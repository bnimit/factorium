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

/// A proposed work breakdown. Only the host can attach routes, input digests
/// and cost ceilings. Names and objectives never select a file.
#[derive(serde::Deserialize, serde::Serialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct WorkTask {
    pub id: String,
    pub role: String,
    pub objective: String,
    pub after: Vec<String>,
    pub write: Vec<String>,
    pub checks: Vec<String>,
    pub tool: String,
    pub complexity: String,
}
pub const OWNERS: [(&str, &[&str]); 3] = [
    (
        "backend",
        &["src/domain.mjs", "src/storage.mjs", "src/domain.test.mjs"],
    ),
    ("frontend", &["src/View.tsx", "src/style.css"]),
    ("integration", &["src/main.tsx"]),
];

pub fn order(tasks: &[WorkTask]) -> Option<Vec<&WorkTask>> {
    let mut pending = BTreeMap::new();
    let mut owned = BTreeSet::new();
    if !(3..=LIMIT).contains(&tasks.len()) {
        return None;
    }
    for t in tasks {
        let (_, files) = OWNERS.iter().find(|(r, _)| *r == t.role)?;
        let (tool, prior) = if t.role == "integration" {
            ("sandbox.assemble", json!(["backend", "frontend"]))
        } else {
            ("sandbox.patch", json!(["G2"]))
        };
        let step = GRAPH["steps"]
            .as_array()?
            .iter()
            .find(|v| v["agent"] == t.role)?;
        let tools = role(&t.role).ok()?["tools"].as_array()?;
        if step["after"] != prior
            || t.tool != tool
            || !["repo.read", tool, "sandbox.test"]
                .iter()
                .all(|s| tools.contains(&json!(s)))
            || t.id.is_empty()
            || t.id.len() > 16
            || !t
                .id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            || pending.insert(t.id.as_str(), t).is_some()
            || ![&t.objective, &t.complexity]
                .iter()
                .all(|v| crate::discovery::text(v, 120))
            || t.checks != ["AC1"]
            || t.write.is_empty()
            || !t
                .write
                .iter()
                .all(|p| files.contains(&p.as_str()) && owned.insert(p))
            || t.after.iter().collect::<BTreeSet<_>>().len() != t.after.len()
        {
            return None;
        }
    }
    if owned.len() != OWNERS.iter().map(|(_, f)| f.len()).sum::<usize>() {
        return None;
    }
    let mut done = BTreeSet::new();
    let mut result = vec![];
    while !pending.is_empty() {
        let (&key, &task) = pending
            .iter()
            .find(|(_, t)| t.after.iter().all(|dep| done.contains(dep.as_str())))?;
        if task.role == "integration" && task.after.len() + 1 != tasks.len() {
            return None;
        }
        result.push(task);
        pending.remove(key);
        done.insert(key);
    }
    Some(result)
}

/// Price both passes, two critiques, two diagnosis/patch pairs per pass,
/// one revision plan and one documentation request. Any author could repair.
pub fn exposure(tasks: &[WorkTask], rates: &BTreeMap<String, i64>) -> Option<Value> {
    let rate = |k: &str| rates.get(k).copied().filter(|v| *v > 0);
    let mut author = 0i64;
    let mut repair = 0;
    let mut roles = BTreeMap::new();
    for t in tasks {
        let v = rate(&t.role)?;
        repair = repair.max(v);
        author = author.checked_add(v)?;
        *roles.entry(t.role.as_str()).or_insert(0i64) += 1;
    }
    for (name, n) in &mut roles {
        *n = rate(name)?.checked_mul(*n * 2 + 4)?;
    }
    for (role, count) in [("review", 6), ("lead", 1), ("docs", 1)] {
        roles.insert(role, rate(role)?.checked_mul(count)?);
    }
    let build = author
        .checked_add(rate("review")?.checked_mul(3)?)?
        .checked_add(repair.checked_mul(2)?)?;
    let change = build
        .checked_add(rate("lead")?)?
        .checked_add(rate("docs")?)?;
    let total = build.checked_add(change)?;
    let calls = tasks.len() * 2 + 12;
    (calls<=24).then(||json!({"initial":build,"revision":change,"maximum":total,"calls":calls,"roles":roles,"actual":0}))
}

/// Producer paths are exclusive within a generation. A change starts only
/// after the original has an independent verification receipt.
pub const TRIAL_STAGES: [(&str, &str); 15] = [
    ("interpretation", "intake"),
    ("scope", "product"),
    ("feasibility", "feasibility"),
    ("design", "design"),
    ("planning", "lead"),
    ("code", "integration"),
    ("critique", "review"),
    ("verification", "automation"),
    ("change", "integration"),
    ("change_critique", "review"),
    ("retest", "automation"),
    ("acceptance", "uat"),
    ("documentation", "docs"),
    ("export", "release"),
    ("reproduction", "automation"),
];

pub fn trial_nodes(contract: &Value) -> Option<Value> {
    let goals = contract["terms"]["goals"].as_array()?;
    let examples = contract["examples"].as_array()?;
    if goals.is_empty()
        || goals
            .iter()
            .any(|g| !examples.iter().any(|e| e["goal"] == g["id"]))
    {
        return None;
    }
    let checks = examples
        .iter()
        .map(|e| e["id"].as_str())
        .collect::<Option<BTreeSet<_>>>()?;
    if checks.len() != examples.len() {
        return None;
    }
    let mut nodes = Vec::new();
    for (id, actor, after) in [
        ("domain", "backend", vec![]),
        ("view", "frontend", vec![]),
        ("assemble", "integration", vec!["domain", "view"]),
        ("critique", "review", vec!["assemble"]),
        ("verify", "automation", vec!["critique"]),
        ("revise", "integration", vec!["verify"]),
        ("recheck", "review", vec!["revise"]),
        ("retest", "automation", vec!["recheck"]),
        ("accept", "uat", vec!["retest"]),
        ("document", "docs", vec!["accept"]),
        ("export", "release", vec!["document"]),
        ("rebuild", "automation", vec!["export"]),
    ] {
        role(actor).ok()?;
        let write = if nodes.len() < 3 {
            OWNERS[nodes.len()].1
        } else {
            &[]
        };
        nodes.push(json!({"id":id,"role":actor,"after":after,"write":write,"checks":checks}));
    }
    Some(json!(nodes))
}

/// Worst case includes both critiques, repeated verification, change,
/// handoff, two bounded diagnosis/repair pairs and isolated worker teardown.
pub fn trial_budget(seconds: u64, calls: u64, maximum: i64) -> Option<Value> {
    let phases = [
        ("discovery", 5, 0),
        ("planning", 2, 0),
        ("original", 3, 120),
        ("verification", 2, 120),
        ("change", 3, 120),
        ("retest", 2, 120),
        ("repair", 4, 240),
        ("handoff", 1, 120),
        ("cleanup", 0, 60),
    ];
    let mut required_calls = 0u64;
    let mut required_seconds = 0u64;
    let mut reserves = BTreeMap::new();
    for (name, count, tools) in phases {
        let duration = count * 40 + tools;
        required_calls += count;
        required_seconds += duration;
        reserves.insert(
            name,
            json!({"calls":count,"seconds":duration,"micros":maximum.checked_mul(count as i64)?}),
        );
    }
    (maximum>=0 && (required_calls..=24).contains(&calls) && (required_seconds..=1800).contains(&seconds)).then_some(
        json!({"seconds":seconds,"calls":calls,"required_seconds":required_seconds,"required_calls":required_calls,
        "maximum":maximum.checked_mul(required_calls as i64)?,"reserves":reserves,"parallel":2,"tools_per_turn":4,"repairs":2}))
}

#[cfg(test)]
mod trial_tests {
    use super::*;
    #[test]
    fn preserve_retest_and_handoff_even_on_tight_plans() {
        let budget = trial_budget(1800, 24, 10).unwrap();
        assert_eq!(budget["maximum"], 220);
        assert_eq!(budget["required_seconds"], 1780);
        assert!(trial_budget(1779, 24, 1).is_none());
        assert!(trial_budget(1800, 21, 1).is_none());
        assert!(trial_budget(1800, 24, i64::MAX).is_none());
        assert!(trial_nodes(&json!({"terms":{"goals":[{"id":"goal"}]},"examples":[]})).is_none());
    }
}

/// A reservation covers the entire assignment. Completed planned slots reduce
/// the reserve. Superseded or additional attempts consume separate capacity.
#[derive(Debug, Clone)]
pub struct JourneyBudget {
    pub planned: u64,
    pub completed: u64,
    pub extra: u64,
    pub extra_approved: bool,
    pub repairs: u64,
    pub seconds_per_call: u64,
    pub tool_seconds: u64,
    pub token_max: u64,
    pub image_max: Option<u64>,
    pub settled: u64,
    pub held: u64,
    pub ceiling: u64,
}
impl JourneyBudget {
    pub fn quote(&self) -> Option<Value> {
        if !matches!(self.planned, 22 | 23)
            || self.repairs > 2
            || self.extra > 0 && !self.extra_approved
            || !(1..=90).contains(&self.seconds_per_call)
            || self.tool_seconds == 0
        {
            return None;
        }
        let calls = self.planned.checked_add(self.extra)?;
        // Extra slots are prospective until their cost is held or settled.
        let remaining = calls.checked_sub(self.completed)?;
        let seconds = calls
            .checked_mul(self.seconds_per_call)?
            .checked_add(self.tool_seconds)?;
        let per_call = self.token_max.checked_add(self.image_max?)?;
        let maximum = remaining
            .checked_mul(per_call)?
            .checked_add(self.held)?
            .checked_add(self.settled)?;
        (calls<=24 && seconds<=1800 && maximum<=self.ceiling).then(||json!({
            "calls":calls,"completed":self.completed,"remaining":remaining,"seconds":seconds,
            "maximum":maximum,"held":self.held,"settled":self.settled,"repairs_left":2-self.repairs,
            "tools_per_turn":4,"parallel":2,"dispatch":false
        }))
    }
}

#[test]
fn journey_budget() {
    let mut b = JourneyBudget {
        planned: 23,
        completed: 5,
        extra: 0,
        extra_approved: false,
        repairs: 2,
        seconds_per_call: 30,
        tool_seconds: 1020,
        token_max: 6,
        image_max: Some(3),
        settled: 30,
        held: 2,
        ceiling: 194,
    };
    let q = b.quote().unwrap();
    assert_eq!(
        (
            q["calls"].as_u64(),
            q["remaining"].as_u64(),
            q["seconds"].as_u64()
        ),
        (Some(23), Some(18), Some(1710))
    );
    assert_eq!(q["maximum"], 194);
    b.planned = 22;
    assert_eq!(b.quote().unwrap()["remaining"], 17);
    b.planned = 23;
    for invalid in [
        JourneyBudget {
            extra: 1,
            ..b.clone()
        },
        JourneyBudget {
            extra: 2,
            extra_approved: true,
            ..b.clone()
        },
        JourneyBudget {
            repairs: 3,
            ..b.clone()
        },
        JourneyBudget {
            tool_seconds: 1111,
            ..b.clone()
        },
        JourneyBudget {
            tool_seconds: 900,
            seconds_per_call: 40,
            ..b.clone()
        },
        JourneyBudget {
            image_max: None,
            ..b.clone()
        },
        JourneyBudget {
            held: 3,
            ..b.clone()
        },
        JourneyBudget {
            settled: u64::MAX,
            ..b.clone()
        },
        JourneyBudget {
            completed: 24,
            ..b.clone()
        },
    ] {
        assert!(invalid.quote().is_none());
    }
    b.extra = 1;
    b.extra_approved = true;
    assert!(b.quote().is_none());
    b.ceiling += 9;
    assert_eq!(b.quote().unwrap()["calls"], 24);
    b.completed += 1;
    b.settled += 9;
    assert_eq!(b.quote().unwrap()["maximum"], 203);
}

pub fn local_owners() -> Value {
    json!({"frontend":["src/View.tsx","src/style.css","src/api.ts","src/view.test.tsx"],
        "backend":["server/src/app.rs","server/migrations/001.sql","server/tests/api.rs"],
        "integration":["src/main.tsx"]})
}
