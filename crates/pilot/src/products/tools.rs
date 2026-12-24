//! Single-file offline workspaces. Every authority change consumes a state
//! digest under the same project lock as stop, source edits and approvals.
use super::*;
use axum::extract::State;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Lab {
    pub worker: String,
    pub verifier: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Screen {
    pub title: String,
    pub body: String,
    pub actions: Vec<String>,
}
impl Screen {
    fn valid(&self) -> bool {
        text(&self.title, 96)
            && text(&self.body, 512)
            && (1..=8).contains(&self.actions.len())
            && self.actions.iter().all(|v| text(v, 64))
            && self
                .actions
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                == self.actions.len()
    }
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ResultV1 {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    view: Option<Screen>,
}
#[derive(Deserialize, Serialize)]
struct Call {
    fence: String,
    base: String,
    command_id: String,
    #[serde(flatten)]
    op: Op,
}
#[derive(Deserialize, Serialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Op {
    Open { path: String, patch: String },
    Approve {},
    List {},
    Read { path: String },
    Search { query: String },
    Diff {},
    ApplyPatch {},
    Build {},
    Test {},
    Browser {},
    Recover {},
    Withdraw {},
}
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Worker {
    Claim {
        ticket: String,
    },
    Finish {
        ticket: String,
        lease: String,
        result: ResultV1,
    },
}
pub(super) async fn purge(s: &mut Session<'_>) -> Api<()> {
    sqlx::query("UPDATE agent_labs r SET sealed=NULL,deadline=NULL WHERE sealed IS NOT NULL AND
      (generation<>$1 OR NOT EXISTS(SELECT 1 FROM discovery_versions d WHERE d.owner=r.owner AND d.id=r.product
       AND d.revision=r.revision AND d.saved>clock_timestamp()-interval '30 days' AND d.content IS NOT NULL)
       OR EXISTS(SELECT 1 FROM discovery_versions n WHERE n.owner=r.owner AND n.id=r.product AND n.revision>r.revision))")
       .bind(s.generation).execute(&mut *s.tx).await.map_err(offline)?;
    Ok(())
}
pub(super) fn enabled(app: &App) -> Api<()> {
    if cfg!(debug_assertions)
        && app
            .policy
            .products
            .as_ref()
            .and_then(|p| p.agents.as_ref())
            .and_then(|a| a.lab.as_ref())
            .is_some()
    {
        Ok(())
    } else {
        Err(S::NOT_FOUND)
    }
}
pub(super) async fn load(s: &mut Session<'_>, id: &str, d: &Value) -> Api<Value> {
    check(d["expired"] != true)?;
    let rev = d["revision"].as_i64().ok_or(BAD)?;
    let row:Option<Value>=sqlx::query_scalar("SELECT sealed FROM agent_labs WHERE product=$1 AND revision=$2 AND generation=$3 AND sealed IS NOT NULL")
        .bind(id).bind(rev).bind(s.generation).fetch_optional(&mut *s.tx).await.map_err(offline)?;
    let label = format!("lab/{id}/{rev}/{}", s.generation);
    if let Some(blob) = row {
        return previews::decode(s.app, &label, &blob);
    }
    Ok(
        json!({"id":id,"revision":rev,"generation":s.generation,"sequence":0,"state":"empty","base":hash(""),"source":"","results":{}}),
    )
}
fn fence(w: &Value) -> String {
    hash(w.to_string())
}
pub(super) async fn save(
    s: &mut Session<'_>,
    id: &str,
    w: &mut Value,
    who: &str,
    op: &str,
) -> Api<()> {
    let p = &s.app.policy;
    let rev = w["revision"].as_i64().ok_or(BAD)?;
    w["sequence"] = json!(w["sequence"].as_u64().ok_or(BAD)? + 1);
    let label = format!("lab/{id}/{rev}/{}", s.generation);
    let bytes = w.to_string();
    check(bytes.len() <= 65536)?;
    let blob = s.app.vault.seal(&label, &bytes)?;
    let deadline = w["job"]["deadline"].as_u64().map(|v| v as f64);
    sqlx::query("INSERT INTO agent_labs VALUES($1,$2,$3,$4,$5,$6,$7,to_timestamp($8))
      ON CONFLICT(tenant,project,owner,product) DO UPDATE SET revision=$5,generation=$6,sealed=$7,deadline=to_timestamp($8)")
      .bind(&p.tenant).bind(&p.project).bind(&p.operator).bind(id).bind(rev).bind(s.generation).bind(json!(blob)).bind(deadline)
      .execute(&mut *s.tx).await.map_err(offline)?;
    audit(&mut s.tx, who, &format!("lab.{op}"), &fence(w)).await
}
pub(super) async fn view(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path(id): Path<String>,
) -> Api<Json<Value>> {
    enabled(&app)?;
    let (mut s, _, _) = agents::access(&app, &h, &["operator", "reviewer"]).await?;
    let d = s.snapshot(&id).await?;
    let mut w = load(&mut s, &id, &d).await?;
    w["fence"] = json!(fence(&w));
    if let Some(job) = w["job"].as_object_mut() {
        job.remove("lease");
    }
    s.finish(w).await
}
fn path_ok(path: &str) -> Api<()> {
    if path == "app.mjs" { Ok(()) } else { Err(BAD) }
}
fn active(w: &Value) -> Api<()> {
    check(w["until"].as_u64().is_some_and(|v| v > now()) && w["state"] == "active")
}
async fn worker(s: &mut Session<'_>, w: &mut Value, role: &str, a: Worker) -> Api<Value> {
    active(w)?;
    let job = &w["job"];
    check(job["role"] == role && job["base"] == w["base"])?;
    let valid: bool =
        sqlx::query_scalar("SELECT deadline>clock_timestamp() FROM agent_labs WHERE product=$1")
            .bind(field(w, "id")?)
            .fetch_one(&mut *s.tx)
            .await
            .map_err(offline)?;
    check(valid)?;
    let kind = field(job, "kind")?.to_string();
    match a {
        Worker::Claim { ticket } => {
            check(job["ticket"] == ticket && job["lease"].is_null())?;
            let busy: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM agent_labs WHERE deadline>clock_timestamp()",
            )
            .fetch_one(&mut *s.tx)
            .await
            .map_err(offline)?;
            check(busy <= 2)?;
            let lease: String = sqlx::query_scalar("SELECT gen_random_uuid()::text")
                .fetch_one(&mut *s.tx)
                .await
                .map_err(offline)?;
            w["job"]["lease"] = json!(lease);
            Ok(json!({"lease":lease,"base":w["base"],"kind":kind,"source":w["source"]}))
        }
        Worker::Finish {
            ticket,
            lease,
            result,
        } => {
            check(job["ticket"] == ticket && job["lease"] == lease)?;
            check(
                result.view.is_some() == (kind == "browser" && result.ok)
                    && result.view.as_ref().is_none_or(Screen::valid),
            )?;
            w["results"][&kind] = json!(result);
            w["job"] = Value::Null;
            Ok(json!(result))
        }
    }
}
pub(super) async fn command(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path(id): Path<String>,
    Json(raw): Json<Value>,
) -> Api<Json<Value>> {
    enabled(&app)?;
    let (mut s, who, role) = agents::access(
        &app,
        &h,
        &["operator", "reviewer", "lab-worker", "lab-check"],
    )
    .await?;
    let d = s.snapshot(&id).await?;
    check(d["confirmed"] == true)?;
    let mut w = load(&mut s, &id, &d).await?;
    let op = field(&raw, "action")?.to_string();
    let out = if matches!(op.as_str(), "claim" | "finish") {
        if !matches!(role, "lab-worker" | "lab-check") {
            return Err(S::FORBIDDEN);
        }
        worker(
            &mut s,
            &mut w,
            role,
            serde_json::from_value(raw).map_err(|_| BAD)?,
        )
        .await?
    } else {
        let a: Call = serde_json::from_value(raw).map_err(|_| BAD)?;
        let expected = if matches!(a.op, Op::Approve {}) {
            "reviewer"
        } else {
            "operator"
        };
        if role != expected {
            return Err(S::FORBIDDEN);
        }
        check(uuid(&a.command_id) && a.fence == fence(&w) && w["base"] == a.base)?;
        w["command"] = json!(a.command_id);
        match a.op {
            Op::Withdraw {} => {
                w = json!({"id":id,"revision":d["revision"],"generation":s.generation,"sequence":w["sequence"],"state":"withdrawn","base":hash(""),"source":"","results":{}});
                json!({"removed":true})
            }
            Op::Recover {} => {
                let expired:Option<bool>=sqlx::query_scalar("SELECT deadline<=clock_timestamp() FROM agent_labs WHERE product=$1 AND deadline IS NOT NULL")
                    .bind(&id).fetch_optional(&mut *s.tx).await.map_err(offline)?;
                check(expired == Some(true))?;
                w["job"] = Value::Null;
                json!({"recovered":true})
            }
            Op::Open { path, patch } => {
                check(matches!(w["state"].as_str(), Some("empty" | "withdrawn")))?;
                if matches!(path.as_str(), "package.json" | "package-lock.json") {
                    json!({"review":"dependency"})
                } else {
                    path_ok(&path)?;
                    if !text(&patch, 8192) || patch.starts_with("#!") {
                        return Err(BAD);
                    }
                    w["task"] = json!(a.command_id);
                    w["patch"] = json!(patch);
                    w["state"] = json!("review");
                    w["until"] = json!(s.until);
                    w["before"] = w["source"].clone();
                    json!({"review":"patch"})
                }
            }
            Op::Approve {} => {
                check(w["state"] == "review" && w["until"].as_u64().is_some_and(|v| v > now()))?;
                w["until"] = json!(s.until.min(w["until"].as_u64().ok_or(BAD)?));
                w["state"] = json!("active");
                w["reviewer"] = json!(who);
                json!({"approved":true})
            }
            action => {
                active(&w)?;
                check(w["job"].is_null())?;
                let source = field(&w, "source")?;
                match action {
                    Op::List {} => json!({"files":["app.mjs"]}),
                    Op::Read { path } => {
                        path_ok(&path)?;
                        json!({"text":source})
                    }
                    Op::Search { query } => {
                        if !text(&query, 96) {
                            return Err(BAD);
                        }
                        let lines: Vec<_> = source
                            .lines()
                            .enumerate()
                            .filter_map(|(i, v)| v.contains(&query).then_some(i + 1))
                            .take(32)
                            .collect();
                        json!({"lines":lines})
                    }
                    Op::Diff {} => json!({"before":w["before"],"after":source}),
                    Op::ApplyPatch {} => {
                        check(w["applied"] != true)?;
                        w["base"] = json!(hash(field(&w, "patch")?));
                        w["source"] = w["patch"].clone();
                        w["applied"] = json!(true);
                        json!({"base":w["base"]})
                    }
                    Op::Build {} | Op::Test {} | Op::Browser {} => {
                        let count = w["executions"].as_u64().unwrap_or(0);
                        check(w["applied"] == true && count < 4)?;
                        w["executions"] = json!(count + 1);
                        let busy: i64 = sqlx::query_scalar(
                            "SELECT count(*) FROM agent_labs WHERE deadline>clock_timestamp()",
                        )
                        .fetch_one(&mut *s.tx)
                        .await
                        .map_err(offline)?;
                        check(busy < 2)?;
                        let ticket = hash(json!([a.fence, a.command_id, op, a.base]).to_string());
                        let deadline = w["until"].as_u64().ok_or(BAD)?.min(now() + 60);
                        w["job"] = json!({"role":"lab-worker","kind":op,"ticket":ticket,"deadline":deadline,"base":a.base});
                        json!({"ticket":ticket})
                    }
                    _ => return Err(BAD),
                }
            }
        }
    };
    save(&mut s, &id, &mut w, &who, &op).await?;
    s.finish(out).await
}
