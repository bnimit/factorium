//! Task workers get immutable inputs. Only the locked review may integrate a result.
use super::*;
#[path = "protected.rs"]
pub(in crate::pilot::products) mod protected;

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
pub(in crate::pilot::products) struct Batch {
    suite: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    protection: Option<protected::Protection>,
    jobs: BTreeMap<String, Job>,
    pub(super) result: Value,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) repairs: Vec<Value>,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    rejected: Value,
}
impl Batch {
    pub(super) fn slots(&self) -> Vec<i64> {
        self.jobs
            .values()
            .filter(|j| j.state == "working")
            .map(|j| j.until as i64)
            .collect()
    }
    pub(super) fn approve(&mut self, digest: &str) -> Api<()> {
        self.protection.as_mut().ok_or(S::CONFLICT)?.approve(digest)
    }
    pub(in crate::pilot::products) fn available(&self, key: &str) -> bool {
        self.protection.as_ref().is_none_or(|p| p.approved())
            && self.result.is_null()
            && !self.busy(key)
    }
    fn busy(&self, key: &str) -> bool {
        self.jobs
            .values()
            .any(|j| j.op["task"] == key && !matches!(j.state.as_str(), "returned" | "superseded"))
    }
    pub(super) fn done(&self) -> bool {
        self.jobs
            .values()
            .all(|j| matches!(j.state.as_str(), "merged" | "returned" | "superseded"))
    }
    pub(super) fn view(&self) -> Value {
        let jobs: Vec<_> = self
            .jobs
            .iter()
            .map(
                |(run, j)| json!({"run":run,"task":j.op["task"],"state":j.state,"attempt":j.fence}),
            )
            .collect();
        let mut result = self.result.clone();
        if let Some(m) = result.as_object_mut() {
            m.remove("signal");
        }
        let history:Vec<_>=self.repairs.iter().map(|v|json!({"path":v["path"],"run":v["issue"]["run"],"tree":v["issue"]["tree"],"cause":v["issue"]["outcome"]})).collect();
        json!({"protection":self.protection.as_ref().map(|p|p.view()),"jobs":jobs,"result":result,"history":history,"remaining":2usize.saturating_sub(history.len())})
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
        check(self.log.batch.as_ref().is_some_and(|b| b.result.is_null()))?;
        let part = match candidate::source(s, d, op, self).await {
            Err(BAD) if self.focus().is_some_and(|v| v["task"] == op["task"]) => {
                let b = self.log.batch.as_mut().ok_or(BAD)?;
                b.result = verdicts::diagnosis(
                    "unsafe",
                    field(op, "run")?,
                    &hash(op.to_string()),
                    "",
                    &b.repairs,
                )?;
                return Ok(());
            }
            value => value?,
        };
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
    check(
        r.log.run.is_none()
            && matches!(j.state.as_str(), "queued" | "working")
            && r.log.batch.as_ref().is_some_and(|b| b.result.is_null()),
    )?;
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
                    "interface" | "conflict" if part["repair"].is_object() => {
                        let b = r.log.batch.as_mut().ok_or(BAD)?;
                        b.result = verdicts::diagnosis("unsafe", run, &digest, "", &b.repairs)?;
                        "unsafe"
                    }
                    "pass" | "conflict" => "conflict",
                    "interface" => "interface",
                    "compiler" | "inconclusive" => {
                        let b = r.log.batch.as_mut().ok_or(BAD)?;
                        if b.result.is_null() {
                            let signal = if outcome == "compiler" {
                                hash(json!(["compiler", part["task"]]).to_string())
                            } else {
                                String::new()
                            };
                            b.result =
                                verdicts::diagnosis(outcome, run, &digest, &signal, &b.repairs)?;
                            b.result["task"] = part["task"].clone();
                            b.rejected = part;
                        }
                        outcome.as_str()
                    }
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
    if !matches!(cmd, Command::Heartbeat { .. }) {
        iteration::event(
            &mut s,
            &id,
            d["revision"].as_i64().ok_or(BAD)?,
            field(&input["node"], "role")?,
            &j.state,
            j.op["task"].as_str(),
        )
        .await?;
    }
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
        matches!(j.state.as_str(), "interface" | "conflict")
            || (j.fence == 3 && j.state == "working" && j.until <= now()),
    )?;
    j.state = "returned".into();
    let task = j.op["task"].clone();
    r.save(&mut s).await?;
    iteration::event(
        &mut s,
        &id,
        d["revision"].as_i64().ok_or(BAD)?,
        "integration",
        "returned",
        task.as_str(),
    )
    .await?;
    audit(&mut s.tx, &app.assertion(&h)?.sub, "source.return", &a.run).await?;
    s.finish(json!({"state":"returned","task":task})).await
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(in crate::pilot::products) enum Check {
    Protect {
        version: String,
        suite: String,
        harness: String,
    },
    Attest {
        run: String,
        suite: String,
        report: protected::Report,
        tag: String,
    },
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
        signal: String,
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
    let out = match &a {
        Check::Pin { version, suite } | Check::Protect { version, suite, .. } => {
            check(
                candidate::digest(suite)
                    && version == &r.version()
                    && r.log.batch.is_none()
                    && r.log.operations.is_empty()
                    && r.log.generated.is_empty()
                    && r.log.run.is_none()
                    && r.log.graph.is_object(),
            )?;
            let protection = if let Check::Protect { harness, .. } = &a {
                let started:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM agent_runs WHERE product=$1 AND snapshot->'grant'->'selection'->>'source_task' IS NOT NULL)")
                    .bind(&id).fetch_one(&mut *s.tx).await.map_err(offline)?;
                check(
                    !started
                        && r.log.graph["nodes"]
                            .as_array()
                            .is_some_and(|n| n.len() == 3),
                )?;
                Some(protected::Protection::new(&r, &d, suite, harness)?)
            } else {
                None
            };
            r.log.batch = Some(Batch {
                protection,
                suite: suite.clone(),
                ..Default::default()
            });
            json!({"state":"pinned"})
        }
        Check::Inspect { run, suite }
        | Check::Report { run, suite, .. }
        | Check::Attest { run, suite, .. } => {
            check(r.log.run.as_ref() == Some(run))?;
            r.verify_sources(&mut s, &d).await?;
            let input = r.work()?;
            let digest = hash(input.to_string());
            let source:Value=sqlx::query_scalar("SELECT manifest->'source' FROM product_builds WHERE run=$1::uuid AND parent=$2::uuid AND state='created' AND input_hash=$3")
                .bind(run).bind(&r.parent).bind(&digest).fetch_optional(&mut *s.tx).await.map_err(offline)?.ok_or(S::CONFLICT)?;
            let b = r.log.batch.as_mut().ok_or(S::CONFLICT)?;
            check(suite == &b.suite && b.done())?;
            if let Check::Attest { report, tag, .. } = &a
                && b.result["receipt"] == hash(json!([report, tag]).to_string())
            {
                return s.finish(b.result.clone()).await;
            }
            check(b.result.is_null())?;
            match (&a, &mut b.protection) {
                (Check::Inspect { .. }, protection) => {
                    let mut claim = json!({"input":input,"digest":digest,"distribution":source["distribution"]});
                    if let Some(p) = protection {
                        let target = p.target(run, &digest, &source)?;
                        claim["protected"] = p.issue(target)?;
                    }
                    claim
                }
                (Check::Attest { report, tag, .. }, Some(p)) => {
                    let target = p.target(run, &digest, &source)?;
                    b.result = p.grade(&target, report, tag, &b.repairs)?;
                    b.result.clone()
                }
                (
                    Check::Report {
                        digest: reported,
                        outcome,
                        signal,
                        ..
                    },
                    None,
                ) => {
                    check(
                        &digest == reported
                            && matches!(
                                outcome.as_str(),
                                "pass" | "logic" | "inconclusive" | "flaky"
                            ),
                    )?;
                    b.result = verdicts::diagnosis(outcome, run, &digest, signal, &b.repairs)?;
                    b.result["tree"] = source["tree"].clone();
                    b.result.clone()
                }
                _ => return Err(S::CONFLICT),
            }
        }
    };
    r.save(&mut s).await?;
    let action = match a {
        Check::Inspect { .. } => "checking",
        Check::Pin { .. } | Check::Protect { .. } => "pinned",
        _ => field(&out, "outcome")?,
    };
    iteration::event(
        &mut s,
        &id,
        d["revision"].as_i64().ok_or(BAD)?,
        "automation",
        action,
        None,
    )
    .await?;
    audit(
        &mut s.tx,
        &app.assertion(&h)?.sub,
        "source.checks",
        &r.parent,
    )
    .await?;
    s.finish(out).await
}

impl Review {
    // The previous attempt stays sealed. Only a single missing task can have
    // a repair in progress, and only one file in that task can change.
    pub(super) fn focus(&self) -> Option<&Value> {
        let b = self.log.batch.as_ref()?;
        let target = b.repairs.last()?;
        (!self.log.generated.contains_key(target["task"].as_str()?)).then_some(target)
    }
    pub(super) fn begin_fix(&mut self, op: &Value) -> Api<()> {
        let path = field(op, "path")?;
        let task = field(op, "task")?;
        let hypothesis = field(op, "hypothesis")?;
        check(
            op.as_object().is_some_and(|m| m.len() == 4)
                && (12..=200).contains(&hypothesis.trim().len())
                && discovery::permitted(hypothesis)
                && !path.ends_with(".test.mjs")
                && self.node(task)?["write"]
                    .as_array()
                    .is_some_and(|w| w.contains(&json!(path))),
        )?;
        let b = self.log.batch.as_mut().ok_or(S::CONFLICT)?;
        check(
            b.result["can_repair"] == true
                && b.result["reproducer"] == op["reproducer"]
                && b.repairs.len() < 2,
        )?;
        let prior = if b.result["outcome"] == "compiler" {
            check(b.rejected["task"] == task && b.rejected["run"] == b.result["run"])?;
            b.rejected.take()
        } else {
            check(
                b.result["outcome"] == "logic"
                    && self.log.run.as_deref() == b.result["run"].as_str(),
            )?;
            self.log.run = None;
            self.log.generated.remove(task).ok_or(S::CONFLICT)?
        };
        let job = b.jobs.get_mut(field(&prior, "run")?).ok_or(BAD)?;
        check(matches!(job.state.as_str(), "compiler" | "merged"))?;
        job.state = "superseded".into();
        b.repairs.push(json!({"issue":b.result.take(),"task":task,"path":path,"previous":prior,"hypothesis":hypothesis}));
        Ok(())
    }

    pub(in crate::pilot::products) fn repaired(&self, mut part: Value) -> Api<Value> {
        if let Some(fix) = self.focus().filter(|v| v["task"] == part["task"]) {
            let path = field(fix, "path")?;
            let previous = &fix["previous"];
            let replacement = field(&part["files"], path)?.to_owned();
            if previous["files"][path] == replacement {
                return Err(BAD);
            }
            part["files"] = previous["files"].clone();
            part["files"][path] = json!(replacement);
            part["preimages"] = previous["preimages"].clone();
            part["repair"] = json!({"path":path,"prior":previous["attempt"],"before":hash(field(&previous["files"],path)?),
                "reproducer":fix["issue"]["reproducer"]});
        }
        Ok(part)
    }
    pub(super) fn trace(&self, id: &str, path: &str, part: &Value) -> Api<Value> {
        let mut owner = part;
        for repair in self.log.batch.iter().flat_map(|b| b.repairs.iter().rev()) {
            if repair["task"] == id
                && owner["repair"].is_object()
                && owner["repair"]["path"] != path
            {
                owner = &repair["previous"];
            }
        }
        let mut trace = json!({"task":id,"attempt":owner["attempt"],"role":owner["role"],"run":owner["run"],"preimage":owner["preimages"][path],"origin":owner["origin"],"request":owner["request"]});
        if owner["repair"].is_object() {
            trace["repair"] = owner["repair"].clone();
        }
        Ok(trace)
    }
}

/// Apply a parallel wave against one immutable parent. No last-writer wins.
pub(in crate::pilot::products) fn trial_merge(
    base: &Value,
    pending: &Value,
    roles: &[&str],
) -> Api<Value> {
    let tree = hash(base.to_string());
    let mut files = base.clone();
    let mut seen = std::collections::BTreeSet::new();
    for role in roles {
        let batch = &pending[*role]["batch"];
        check(batch["role"] == *role)?;
        for patch in batch["patches"].as_array().ok_or(BAD)? {
            let path = field(patch, "path")?;
            check(
                seen.insert(path)
                    && patch["input_tree"] == tree
                    && patch["base_hash"]
                        == base[path]
                            .as_str()
                            .map(str::to_owned)
                            .unwrap_or_else(|| hash([])),
            )?;
            files[path] = patch["output_hash"].clone();
        }
    }
    Ok(files)
}

pub(in crate::pilot::products) fn local_receipt(job: &Value, role: &str) -> Value {
    json!({
        "parent": job["id"], "interface": job["interface"],
        "files": job["files"][role], "passed": true
    })
}

pub(in crate::pilot::products) fn local_lane(
    b: &mut Value,
    role: &str,
    evidence: &Value,
) -> Api<()> {
    check(
        b["state"] == "parallel"
            && matches!(role, "frontend" | "backend")
            && b["lanes"][role].is_null()
            && evidence == &local_receipt(&b["job"], role),
    )?;
    b["lanes"][role] = evidence.clone();
    Ok(())
}
