//! Compile bounded engineering work from the approved first release.
//! A proposed schedule can add ordering constraints, never capabilities.
use crate::catalog::{GRAPH, hash, role};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const LIMIT: usize = 12;
const ROLES: [&str; 3] = ["backend", "frontend", "integration"];

fn identity(subject: &Value, label: &str) -> String {
    let h = hash(json!([subject, label]).to_string());
    format!(
        "{}-{}-8{}-a{}-{}",
        &h[..8],
        &h[8..12],
        &h[13..16],
        &h[17..20],
        &h[20..32]
    )
}

pub fn compile(d: &Value, base: &str, until: u64) -> Option<Value> {
    let def = &d["definition"];
    let first: Vec<_> = def["spec"]["items"]
        .as_array()?
        .iter()
        .filter(|i| i["priority"] == "first")
        .collect();
    if first.is_empty() || first.len() > 12 || base.len() != 64 {
        return None;
    }
    let subject = json!([
        d["id"],
        def["digest"],
        d["architecture"]["digest"],
        d["design"]["digest"],
        d["review"]["receipt"]
    ]);
    // Batch adjacent stories to leave space for integration without dropping work.
    let width = first.len().div_ceil((LIMIT - 1) / 2);
    let mut assigned = BTreeMap::new();
    let mut nodes = vec![];
    let mut paths = vec![];
    for (index, group) in first.chunks(width).enumerate() {
        let mut after = BTreeSet::new();
        for story in group {
            for dep in story["depends"].as_array()? {
                let parent = *assigned.get(dep.as_str()?)?;
                if parent != index {
                    for r in &ROLES[..2] {
                        after.insert(identity(&subject, &format!("{parent}/{r}")));
                    }
                }
            }
            assigned.insert(story["id"].as_str()?, index);
        }
        let folder = format!("src/features/{index}");
        for r in &ROLES[..2] {
            if *r == "frontend"
                && d["architecture"]["advice"]["candidate"]["sequence"] == "backend-first"
            {
                after.insert(identity(&subject, &format!("{index}/backend")));
            }
            let writes = if *r == "backend" {
                vec!["domain.mjs", "storage.mjs", "domain.test.mjs"]
            } else {
                vec!["View.tsx"]
            };
            let writes: Vec<_> = writes.iter().map(|s| format!("{folder}/{s}")).collect();
            paths.extend(writes.iter().cloned());
            nodes.push(
                json!({"id":identity(&subject,&format!("{index}/{r}")),"role":r,
              "requirements":group.iter().map(|i|&i["id"]).collect::<Vec<_>>(),"after":after,
              "read":["src/project.json"],"write":writes}),
            );
        }
    }
    let deps: Vec<_> = nodes.iter().map(|n| n["id"].clone()).collect();
    paths.push("src/main.tsx".into());
    nodes.push(json!({"id":identity(&subject,"integration"),"role":"integration",
        "requirements":first.iter().map(|i|&i["id"]).collect::<Vec<_>>(),"after":deps,"read":paths,"write":["src/main.tsx"]}));
    for n in &mut nodes {
        let name = n["role"].as_str()?;
        let r = role(name).ok()?;
        let step = GRAPH["steps"]
            .as_array()?
            .iter()
            .find(|s| s["agent"] == name)?;
        let (tool, prior) = if name == "integration" {
            ("sandbox.assemble", json!(["backend", "frontend"]))
        } else {
            ("sandbox.patch", json!(["G2"]))
        };
        if step["after"] != prior
            || !["repo.read", tool, "sandbox.test"].iter().all(|t| {
                r["tools"]
                    .as_array()
                    .is_some_and(|list| list.contains(&json!(t)))
            })
        {
            return None;
        }
        let req = n["requirements"].as_array()?;
        let checks: Vec<_> = def["checks"]
            .as_array()?
            .iter()
            .filter(|c| req.contains(&c["requirement"]))
            .collect();
        for id in req {
            for case in ["success", "failure", "recovery"] {
                if !checks.iter().any(|c| {
                    c["requirement"] == *id
                        && c["id"] == format!("{}/{case}", id.as_str().unwrap_or_default())
                        && c["example"].as_str().is_some_and(|s| !s.trim().is_empty())
                }) {
                    return None;
                }
            }
        }
        *n = json!({"schema":"TaskV1","id":n["id"],"version":1,"role":name,"requirements":req,
          "checks":checks.iter().map(|c|&c["id"]).collect::<Vec<_>>(),"acceptance":hash(json!(checks).to_string()),
          "after":n["after"],"gates":["G1","G2"],"base":base,"read":n["read"],"write":n["write"],
          "tools":["repo.read",tool,"sandbox.test"],"budget_micros":0,"deadline":until});
    }
    summarize(nodes, 1, hash(subject.to_string()))
}

fn summarize(nodes: Vec<Value>, version: u64, subject: String) -> Option<Value> {
    if nodes.len() > LIMIT {
        return None;
    }
    let mut seen = BTreeSet::new();
    let mut written = BTreeSet::new();
    for n in &nodes {
        if !seen.insert(n["id"].as_str()?)
            || !n["write"]
                .as_array()?
                .iter()
                .all(|p| p.as_str().is_some_and(|v| written.insert(v)))
        {
            return None;
        }
    }
    let mut paths: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut order = vec![];
    while paths.len() < nodes.len() {
        let before = paths.len();
        for n in &nodes {
            let id = n["id"].as_str()?;
            if paths.contains_key(id) {
                continue;
            }
            let deps = n["after"].as_array()?;
            if deps.len() >= nodes.len() {
                return None;
            }
            let mut unique = BTreeSet::new();
            if !deps.iter().all(|v| {
                v.as_str()
                    .is_some_and(|p| seen.contains(p) && unique.insert(p))
            }) {
                return None;
            }
            if unique.iter().all(|p| paths.contains_key(p)) {
                let mut chain = unique
                    .iter()
                    .map(|p| &paths[p])
                    .max_by_key(|p| p.len())
                    .cloned()
                    .unwrap_or_default();
                chain.push(id);
                paths.insert(id, chain);
                order.push(id);
            }
        }
        if paths.len() == before {
            return None;
        }
    }
    let critical = paths.values().max_by_key(|p| p.len())?;
    let mut graph = json!({"schema":"factorium.tasks.v1","version":version,"subject":subject,"nodes":nodes,"order":order,"critical_path":critical,
        "skills":ROLES,"projected_micros":0,"maximum_micros":0,"origin":"catalog","catalog":hash(GRAPH["steps"].to_string())});
    graph["digest"] = json!(hash(graph.to_string()));
    Some(graph)
}

/// Rebind the authorized template to the measured Git tree, then allow only
/// additional prerequisites. Unrelated finished artifacts keep their receipts.
pub fn bind(template: &Value, base: &str, until: u64) -> Option<Value> {
    let mut nodes = template["nodes"].as_array()?.clone();
    for n in &mut nodes {
        n["base"] = json!(base);
        n["deadline"] = json!(until.min(n["deadline"].as_u64()?));
    }
    summarize(nodes, 1, template["subject"].as_str()?.into())
}

pub fn replan(current: &Value, proposal: &Value, completed: &BTreeSet<String>) -> Option<Value> {
    let previous = current["nodes"].as_array()?;
    let mut nodes = proposal.as_array()?.clone();
    let version = current["version"].as_u64()?.checked_add(1)?;
    if version > 32 || nodes.len() != previous.len() || nodes == *previous {
        return None;
    }
    for (node, prior) in nodes.iter_mut().zip(previous) {
        if completed.contains(prior["id"].as_str()?) {
            if node != prior {
                return None;
            }
            continue;
        }
        let after = node["after"].as_array()?;
        if !prior["after"].as_array()?.iter().all(|p| after.contains(p)) {
            return None;
        }
        let mut expected = prior.clone();
        expected["after"] = json!(after);
        if *node != expected {
            return None;
        }
        node["version"] = json!(version);
    }
    summarize(nodes, version, current["subject"].as_str()?.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batches_and_preserves_completed_work() {
        let stories: Vec<_> = (0..12)
            .map(|i| json!({"priority":"first","id":format!("r{i}"),"depends":[]}))
            .collect();
        let checks:Vec<_>=stories.iter().flat_map(|s| ["success","failure","recovery"].map(|case|json!({"id":format!("{}/{case}",s["id"].as_str().unwrap()),"requirement":s["id"],"example":"observe"}))).collect();
        let mut d = json!({"definition":{"spec":{"items":stories},"checks":checks}});
        let g = compile(&d, &hash("seed"), 100).unwrap();
        let mut nodes = g["nodes"].clone();
        assert!(nodes.as_array().unwrap().len() <= LIMIT);
        assert_eq!(
            nodes.as_array().unwrap().last().unwrap()["checks"]
                .as_array()
                .unwrap()
                .len(),
            36
        );
        let completed = BTreeSet::from([nodes[0]["id"].as_str().unwrap().to_owned()]);
        nodes[1]["after"] = json!([nodes[0]["id"]]);
        let next = replan(&g, &nodes, &completed).unwrap();
        assert_eq!(next["nodes"][0], g["nodes"][0]);
        assert_eq!(next["nodes"][1]["version"], 2);
        nodes[0]["after"] = json!([nodes[2]["id"]]);
        assert!(replan(&g, &nodes, &completed).is_none());
        d["definition"]["checks"].as_array_mut().unwrap().pop();
        assert!(compile(&d, &hash("seed"), 100).is_none());
    }
}
