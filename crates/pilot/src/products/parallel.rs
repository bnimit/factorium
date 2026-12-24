//! Task workers get immutable inputs. Only the locked review may integrate a result.
use super::*;

#[derive(Serialize, Deserialize)]
struct Job {
    op: Value,
    state: String,
    fence: u32,
    token: String,
    until: u64,
    deadline: u64,
    input: String,
    receipt: String,
}
#[derive(Default, Serialize, Deserialize)]
pub(super) struct Batch {
    suite: String,
    jobs: BTreeMap<String, Job>,
    result: Value,
}
impl Batch {
    pub(super) fn slots(&self) -> Vec<i64> {
        self.jobs
            .values()
            .filter(|j| j.state == "working")
            .map(|j| j.until as i64)
            .collect()
    }
    pub(super) fn busy(&self, key: &str) -> bool {
        self.jobs
            .values()
            .any(|j| j.op["task"] == key && j.state != "returned")
    }
    pub(super) fn done(&self) -> bool {
        self.jobs
            .values()
            .all(|j| matches!(j.state.as_str(), "merged" | "returned"))
    }
    pub(super) fn view(&self) -> Value {
        let jobs: Vec<_> = self
            .jobs
            .iter()
            .map(
                |(run, j)| json!({"run":run,"task":j.op["task"],"state":j.state,"attempt":j.fence}),
            )
            .collect();
        json!({"jobs":jobs,"result":self.result})
    }
}

// All callers hold the workspace control lock. Only expiry times are public to SQL.
pub(in crate::pilot::products) async fn capacity(
    s: &mut Session<'_>,
    excluding: Option<&str>,
) -> Api<()> {
    let used:i64=sqlx::query_scalar("SELECT (SELECT count(*) FROM product_builds WHERE state='building' AND heartbeat>clock_timestamp() AND run IS DISTINCT FROM $1::uuid)
        + (SELECT count(*) FROM product_builds b,unnest(b.task_slots) AS slot WHERE slot>$2)")
        .bind(excluding).bind(now() as i64).fetch_one(&mut *s.tx).await.map_err(offline)?;
    check(used < 2)
}
impl Review {
    pub(super) async fn enqueue(&mut self, s: &mut Session<'_>, d: &Value, op: &Value) -> Api<()> {
        let part = candidate::source(s, d, op, self).await?;
        let key = field(op, "task")?;
        let run = field(op, "run")?;
        let b = self.log.batch.as_mut().ok_or(S::CONFLICT)?;
        check(!b.jobs.contains_key(run) && !b.busy(key) && part["task"] == key)?;
        b.jobs.insert(
            run.into(),
            Job {
                op: op.clone(),
                state: "queued".into(),
                fence: 0,
                token: String::new(),
                until: 0,
                deadline: 0,
                input: String::new(),
                receipt: String::new(),
            },
        );
        Ok(())
    }
    // Include only declared read dependencies. Unrelated commits can advance
    // while a worker holds this snapshot, but a changed read or write cannot.
    fn snapshot_task(&self, part: &Value) -> Api<Value> {
        let node = self.node(field(part, "task")?)?;
        let mut reads = json!({});
        let mut before = Self::preimages(node)?;
        for other in self.log.generated.values() {
            for (path, source) in other["files"].as_object().ok_or(BAD)? {
                if before.get(path).is_some() {
                    before[path] = json!(hash(source.as_str().ok_or(BAD)?));
                }
                if node["read"].as_array().ok_or(BAD)?.contains(&json!(path)) {
                    reads[path] = source.clone();
                }
            }
        }
        Ok(
            json!({"starter":self.input,"node":node,"part":part,"reads":reads,"before":before,"graph":self.log.graph["digest"]}),
        )
    }
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(in crate::pilot::products) enum Command {
    Claim {
        run: String,
    },
    Heartbeat {
        run: String,
        lease: String,
        fence: u32,
    },
    Complete {
        run: String,
        lease: String,
        fence: u32,
        digest: String,
        outcome: String,
    },
}
pub(in crate::pilot::products) async fn worker(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path(id): Path<String>,
    Json(cmd): Json<Command>,
) -> Api<Json<Value>> {
    let mut s = Session::authenticate(&app, &h, Access::Builder).await?;
    check(cfg!(debug_assertions))?;
    let d = s.snapshot(&id).await?;
    let mut r = Review::load(&mut s, &d).await?;
    let run = match &cmd {
        Command::Claim { run } | Command::Heartbeat { run, .. } | Command::Complete { run, .. } => {
            run
        }
    };
    let mut j = r
        .log
        .batch
        .as_mut()
        .ok_or(S::CONFLICT)?
        .jobs
        .remove(run)
        .ok_or(S::CONFLICT)?;
    let receipt = hash(json!(cmd).to_string());
    if j.receipt == receipt {
        return s.finish(json!({"state":j.state})).await;
    }
    check(r.log.run.is_none() && matches!(j.state.as_str(), "queued" | "working"))?;
    r.verify_sources(&mut s, &d).await?;
    let part = candidate::source(&mut s, &d, &j.op, &r).await?;
    let input = r.snapshot_task(&part)?;
    let digest = hash(input.to_string());
    let time = now();
    let out = match &cmd {
        Command::Claim { .. } => {
            check(j.until <= time && j.fence < 3 && input["before"] == part["preimages"])?;
            capacity(&mut s, None).await?;
            j.token = sqlx::query_scalar("SELECT gen_random_uuid()::text")
                .fetch_one(&mut *s.tx)
                .await
                .map_err(offline)?;
            j.fence += 1;
            j.input = digest.clone();
            j.state = "working".into();
            j.deadline = (time + 120).min(input["node"]["deadline"].as_u64().ok_or(BAD)?);
            j.until = (time + 10).min(j.deadline);
            json!({"lease":j.token,"fence":j.fence,"input":input,"digest":digest})
        }
        Command::Heartbeat { lease, fence, .. } | Command::Complete { lease, fence, .. } => {
            check(
                j.state == "working" && lease == &j.token && *fence == j.fence && time < j.until,
            )?;
            if let Command::Complete {
                digest: claimed,
                outcome,
                ..
            } = &cmd
            {
                check(claimed == &j.input)?;
                j.state = match outcome.as_str() {
                    "pass" if digest == j.input && input["before"] == part["preimages"] => {
                        let key = field(&part, "task")?.to_string();
                        check(!r.log.generated.contains_key(&key))?;
                        r.log.generated.insert(key, part);
                        "merged"
                    }
                    "pass" | "conflict" => "conflict",
                    "interface" => "interface",
                    "inconclusive" => "inconclusive",
                    _ => return Err(BAD),
                }
                .into();
                j.receipt = receipt;
                j.token.clear();
            } else {
                j.until = (time + 10).min(j.deadline);
            }
            json!({"state":j.state})
        }
    };
    r.log.batch.as_mut().ok_or(BAD)?.jobs.insert(run.clone(), j);
    r.save(&mut s).await?;
    audit(&mut s.tx, &app.assertion(&h)?.sub, "source.worker", run).await?;
    s.finish(out).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::pilot::products) struct Return {
    run: String,
    version: String,
    integration: String,
}
pub(in crate::pilot::products) async fn resolve(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path(id): Path<String>,
    Json(a): Json<Return>,
) -> Api<Json<Value>> {
    let mut s = Session::start(&app, &h, true).await?;
    // Limit the lead's access to returning a conflicting job in this workspace.
    sqlx::query("SELECT set_config('factorium.product_owner',$1,true)")
        .bind(&app.policy.operator)
        .execute(&mut *s.tx)
        .await
        .map_err(offline)?;
    let d = s.snapshot(&id).await?;
    let mut r = Review::load(&mut s, &d).await?;
    check(
        cfg!(debug_assertions)
            && a.version == r.version()
            && r.node(&a.integration)?["role"] == "integration",
    )?;
    let j = r
        .log
        .batch
        .as_mut()
        .and_then(|b| b.jobs.get_mut(&a.run))
        .ok_or(S::CONFLICT)?;
    check(
        matches!(j.state.as_str(), "interface" | "conflict" | "inconclusive")
            || (j.fence == 3 && j.state == "working" && j.until <= now()),
    )?;
    j.state = "returned".into();
    let task = j.op["task"].clone();
    r.save(&mut s).await?;
    audit(&mut s.tx, &app.assertion(&h)?.sub, "source.return", &a.run).await?;
    s.finish(json!({"state":"returned","task":task})).await
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(in crate::pilot::products) enum Check {
    Pin {
        version: String,
        suite: String,
    },
    Inspect {
        run: String,
        suite: String,
    },
    Report {
        run: String,
        suite: String,
        digest: String,
        outcome: String,
    },
}
pub(in crate::pilot::products) async fn evaluate(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path(id): Path<String>,
    Json(a): Json<Check>,
) -> Api<Json<Value>> {
    let mut s = Session::authenticate(&app, &h, Access::Evaluator).await?;
    check(cfg!(debug_assertions))?;
    let d = s.snapshot(&id).await?;
    let mut r = Review::load(&mut s, &d).await?;
    let out = match a {
        Check::Pin { version, suite } => {
            check(
                candidate::digest(&suite)
                    && version == r.version()
                    && r.log.batch.is_none()
                    && r.log.operations.is_empty()
                    && r.log.generated.is_empty()
                    && r.log.run.is_none()
                    && r.log.graph.is_object(),
            )?;
            r.log.batch = Some(Batch {
                suite,
                ..Default::default()
            });
            json!({"state":"pinned"})
        }
        Check::Inspect { ref run, ref suite }
        | Check::Report {
            ref run, ref suite, ..
        } => {
            check(r.log.run.as_ref() == Some(run))?;
            r.verify_sources(&mut s, &d).await?;
            let input = r.work()?;
            let digest = hash(input.to_string());
            let source:Value=sqlx::query_scalar("SELECT manifest->'source' FROM product_builds WHERE run=$1::uuid AND parent=$2::uuid AND state='created' AND input_hash=$3")
                .bind(run).bind(&r.parent).bind(&digest).fetch_optional(&mut *s.tx).await.map_err(offline)?.ok_or(S::CONFLICT)?;
            let b = r.log.batch.as_mut().ok_or(S::CONFLICT)?;
            check(suite == &b.suite && b.done() && b.result.is_null())?;
            if let Check::Report {
                digest: ref reported,
                ref outcome,
                ..
            } = a
            {
                check(
                    &digest == reported
                        && matches!(outcome.as_str(), "pass" | "failed" | "inconclusive"),
                )?;
                b.result =
                    json!({"run":run,"digest":digest,"outcome":outcome,"tree":source["tree"]});
                b.result.clone()
            } else {
                return s.finish(json!({"input":input,"digest":digest,"distribution":source["distribution"]})).await;
            }
        }
    };
    r.save(&mut s).await?;
    audit(
        &mut s.tx,
        &app.assertion(&h)?.sub,
        "source.checks",
        &r.parent,
    )
    .await?;
    s.finish(out).await
}
