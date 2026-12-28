//! Repair choices follow verified failures. No provider or evaluator can
//! supply executable tools, diagnostic text or extra file capabilities.
use super::*;
use factorium_domain::creation::PatchV1;
use tasks::trial_plan;

fn used(w: &Value) -> usize {
    w["repairs"].as_array().map_or(0, Vec::len)
}

fn budget(w: &Value) -> bool {
    let g = &w["graph"];
    let stage = w["recovery"]["state"].as_str();
    let needed = if matches!(stage, Some("repair" | "review")) {
        1
    } else {
        2
    };
    let calls = w["effects"].as_array().map_or(0, Vec::len);
    let max = g["routes"]
        .as_object()
        .and_then(|m| m.values().filter_map(|v| v["maximum"].as_i64()).max());
    // Keep the reviewed remainder, including change, retest and handoff,
    // available after every requested turn.
    let remaining = 22usize.saturating_sub(calls);
    let remaining_seconds = remaining as u64 * 40 + 120 + 60;
    used(w) < 2
        && needed <= remaining
        && g["limits"]["calls"]
            .as_u64()
            .is_some_and(|limit| limit >= 22)
        && w["held"] == 0
        && g["until"]
            .as_u64()
            .is_some_and(|until| until > now() + remaining_seconds)
        && max
            .and_then(|p| p.checked_mul(remaining as i64))
            .and_then(|n| w["settled"].as_i64()?.checked_add(n))
            .is_some_and(|n| g["ceiling"].as_i64().is_some_and(|cap| n <= cap))
}

fn owner(failed: &[Value]) -> (&'static str, &'static str, &'static str) {
    if failed.contains(&json!("accessibility")) {
        ("frontend", "src/View.tsx", "controls")
    } else if failed.contains(&json!("responsive")) {
        ("frontend", "src/style.css", "layout")
    } else if failed.contains(&json!("storage")) && !failed.contains(&json!("behavior")) {
        ("backend", "src/storage.mjs", "persistence")
    } else {
        ("backend", "src/domain.mjs", "calculation")
    }
}

fn stop(w: &mut Value, reason: &str) {
    w["recovery"] = json!({"state":"stopped","reason":reason,"used":used(w)});
}

pub(in crate::pilot::products) fn after_verdict(r: &mut Value) -> Api<()> {
    let w = &mut r["tasks"];
    let v = &w["verdict"];
    let inv = &v["target"]["inventory"];
    let outcome = field(v, "outcome")?.to_owned();
    let failed = v["failed"].as_array().ok_or(BAD)?;
    let signal = hash(json!(failed).to_string());
    let repeated = w["repairs"]
        .as_array()
        .is_some_and(|items| items.iter().any(|x| x["signal"] == signal));
    match outcome.as_str() {
        "pass" => {
            w["last_verified"] = json!({"tree":v["target"]["tree"],"inventory":inv,"distribution":v["proof"]["report"]["distribution"]});
            w["recovery"] = json!({"state":"verified","used":used(w)});
        }
        "infrastructure" if w["retried"] != true => {
            w["recovery"] = json!({"state":"retry","used":used(w),"tree":v["target"]["tree"]});
        }
        "defect" if repeated => stop(w, "repeat"),
        "defect" if !budget(w) => stop(w, "budget"),
        "defect" => {
            let (role, path, code) = owner(failed);
            w["recovery"] = json!({"state":"diagnosis","used":used(w),"tree":v["target"]["tree"],
                "role":role,"path":path,"code":code,"signal":signal,"verdict":hash(v.to_string())});
        }
        _ => stop(w, &outcome),
    }
    Ok(())
}

pub(in crate::pilot::products) fn refresh(w: &mut Value) {
    if matches!(
        w["recovery"]["state"].as_str(),
        Some("diagnosis" | "review" | "repair")
    ) && !budget(w)
    {
        stop(w, "budget");
    }
    if w["recovery"]["state"] == "retry"
        && w["graph"]["until"]
            .as_u64()
            .is_none_or(|t| t <= now() + 120)
    {
        stop(w, "budget");
    }
}

fn latest(w: &Value) -> Api<&Value> {
    w["versions"]
        .as_array()
        .and_then(|a| a.last())
        .ok_or(S::CONFLICT)
}

pub(in crate::pilot::products) fn context(r: &Value) -> Api<Value> {
    let w = &r["tasks"];
    let c = &w["recovery"];
    if r["paused"] != false || w["state"] != "blocked" || !r["incident"].is_null() {
        return Ok(Value::Null);
    }
    let stage = match c["state"].as_str() {
        Some("diagnosis") => "diagnosis",
        Some("repair") => "repair",
        _ => return Ok(Value::Null),
    };
    if !budget(w) {
        return Ok(Value::Null);
    }
    let v = latest(w)?;
    let inv = &v["inventory"];
    let path = field(c, "path")?;
    let role = if stage == "diagnosis" {
        "review"
    } else {
        field(c, "role")?
    };
    check(
        inv["tree"] == c["tree"]
            && c["verdict"] == hash(w["verdict"].to_string())
            && inv["origins"][path]["role"] == c["role"]
            && !path.ends_with(".test.mjs"),
    )?;
    let mut ctx = json!({"schema":"repair.context.v2","task":stage,"role":role,
        "prompt":w["graph"]["routes"][role]["prompt"],"tree":inv["tree"],"attempt":used(w)+1,
        "code":c["code"],"owner":c["role"],"verdict":c["verdict"],"path":path,
        "checks":w["graph"]["nodes"][0]["checks"],"base":inv["files"][path],"write":[]});
    let reads = tools::trial_reads(w, field(c, "role")?, &inv["files"], &[path])?;
    ctx["source"] = json!(field(&reads, path)?);
    if stage == "repair" {
        ctx["write"] = json!([path]);
    }
    Ok(ctx)
}

fn record_patch(w: &mut Value, patch: &Value, proof: &Value, ctx: &Value) -> Api<()> {
    let path = field(ctx, "path")?;
    let role = field(ctx, "role")?;
    let before = latest(w)?["inventory"].clone();
    let mut inv = before.clone();
    let receipt = &proof["receipt"];
    let origin = json!({"kind":"repaired","role":role,"generation":w["versions"].as_array().ok_or(BAD)?.len(),
        "model":w["graph"]["routes"][role]["model"],"prompt":ctx["prompt"],"input":hash(ctx.to_string()),
        "effect":receipt["effect"],"request":receipt["subject"],"response":receipt["response"],
        "origin":receipt["origin"],"patch":hash(patch.to_string()),"before":patch["base_hash"]});
    if before["origins"][path]["kind"] != "repaired" {
        inv["counts"]["generated"] = json!(
            before["counts"]["generated"]
                .as_u64()
                .ok_or(BAD)?
                .checked_sub(1)
                .ok_or(BAD)?
        );
        inv["counts"]["repaired"] = json!(before["counts"]["repaired"].as_u64().ok_or(BAD)? + 1);
    }
    inv["parent"] = before["tree"].clone();
    inv["files"][path] = patch["output_hash"].clone();
    inv["origins"][path] = origin;
    inv["tree"] = json!(hash(inv["files"].to_string()));
    inv["head"] = w["head"].clone();
    check(
        !w["versions"]
            .as_array()
            .ok_or(BAD)?
            .iter()
            .any(|v| v["inventory"]["tree"] == inv["tree"])
            && !w["repairs"]
                .as_array()
                .is_some_and(|a| a.iter().any(|item| item["tree"] == inv["tree"])),
    )?;
    inv.as_object_mut().ok_or(BAD)?.remove("digest");
    inv["digest"] = json!(hash(inv.to_string()));
    let entry =
        json!({"before":before,"patch":patch,"proof":proof,"context":hash(ctx.to_string())});
    let trail = json!({"tree":before["tree"],"signal":w["recovery"]["signal"],
        "verdict":w["verdict"],"diagnosis":w["recovery"]["diagnosis"],"result":inv["digest"]});
    w["head"] = json!(hash(json!([w["head"], trail, entry]).to_string()));
    let version = w["versions"]
        .as_array_mut()
        .and_then(|a| a.last_mut())
        .ok_or(BAD)?;
    version["inventory"] = inv;
    if version["repairs"].is_null() {
        version["repairs"] = json!([]);
    }
    version["repairs"].as_array_mut().ok_or(BAD)?.push(entry);
    if w["repairs"].is_null() {
        w["repairs"] = json!([]);
    }
    w["repairs"].as_array_mut().ok_or(BAD)?.push(trail);
    w["verdict"] = Value::Null;
    w["recovery"] = json!({"state":"retest","used":used(w)});
    Ok(())
}

pub(in crate::pilot::products) fn action(
    app: &App,
    r: &mut Value,
    name: &str,
    payload: Value,
) -> Api<()> {
    let w = &r["tasks"];
    let c = &w["recovery"];
    check(w["state"] == "blocked" && r["paused"] == false && r["incident"].is_null())?;
    if name == "retry_checks" {
        check(
            c["state"] == "retry" && w["retried"] != true && payload == json!({"tree":c["tree"]}),
        )?;
        let w = &mut r["tasks"];
        w["head"] = json!(hash(json!([w["head"], "retry", w["verdict"]]).to_string()));
        w["interrupted"] = w["verdict"].take();
        w["retried"] = json!(true);
        w["recovery"] = json!({"state":"retest","used":used(w)});
        return Ok(());
    }
    check(budget(w))?;
    if name == "approve_repair" {
        check(
            c["state"] == "review" && payload == json!({"tree":c["tree"],"decision":c["decision"]}),
        )?;
        let w = &mut r["tasks"];
        w["head"] = json!(hash(json!([w["head"], "approve", payload]).to_string()));
        w["recovery"]["state"] = json!("repair");
        return Ok(());
    }
    let ctx = &r["repair_work"];
    check(ctx.is_object())?;
    let stage = field(ctx, "task")?;
    let role = field(ctx, "role")?;
    let request = trial_plan::request(r, stage, role, ctx, &ctx["write"]);
    let proof = &payload["proof"];
    if name == "repair_incident" {
        let gate = app
            .policy
            .products
            .as_ref()
            .and_then(|p| p.trial_gate.as_ref())
            .ok_or(S::CONFLICT)?;
        let receipt = &proof["receipt"];
        check(
            payload == json!({"proof":proof})
                && gate.keys.incident(&request, proof)
                && uuid(field(receipt, "effect")?)
                && !w["effects"]
                    .as_array()
                    .ok_or(BAD)?
                    .contains(&receipt["effect"]),
        )?;
        let reason = field(receipt, "outcome")?;
        let held = if reason == "uncertain" {
            request["route"]["maximum"].clone()
        } else {
            json!(0)
        };
        r["incident"] = json!({"proof":proof,"held":held,"reason":reason});
        r["tasks"]["held"] = held;
        stop(&mut r["tasks"], reason);
        return Ok(());
    }
    let output = &payload["result"];
    check(payload.as_object().is_some_and(|m| m.len() == 2))?;
    let cost = trial_plan::verify(app, r, &request, proof, &hash(output.to_string()))?;
    if name == "diagnose" {
        check(
            stage == "diagnosis"
                && (output == &json!({"decision":"repair","path":ctx["path"]})
                    || output == &json!({"decision":"clarify"})),
        )?;
        let decision = hash(payload.to_string());
        trial_plan::charge(r, proof, cost)?;
        let w = &mut r["tasks"];
        w["head"] = json!(hash(json!([w["head"], "diagnosis", decision]).to_string()));
        if output["decision"] == "clarify" {
            stop(w, "ambiguous");
        } else {
            w["recovery"]["state"] = json!("review");
            w["recovery"]["decision"] = json!(decision);
        }
        w["recovery"]["diagnosis"] = payload;
        return Ok(());
    }
    check(stage == "repair" && name == "repair_patch")?;
    let p: PatchV1 = serde_json::from_value(output.clone()).map_err(|_| BAD)?;
    let checks: Vec<String> = serde_json::from_value(ctx["checks"].clone()).map_err(offline)?;
    check(
        p.valid_preimage(
            role,
            "repair",
            &[field(ctx, "path")?.to_owned()],
            &checks,
            field(ctx, "tree")?,
            Some(field(ctx, "base")?),
        ) && !p
            .content
            .split_whitespace()
            .eq(field(ctx, "source")?.split_whitespace())
            && authoring::trial_source::original(&p, &r["contract"]["examples"]),
    )?;
    let ctx = ctx.clone();
    trial_plan::charge(r, proof, cost)?;
    record_patch(&mut r["tasks"], output, proof, &ctx)
}

// A correction can only remove a signed edit at the path implicated by the
// observer. Never guess at a fix for an ambiguous or infrastructure failure.
pub(in crate::pilot::products) fn local_finding(b: &mut Value, cause: &str) -> Api<()> {
    let job = &b["job"];
    let goal = if job["recipe"]["kind"] == "journal" {
        "record"
    } else {
        "items"
    };
    let (file, goal, steps) = match cause {
        "clip" => (
            "src/style.css",
            goal,
            "At phone width, check that the full save label fits.",
        ),
        "focus" => (
            "src/style.css",
            goal,
            "Tab to the save button and check the focus ring.",
        ),
        "aggregate" => (
            "src/View.tsx",
            "shares",
            "Add an item and compare the displayed total with the stored price.",
        ),
        "save" => (
            "src/api.ts",
            goal,
            "Save one entry and reload. It should still be present.",
        ),
        "storage" => (
            "server/src/app.rs",
            goal,
            "Check the saved row and duplicate write handling.",
        ),
        "review" => (
            "",
            goal,
            "The reviewer disagreed with the checks. Request independent adjudication.",
        ),
        "budget" => (
            "",
            goal,
            "A measured limit was exceeded. Review the measurements before another build.",
        ),
        "render" => (
            "",
            goal,
            "A screen could not be verified. Check layout, controls and local assets.",
        ),
        "motion" => (
            "src/style.css",
            goal,
            "Enable reduced motion and check the screen for animation.",
        ),
        "contrast" => (
            "src/style.css",
            goal,
            "Compare text, control edges and backgrounds against the approved palette.",
        ),
        _ => return Err(S::CONFLICT),
    };
    let owner = if file.starts_with("src/") {
        "frontend"
    } else if file.starts_with("server/") {
        "backend"
    } else {
        "review"
    };
    let available = b["repairs"].as_array().ok_or(BAD)?.len() < 2;
    let variant = job["recipe"]["exercise"].as_str();
    let next = match (variant, cause) {
        (Some("pair"), "clip") => Some("focus"),
        (Some("triple"), "clip") => Some("focus_save"),
        (Some("focus_save"), "focus") => Some("save"),
        (Some(id), failure) if id == failure => Some(""),
        _ => None,
    };
    let mut finding = json!({"parent":job["id"],"seal":b["seal"],"evidence":b["qa_digest"],
        "owner":owner,"file":file,"goal":goal,"cause":cause,"steps":steps,
        "at":b["qa"]["at"],"next":next,"before":job["files"][owner][file]});
    if available && let Some(target) = next {
        let mut recipe = job["recipe"].clone();
        recipe.as_object_mut().ok_or(BAD)?.remove("exercise");
        if !target.is_empty() {
            recipe["exercise"] = json!(target);
        }
        let fixed = factorium_pilot::provider::local_source::render(&recipe).map_err(|_| BAD)?;
        let after = hash(field(&fixed["files"], file)?);
        check(finding["before"].is_string() && finding["before"] != after)?;
        finding["after"] = json!(after);
        b["state"] = json!("repair");
    } else {
        b["state"] = json!("blocked");
    }
    finding["digest"] = json!(hash(finding.to_string()));
    b["finding"] = finding;
    b["owner"] = json!(owner);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn work() -> Value {
        json!({"held":0,"settled":10,"effects":["first"],"repairs":[],
            "graph":{"limits":{"calls":24},"until":now()+1800,"ceiling":220,
            "routes":{"backend":{"maximum":10}}}})
    }

    #[test]
    fn repair_preserves_reserves_and_stops_on_expiry() {
        let mut w = work();
        assert!(budget(&w));
        w["settled"] = json!(11);
        assert!(!budget(&w));
        w = work();
        w["held"] = json!(1);
        assert!(!budget(&w));
        w = work();
        w["graph"]["until"] = json!(now() + 15);
        w["recovery"] = json!({"state":"review"});
        refresh(&mut w);
        assert_eq!(w["recovery"]["reason"], "budget");
    }

    #[test]
    fn no_authority_for_unclear_or_unsafe_results() {
        for outcome in ["policy", "ambiguous", "grader", "infrastructure"] {
            let mut r = json!({"tasks":work()});
            r["tasks"]["retried"] = json!(true);
            r["tasks"]["last_verified"] = json!({"tree":"prior"});
            r["tasks"]["verdict"] = json!({"failed":[],"outcome":outcome});
            after_verdict(&mut r).unwrap();
            assert_eq!(r["tasks"]["recovery"]["reason"], outcome);
            assert_eq!(r["tasks"]["last_verified"]["tree"], "prior");
        }
    }
}
