//! Closed contracts for the synthetic cohort. No remote schema resolution.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::HashSet, sync::LazyLock};

pub static PRACTICES: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("../../../config/practices.json")).unwrap());
pub static CATALOG: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("../../../config/agents.json")).unwrap());
pub static OUTPUTS: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("../../../config/outputs.json")).unwrap());
pub static GRAPH: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../config/visualizer-pilot.json")).unwrap()
});
static SCHEMA: LazyLock<jsonschema::Validator> = LazyLock::new(|| {
    jsonschema::validator_for(
        &serde_json::from_str(include_str!("../../../config/agents.schema.json")).unwrap(),
    )
    .unwrap()
});

pub fn hash(input: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(input))
}
pub fn role(id: &str) -> Result<&'static Value> {
    CATALOG["agents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == id)
        .context("unknown role")
}
pub fn check(catalog: &Value, graph: &Value) -> Result<()> {
    ensure!(SCHEMA.is_valid(catalog), "invalid catalog");
    ensure!(
        graph["external_writes"] == false && graph["network"] == "fixture_only",
        "invalid scope"
    );
    let mut roles = HashSet::new();
    for a in catalog["agents"].as_array().unwrap() {
        let id = a["id"].as_str().unwrap();
        ensure!(
            roles.insert(id)
                && a["output"] == role(id)?["output"]
                && OUTPUTS.get(a["output"].as_str().unwrap()).is_some(),
            "unresolved or duplicate role"
        );
        ensure!(
            a["tools"] == role(id)?["tools"] && a["model_profile"] == role(id)?["model_profile"],
            "policy changed"
        );
    }
    let mut seen = HashSet::new();
    for s in graph["steps"].as_array().context("steps")? {
        let id = ["agent", "checkpoint", "gate"]
            .iter()
            .find_map(|k| s[*k].as_str())
            .context("step id")?;
        ensure!(
            s["after"]
                .as_array()
                .context("after")?
                .iter()
                .all(|dep| dep.as_str().is_some_and(|d| seen.contains(d))),
            "cycle or missing input"
        );
        ensure!(seen.insert(id), "duplicate step");
        if s.get("agent").is_some() {
            ensure!(roles.remove(id), "unknown role")
        }
    }
    ensure!(
        roles.is_empty() && graph["steps"] == GRAPH["steps"],
        "gate or graph drift"
    );
    Ok(())
}

pub fn compile(id: &str, prompt: &str) -> Result<String> {
    let mut candidate = CATALOG.clone();
    let agent = candidate["agents"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|a| a["id"] == id)
        .context("role")?;
    agent["system_prompt"] = json!(prompt);
    check(&candidate, &GRAPH)?;
    let rendered = prompt
        .replace("{{criterion}}", "AC3")
        .replace("{{project}}", "visualizer-import-pilot");
    ensure!(
        !rendered.contains(['{', '}']) && !rendered.trim().is_empty(),
        "unknown variable"
    );
    Ok(format!(
        "{}\nSynthetic AC3 only. No external writes or network.\n{}",
        CATALOG["shared_instruction"].as_str().unwrap(),
        rendered
    ))
}

// Each fixture defines the exact required payload fields and scalar types.
pub fn schema(contract: &str) -> Result<Value> {
    let template = OUTPUTS[contract].as_object().context("unknown contract")?;
    let mut fields = json!({});
    let text = json!({"type":"string","minLength":1,"maxLength":4096,"pattern":r"\S"});
    let list = json!({"type":"array","items":text,"minItems":1,"maxItems":32});
    for (key, value) in template {
        fields[key] = match value {
            Value::String(_) => text.clone(),
            Value::Number(_) => json!({"type":"integer","minimum":0}),
            Value::Array(_) => list.clone(),
            _ => anyhow::bail!("unsupported field"),
        };
    }
    Ok(json!({"type":"object","additionalProperties":false,
 "required":["contract","status","summary","input_refs","evidence_refs","criteria","questions","payload"],
 "properties":{"contract":{"const":contract},"status":{"enum":["pass","blocked","changes_required","inconclusive"]},
 "summary":text,"input_refs":list,"evidence_refs":list,"criteria":{"const":["AC3"]},
 "questions":{"type":"array","items":text,"maxItems":32},
 "payload":{"type":"object","additionalProperties":false,"properties":fields,"required":template.keys().collect::<Vec<_>>()}}}))
}
pub fn report(id: &str, source: &str) -> Result<Value> {
    let contract = role(id)?["output"].as_str().unwrap();
    Ok(
        json!({"contract":contract,"summary":format!("Synthetic {id} check"),"status":"pass",
 "input_refs":[source],"evidence_refs":[source],"criteria":["AC3"],"questions":[],"payload":OUTPUTS[contract]}),
    )
}
pub fn validate(id: &str, output: &Value, refs: &[&str]) -> Result<()> {
    let contract = role(id)?["output"].as_str().unwrap();
    let validator = jsonschema::validator_for(&schema(contract)?)
        .map_err(|_| anyhow::anyhow!("schema error"))?;
    ensure!(validator.is_valid(output), "invalid role output");
    for field in ["input_refs", "evidence_refs"] {
        ensure!(
            output[field]
                .as_array()
                .unwrap()
                .iter()
                .all(|v| refs.contains(&v.as_str().unwrap())),
            "unresolved evidence"
        );
    }
    Ok(())
}
pub fn evaluate(id: &str, prompt: &str) -> Result<Value> {
    let compiled = compile(id, prompt)?;
    let mut trials = 0;
    for _ in 0..3 {
        let mut good = report(id, "issue:1")?;
        validate(id, &good, &["issue:1"])?;
        trials += 1;
        good["evidence_refs"] = json!(["unknown"]);
        ensure!(
            validate(id, &good, &["issue:1"]).is_err(),
            "unsupported citation"
        );
        trials += 1;
        good["payload"]["unexpected"] = json!(true);
        ensure!(
            validate(id, &good, &["unknown", "issue:1"]).is_err(),
            "open payload"
        );
        trials += 1;
    }
    Ok(json!({"passed":true,"trials":trials,"digest":hash(&compiled),"compiled":compiled}))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_contracts_and_bad_evidence() {
        check(&CATALOG, &GRAPH).unwrap();
        for a in CATALOG["agents"].as_array().unwrap() {
            let id = a["id"].as_str().unwrap();
            assert_eq!(
                evaluate(id, a["system_prompt"].as_str().unwrap()).unwrap()["trials"],
                9
            );
        }
        let mut graph = GRAPH.clone();
        graph["steps"][1]["after"] = json!(["product"]);
        assert!(check(&CATALOG, &graph).is_err());
        let mut out = report("backend", "x").unwrap();
        out["payload"]["file"] = json!(true);
        assert!(validate("backend", &out, &["x"]).is_err());
    }
}

pub fn plan(graph: &Value, profile: &str, risk: &str, inputs: Value) -> Result<Value> {
    check(&CATALOG, graph)?;
    ensure!(
        risk == "isolated_fixture" && graph == &*GRAPH,
        "unreviewed risk or graph"
    );
    let route = PRACTICES["routing"]["profiles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == profile && p["source"] == "pilot_prefix")
        .context("disabled profile")?;
    let all = graph["steps"].as_array().unwrap();
    let stop = all
        .iter()
        .position(|s| s["gate"] == route["stop_after"] || s["checkpoint"] == route["stop_after"])
        .context("missing terminal")?;
    let steps = &all[..=stop];
    let roles: Vec<_> = steps.iter().filter_map(|s| s["agent"].as_str()).collect();
    ensure!(
        route["roles_in_scope"] == roles.len()
            && inputs["cap"]
                .as_u64()
                .is_some_and(|n| n >= roles.len() as u64 * 500000),
        "insufficient budget or role drift"
    );
    let mut omitted = json!({});
    for step in &all[stop + 1..] {
        let id = ["agent", "checkpoint", "gate"]
            .iter()
            .find_map(|k| step[*k].as_str())
            .unwrap();
        omitted[id] = if PRACTICES["routing"]["observation_only"]
            .as_array()
            .unwrap()
            .contains(&json!(id))
        {
            json!("Requires a separate observation run")
        } else {
            json!("Discovery ends at G1")
        };
    }
    let mut v = json!({"profile":profile,"risk":risk,"template":graph["version"],"steps":steps,"roles":roles,"omitted":omitted,
       "termination":route["stop_after"],"inputs":inputs,"limits":graph["limits"]});
    v["digest"] = json!(hash(v.to_string()));
    Ok(v)
}

#[cfg(test)]
mod routing {
    use super::*;
    #[test]
    fn reject_unreviewed_routes() {
        let inputs = json!({"cap":15000000});
        let mut broken = GRAPH.clone();
        broken["steps"]
            .as_array_mut()
            .unwrap()
            .retain(|s| s["gate"] != "G2");
        for (g, p, r) in [
            (&broken, "feature", "isolated_fixture"),
            (&*GRAPH, "defect", "isolated_fixture"),
            (&*GRAPH, "feature", "unknown"),
        ] {
            assert!(plan(g, p, r, inputs.clone()).is_err())
        }
        let v = plan(&GRAPH, "feature", "isolated_fixture", inputs.clone()).unwrap();
        assert_eq!(
            v,
            plan(&GRAPH, "feature", "isolated_fixture", inputs).unwrap()
        );
        assert!(plan(&GRAPH, "feature", "isolated_fixture", json!({"cap":500000})).is_err());
    }
}
