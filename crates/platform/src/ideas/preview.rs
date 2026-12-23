//! Trial rows never enter discovery, the idea list, or shared command receipts.
pub(super) mod package;
use super::{
    outline::Task,
    runtime::{self, Action, Layout, Row},
    *,
};

pub(super) struct Failure(StatusCode, &'static str);
impl IntoResponse for Failure {
    fn into_response(self) -> axum::response::Response {
        (self.0, Json(json!({"reason":self.1}))).into_response()
    }
}
impl From<Error> for Failure {
    fn from(e: Error) -> Self {
        match e {
            Error::Conflict => Self(StatusCode::CONFLICT, "stale_review"),
            Error::Invalid => Self(StatusCode::UNPROCESSABLE_ENTITY, "invalid_command"),
            Error::Internal => Self(StatusCode::INTERNAL_SERVER_ERROR, "unavailable"),
            _ => Self(e.into_response().status(), "access_required"),
        }
    }
}
impl From<sqlx::Error> for Failure {
    fn from(e: sqlx::Error) -> Self {
        Self::from(Error::from(e))
    }
}
type Result<T> = std::result::Result<T, Failure>;
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Command {
    key: String,
    revision: String,
    data_version: i64,
    action: Action,
}
struct Context {
    owner: String,
    generation: i64,
    funded: bool,
    expires: i64,
    now: i64,
    run: String,
    revision: String,
    spec: Value,
    task: Task,
}

async fn scope(a: &mut auth::Access, run: &str, owner: Option<&str>) -> Api<()> {
    sqlx::query(
        "SELECT set_config('factorium.preview_owner',$1,true),
                set_config('factorium.preview_run',$2,true)",
    )
    .bind(owner.unwrap_or(&a.actor))
    .bind(run)
    .execute(&mut *a.tx)
    .await?;
    Ok(())
}

pub(super) async fn discard(a: &mut auth::Access, id: &str, run: &str) -> Api<()> {
    scope(a, run, None).await?;
    sqlx::query("DELETE FROM studio_previews WHERE idea=$1 AND run=$2 AND owner=$3")
        .bind(id)
        .bind(run)
        .bind(&a.actor)
        .execute(&mut *a.tx)
        .await?;
    Ok(())
}

async fn authorized(a: &mut auth::Access, id: &str) -> Api<Context> {
    context(a, id, false).await
}
fn studio_enabled() -> Api<()> {
    if env::var("FACTORIUM_STUDIO").as_deref() == Ok("off") {
        return Err(Error::NotFound);
    }
    Ok(())
}
async fn context(a: &mut auth::Access, id: &str, review: bool) -> Api<Context> {
    studio_enabled()?;
    if a.role != "operator" && !(review && a.role == "approver") {
        return Err(Error::Forbidden);
    }
    let generation: i64 = sqlx::query_scalar("SELECT version FROM projects WHERE open FOR SHARE")
        .fetch_optional(&mut *a.tx)
        .await?
        .ok_or(Error::Conflict)?;
    // Serialize approval changes, withdrawal, and data writes on the parent row.
    let (owner,mut s):(String,Value) =
        sqlx::query_as("SELECT author,state FROM ideas WHERE id=$1 AND ((author=$2 AND NOT $3) OR (author<>$2 AND $3)) FOR UPDATE")
            .bind(id)
            .bind(&a.actor)
            .bind(a.role=="approver")
            .fetch_optional(&mut *a.tx)
            .await?
            .ok_or(Error::NotFound)?;
    let now: i64 = sqlx::query_scalar("SELECT extract(epoch FROM clock_timestamp())::bigint")
        .fetch_one(&mut *a.tx)
        .await?;
    let run = s["run"].as_str().ok_or(Error::Conflict)?.to_owned();
    if s["generation"] != generation
        || s["scope"] != "solo"
        || !s["outline"].is_object()
        || !matches!(
            (s["stage"].as_str(), s["g1"]["choice"].as_str()),
            (Some("funded"), Some("fund")) | (Some("experiment"), Some("experiment"))
        )
        || s["g1"]["actor"] == owner
        || s["brief"] != outline::brief(&s)
        || !s["reports"]
            .as_array()
            .is_some_and(|r| valid_reports(&s, r))
    {
        return Err(Error::Conflict);
    }
    journey::current(&mut a.tx, &s, now).await?;
    let decision = s
        .as_object_mut()
        .ok_or(Error::Conflict)?
        .remove("g1")
        .ok_or(Error::Conflict)?;
    s["stage"] = json!("evidence");
    if decision["subject"] != hash(s.to_string()) {
        return Err(Error::Conflict);
    }
    let task = Task::parse(&s["outline"]["task"])?;
    let spec = runtime::definition(&task);
    let revision = hash(json!([TENANT, PROJECT, id, run, generation, decision, spec]).to_string());
    scope(a, &run, Some(&owner)).await?;
    Ok(Context {
        generation,
        owner,
        funded: decision["choice"] == "fund",
        expires: s["expires"].as_i64().ok_or(Error::Conflict)?,
        now,
        run,
        revision,
        spec,
        task,
    })
}

struct Snapshot {
    version: i64,
    rows: Vec<Row>,
    layouts: Vec<Layout>,
    evidence: Value,
}
impl Snapshot {
    fn invalidate(&mut self) {
        self.evidence["checks"] = json!([]);
        self.evidence["practice"] = Value::Null;
        self.advance();
    }
    fn advance(&mut self) {
        self.evidence["version"] = json!(self.evidence["version"].as_i64().unwrap() + 1);
    }
    fn assess(&mut self, c: &Context, cmd: Action, revision: &str) -> Result<()> {
        let version = self.evidence["version"].as_i64().unwrap();
        match cmd {
            Action::Check { evidence } if evidence == version => {
                self.evidence["checks"] = runtime::checks::run(
                    &c.task,
                    &c.spec,
                    self.history(c).last().unwrap(),
                    revision,
                );
            }
            Action::Practice {
                evidence,
                consent: true,
                success,
                assisted,
                issue,
            } if evidence == version && self.evidence["practice"].is_null() => {
                if !matches!(issue.as_str(), "none" | "navigation" | "wording" | "rule")
                    || (!success && issue == "none")
                {
                    return Err(Error::Invalid.into());
                }
                self.evidence["practice"] = json!({"consent":true,"simulation":true,"revision":revision,"task":c.task.mode,"success":success,"assisted":assisted,"issue":issue});
                self.evidence["repeat"] = json!(!success);
            }
            Action::Withdraw { evidence }
                if evidence == version && !self.evidence["practice"].is_null() =>
            {
                self.invalidate();
                return Ok(());
            }
            _ => return Err(Failure(StatusCode::CONFLICT, "stale_evidence")),
        }
        self.advance();
        Ok(())
    }
    fn revision(&self, c: &Context) -> String {
        if self.layouts.is_empty() {
            c.revision.clone()
        } else {
            hash(json!([c.revision, self.layouts]).to_string())
        }
    }
    fn history(&self, c: &Context) -> Vec<Layout> {
        let mut history = vec![Layout::initial(&c.task)];
        history.extend(self.layouts.iter().cloned());
        history
    }
}
async fn snapshot(a: &mut auth::Access, id: &str, c: &Context) -> Api<Option<Snapshot>> {
    let record: Option<(String, Value, i64, Value, Value,Value)> = sqlx::query_as(
        "SELECT revision, definition, data_version, CASE WHEN $4 THEN records ELSE '[]'::jsonb END,layouts,
         jsonb_build_object('checks',check_results,'practice',CASE WHEN $4 THEN practice END,'version',evidence_version,'repeat',repeat_task) FROM studio_previews
         WHERE idea=$1 AND run=$2 AND owner=$3",
    )
    .bind(id)
    .bind(&c.run)
    .bind(&c.owner)
    .bind(a.actor==c.owner)
    .fetch_optional(&mut *a.tx)
    .await?;
    if let Some((revision, spec, version, records, layouts, evidence)) = record {
        let layouts: Vec<Layout> = serde_json::from_value(layouts).map_err(|_| Error::Conflict)?;
        if !layouts.iter().all(|v| v.valid(&c.task)) {
            return Err(Error::Conflict);
        }
        if revision != c.revision || !runtime::valid(&spec, &c.task) {
            return Err(Error::Conflict);
        }
        Ok(Some(Snapshot {
            evidence,
            layouts,
            version,
            rows: serde_json::from_value(records).map_err(|_| Error::Internal)?,
        }))
    } else {
        Ok(None)
    }
}

pub(super) async fn read(
    State(app): State<App>,
    Path(id): Path<String>,
    h: HeaderMap,
) -> Result<impl IntoResponse> {
    let mut a = member(&app, &h).await?;
    let c = authorized(&mut a, &id).await?;
    let current = snapshot(&mut a, &id, &c).await?;
    let opened = current.is_some();
    let snapshot = current.unwrap_or(Snapshot {
        evidence: json!({"checks":[],"version":0,"practice":null,"repeat":false}),
        version: -1,
        layouts: vec![],
        rows: vec![],
    });
    let actions = if opened {
        let mut actions = c.spec["app"]["actions"].clone();
        actions.as_array_mut().unwrap().extend([
            json!("check"),
            json!("practice"),
            json!("withdraw"),
        ]);
        if snapshot.layouts.len() < 19 {
            actions.as_array_mut().unwrap().push(json!("edit"));
        }
        actions
    } else {
        json!(["open"])
    };
    let today: String =
        sqlx::query_scalar("SELECT to_char(clock_timestamp() AT TIME ZONE 'UTC','YYYY-MM-DD')")
            .fetch_one(&mut *a.tx)
            .await?;
    a.tx.commit().await?;
    Ok((
        [("cache-control", "no-store")],
        Json(
            json!({"revision":snapshot.revision(&c),"evidence":snapshot.evidence,"history":snapshot.history(&c),"definition":c.spec,"run":c.run,"data_version":snapshot.version,
 "actions":actions,"records":snapshot.rows,"today":today,"opened":opened}),
        ),
    ))
}

pub(super) async fn write(
    State(app): State<App>,
    Path(id): Path<String>,
    h: HeaderMap,
    payload: std::result::Result<Json<Command>, axum::extract::rejection::JsonRejection>,
) -> Result<impl IntoResponse> {
    csrf(&h)?;
    let Json(b) = payload.map_err(|e| Failure(e.status(), "invalid_command"))?;
    if b.key.len() != 36
        || !b.key.chars().enumerate().all(|(i, ch)| {
            if [8, 13, 18, 23].contains(&i) {
                ch == '-'
            } else {
                ch.is_ascii_hexdigit()
            }
        })
    {
        return Err(Error::Invalid.into());
    }
    let mut a = member(&app, &h).await?;
    let c = authorized(&mut a, &id).await?;
    let current = snapshot(&mut a, &id, &c).await?;
    let mut revision = current
        .as_ref()
        .map_or_else(|| c.revision.clone(), |s| s.revision(&c));
    // An exact retry can reference a prior edit, but never a different approval or run.
    if b.revision != c.revision
        && !current.as_ref().is_some_and(|s| {
            (1..=s.layouts.len())
                .any(|i| hash(json!([c.revision, &s.layouts[..i]]).to_string()) == b.revision)
        })
    {
        return Err(Error::Conflict.into());
    }
    let request = json!({"preview":hash(json!([id,b]).to_string())});
    if let Some(receipt) = a.previous(&b.key, &request).await? {
        return Ok(Json(receipt));
    }
    if b.revision != revision {
        return Err(Failure(StatusCode::CONFLICT, "stale_layout"));
    }
    if current.as_ref().map_or(-1, |s| s.version) != b.data_version {
        return Err(Failure(StatusCode::CONFLICT, "stale_data"));
    }
    let mut version = b.data_version + 1;
    let action = json!(b.action)["type"].clone();
    if let Some(mut s) = current {
        if matches!(
            b.action,
            Action::Check { .. } | Action::Practice { .. } | Action::Withdraw { .. }
        ) {
            s.assess(&c, b.action, &revision)?;
            version = b.data_version;
        } else if let Action::Edit { layout, confirm } = b.action {
            if !confirm || !layout.valid(&c.task) || s.history(&c).last() == Some(&layout) {
                return Err(Error::Invalid.into());
            }
            if s.layouts.len() >= 19 {
                return Err(Failure(StatusCode::CONFLICT, "revision_limit"));
            }
            s.invalidate();
            s.layouts.push(layout);
            revision = s.revision(&c);
            version = b.data_version;
        } else {
            if matches!(b.action, Action::Reset { .. }) {
                s.invalidate();
            }
            runtime::apply(c.task.mode, &c.spec, &mut s.rows, b.action, version).map_err(
                |reason| {
                    Failure(
                        if matches!(
                            reason,
                            "overlap" | "already_lent" | "duplicate_name" | "not_active"
                        ) {
                            StatusCode::CONFLICT
                        } else {
                            StatusCode::UNPROCESSABLE_ENTITY
                        },
                        reason,
                    )
                },
            )?;
        }
        let n = sqlx::query(
            "UPDATE studio_previews SET data_version=$1,records=$2,layouts=$8,check_results=$9,practice=$10,
          review=CASE WHEN evidence_version=$11 THEN review END,evidence_version=$11,repeat_task=$12
         WHERE idea=$3 AND run=$4 AND revision=$5 AND data_version=$6 AND owner=$7",
        )
        .bind(version)
        .bind(json!(s.rows))
        .bind(&id)
        .bind(&c.run)
        .bind(&c.revision)
        .bind(b.data_version)
        .bind(&a.actor)
        .bind(json!(s.layouts))
        .bind(&s.evidence["checks"])
        .bind((!s.evidence["practice"].is_null()).then_some(&s.evidence["practice"]))
        .bind(s.evidence["version"].as_i64().unwrap())
        .bind(s.evidence["repeat"].as_bool().unwrap())
        .execute(&mut *a.tx)
        .await?
        .rows_affected();
        if n != 1 {
            return Err(Error::Conflict.into());
        }
    } else {
        if !matches!(b.action, Action::Open {}) || !runtime::valid(&c.spec, &c.task) {
            return Err(Error::Invalid.into());
        }
        sqlx::query(
            "INSERT INTO studio_previews(tenant,project,idea,owner,run,revision,definition,records)
         VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
        )
        .bind(TENANT)
        .bind(PROJECT)
        .bind(&id)
        .bind(&a.actor)
        .bind(&c.run)
        .bind(&c.revision)
        .bind(&c.spec)
        .bind(json!(runtime::seeds(&c.spec)))
        .execute(&mut *a.tx)
        .await?;
    }
    let receipt = json!({"idea":id,"revision":revision,"data_version":version,"action":action});
    a.audit("studio.change", receipt.clone()).await?;
    Ok(a.finish(&b.key, request, receipt).await?)
}
