//! Approved starter -> sealed operations -> separately authorized candidate.
use super::*;
use axum::extract::State;
use base64::{Engine, engine::general_purpose::STANDARD};
use factorium_domain::changeset::{self, ORDER};
use factorium_pilot::provider::product_operation;

#[derive(Default, Deserialize, Serialize)]
pub(super) struct Journal {
    operations: Vec<Value>,
    selection: Vec<String>,
    pub run: Option<String>,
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
        check(input["project"]["record"].is_object())?;
        let row:Value=sqlx::query_scalar("SELECT jsonb_build_object('run',run,'manifest',manifest,'artifact',artifact,'edits',edits)
            FROM product_builds WHERE subject=$1 AND product=$2 AND revision=$3 AND generation=$4
            AND input_hash=$5 AND parent IS NULL AND state='created' AND artifact IS NOT NULL FOR UPDATE")
            .bind(field(&d["admission"],"digest")?).bind(field(d,"id")?).bind(d["revision"].as_i64().ok_or(BAD)?)
            .bind(s.generation).bind(hash(input.to_string())).fetch_optional(&mut *s.tx).await.map_err(offline)?.ok_or(S::CONFLICT)?;
        verify_bundle(s.app, &row)?;
        let parent = field(&row, "run")?.to_owned();
        let base = field(&row["manifest"]["result"], "tree")?.to_owned();
        let tasks = changeset::tasks(&base, field(&input["project"]["requirements"][0], "id")?);
        let log = if row["edits"].is_null() {
            Journal::default()
        } else {
            let blob = serde_json::from_value(row["edits"].clone()).map_err(offline)?;
            serde_json::from_str(&s.app.vault.open(&format!("changes/{parent}"), &blob)?)
                .map_err(offline)?
        };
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
    s.finish(json!({"version":r.version(),"base":r.base,"tasks":r.tasks,"proposals":proposals,"conflicts":conflicts,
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
        match a.action.as_str() {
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
        if a.action == "integrate" {
            S::ACCEPTED
        } else {
            S::OK
        },
        s.finish(json!({"command_id":a.command_id})).await?,
    ))
}
