use crate::broker::Permit;
use anyhow::{Context, Result, ensure};
use factorium_domain::catalog;
use serde_json::{Value, json};

pub type Input = (String, String, String, Vec<Value>);

pub async fn produce((run, case, role, upstream): Input) -> Result<Value> {
    let issue: Value = serde_json::from_str(factorium_domain::PROFILE)?;
    let issue = &issue["issue"];
    let mut sources: Value = serde_json::from_str(include_str!("../../../config/discovery.json"))?;

    let actual = issue["history"][1]["observed_layers"]
        .as_u64()
        .context("observation")?;
    sources["issue:1"] = json!(format!(
        "{} Observed layer count: {actual}.",
        issue["problem"].as_str().context("issue")?
    ));
    let trace = match case.as_str() {
        "complete" => Some("trace:1"),
        "disputed" => Some("trace:2"),
        "missing" => None,
        _ => anyhow::bail!("unapproved source set"),
    };
    let (tool, source) = match role.as_str() {
        "intake" => ("issue.read", "issue:1"),
        "market" => ("evidence.read", "market:1"),
        "research" => ("evidence.read", "study:1"),
        "feasibility" => ("repo.read", "repo:1"),
        "product" => ("evidence.read", "issue:1"),
        _ => anyhow::bail!("role denied"),
    };
    let step = catalog::GRAPH["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["agent"] == role)
        .context("step")?;
    if role != "intake" {
        ensure!(
            step["after"] == json!(upstream.iter().map(|s| &s["role"]).collect::<Vec<_>>()),
            "missing dependency"
        );
    }
    let permit = Permit::reserve(&run, &role, tool, &role).await?;
    let mut output = catalog::report(&role, source)?;
    let mut ids = vec![source];
    let mut question = None;
    match role.as_str() {
        "intake" => output["payload"]["problem"] = issue["problem"].clone(),
        "research" => match trace {
            None => {
                question = Some(
                    "The retry trace is missing. Can the product owner supply a verified count?",
                )
            }
            Some(id) => {
                let count = sources[id].as_u64().context("trace")?;
                ids.push(id);
                ids.push("issue:1");
                if actual != count {
                    question = Some(
                        "The layer count is disputed. Which trace belongs to the corrected retry?",
                    )
                }
            }
        },
        "product" => {
            for report in &upstream {
                for reference in report["evidence_refs"].as_array().context("refs")? {
                    let key = reference.as_str().context("ref")?;
                    if !ids.contains(&key) {
                        ids.push(key)
                    }
                }
                if report["status"] != "pass" {
                    question = Some(
                        report["questions"][0]
                            .as_str()
                            .context("unresolved question")?,
                    )
                }
            }
        }
        _ => (),
    }
    if let Some(q) = question {
        output["questions"] = json!([q]);
        output["status"] = json!("blocked");
        output["summary"] = json!(q);
    } else {
        output["summary"] = match role.as_str() {
            "product" => json!(
                "AC3 · Persist the corrected retry once. Verify one layer and restore keyboard focus."
            ),
            _ => sources[source].clone(),
        };
    }
    output["evidence_refs"] = json!(ids);
    for id in ["trace:1", "trace:2"] {
        if trace == Some(id) {
            sources[id] = json!(format!("Corrected retry layer count: {}.", sources[id]));
        } else {
            sources.as_object_mut().unwrap().remove(id);
        }
    }
    let allowed = sources
        .as_object()
        .unwrap()
        .keys()
        .map(|k| k.as_str())
        .collect::<Vec<_>>();
    catalog::validate(&role, &output, &allowed)?;
    output["role"] = json!(role);
    output["citations"]=json!(ids.iter().map(|k|json!({"id":k,"text":sources[*k],"digest":catalog::hash(sources[*k].to_string())})).collect::<Vec<_>>());
    if question.is_some() {
        output["owner"] = json!("fixture_product_owner")
    }
    permit.settle(&output).await?;
    Ok(output)
}
