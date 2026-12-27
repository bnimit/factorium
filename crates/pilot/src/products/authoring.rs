//! Creator source stays encrypted in the draft log. Only reviewed tasks can
//! enter the inventory. No source is executed by the pilot.
use super::*;
#[path = "trial_source.rs"]
pub(super) mod trial_source;
use axum::{extract::State, routing::post};
use factorium_domain::{agent::RunV1, creation::PatchV1, task_graph::WorkTask};

pub(super) fn routes() -> Router<Arc<App>> {
    Router::new()
        .route("/v1/products/source-builder", post(worker))
        .route("/v1/products/source-evaluation", post(verification::worker))
        .layer(axum::extract::DefaultBodyLimit::max(4096))
}
pub(super) fn approved<'a>(app: &App, d: &'a Value) -> Api<&'a Value> {
    let c = &d["creator"];
    let w = &c["work"];
    check(
        creator::simulated(app)
            && c["phase"] == "confirmed"
            && app.policy.products.as_ref().is_some_and(|p| {
                p.generation && p.build_broker.is_some() && p.trial_build_cap_micros == Some(0)
            })
            && c["walkthrough"]["state"] == "approved"
            && w["state"] == "approved"
            && w["approved_by"] == app.policy.operator
            && w["at"] == d["revision"]
            && w["subject"]["review"] == c["walkthrough"]["review"]
            && w["digest"] == hash(w["subject"].to_string())
            && w["subject"]["until"].as_u64().is_some_and(|v| v > now()),
    )?;
    Ok(w)
}

pub(super) fn context(app: &App, d: &Value, id: &str, agent: &str) -> Api<Value> {
    let w = approved(app, d)?;
    if id.starts_with(':') {
        return verification::context(app, d, id, agent);
    }
    check(w["build"].is_null() && w["completed"][id].is_null())?;
    let nodes = w["subject"]["nodes"].as_array().ok_or(BAD)?;
    let task = &nodes
        .iter()
        .find(|n| n["task"]["id"] == id && n["task"]["role"] == agent)
        .ok_or(S::CONFLICT)?["task"];
    let mut reads = json!({});
    for dep in task["after"].as_array().ok_or(BAD)? {
        let key = dep.as_str().ok_or(BAD)?;
        let prior = &w["completed"][key];
        check(prior.is_object())?;
        for file in prior["paths"].as_array().ok_or(BAD)? {
            let path = file.as_str().ok_or(BAD)?;
            let p = &w["patches"][path]["patch"];
            reads[path] = json!({"hash":p["output_hash"],"source":p["content"]});
        }
    }
    let tree = candidate::creator_tree(w)?;
    let mut bases = json!({});
    for name in task["write"].as_array().ok_or(BAD)? {
        let path = name.as_str().ok_or(BAD)?;
        check(w["patches"][path].is_null())?;
        bases[path] = tree["files"][path].clone();
    }
    Ok(
        json!({"schema":"source-request.v1","runtime":build::RUNTIME,"task":task,"approval":w["digest"],"tree":tree["tree"],"base":bases,"read":reads,"contract":d["creator"]["walkthrough"]["plan"],"requirement":d["creator"]["release"]["scope"]["requirement"]}),
    )
}
pub(super) fn matches(app: &App, d: &Value, r: &RunV1) -> bool {
    let g = &r.grant;
    let route = &d["creator"]["work"]["subject"]["routes"][&g.agent];
    g.selection["source_task"].as_str().is_some_and(|id| {
        route["model"] == g.model
            && route["provider"] == g.provider
            && route["prompt"] == g.prompt
            && route["maximum"] == g.maximum
            && context(app, d, id, &g.agent)
                .is_ok_and(|v| hash(v.to_string()) == g.selection["source_context"])
    })
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    path: String,
    source: String,
}

pub(super) fn adopt(app: &App, d: &mut Value, r: &RunV1, raw: &str) -> Api<()> {
    check(matches(app, d, r) && r.origin == "simulated_model" && r.receipt.is_some())?;
    let task_id = field(&r.grant.selection, "source_task")?;
    let context = context(app, d, task_id, &r.grant.agent)?;
    if task_id.starts_with(':') {
        return verification::adopt(d, r, raw, &context);
    }
    let task: WorkTask = serde_json::from_value(context["task"].clone()).map_err(|_| BAD)?;
    let files: Vec<File> = serde_json::from_str(raw).map_err(|_| BAD)?;
    check(files.len() == task.write.len())?;
    let rev = d["revision"].as_i64().ok_or(BAD)? + 1;
    let work = &mut d["creator"]["work"];
    let tree = field(&context, "tree")?;
    for f in files {
        let base = context["base"][&f.path].as_str();
        let patch = PatchV1 {
            task: task_id.into(),
            input_tree: tree.into(),
            path: f.path.clone(),
            operation: if base.is_some() { "replace" } else { "create" }.into(),
            base_hash: base.map(str::to_owned).unwrap_or_else(|| hash([])),
            output_hash: hash(f.source.as_bytes()),
            content: f.source,
            criteria: task.checks.clone(),
        };
        check(work["patches"][&f.path].is_null() && patch.valid(&task, tree, base))?;
        work["patches"][&f.path] = json!({"patch":patch,"origin":{"kind":r.origin,"agent":r.grant.agent,"run":r.run,"receipt":r.receipt,"request":r.grant.request,"prompt":r.grant.prompt}});
    }
    work["completed"][task_id] = json!({"paths":task.write,"input":tree,"run":r.run});
    work["inventory"] = candidate::creator_tree(work)?;
    work["at"] = json!(rev);
    Ok(())
}
// Only the authenticated owner can amend an integrated tree. Preserve the
// generated preimage and all corrections. A new build needs fresh consent.
pub(super) fn adjust(
    app: &App,
    d: &mut Value,
    digest: &str,
    confirmed: bool,
    patch: PatchV1,
) -> Api<()> {
    let work = approved(app, d)?;
    let inv = &work["inventory"];
    let failed = work["build"]["state"] == "failed";
    let nodes = work["subject"]["nodes"].as_array().ok_or(BAD)?;
    check(
        confirmed
            && inv["digest"] == digest
            && inv == &candidate::creator_tree(work)?
            && nodes.len() == work["completed"].as_object().ok_or(BAD)?.len()
            && work["attempts"].is_null()
            && work["subject"]["change"].is_null()
            && (failed || work["build"].is_null())
            && patch.path != "src/domain.test.mjs",
    )?;
    let node = nodes
        .iter()
        .find(|n| n["task"]["id"] == patch.task)
        .ok_or(S::CONFLICT)?;
    let task: WorkTask = serde_json::from_value(node["task"].clone()).map_err(offline)?;
    let base = inv["files"][&patch.path].as_str().ok_or(S::CONFLICT)?;
    check(patch.valid(&task, field(inv, "tree")?, Some(base)))?;
    let kind = if failed { "manual_repair" } else { "manual" };
    let mut edits = work["edits"].as_array().cloned().unwrap_or_default();
    check(!edits.iter().any(|e| e["origin"]["kind"] == kind) && (failed || edits.is_empty()))?;
    let prior = &inv["origins"][&patch.path];
    let origin = json!({"kind":kind,"actor":app.policy.operator,"agent":task.role,"parent":digest,
        "before":prior,"patch":hash(json!(patch).to_string()),"failed_build":work["build"]["result"]});
    edits.push(json!({"origin":origin,"patch":patch}));
    let rev = d["revision"].as_i64().ok_or(BAD)? + 1;
    let work = &mut d["creator"]["work"];
    work["edits"] = json!(edits);
    work["inventory"] = candidate::creator_tree(work)?;
    work["build"] = Value::Null;
    work["at"] = json!(rev);
    Ok(())
}

pub(super) fn submit(app: &App, d: &mut Value, digest: &str, confirmed: bool) -> Api<()> {
    let work = approved(app, d)?;
    let nodes = work["subject"]["nodes"].as_array().ok_or(BAD)?;
    check(
        confirmed
            && work["build"].is_null()
            && (work["subject"]["change"].is_null() || work["changed"] == true)
            && work["inventory"]["digest"] == digest
            && candidate::creator_tree(work)? == work["inventory"]
            && nodes.iter().all(|n| {
                n["task"]["id"]
                    .as_str()
                    .is_some_and(|id| work["completed"][id].is_object())
            }),
    )?;
    let revision = d["revision"].as_i64().ok_or(BAD)? + 1;
    d["creator"]["work"]["build"] = json!({"state":"queued","digest":digest});
    d["creator"]["work"]["at"] = json!(revision);
    Ok(())
}
#[derive(Deserialize, Serialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Command {
    Next {},
    Claim {
        id: String,
        revision: i64,
        digest: String,
        lease: String,
    },
    Finish {
        id: String,
        revision: i64,
        digest: String,
        lease: String,
        distribution: Option<String>,
    },
}
fn lease_current(b: &Value, lease: &str, time: u64) -> bool {
    b["state"] == "building"
        && b["lease"] == hash(lease)
        && b["until"].as_u64().is_some_and(|t| t > time)
}
#[cfg(test)]
#[test]
fn old_leases_cannot_finish() {
    let b = json!({"state":"building","lease":hash("token"),"until":10});
    assert!(lease_current(&b, "token", 9));
    assert!(!lease_current(&b, "token", 10));
    assert!(!lease_current(&b, "other", 9));
}
async fn worker(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Json(a): Json<Command>,
) -> Api<Json<Value>> {
    if !creator::simulated(&app) {
        return Err(S::NOT_FOUND);
    }
    let mut s = Session::authenticate(&app, &h, Access::Builder).await?;
    let actor = app.assertion(&h)?.sub;
    let (id, revision, digest, lease) = match &a {
        Command::Next {} => {
            let mut items = vec![];
            for row in s.book(json!({"op":"index"})).await?.as_array().ok_or(BAD)? {
                let d = s.snapshot(field(row, "id")?).await?;
                if let Ok(work) = approved(&app, &d)
                    && work["build"]["state"] == "queued"
                {
                    items.push(json!({"id":d["id"],"revision":d["revision"],"digest":work["inventory"]["digest"]}));
                }
            }
            return s.finish(json!({"items":items})).await;
        }
        Command::Claim {
            id,
            revision,
            digest,
            lease,
        }
        | Command::Finish {
            id,
            revision,
            digest,
            lease,
            ..
        } => (id, *revision, digest, lease),
    };
    let mut d = s.snapshot(id).await?;
    let work = approved(&app, &d)?;
    check(
        uuid(lease)
            && work["build"]["digest"] == *digest
            && work["inventory"] == candidate::creator_tree(work)?
            && revision < 100,
    )?;
    let b = &work["build"];
    let fp = hash(json!(a).to_string());
    if b["result"] == fp {
        return s.finish(json!({"state":b["state"]})).await;
    }
    check(d["revision"] == revision)?;
    let (out, event) = match &a {
        Command::Claim { .. } => {
            check(b["state"] == "queued")?;
            let out = json!({"inventory":work["inventory"],"patches":work["patches"],"edits":work["edits"],"revision":revision+1});
            d["creator"]["work"]["build"] =
                json!({"state":"building","lease":hash(lease),"digest":digest,"until":now()+180});
            (out, "source.claim")
        }
        Command::Finish { distribution, .. } => {
            check(
                lease_current(b, lease, now())
                    && distribution.as_ref().is_none_or(|v| candidate::digest(v)),
            )?;
            let state = if distribution.is_some() {
                "unverified"
            } else {
                "failed"
            };
            d["creator"]["work"]["build"] =
                json!({"state":state,"digest":digest,"distribution":distribution,"result":fp});
            (json!({"state":state}), "source.checked")
        }
        _ => return Err(BAD),
    };
    d["creator"]["work"]["at"] = json!(revision + 1);
    book::save_definition(&app, &mut s.tx, d).await?;
    tasks::iteration::event(&mut s, id, 0, "integration", event, None).await?;
    audit(&mut s.tx, &actor, event, &fp).await?;
    s.finish(out).await
}
