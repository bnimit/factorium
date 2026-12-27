//! Independent local evaluation of reviewed creator builds. A reviewer sees
//! public source only. The evaluator receives no provider or owner authority.
use super::*;
use axum::extract::State;
use factorium_domain::{agent::RunV1, creation::PatchV1, task_graph::WorkTask};

pub(super) fn harness() -> String {
    #[cfg(debug_assertions)]
    {
        hash(
            [
                include_bytes!("../../../../apps/console/source-observer.mjs").as_slice(),
                include_bytes!("../../../../apps/console/creator-preview.mjs").as_slice(),
                include_bytes!("../../../../tools/product_preview.py").as_slice(),
                include_bytes!("../../../../apps/console/package-lock.json").as_slice(),
                include_bytes!("../../../../tools/creation_verifier.py").as_slice(),
                include_bytes!("../../../../tools/protected_checks.py").as_slice(),
                include_bytes!("../../../../tools/product_checks.py").as_slice(),
                include_bytes!("../../../../tools/product_runner.py").as_slice(),
                include_bytes!("../../../../tools/author_worker.py").as_slice(),
            ]
            .concat(),
        )
    }
    #[cfg(not(debug_assertions))]
    {
        String::new()
    }
}

fn source<'a>(work: &'a Value, path: &str) -> Api<&'a str> {
    let patch = work["edits"]
        .as_array()
        .and_then(|edits| edits.iter().rev().find(|e| e["patch"]["path"] == path))
        .unwrap_or(&work["patches"][path]);
    let text = field(&patch["patch"], "content")?;
    check(work["inventory"]["files"][path] == hash(text))?;
    Ok(text)
}

pub(super) fn context(app: &App, d: &Value, id: &str, agent: &str) -> Api<Value> {
    let c = &d["creator"];
    let w = &c["work"];
    let inv = &w["inventory"];
    if id == ":change" {
        let path = "src/View.tsx";
        let delta = &w["subject"]["change"];
        check(
            agent == "frontend"
                && delta.is_object()
                && w["changed"].is_null()
                && w["build"].is_null()
                && inv["tree"] == delta["tree"]
                && delta["parent"] == c["predecessor"]["evaluation"]["receipt"],
        )?;
        return Ok(
            json!({"schema":"source-change.v1","path":path,"source":source(w,path)?,"base":inv["files"][path],"tree":inv["tree"],
            "contract":c["walkthrough"]["plan"],"change":delta}),
        );
    }
    let evaluation = &w["evaluation"];
    let n = w["attempts"].as_array().map_or(0, Vec::len);
    check(
        app.policy
            .products
            .as_ref()
            .is_some_and(|p| p.evaluator.is_some())
            && n <= 2
            && w["build"]["state"] == "unverified"
            && w["build"]["digest"] == inv["digest"]
            && candidate::creator_tree(w)? == *inv,
    )?;
    let mut out = json!({"tree":inv["tree"],"contract":c["walkthrough"]["plan"],"requirement":c["release"]["scope"]["requirement"],
        "excluded":c["intent"]["exclusions"]});
    if w["subject"]["change"].is_object() {
        out["change"] = w["subject"]["change"].clone();
    }
    if id == format!(":critique{n}") {
        check(agent == "review" && evaluation.is_null())?;
        out["schema"] = json!("source-critique.v1");
        let mut files = json!({});
        for path in w["patches"].as_object().ok_or(BAD)?.keys() {
            files[path] = json!(source(w, path)?);
        }
        out["files"] = files;
    } else {
        check(
            id == format!(":repair{}", n + 1)
                && n < 2
                && evaluation["state"] == "repair"
                && evaluation["target"] == target(d)?,
        )?;
        let path = field(evaluation, "path")?;
        check(path != "src/domain.test.mjs" && inv["origins"][path]["agent"] == agent)?;
        out["schema"] = json!("source-repair.v1");
        out["categories"] = evaluation["categories"].clone();
        out["path"] = json!(path);
        out["base"] = inv["files"][path].clone();
        out["source"] = json!(source(w, path)?);
    }
    Ok(out)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Critique {
    finding: String,
    reason: String,
}
fn critique(raw: &str) -> Api<Value> {
    let reply: Critique = serde_json::from_str(raw).map_err(|_| BAD)?;
    check(
        creator::safe(&reply.reason)
            && matches!(reply.finding.as_str(), "clear" | "concern" | "critical"),
    )?;
    let stop = reply.finding == "critical";
    Ok(
        json!({"state":if stop { "escalated" } else { "queued" }, "verified":false,
        "issue":stop.then(||json!({"pause":"critical review finding"})),
        "critique":{"finding":reply.finding, "reason":reply.reason}}),
    )
}
fn replacement(ctx: &Value, raw: &str) -> Api<Replacement> {
    let edit: Replacement = serde_json::from_str(raw).map_err(|_| BAD)?;
    check(ctx["path"] == edit.path && edit.path != "src/domain.test.mjs")?;
    Ok(edit)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Replacement {
    path: String,
    source: String,
}

pub(super) fn adopt(d: &mut Value, r: &RunV1, raw: &str, ctx: &Value) -> Api<()> {
    let revision = d["revision"].as_i64().ok_or(BAD)? + 1;
    let w = &mut d["creator"]["work"];
    let inv = &w["inventory"];
    if ctx["schema"] == "source-critique.v1" {
        let mut result = critique(raw)?;
        result["critique"]["run"] = json!(r.run);
        result["critique"]["receipt"] = json!(r.receipt);
        result["critique"]["tree"] = inv["tree"].clone();
        w["evaluation"] = result;
    } else {
        let edit = replacement(ctx, raw)?;
        let task_id = &w["patches"][&edit.path]["patch"]["task"];
        let node = w["subject"]["nodes"]
            .as_array()
            .ok_or(BAD)?
            .iter()
            .find(|n| n["task"]["id"] == *task_id)
            .ok_or(BAD)?;
        let task: WorkTask = serde_json::from_value(node["task"].clone()).map_err(|_| BAD)?;
        let patch = PatchV1 {
            task: task.id.clone(),
            input_tree: field(ctx, "tree")?.into(),
            path: edit.path,
            operation: "replace".into(),
            base_hash: field(ctx, "base")?.into(),
            output_hash: hash(&edit.source),
            content: edit.source,
            criteria: task.checks.clone(),
        };
        check(
            task.role == r.grant.agent
                && patch.valid(
                    &task,
                    field(inv, "tree")?,
                    inv["files"][&patch.path].as_str(),
                ),
        )?;
        let mut edits = w["edits"].as_array().cloned().unwrap_or_default();
        let mut attempts = w["attempts"].as_array().cloned().unwrap_or_default();
        let evaluation = &w["evaluation"];
        let changing = ctx["schema"] == "source-change.v1";
        let origin = json!({"kind":if changing {"agent_change"}else{"agent_repair"},"agent":task.role,"run":r.run,"receipt":r.receipt,
            "parent":inv["digest"],"before":inv["origins"][&patch.path],"patch":hash(json!(patch).to_string()),"verdict":evaluation["receipt"]});
        edits.push(json!({"origin":origin,"patch":patch}));
        if changing {
            w["changed"] = json!(true);
        } else {
            attempts.push(evaluation.clone());
        }
        w["attempts"] = json!(attempts);
        w["edits"] = json!(edits);
        w["inventory"] = candidate::creator_tree(w)?;
        w["build"] = Value::Null;
        w["evaluation"] = Value::Null;
    }
    w["at"] = json!(revision);
    Ok(())
}

fn target(d: &Value) -> Api<Value> {
    let c = &d["creator"];
    let w = &c["work"];
    let design = &c["walkthrough"];
    let inv = &w["inventory"];
    let critique = &w["evaluation"]["critique"];
    check(
        w["build"]["state"] == "unverified"
            && w["build"]["digest"] == inv["digest"]
            && *inv == candidate::creator_tree(w)?
            && critique["tree"] == inv["tree"]
            && critique["receipt"].is_string()
            && w["subject"]["grader"] == harness(),
    )?;
    let env = json!({"image":inv["image"],"browser":verdicts::plan()["browser"],"starter":inv["starter"],
        "harness":w["subject"]["grader"],"seconds":180,"action_ms":2000});
    let suite = hash(
        json!([
            design["review"],
            design["controls"],
            design["plan"],
            w["subject"]["change"],
            env
        ])
        .to_string(),
    );
    Ok(
        json!({"id":d["id"],"tree":inv["tree"],"candidate":inv["digest"],"distribution":w["build"]["distribution"],
        "image":inv["image"],"environment":hash(env.to_string()),"suite":suite,"criterion":"AC1",
        "change":w["subject"]["change"]["kind"],"critique":hash(critique.to_string())}),
    )
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Command {
    Next {},
    Claim {
        id: String,
        revision: i64,
        candidate: String,
        commitment: String,
    },
    Finish {
        id: String,
        revision: i64,
        candidate: String,
        key: String,
        tag: String,
        report: Value,
    },
}

pub(super) async fn worker(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Json(cmd): Json<Command>,
) -> Api<Json<Value>> {
    if !creator::simulated(&app) {
        return Err(S::NOT_FOUND);
    }
    let mut s = Session::authenticate(&app, &h, Access::Evaluator).await?;
    let actor = app.assertion(&h)?.sub;
    let (id, revision, digest) = match &cmd {
        Command::Next {} => {
            let mut items = vec![];
            for row in s.book(json!({"op":"index"})).await?.as_array().ok_or(BAD)? {
                let d = s.snapshot(field(row, "id")?).await?;
                if let Ok(w) = authoring::approved(&app, &d)
                    && w["evaluation"]["state"] == "queued"
                {
                    items.push(json!({"id":d["id"],"revision":d["revision"],"candidate":w["inventory"]["digest"]}));
                }
            }
            return s.finish(json!({"items":items})).await;
        }
        Command::Claim {
            id,
            revision,
            candidate,
            ..
        }
        | Command::Finish {
            id,
            revision,
            candidate,
            ..
        } => (id, *revision, candidate),
    };
    let mut d = s.snapshot(id).await?;
    let w = authoring::approved(&app, &d)?;
    let subject = target(&d)?;
    let ev = &w["evaluation"];
    let fp = hash(json!(cmd).to_string());
    check(subject["candidate"] == *digest && revision < 100)?;
    if ev["receipt"] == fp {
        return s.finish(json!({"state":ev["state"]})).await;
    }
    check(d["revision"] == revision)?;
    let (out, event) = match &cmd {
        Command::Claim { commitment, .. } => {
            check(ev["state"] == "queued" && candidate::digest(commitment))?;
            let design = &d["creator"]["walkthrough"];
            let out = json!({"target":subject,"revision":revision+1,"inventory":w["inventory"],"patches":w["patches"],"edits":w["edits"],
                "plan":design["plan"],"change":w["subject"]["change"],"controls":design["controls"],"review":design["review"],"harness":w["subject"]["grader"],"browser":verdicts::plan()["browser"]});
            let e = &mut d["creator"]["work"]["evaluation"];
            e["state"] = json!("checking");
            e["commitment"] = json!(commitment);
            e["until"] = json!(now() + 180);
            (out, "source.evaluation_claim")
        }
        Command::Finish {
            key, tag, report, ..
        } => {
            check(
                ev["state"] == "checking"
                    && ev["until"].as_u64().is_some_and(|t| t > now())
                    && report["target"] == subject
                    && report.as_object().is_some_and(|m| m.len() == 2),
            )?;
            tasks::parallel::protected::authenticate_report(&ev["commitment"], key, tag, report)?;
            let history = w["attempts"].as_array().map_or(&[][..], Vec::as_slice);
            let mut result =
                verdicts::source_result(report, field(&ev["critique"], "finding")?, history)?;
            result["critique"] = ev["critique"].clone();
            result["receipt"] = json!(fp);
            result["evaluator"] = json!(actor);
            if result["verified"] == true {
                // The encrypted revision retains the immutable full inventory.
                d["creator"]["last_verified"] =
                    json!({"revision":revision+1,"receipt":fp,"target":subject});
            }
            let out = json!({"state":result["state"]});
            d["creator"]["work"]["evaluation"] = result;
            (out, "source.evaluation_result")
        }
        _ => return Err(BAD),
    };
    d["creator"]["work"]["at"] = json!(revision + 1);
    book::save_definition(&app, &mut s.tx, d).await?;
    tasks::iteration::event(&mut s, id, 0, "automation", event, None).await?;
    audit(&mut s.tx, &actor, event, &fp).await?;
    s.finish(out).await
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TrialEvaluator {
    pub(super) key: String,
    pub(super) suite: String,
    pub(super) harness: String,
}

pub(super) fn evaluator(app: &App) -> Option<&TrialEvaluator> {
    app.policy
        .products
        .as_ref()?
        .trial_gate
        .as_ref()?
        .evaluator
        .as_ref()
}

pub(super) fn trial_policy(app: &App) -> Value {
    evaluator(app).map_or(Value::Null, |e| json!(hash(json!(e).to_string())))
}

fn latest(w: &Value) -> Api<&Value> {
    Ok(&w["versions"]
        .as_array()
        .and_then(|v| v.last())
        .ok_or(S::CONFLICT)?["inventory"])
}

pub(super) fn trial_target(app: &App, r: &Value) -> Api<Value> {
    let w = &r["tasks"];
    let Some(e) = evaluator(app) else {
        return Ok(Value::Null);
    };
    if r["paused"] != false || w["state"] != "blocked" || !w["verdict"].is_null() {
        return Ok(Value::Null);
    }
    let stage = match w["receipts"].as_array().ok_or(BAD)?.len() {
        7 => "verification",
        10 => "retest",
        _ => return Ok(Value::Null),
    };
    let inv = latest(w)?;
    let mut criteria = json!(verdicts::TRIAL_CHECKS);
    if stage == "retest" {
        check(
            w["accepted"]["digest"].is_string() && w["change"]["base"] == w["accepted"]["digest"],
        )?;
        for test in ["baseline", "migration", "new_field", "change_example"] {
            criteria.as_array_mut().ok_or(BAD)?.push(json!(test));
        }
    }
    let mut examples = vec![];
    for item in r["contract"]["examples"].as_array().ok_or(BAD)? {
        criteria.as_array_mut().ok_or(BAD)?.push(item["id"].clone());
        let expected = field(item, "expected")?;
        examples.push(json!({"id":item["id"],"operation":item["operation"],"input":item["input"],
            "output":hash(if expected=="reject" && item["operation"]=="split" {"Invalid"}else{expected})}));
    }
    Ok(
        json!({"schema":"source.target.v2","origin":factorium_pilot::provider::trial::PRODUCT_ORIGIN,
        "plan":w["digest"],"stage":stage,"head":w["head"],"tree":inv["tree"],"inventory":inv["digest"],
        "until":w["graph"]["until"],"suite":e.suite,"harness":e.harness,"criteria":criteria,"examples":examples,
        "storage":r["contract"]["data"]["storage"],"finding":w["finding"],"change":w["change"]}),
    )
}

pub(super) fn trial_action(app: &App, r: &mut Value, action: &str, payload: Value) -> Api<()> {
    use tasks::trial_plan;
    let w = &r["tasks"];
    check(r["paused"] == false && w["state"] == "blocked")?;
    let evaluator = evaluator(app).ok_or(S::CONFLICT)?;
    if action == "critique" {
        let stage = match w["receipts"].as_array().ok_or(BAD)?.len() {
            6 => "critique",
            9 => "change_critique",
            _ => return Err(S::CONFLICT),
        };
        let inv = latest(w)?;
        let input = json!({"tree":inv["tree"],"inventory":inv["digest"],"stage":stage});
        let finding = field(&payload, "finding")?;
        check(
            payload.as_object().is_some_and(|v| v.len() == 2)
                && matches!(finding, "clear" | "concern" | "critical"),
        )?;
        let request = trial_plan::request(r, stage, "review", &input, &json!([]));
        let proof = &payload["proof"];
        let cost = trial_plan::verify(
            app,
            r,
            &request,
            proof,
            &hash(json!({"finding":finding}).to_string()),
        )?;
        trial_plan::charge(r, proof, cost)?;
        r["tasks"]["finding"] = json!(finding);
        r["tasks"]["verdict"] = Value::Null;
        return trial_plan::advance(r, stage, payload);
    }
    let target = trial_target(app, r)?;
    check(target.is_object() && payload.as_object().is_some_and(|m| m.len() == 2))?;
    let report = &payload["report"];
    let mut result = verdicts::trial_result(&target, report)?;
    tasks::parallel::protected::trial_signatures(&evaluator.key, report, &payload["signatures"])?;
    result["target"] = target.clone();
    result["proof"] = payload;
    if result["outcome"] == "pass" {
        trial_plan::advance(r, field(&target, "stage")?, result.clone())?;
    }
    r["tasks"]["verdict"] = result;
    tasks::iteration::repair::after_verdict(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safety_findings_stop_before_a_second_build() {
        assert!(critique(r#"{"finding":"clear"}"#).is_err());
        assert!(critique(r#"{"finding":"pass","reason":"Looks fine"}"#).is_err());
        let critical =
            critique(r#"{"finding":"critical","reason":"Unexpected data transfer"}"#).unwrap();
        assert_eq!(critical["state"], "escalated");
        assert_eq!(critical["verified"], false);
        assert_eq!(
            critique(r#"{"finding":"clear","reason":"One local input"}"#).unwrap()["state"],
            "queued"
        );
    }

    #[test]
    fn repair_scope_cannot_expand_or_change_tests() {
        let context = json!({"path":"src/View.tsx"});
        for path in [
            "src/domain.test.mjs",
            "src/storage.mjs",
            "package.json",
            "../src/View.tsx",
        ] {
            assert!(
                replacement(&context, &json!({"path":path,"source":"new"}).to_string()).is_err()
            );
        }
        assert!(
            replacement(
                &context,
                r#"{"path":"src/View.tsx","source":"new","checks":[]}"#
            )
            .is_err()
        );
        assert!(replacement(&context, r#"{"path":"src/View.tsx","source":"new"}"#).is_ok());
    }
}
