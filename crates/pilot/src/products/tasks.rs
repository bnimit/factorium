//! Approved starter -> sealed operations -> separately authorized candidate.
use super::*;
#[path = "iteration.rs"]
pub(super) mod iteration;
#[path = "parallel.rs"]
pub(super) mod parallel;
use axum::extract::State;
use base64::{Engine, engine::general_purpose::STANDARD};
use factorium_domain::changeset::{self, ORDER};
use factorium_domain::task_graph;
use factorium_pilot::provider::product_operation;

#[derive(Default, Deserialize, Serialize)]
pub(super) struct Journal {
    #[serde(default, skip_serializing_if = "Value::is_null")]
    graph: Value,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    iteration: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) batch: Option<parallel::Batch>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    generated: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    discarded: Vec<Value>,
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
        sqlx::query("UPDATE product_builds SET edits=$2,task_slots=$3 WHERE run=$1::uuid")
            .bind(&self.parent)
            .bind(json!(blob))
            .bind(
                self.log
                    .batch
                    .as_ref()
                    .map(|b| b.slots())
                    .unwrap_or_default(),
            )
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
    fn node(&self, id: &str) -> Api<&Value> {
        self.log.graph["nodes"]
            .as_array()
            .and_then(|nodes| nodes.iter().find(|v| v["id"] == id))
            .ok_or(S::CONFLICT)
    }
    fn preimages(node: &Value) -> Api<Value> {
        let mut result = json!({});
        for path in node["write"].as_array().ok_or(BAD)? {
            let path = path.as_str().ok_or(BAD)?;
            result[path] = if path == "src/main.tsx" {
                build::main_digest()
            } else {
                json!(hash(""))
            };
        }
        Ok(result)
    }
    pub(super) fn source_context(&self, id: &str, role: &str) -> Api<Value> {
        let node = self.node(id)?;
        check(
            self.log.run.is_none()
                && self.log.operations.is_empty()
                && self.log.discarded.len() < 3
                && node["role"] == role
                && !self.log.generated.contains_key(id)
                && node["after"].as_array().is_some_and(|deps| {
                    deps.iter().all(|key| {
                        key.as_str()
                            .is_some_and(|k| self.log.generated.contains_key(k))
                    })
                }),
        )?;
        let req: Vec<_> = self.input["project"]["requirements"]
            .as_array()
            .ok_or(BAD)?
            .iter()
            .filter(|r| {
                node["requirements"]
                    .as_array()
                    .is_some_and(|ids| ids.contains(&r["id"]))
            })
            .collect();
        let mut ctx = json!({"schema":"source-request.v1","task":id,"graph":self.log.graph["digest"],"epoch":self.log.discarded.len(),
            "base":self.base,"rules":self.input["project"]["rules"],"requirements":req,"write":node["write"],"read":node["read"],"preimages":Self::preimages(node)?,
            "contract":"Each feature uses a default View.tsx export and named step(value) in domain.mjs, load and save in storage.mjs. Test step in domain.test.mjs. Entry imports the feature views."});
        if let Some(fix) = self.focus().filter(|v| v["task"] == id) {
            let path = field(fix, "path")?;
            let old = field(&fix["previous"]["files"], path)?;
            ctx["write"] = json!([path]);
            ctx["preimages"] = json!({(path):hash(old)});
            ctx["repair"] = json!({"prior":old,"hypothesis":fix["hypothesis"],"failure":fix["issue"]["outcome"],"reproducer":fix["issue"]["reproducer"],"limit":1});
        }
        Ok(ctx)
    }
    pub(super) fn matches_turn(&self, r: &factorium_domain::agent::RunV1, id: &str) -> bool {
        if self.previous().any(|prior| {
            prior["task"] == id
                && prior["run"] == r.run
                && prior["context"] == r.grant.selection["source_context"]
        }) {
            return true;
        }
        if let Some(staged) = self.log.generated.get(id) {
            return staged["run"] == r.run
                && staged["context"] == r.grant.selection["source_context"];
        }
        self.source_context(id, &r.grant.agent)
            .is_ok_and(|v| hash(v.to_string()) == r.grant.selection["source_context"])
    }
    fn previous(&self) -> impl Iterator<Item = &Value> {
        self.log
            .batch
            .iter()
            .flat_map(|b| b.repairs.iter())
            .map(|v| &v["previous"])
    }
    async fn verify_sources(&self, s: &mut Session<'_>, d: &Value) -> Api<()> {
        for item in self.log.generated.values().chain(self.previous()) {
            let turn = agents::load(s, field(d, "id")?, field(item, "run")?).await?;
            check(
                turn.state == "accepted"
                    && turn.dispatch.as_deref() == item["attempt"].as_str()
                    && agents::source_current(s, &turn, d, self).await?,
            )?;
        }
        Ok(())
    }
    pub fn work(&self) -> Api<Value> {
        let mut work = self.input.clone();
        if !self.log.generated.is_empty() {
            let order = self.log.graph["order"].as_array().ok_or(BAD)?;
            check(order.len() == self.log.generated.len())?;
            let mut files = json!({});
            let mut trace = json!({});
            for key in order {
                let id = key.as_str().ok_or(BAD)?;
                let part = self.log.generated.get(id).ok_or(S::CONFLICT)?;
                for (path, source) in part["files"].as_object().ok_or(BAD)? {
                    check(files.get(path).is_none())?;
                    files[path] = source.clone();
                    trace[path] = self.trace(id, path, part)?;
                }
            }
            work["patch"] = json!({"schema":"factorium.source.v1","graph":self.log.graph,"base":self.base,"files":files,"trace":trace});
            return Ok(work);
        }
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
    r.verify_sources(s, d).await?;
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
        "SELECT jsonb_build_object('state',state,'run',run,'tree',manifest->'result'->'tree','source',manifest->'source')
       FROM product_builds WHERE parent=$1::uuid AND run=$2::uuid",
    )
    .bind(&r.parent)
    .bind(&r.log.run)
    .fetch_optional(&mut *s.tx)
    .await
    .map_err(offline)?;
    let mut ready = json!({});
    for n in r.log.graph["nodes"].as_array().into_iter().flatten() {
        let key = field(n, "id")?;
        if r.log.batch.as_ref().is_some_and(|b| !b.available(key)) {
            continue;
        }
        if let Ok(ctx) = r.source_context(key, field(n, "role")?) {
            ready[key] = ctx["preimages"].clone();
        }
    }
    let old = include_str!("../../../../fixtures/product-starters/web/src/main.tsx");
    check(build::main_digest() == hash(old))?;
    s.finish(json!({"parallel":r.log.batch.as_ref().map(|b| b.view()),"version":r.version(),"base":r.base,"graph":r.log.graph,"ready":ready,"generated":r.log.generated,"rollbacks":r.log.discarded.len(),"tasks":if r.input["project"]["record"].is_object(){r.tasks.clone()}else{json!([])},"proposals":proposals,"conflicts":conflicts,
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
        if !a.action.starts_with("trial_")
            && !matches!(
                a.action.as_str(),
                "replan"
                    | "approve_checks"
                    | "repair_source"
                    | "queue_source"
                    | "adopt_source"
                    | "build_source"
                    | "rollback_source"
                    | "cancel"
            )
        {
            check(
                r.input["project"]["record"].is_object()
                    && r.log.generated.is_empty()
                    && r.log.batch.is_none(),
            )?;
        }
        match a.action.as_str() {
            cmd if cmd.starts_with("trial_") => {
                r.trial(&mut s, &d, &a).await?;
            }
            "approve_checks" | "repair_source" | "queue_source" | "adopt_source"
            | "build_source" | "rollback_source" => {
                check(
                    cfg!(debug_assertions)
                        && r.log.graph.is_object()
                        && r.log.operations.is_empty()
                        && a.selection.is_none()
                        && a.consent == Some(true),
                )?;
                match a.action.as_str() {
                    "approve_checks" => {
                        r.log
                            .batch
                            .as_mut()
                            .ok_or(S::CONFLICT)?
                            .approve(a.operation.as_ref().and_then(Value::as_str).ok_or(BAD)?)?;
                    }
                    "repair_source" => {
                        r.verify_sources(&mut s, &d).await?;
                        r.begin_fix(a.operation.as_ref().ok_or(BAD)?)?;
                    }
                    "queue_source" => {
                        r.enqueue(&mut s, &d, a.operation.as_ref().ok_or(BAD)?)
                            .await?;
                    }
                    "adopt_source" => {
                        check(r.log.batch.is_none())?;
                        let op = a.operation.as_ref().ok_or(BAD)?;
                        let part = candidate::source(&mut s, &d, op, &r).await?;
                        r.log.generated.insert(field(op, "task")?.to_owned(), part);
                    }
                    "build_source" => {
                        check(
                            r.log.run.is_none()
                                && !r.log.generated.is_empty()
                                && a.operation.is_none(),
                        )?;
                        check(r.log.batch.as_ref().is_none_or(|b| b.done()))?;
                        r.verify_sources(&mut s, &d).await?;
                        r.queue(&mut s, &d, &a).await?;
                    }
                    _ => {
                        check(
                            (!r.log.generated.is_empty() || r.log.batch.is_some())
                                && a.operation.is_none()
                                && r.log.discarded.len() < 3,
                        )?;
                        if let Some(run) = &r.log.run {
                            let busy:bool=sqlx::query_scalar("SELECT state IN ('queued','building') FROM product_builds WHERE run=$1::uuid AND parent=$2::uuid")
                                .bind(run).bind(&r.parent).fetch_one(&mut *s.tx).await.map_err(offline)?;
                            check(!busy)?;
                        }
                        check(r.log.iteration["accepted"].is_null())?;
                        r.log.discarded.push(json!({"run":r.log.run.take(),"reverted":hash(json!(r.log.generated).to_string())}));
                        r.log.generated.clear();
                        r.log.batch = None;
                        r.log.iteration = Value::Null;
                    }
                }
            }
            "replan" => {
                check(
                    r.log.run.is_none()
                        && r.log.batch.is_none()
                        && r.log.operations.is_empty()
                        && a.selection.is_none()
                        && a.consent == Some(true),
                )?;
                r.log.graph = task_graph::replan(
                    &r.log.graph,
                    a.operation.as_ref().ok_or(BAD)?,
                    &r.log.generated.keys().cloned().collect(),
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
        if r.log.graph.is_object() {
            iteration::event(
                &mut s,
                &id,
                a.expected_revision,
                "owner",
                &a.action,
                a.operation
                    .as_ref()
                    .and_then(|v| v["task"].as_str())
                    .filter(|k| r.node(k).is_ok()),
            )
            .await?;
        }
        audit(
            &mut s.tx,
            owner,
            &format!("changes.{}", a.action),
            &a.command_id,
        )
        .await?;
    }
    Ok((
        if matches!(a.action.as_str(), "integrate" | "repair" | "build_source") {
            S::ACCEPTED
        } else {
            S::OK
        },
        s.finish(json!({"command_id":a.command_id})).await?,
    ))
}

use task_graph::WorkTask;

pub(super) fn plan_input(d: &Value) -> Value {
    let c = &d["creator"];
    let w = &c["walkthrough"];
    json!({"schema":"work-request.v1","requirement":w["subject"]["requirement"],"plan":w["plan"],
        "excluded":c["intent"]["exclusions"],"deferred":c["release"]["scope"]["deferred"],
        "owners":task_graph::OWNERS,"inputs":[w["digest"],w["subject"]["starter"],w["subject"]["release"]]})
}

async fn compile_work(
    s: &mut Session<'_>,
    d: &Value,
    tasks: &[WorkTask],
    version: i64,
    source: &str,
) -> Api<Value> {
    let w = &d["creator"]["walkthrough"];
    check(creator::simulated(s.app) && w["state"] == "approved" && architecture::current(s, d))?;
    let sorted = task_graph::order(tasks).ok_or(BAD)?;
    if !tasks
        .iter()
        .all(|t| creator::safe(&t.objective) && creator::safe(&t.complexity))
    {
        return Err(BAD);
    }
    let settings = Settings::load(&mut s.tx).await?;
    let mut routes = json!({});
    let mut rates = BTreeMap::new();
    let mut limits = BTreeMap::new();
    let mut blocked = vec![];
    let input = plan_input(d);
    for role in [
        "lead",
        "backend",
        "frontend",
        "integration",
        "review",
        "docs",
    ] {
        let left = agents::remaining(s, &settings, role).await?;
        limits.insert(role, left);
        let goal = sorted
            .iter()
            .filter(|t| t.role == role)
            .map(|t| t.complexity.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let Some(mut route) = routing::recommendation(s.app, &settings, role, left, &goal) else {
            blocked.push(format!("{role} needs an eligible priced model and budget"));
            continue;
        };
        route["prompt"] = json!(prompts::turn(s, role, true).await?.0);
        rates.insert(role.to_string(), route["maximum"].as_i64().ok_or(BAD)?);
        routes[role] = route;
    }
    let cost = task_graph::exposure(tasks, &rates);
    if let Some(cost) = &cost {
        // A sent author request already occupies a slot in this manifest
        // and is charged or held by the ledger. Never count it twice.
        let work = &d["creator"]["work"];
        let mut consumed = BTreeMap::new();
        if work["state"] == "approved" && work["subject"]["revision"] == version {
            let rows:Vec<(String,i64)>=sqlx::query_as(
                "SELECT snapshot#>>'{grant,agent}',(snapshot#>>'{grant,maximum}')::bigint
                 FROM agent_runs WHERE product=$1 AND snapshot#>>'{grant,selection,manifest}'=$2 AND sent IS NOT NULL")
                .bind(field(d,"id")?).bind(field(work,"digest")?).fetch_all(&mut *s.tx).await.map_err(offline)?;
            // One critique per candidate, plus at most two scoped repairs.
            check(rows.len() <= tasks.len() + 5)?;
            for (role, amount) in rows {
                check(rates.get(&role) == Some(&amount))?;
                *consumed.entry(role).or_insert(0i64) += amount;
            }
        }
        let current = agents::remaining(s, &settings, "")
            .await?
            .saturating_add(consumed.values().sum());
        if cost["maximum"].as_i64().ok_or(BAD)? > current {
            blocked.push("Insufficient budget for the build and required revision".into())
        }
        for (role, limit) in limits {
            let remaining =
                cost["roles"][role].as_i64().ok_or(BAD)? - consumed.get(role).copied().unwrap_or(0);
            if remaining > limit {
                blocked.push(format!("{role} exceeds the remaining limit"))
            }
        }
    } else {
        blocked.push("Incomplete prices or too many calls".into())
    }
    let mut nodes = vec![];
    for task in sorted {
        nodes.push(
            json!({"task":task,"inputs":input["inputs"],"maximum":routes[&task.role]["maximum"]}),
        );
    }
    let subject = json!({"schema":"work.v1","change":d["creator"]["change"],"grader":verification::harness(),"review":w["review"],"revision":version,"origin":source,"routes":routes,"nodes":nodes,
        "cost":cost,"generation":s.generation,"policy":s.app.pin,"until":w["subject"]["until"]});
    let digest = hash(subject.to_string());
    Ok(
        json!({"subject":subject,"digest":digest,"state":if blocked.is_empty(){"planned"}else{"blocked"},
        "blocked":blocked,"skipped":["Hosting and external delivery are outside this local design"],"at":version}),
    )
}
pub(super) async fn plan(
    s: &mut Session<'_>,
    d: &mut Value,
    tasks: Vec<WorkTask>,
    source: &str,
) -> Api<()> {
    let version = d["revision"].as_i64().ok_or(BAD)? + 1;
    check(d["creator"]["change"].is_null() || source == "revision")?;
    let proposed = compile_work(s, d, &tasks, version, source).await?;
    d["creator"]["work"] = proposed;
    Ok(())
}
pub(super) async fn refresh_plan(s: &mut Session<'_>, d: &mut Value) -> Api<()> {
    let work = &d["creator"]["work"];
    if !work.is_object() {
        return Ok(());
    }
    if d["creator"]["walkthrough"]["state"] != "approved" {
        d["creator"]["work"] = Value::Null;
        return Ok(());
    }
    let sub = &work["subject"];
    let tasks: Vec<WorkTask> = sub["nodes"]
        .as_array()
        .ok_or(BAD)?
        .iter()
        .map(|n| serde_json::from_value(n["task"].clone()).map_err(|_| BAD))
        .collect::<Api<_>>()?;
    let check = compile_work(
        s,
        d,
        &tasks,
        sub["revision"].as_i64().ok_or(BAD)?,
        field(sub, "origin")?,
    )
    .await?;
    if check["digest"] != work["digest"] || check["blocked"] != work["blocked"] {
        let w = &mut d["creator"]["work"];
        w["state"] = json!("blocked");
        w["blocked"] = json!(["Prompts, routes or budget changed. Review a new plan."]);
        w["approved_by"] = Value::Null;
        w["evaluation"] = Value::Null;
    }
    Ok(())
}
pub(super) fn approve_work(
    s: &Session<'_>,
    d: &mut Value,
    digest: &str,
    confirmed: bool,
) -> Api<()> {
    let work = &mut d["creator"]["work"];
    check(
        confirmed
            && work["state"] == "planned"
            && work["digest"] == digest
            && work["blocked"] == json!([]),
    )?;
    work["state"] = json!("approved");
    work["approved_by"] = json!(s.app.policy.operator);
    work["at"] = json!(work["at"].as_i64().ok_or(BAD)? + 1);
    Ok(())
}

#[path = "trial_plan.rs"]
pub(super) mod trial_plan;
