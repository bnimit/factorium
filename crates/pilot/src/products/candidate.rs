//! Seal only a reviewed provider patch with an independent behavioral receipt.
use super::*;
const INDEX: &str = include_str!("../../../../fixtures/product-starters/module/index.html");
const SHELL: &str = include_str!("../../../../fixtures/product-starters/module/shell.mjs");
const WORKER: &str = include_str!("../../../../fixtures/product-starters/module/worker.mjs");
const PINS: &str = include_str!("../../../../config/product-starters.json");
const BROWSER: &str = "mcr.microsoft.com/playwright@sha256:6446946a1d9fd62d9ae501312a2d76a43ee688542b21622056a372959b65d63d";
pub(super) fn digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Proof {
    pub suite: String,
    pub distribution: String,
    pub negative: bool,
    pub observed: String,
    pub baseline: String,
}

pub(super) async fn adopt(
    s: &mut Session<'_>,
    id: &str,
    w: &mut Value,
    run: &str,
    task: &str,
) -> Api<Value> {
    check(w["state"] == "planning")?;
    let r = agents::load(s, id, run).await?;
    check(
        r.state == "accepted"
            && r.origin == "simulated_model"
            && r.grant.scope == "offline-module.v1"
            && r.grant.agent == "frontend"
            && r.grant.selection["module"] == w["context"]
            && agents::current(s, &r).await?,
    )?;
    let answer = agents::artifact(s, &r).await?;
    let patch = field(&answer, "next")?;
    check(!patch.starts_with("#!") && patch != w["source"] && discovery::permitted(patch))?;
    w["proposal"] = json!({"run":run,"attempt":r.dispatch,"model":r.grant.model,"role":r.grant.agent,"prompt":r.grant.prompt,"receipt":r.receipt,"spent":r.spent,"request":r.grant.request,"context":w["context"]});
    w["patch"] = json!(patch);
    w["before"] = w["source"].clone();
    w["task"] = json!(task);
    w["state"] = json!("review");
    w["until"] = json!(s.until);
    Ok(json!({"review":"patch"}))
}
pub(super) async fn current(s: &mut Session<'_>, id: &str, w: &Value) -> Api<()> {
    if let Some(run) = w["proposal"]["run"].as_str() {
        let r = agents::load(s, id, run).await?;
        check(r.state == "accepted" && agents::current(s, &r).await?)?;
    }
    Ok(())
}
fn files(w: &Value) -> Value {
    json!({"index.html":INDEX,"shell.mjs":SHELL,"worker.mjs":WORKER,"app.mjs":w["source"]})
}
pub(super) fn distribution(w: &Value) -> String {
    hash(files(w).to_string())
}
pub(super) fn seal(w: &mut Value) -> Api<Value> {
    let results = &w["results"];
    let proof = &results["verify"]["proof"];
    check(
        w["proposal"].is_object()
            && ["build", "test", "browser", "verify"]
                .iter()
                .all(|k| results[k]["ok"] == true)
            && proof["negative"] == true
            && proof["suite"] == w["suite"]
            && proof["distribution"] == distribution(w)
            && proof["baseline"] == hash(field(w, "before")?)
            && digest(field(proof, "observed")?),
    )?;
    let mut inventory = BTreeMap::new();
    for (path, data) in files(w).as_object().ok_or(BAD)? {
        let bytes = data.as_str().ok_or(BAD)?;
        inventory.insert(path.clone(),json!({"sha256":hash(bytes),"bytes":bytes.len(),"mode":"0644","origin":if path=="app.mjs"{"simulated_model"}else{"platform"}}));
    }
    let pins: Value = serde_json::from_str(PINS).map_err(offline)?;
    let manifest = json!({"schema":"candidate.v2","profile":"offline-module.v1","origin":"simulated_model","parent":w["parent"],
        "task":w["task"],"proposal":w["proposal"],"revision":w["revision"],"files":inventory,"tree":hash(json!(inventory).to_string()),
        "recipe":"node-check-static.v1","image":pins["image"],"browser":BROWSER,"dependencies":[],"state_schema":1,
        "distribution":proof["distribution"],"verification":proof,"checks":hash(results.to_string())});
    let receipt = hash(json!({"manifest":manifest,"files":files(w)}).to_string());
    w["screen"] = results["browser"]["view"].clone();
    w["saved"] = w["pending_state"].take();
    w.as_object_mut().ok_or(BAD)?.remove("prior");
    w["manifest"] = manifest;
    w["digest"] = json!(receipt);
    w["state"] = json!("sealed");
    Ok(json!({"manifest":w["manifest"],"digest":receipt}))
}
pub(super) fn download(w: &Value) -> Api<Value> {
    check(w["state"] == "sealed")?;
    let bundle = json!({"manifest":w["manifest"],"files":files(w)});
    check(w["digest"] == hash(bundle.to_string()))?;
    Ok(bundle)
}

/// Reconstruct provenance from the accepted turn, never from client claims.
pub(super) async fn source(
    s: &mut Session<'_>,
    d: &Value,
    op: &Value,
    review: &tasks::Review,
) -> Api<Value> {
    let task = field(op, "task")?;
    let r = agents::load(s, field(d, "id")?, field(op, "run")?).await?;
    check(
        r.state == "accepted"
            && r.origin == "simulated_model"
            && r.grant.scope == "offline-source.v1"
            && r.grant.selection["source_task"] == task
            && r.dispatch.is_some()
            && r.receipt.is_some()
            && agents::current(s, &r).await?,
    )?;
    let context = review.source_context(task, &r.grant.agent)?;
    check(hash(context.to_string()) == r.grant.selection["source_context"])?;
    check(op["preimages"] == context["preimages"] && op.as_object().is_some_and(|m| m.len() == 3))?;
    let answer = agents::artifact(s, &r).await?;
    let files =
        factorium_domain::changeset::source_files(field(&answer, "next")?, &context["write"])
            .ok_or(BAD)?;
    review.repaired(
        json!({"schema":"factorium.source.v1","task":task,"run":r.run,"attempt":r.dispatch,"role":r.grant.agent,"prompt":r.grant.prompt,"receipt":r.receipt,
        "origin":r.origin,"request":r.grant.request,"preimages":context["preimages"],"files":files,"context":r.grant.selection["source_context"]}),
    )
}

/// Seal the complete source inventory, including unchanged starter paths.
/// Origin belongs to the trusted producer, never to an agent-supplied field.
pub(super) fn creator_tree(work: &Value) -> Api<Value> {
    let mut files = build::shell()?;
    let mut origins = json!({});
    for path in files.as_object().ok_or(BAD)?.keys() {
        origins[path] = json!({"kind":"supplied"});
    }
    if let Some(patches) = work["patches"].as_object() {
        for (path, entry) in patches {
            files[path] = entry["patch"]["output_hash"].clone();
            origins[path] = entry["origin"].clone();
        }
    }
    if let Some(edits) = work["edits"].as_array() {
        for entry in edits {
            let p = &entry["patch"];
            let path = field(p, "path")?;
            check(
                p["input_tree"] == hash(files.to_string())
                    && p["base_hash"] == files[path]
                    && entry["origin"]["before"] == origins[path]
                    && entry["origin"]["patch"] == hash(p.to_string()),
            )?;
            files[path] = p["output_hash"].clone();
            origins[path] = entry["origin"].clone();
        }
    }
    let tree = hash(files.to_string());
    let mut seal = json!({"schema":"source.inventory.v1","runtime":build::RUNTIME,"manifest":work["digest"],"image":build::shell_image(),"starter":hash(PINS),"files":files,"origins":origins,"tree":tree});
    seal["digest"] = json!(hash(seal.to_string()));
    Ok(seal)
}

/// Keep inherited producer records intact on a change. The gateway and
/// reviewer signed the proposals. The server derives every inventory field.
pub(super) fn trial_inventory(w: &Value, files: Value) -> Api<Value> {
    let first = &w["versions"][0]["inventory"];
    let changed = first.is_object();
    let base = if changed {
        first["files"].clone()
    } else {
        build::trial_shell(&w["graph"]["profile"])?
    };
    let parent = hash(base.to_string());
    let tree = hash(files.to_string());
    check(parent != tree)?;
    let mut origins = if changed {
        first["origins"].clone()
    } else {
        json!({})
    };
    for path in base.as_object().ok_or(BAD)?.keys() {
        if !changed {
            origins[path] = json!({"kind":"supplied"});
        }
    }
    for (role, item) in w["pending"].as_object().ok_or(BAD)? {
        let receipt = &item["proof"]["receipt"];
        let route = &w["graph"]["routes"][role];
        for patch in item["batch"]["patches"].as_array().ok_or(BAD)? {
            let path = field(patch, "path")?;
            origins[path] = json!({"kind":"generated","role":role,"generation":if changed{2}else{1},
                "model":route["model"],"prompt":route["prompt"],"input":item["context"],
                "effect":receipt["effect"],"request":receipt["subject"],"response":receipt["response"],
                "origin":receipt["origin"],"patch":hash(patch.to_string()),"before":patch["base_hash"]});
        }
    }
    let mut counts = json!({"generated":0,"supplied":0,"repaired":0,"human":0});
    for path in files.as_object().ok_or(BAD)?.keys() {
        let kind = field(&origins[path], "kind")?;
        counts[kind] = json!(counts[kind].as_u64().ok_or(BAD)? + 1);
    }
    check(counts["generated"].as_u64().ok_or(BAD)? + counts["repaired"].as_u64().ok_or(BAD)? == 6)?;
    let mut inv = json!({"schema":"source.inventory.v2","plan":w["digest"],"parent":parent,"tree":tree,
        "recipe":build::trial_recipe(&w["graph"]["profile"]),"files":files,"origins":origins,"counts":counts,
        "change":w["change"],"head":w["head"]});
    inv["digest"] = json!(hash(inv.to_string()));
    Ok(inv)
}
