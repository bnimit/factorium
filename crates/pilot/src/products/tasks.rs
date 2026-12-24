//! Approved starter -> sealed operations -> separately authorized candidate.
use super::*;
use axum::extract::State;
use base64::{Engine, engine::general_purpose::STANDARD};
use factorium_domain::changeset::{self, ORDER};
use factorium_domain::task_graph;
use factorium_pilot::provider::product_operation;

#[derive(Default, Deserialize, Serialize)]
pub(super) struct Journal {
    #[serde(default, skip_serializing_if = "Value::is_null")]
    graph: Value,
    operations: Vec<Value>,
    selection: Vec<String>,
    pub run: Option<String>,
    #[serde(default)]
    pub verdict: Option<Value>,
    #[serde(default)]
    pub history: Vec<Value>,
    #[serde(default)]
    pub proofs: Vec<Value>,
    #[serde(default)]
    pub workspace: Value,
}

pub(super) struct Review {
    pub parent: String,
    base: String,
    pub log: Journal,
    tasks: Value,
    input: Value,
}

pub(super) fn verify_bundle(app: &App, row: &Value) -> Api<()> {
    let sealed = serde_json::from_value(row["artifact"].clone()).map_err(offline)?;
    let bundle = app
        .vault
        .open(&format!("starter/{}", field(row, "run")?), &sealed)?;
    check(
        row["manifest"]["result"]["bundle"]
            == hash(STANDARD.decode(bundle.as_bytes()).map_err(|_| BAD)?),
    )
}

impl Review {
    pub async fn load(s: &mut Session<'_>, d: &Value) -> Api<Self> {
        let input = build::input(s.app, d)?;
        let approved = &d["admission"]["checks"]["graph"];
        check(input["project"]["record"].is_object() || approved.is_object())?;
        let row:Value=sqlx::query_scalar("SELECT jsonb_build_object('run',run,'manifest',manifest,'artifact',artifact,'edits',edits)
            FROM product_builds WHERE subject=$1 AND product=$2 AND revision=$3 AND generation=$4
            AND input_hash=$5 AND parent IS NULL AND state='created' AND artifact IS NOT NULL FOR UPDATE")
            .bind(field(&d["admission"],"digest")?).bind(field(d,"id")?).bind(d["revision"].as_i64().ok_or(BAD)?)
            .bind(s.generation).bind(hash(input.to_string())).fetch_optional(&mut *s.tx).await.map_err(offline)?.ok_or(S::CONFLICT)?;
        verify_bundle(s.app, &row)?;
        let parent = field(&row, "run")?.to_owned();
        let base = field(&row["manifest"]["result"], "tree")?.to_owned();
        let tasks = changeset::tasks(&base, field(&input["project"]["requirements"][0], "id")?);
        let mut log = if row["edits"].is_null() {
            Journal::default()
        } else {
            let blob = serde_json::from_value(row["edits"].clone()).map_err(offline)?;
            serde_json::from_str(&s.app.vault.open(&format!("changes/{parent}"), &blob)?)
                .map_err(offline)?
        };
        if approved.is_object() && log.graph.is_null() {
            log.graph = task_graph::bind(
                approved,
                &base,
                d["admission"]["subject"]["until"].as_u64().ok_or(BAD)?,
            )
            .ok_or(BAD)?;
        }
        verdicts::verify(s.app, &log)?;
        Ok(Self {
            parent,
            base,
            log,
            tasks,
            input,
        })
    }
    pub async fn save(&self, s: &mut Session<'_>) -> Api<()> {
        let blob = s.app.vault.seal(
            &format!("changes/{}", self.parent),
            &json!(self.log).to_string(),
        )?;
        sqlx::query("UPDATE product_builds SET edits=$2 WHERE run=$1::uuid")
            .bind(&self.parent)
            .bind(json!(blob))
            .execute(&mut *s.tx)
            .await
            .map_err(offline)?;
        Ok(())
    }
    fn version(&self) -> String {
        hash(json!([self.base, self.log]).to_string())
    }
    fn repair(&self) -> Api<Value> {
        let Some(report) = &self.log.verdict else {
            return Ok(Value::Null);
        };
        let Some((role, failed)) = verdicts::assignment(report, &self.log.history) else {
            return Ok(Value::Null);
        };
        let Some(mut operation) = self
            .log
            .operations
            .iter()
            .find(|op| op["task"] == role)
            .cloned()
        else {
            return Err(BAD);
        };
        if self
            .log
            .operations
            .iter()
            .any(|op| op["task"] == role && op["variant"] == "guarded")
        {
            return Ok(Value::Null);
        }
        operation["variant"] = json!("guarded");
        let mut repair = self.proposal(&operation)?;
        repair["failed"] = json!(failed);
        repair["before"] = self.work()?["patch"]["files"].clone();
        Ok(repair)
    }
    fn proposal(&self, op: &Value) -> Api<Value> {
        changeset::proposal(&self.tasks, op, &self.input["project"]["record"]).ok_or(BAD)
    }
    fn proposals(&self) -> Api<Vec<Value>> {
        self.log
            .operations
            .iter()
            .map(|op| self.proposal(op))
            .collect()
    }
    pub fn work(&self) -> Api<Value> {
        let mut work = self.input.clone();
        let mut patch =
            changeset::integrate(&self.proposals()?, &self.log.selection).ok_or(S::CONFLICT)?;
        patch["base"] = json!(self.base);
        work["patch"] = patch;
        Ok(work)
    }
    async fn queue(&mut self, s: &mut Session<'_>, d: &Value, a: &Request) -> Api<()> {
        let digest = hash(self.work()?.to_string());
        let until = d["admission"]["subject"]["until"].as_i64().ok_or(BAD)?;
        let run:String=sqlx::query_scalar("INSERT INTO product_builds(tenant,project,owner,product,revision,generation,subject,command,input_hash,parent,deadline)
          SELECT tenant,project,owner,product,revision,generation,$1,$2::uuid,$3,run,least(to_timestamp($4),clock_timestamp()+interval '10 minutes')
          FROM product_builds WHERE run=$5::uuid AND (SELECT count(*) FROM product_builds WHERE state IN ('queued','building'))<2
          ON CONFLICT DO NOTHING RETURNING run::text")
          .bind(hash(json!([self.version(),digest]).to_string())).bind(&a.command_id).bind(digest)
          .bind(until as f64).bind(&self.parent).fetch_optional(&mut *s.tx).await.map_err(offline)?.ok_or(S::CONFLICT)?;
        self.log.run = Some(run);
        Ok(())
    }
}

pub(super) async fn candidate(s: &mut Session<'_>, d: &Value, run: &str) -> Api<Value> {
    let r = Review::load(s, d).await?;
    check(r.log.run.as_deref() == Some(run))?;
    r.work()
}

pub(super) async fn view(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path(id): Path<String>,
) -> Api<Json<Value>> {
    let mut s = Session::begin(&app, &h).await?;
    let d = s.snapshot(&id).await?;
    build::sweep(&mut s.tx, &app).await?;
    let r = Review::load(&mut s, &d).await?;
    let proposals = r.proposals()?;
    let conflicts = ORDER
        .into_iter()
        .filter(|role| proposals.iter().filter(|p| p["role"] == *role).count() > 1)
        .collect::<Vec<_>>();
    let candidate: Option<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('state',state,'run',run,'tree',manifest->'result'->'tree')
       FROM product_builds WHERE parent=$1::uuid AND run=$2::uuid",
    )
    .bind(&r.parent)
    .bind(&r.log.run)
    .fetch_optional(&mut *s.tx)
    .await
    .map_err(offline)?;
    let old = include_str!("../../../../fixtures/product-starters/web/src/main.tsx");
    check(build::main_digest() == hash(old))?;
    s.finish(json!({"version":r.version(),"base":r.base,"graph":r.log.graph,"tasks":if r.input["project"]["record"].is_object(){r.tasks.clone()}else{json!([])},"proposals":proposals,"conflicts":conflicts,
        "preview":app.policy.products.as_ref().is_some_and(|p|p.preview),
        "enabled":app.policy.products.as_ref().is_some_and(|p|p.evaluator.is_some()),
        "verdict":r.log.verdict,"round":r.log.history.len(),"repair":r.repair()?,
        "before":{"src/main.tsx":old},"selection":r.log.selection,"candidate":candidate})).await
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    command_id: String,
    expected_revision: i64,
    base: String,
    version: String,
    action: String,
    operation: Option<Value>,
    selection: Option<Vec<String>>,
    consent: Option<bool>,
}

pub(super) async fn apply(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path(id): Path<String>,
    Json(a): Json<Request>,
) -> Api<(S, Json<Value>)> {
    let mut s = Session::begin(&app, &h).await?;
    let d = s.snapshot(&id).await?;
    check(d["revision"] == a.expected_revision)?;
    if !uuid(&a.command_id) {
        return Err(BAD);
    }
    build::sweep(&mut s.tx, &app).await?;
    let mut r = Review::load(&mut s, &d).await?;
    let owner = &app.policy.operator;
    let fingerprint = hash(json!(["project-changes", id, a]).to_string());
    let insert=sqlx::query("INSERT INTO product_commands(tenant,project,owner,command_id,fingerprint,product,revision,action)
        VALUES($1,$2,$3,$4::uuid,$5,$6,$7,$8) ON CONFLICT DO NOTHING")
        .bind(&app.policy.tenant).bind(&app.policy.project).bind(owner)
        .bind(&a.command_id).bind(&fingerprint).bind(&id).bind(a.expected_revision).bind(&a.action)
        .execute(&mut *s.tx).await.map_err(offline)?;
    if insert.rows_affected() == 0 {
        let prior: String = sqlx::query_scalar(
            "SELECT fingerprint FROM product_commands WHERE command_id=$1::uuid",
        )
        .bind(&a.command_id)
        .fetch_one(&mut *s.tx)
        .await
        .map_err(offline)?;
        check(prior == fingerprint)?;
    } else {
        check(a.base == r.base && a.version == r.version())?;
        if a.action != "replan" {
            check(r.input["project"]["record"].is_object())?;
        }
        match a.action.as_str() {
            "replan" => {
                check(
                    r.log.run.is_none()
                        && r.log.operations.is_empty()
                        && a.selection.is_none()
                        && a.consent == Some(true),
                )?;
                r.log.graph = task_graph::replan(
                    &r.log.graph,
                    a.operation.as_ref().ok_or(BAD)?,
                    &Default::default(),
                )
                .ok_or(BAD)?;
            }
            "prepare" | "propose" => {
                check(r.log.run.is_none() && a.selection.is_none() && a.consent.is_none())?;
                if a.action == "prepare" && a.operation.is_none() {
                    let before = r.log.operations.len();
                    for task in r.tasks.as_array().ok_or(BAD)? {
                        if !r.log.operations.iter().any(|op| op["task"] == task["role"]) {
                            let op = product_operation(task).ok_or(BAD)?;
                            r.proposal(&op)?;
                            r.log.operations.push(op);
                        }
                    }
                    check(r.log.operations.len() > before)?;
                } else if a.action == "propose" {
                    let op = a.operation.as_ref().ok_or(BAD)?;
                    check(op["variant"] != "guarded")?;
                    r.proposal(op)?;
                    check(!r.log.operations.contains(op))?;
                    r.log.operations.push(op.clone());
                } else {
                    return Err(BAD);
                }
            }
            "integrate" => {
                check(r.log.run.is_none() && a.consent == Some(true) && a.operation.is_none())?;
                r.log.selection = a.selection.clone().ok_or(BAD)?;
                r.queue(&mut s, &d, &a).await?;
            }
            "repair" => {
                let fix = r.repair()?;
                check(
                    fix.is_object()
                        && a.consent == Some(true)
                        && a.operation.is_none()
                        && json!(a.selection) == json!([fix["digest"]]),
                )?;
                let current = r.work()?;
                let old = current["patch"]["chunks"]
                    .as_array()
                    .ok_or(BAD)?
                    .iter()
                    .find(|c| c["role"] == fix["role"])
                    .ok_or(BAD)?;
                let selected = r
                    .log
                    .selection
                    .iter_mut()
                    .find(|v| old["digest"] == **v)
                    .ok_or(BAD)?;
                *selected = field(&fix, "digest")?.to_owned();
                r.log.operations.push(fix["operation"].clone());
                r.log.history.push(r.log.verdict.take().ok_or(BAD)?);
                r.queue(&mut s, &d, &a).await?;
            }
            "cancel" => {
                let res=sqlx::query("UPDATE product_builds SET state='cancelled',finished=clock_timestamp(),lease=NULL,cancellation=$1::uuid
                    WHERE parent=$2::uuid AND run=$3::uuid AND state IN ('queued','building')")
                    .bind(&a.command_id).bind(&r.parent).bind(&r.log.run).execute(&mut *s.tx).await.map_err(offline)?;
                check(res.rows_affected() == 1)?;
            }
            _ => return Err(BAD),
        }
        r.save(&mut s).await?;
        audit(
            &mut s.tx,
            owner,
            &format!("changes.{}", a.action),
            &a.command_id,
        )
        .await?;
    }
    Ok((
        if matches!(a.action.as_str(), "integrate" | "repair") {
            S::ACCEPTED
        } else {
            S::OK
        },
        s.finish(json!({"command_id":a.command_id})).await?,
    ))
}
