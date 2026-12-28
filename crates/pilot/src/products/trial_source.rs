//! Validate signed source proposals. The application never runs submitted code.
use super::*;
use factorium_domain::task_graph::OWNERS;
use tasks::{parallel::trial_merge, trial_plan};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Batch {
    schema: String,
    role: String,
    patches: Vec<PatchV1>,
}

fn base(w: &Value) -> Api<Value> {
    let prior = &w["versions"][0]["inventory"];
    if prior.is_null() {
        return build::trial_shell(&w["graph"]["profile"]);
    }
    check(w["change"]["parent"] == prior["tree"])?;
    Ok(prior["files"].clone())
}

pub(in crate::pilot::products) fn contexts(r: &Value) -> Api<Value> {
    let w = &r["tasks"];
    let mut result = json!({});
    if w["state"] != "blocked" || r["paused"] != false {
        return Ok(result);
    }
    let stage = match w["receipts"].as_array().ok_or(BAD)?.len() {
        5 => "code",
        8 if w["change"].is_object() => "change",
        _ => return Ok(result),
    };
    let pending = &w["pending"];
    let together = pending["backend"].is_object() && pending["frontend"].is_object();
    let mut files = base(w)?;
    if together {
        files = trial_merge(&files, pending, &["backend", "frontend"])?;
    }
    let goals = r["contract"]["stories"]
        .as_array()
        .ok_or(BAD)?
        .iter()
        .map(|s| json!({"id":s["id"],"operation":s["operation"],"unit":s["unit"],"text":s["text"]}))
        .collect::<Vec<_>>();
    for (index, (role, write)) in OWNERS.iter().copied().enumerate() {
        if (role == "integration") != together || !pending[role].is_null() {
            continue;
        }
        let node = &w["graph"]["nodes"][index];
        check(node["role"] == role && node["write"] == json!(write))?;
        let mut preimages = json!({});
        for path in write {
            preimages[*path] = files[*path].clone();
        }
        let op = if role == "integration" {
            "sandbox.assemble"
        } else {
            "sandbox.patch"
        };
        let allowed = ["repo.read", op, "sandbox.test"];
        let catalog = factorium_domain::catalog::role(role).map_err(offline)?;
        check(allowed.iter().all(|tool| {
            catalog["tools"]
                .as_array()
                .is_some_and(|a| a.contains(&json!(tool)))
        }))?;
        result[role] = json!({"schema":"source.context.v2","stage":stage,"task":node["id"],
            "role":role,"prompt":w["graph"]["routes"][role]["prompt"],"tree":hash(files.to_string()),
            "goals":goals,"storage":r["contract"]["data"]["storage"],"change":w["change"],
            "checks":node["checks"],"write":write,"preimages":preimages,
            "read":tools::trial_reads(w,role,&files,write)?,
            "tools":allowed,"recipe":build::trial_recipe(&w["graph"]["profile"])});
        if w["graph"]["profile"] == build::RECORDS && role == "backend" {
            result[role]["read"]["src/records.mjs"] = json!(include_str!(
                "../../../../fixtures/product-starters/browser-records-v2/src/records.mjs"
            ));
        }
    }
    Ok(result)
}

// A negative screen, never a claim that a program is correct.
pub(in crate::pilot::products) fn original(p: &PatchV1, examples: &Value) -> bool {
    let compact = p.content.split_whitespace().collect::<String>();
    let digest = hash(&compact);
    if compact.is_empty()
        || include_str!("../../../../config/author-fixtures.sha256")
            .lines()
            .any(|v| v == digest)
    {
        return false;
    }
    match p.path.as_str() {
        "src/domain.mjs" => {
            let executable = compact.contains("export")
                && (compact.contains("function") || compact.contains("=>"));
            // Decline simple constant functions even when the literal differs
            // from the creator's example. Behavioral grading is separate.
            let body = compact
                .split_once("=>")
                .or_else(|| compact.split_once("return"))
                .map(|(_, body)| body.trim_end_matches([';', '}']));
            let constant = body.is_some_and(|v| {
                matches!(v, "true" | "false" | "null" | "undefined" | "[]")
                    || v.parse::<f64>().is_ok()
                    || ['\'', '"']
                        .into_iter()
                        .any(|q| v.starts_with(q) && v.ends_with(q) && v.matches(q).count() == 2)
            });
            executable
                && !constant
                && !examples.as_array().is_some_and(|cases| {
                    cases.iter().any(|c| {
                        let Some(answer) = c["expected"].as_str() else {
                            return true;
                        };
                        let value = answer.split_whitespace().collect::<String>();
                        ["'", "\"", "`"]
                            .iter()
                            .any(|quote| compact.contains(&format!("{quote}{value}{quote}")))
                    })
                })
        }
        "src/domain.test.mjs" => compact.contains("test(") && compact.contains("./domain.mjs"),
        "src/View.tsx" => compact.contains("./domain.mjs") && compact.contains("export"),
        "src/main.tsx" => compact.contains("./View") && compact.contains("render("),
        _ => true,
    }
}

fn validate(batch: &Batch, ctx: &Value, examples: &Value) -> Api<()> {
    let write: Vec<String> = serde_json::from_value(ctx["write"].clone()).map_err(offline)?;
    let checks: Vec<String> = serde_json::from_value(ctx["checks"].clone()).map_err(offline)?;
    let mut paths = std::collections::BTreeSet::new();
    check(
        batch.schema == "source.patch.v2"
            && !batch.patches.is_empty()
            && batch.patches.len() <= write.len()
            && (ctx["stage"] == "change" || batch.patches.len() == write.len()),
    )?;
    for p in &batch.patches {
        check(
            paths.insert(&p.path)
                && p.valid_preimage(
                    &batch.role,
                    field(ctx, "task")?,
                    &write,
                    &checks,
                    field(ctx, "tree")?,
                    ctx["preimages"][&p.path].as_str(),
                )
                && original(p, examples),
        )?;
    }
    Ok(())
}

pub(in crate::pilot::products) fn action(
    app: &App,
    r: &mut Value,
    name: &str,
    payload: Value,
) -> Api<()> {
    let w = &r["tasks"];
    check(w["state"] == "blocked" && r["paused"] == false)?;
    if name == "begin_change" {
        return trial_versions::begin(r, payload);
    }
    let raw = &payload["batch"];
    let proof = &payload["proof"];
    check(payload.as_object().is_some_and(|m| m.len() == 2) && raw.to_string().len() <= 32768)?;
    let b: Batch = serde_json::from_value(raw.clone()).map_err(|_| BAD)?;
    let role = &b.role;
    let ctx = &r["source_work"][role];
    check(ctx.is_object() && ctx["role"] == *role)?;
    validate(&b, ctx, &r["contract"]["examples"])?;
    if ctx["stage"] == "change" {
        for path in ["src/domain.mjs", "src/storage.mjs", "src/View.tsx"] {
            if ctx["write"].as_array().ok_or(BAD)?.contains(&json!(path)) {
                check(b.patches.iter().any(|patch| patch.path == path))?;
            }
        }
    }
    let stage = field(ctx, "stage")?.to_owned();
    let request = trial_plan::request(r, &stage, role, ctx, &ctx["write"]);
    let price = trial_plan::verify(app, r, &request, proof, &hash(raw.to_string()))?;
    let item = json!({"context":hash(ctx.to_string()),"batch":raw,"proof":proof});
    trial_plan::charge(r, proof, price)?;
    let w = &mut r["tasks"];
    w["pending"][role] = item;
    if role == "integration" {
        let both = trial_merge(&base(w)?, &w["pending"], &["backend", "frontend"])?;
        let files = trial_merge(&both, &w["pending"], &["integration"])?;
        let inventory = candidate::trial_inventory(w, files)?;
        w["recovery"] = Value::Null;
        w["verdict"] = Value::Null;
        let proposals = w["pending"].take();
        w["pending"] = json!({});
        w["versions"]
            .as_array_mut()
            .ok_or(BAD)?
            .push(json!({"inventory":inventory,"proposals":proposals}));
        trial_plan::advance(
            r,
            &stage,
            json!({"tree":inventory["tree"],"inventory":inventory["digest"],"proposals":hash(proposals.to_string())}),
        )?;
    }
    Ok(())
}

pub(in crate::pilot::products) fn local_job(
    c: &Value,
    seq: i64,
    execution: &Value,
    exercise: Option<&str>,
    spec: &Value,
    parent: &Value,
) -> Api<Value> {
    let mut contract = c.clone();
    let digest = contract
        .as_object_mut()
        .ok_or(BAD)?
        .remove("digest")
        .ok_or(BAD)?;
    check(
        digest == hash(contract.to_string())
            && c["profile"] == factorium_domain::profiles::LOCAL_WEB
            && c["schema"] == "LocalProductV1"
            && c["owners"] == factorium_domain::task_graph::local_owners(),
    )?;
    let mut recipe = c["recipe"].clone();
    if let Some(name) = exercise {
        recipe["exercise"] = json!(name);
    }
    let bundle =
        factorium_pilot::provider::local_source::render(&recipe).map_err(|_| S::CONFLICT)?;
    check(c["catalog"] == bundle["catalog"] && c["starter"] == bundle["starter"])?;
    let mut files = json!({});
    for (owner, paths) in c["owners"].as_object().ok_or(BAD)? {
        for item in paths.as_array().ok_or(BAD)? {
            let file = item.as_str().ok_or(BAD)?;
            files[owner][file] = json!(hash(field(&bundle["files"], file)?));
        }
    }
    let mut job = json!({"schema":"local.build.v1","contract":digest,"product":c["project"],"run":c["run"],
 "revision":c["revision"],"seq":seq,"execution":hash(execution.to_string()),"design":c["design"],
 "starter":c["starter"],"catalog":c["catalog"],"recipe":recipe,"files":files,
 "verifier":c["routes"]["verifier"],"renderer":c["routes"]["renderer"],
 "quality":bundle["quality"],"spec":spec,"correction":parent,
 "path":c["api"]["path"],"interface":hash(json!([c["api"],c["storage"]]).to_string())});
    job["id"] = json!(hash(job.to_string()));
    Ok(job)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_constant_results_and_unowned_preimages() {
        let context = json!({"task":"domain","stage":"change","write":["src/domain.mjs"],
            "checks":["story-a"],"tree":hash("parent"),"preimages":{"src/domain.mjs":hash("before")}});
        let mut proposal = json!({"schema":"source.patch.v2","role":"backend","patches":[{
            "task":"domain","path":"src/domain.mjs","criteria":["story-a"],"input_tree":hash("parent"),
            "operation":"replace","base_hash":hash("before"),"output_hash":"","content":""}]});
        for (src, ok) in [
            ("export const apply = v => 42;", false),
            ("export function apply(){return 'ok'}", false),
            ("export const apply = v => v.trim();", true),
        ] {
            proposal["patches"][0]["content"] = json!(src);
            proposal["patches"][0]["output_hash"] = json!(hash(src));
            let batch = serde_json::from_value(proposal.clone()).unwrap();
            assert_eq!(validate(&batch, &context, &json!([])).is_ok(), ok);
        }
        proposal["role"] = json!("frontend");
        assert!(
            validate(
                &serde_json::from_value(proposal).unwrap(),
                &context,
                &json!([])
            )
            .is_err()
        );
    }
}
