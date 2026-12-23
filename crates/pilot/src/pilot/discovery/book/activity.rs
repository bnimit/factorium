use super::*;
use factorium_domain::catalog::{CATALOG, GRAPH};
pub async fn view(c: &mut PgConnection, d: &Value, on: bool) -> Api<Value> {
    let rows:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('role',subject->>'agent','ref',left(digest,12),'version',subject->'revision','state',phase,'sent',sent,'queued',created,'settled',settled,'charged',charged,'held',CASE WHEN j.state IN ('uncertain','sending') THEN maximum ELSE 0 END,'mode',subject->>'mode','review',reviewer IS NOT NULL AND subject->>'grant'='') FROM pilot_jobs j JOIN pilot_discovery USING(digest) WHERE j.kind='discovery' AND subject->>'book'=$1 ORDER BY created").bind(field(d,"id")?).fetch_all(c).await.map_err(offline)?;
    let mut nodes = vec![];
    for step in GRAPH["steps"].as_array().unwrap() {
        let key = ["agent", "gate", "checkpoint"]
            .iter()
            .find_map(|k| step[k].as_str())
            .unwrap();
        let role = CATALOG["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == key);
        let calls: Vec<_> = rows.iter().filter(|r| r["role"] == key).collect();
        let active = calls.iter().rev().find(|r| r["version"] == d["revision"]);
        let (state, producer, next) = match key {
            "G0" => (if on { "enabled" } else { "blocked" }, "policy", "operator"),
            "G1" if d["review"].is_object() => (
                d["review"]["decision"].as_str().unwrap_or("blocked"),
                "person",
                if d["review"]["decision"] == "pending" {
                    "reviewer"
                } else {
                    "operator"
                },
            ),
            "design" if d["design"].is_object() => ("proposed", "person", "operator"),
            "lead" if d["architecture"].is_object() => ("selected", "person", "design"),
            "qa" if d["admission"].is_object() => ("frozen plan", "policy", "engineering_lead"),
            "G2" if d["admission"].is_object() => (
                d["admission"]["state"].as_str().unwrap_or("parked"),
                "person",
                if d["admission"]["state"] == "pending" {
                    "engineering_lead"
                } else {
                    "operator"
                },
            ),
            "intake" if d["confirmed"] == true => ("confirmed", "person", "operator"),
            "product" if d["scope"].is_object() => ("proposed", "person", "reviewer"),
            k if d["reports"][k].is_object() => ("confirmed assessment", "person", "product"),
            _ if active.is_some() => {
                let r = active.unwrap();
                let phase = r["state"].as_str().unwrap_or("blocked");
                (
                    if phase == "complete" {
                        "proposed"
                    } else {
                        phase
                    },
                    if r["sent"].is_null() {
                        "no execution"
                    } else if cfg!(debug_assertions) {
                        "scripted example"
                    } else {
                        "provider"
                    },
                    match phase {
                        "review" => "reviewer",
                        "queued" | "sending" => "worker",
                        "uncertain" => "administrator",
                        _ => "operator",
                    },
                )
            }
            "intake" => ("draft", "person", "operator"),
            _ => ("unused", "none", "none"),
        };
        nodes.push(json!({"key":key,"label":role.map(|r|&r["name"]),"after":step["after"],"state":state,"producer":producer,"next":next,"calls":calls}));
    }
    let sum = |k: &str| rows.iter().filter_map(|r| r[k].as_i64()).sum::<i64>();
    Ok(
        json!({"nodes":nodes,"requests":rows.iter().filter(|r|!r["sent"].is_null()).count(),"approvals":rows.iter().filter(|r|r["review"]==true).count(),"held":sum("held"),"charged":sum("charged"),"blocked":d["blockers"]}),
    )
}
