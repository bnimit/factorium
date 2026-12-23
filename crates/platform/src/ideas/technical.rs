use super::*;
use std::collections::BTreeSet;

const BASE: &str = include_str!("../../../../fixtures/idea-checklist/checklist.cjs");
const NEW: &str = "Start with a single-user list in local storage. A server adds access controls and maintenance. Defer synchronization until demand is established.";
const CHANGE: &str = "Preserve the name-only checklist format on read. Assign stable IDs and a default outstanding state on migration. Keep a backup and verify a v1 restore.";
pub(super) fn generate(mut s: Value, b: &Command) -> Api<Value> {
    let days = b.data["capacity"]
        .as_u64()
        .filter(|x| *x <= 365)
        .ok_or(Error::Invalid)?;
    let delay = b.data["delay"]
        .as_u64()
        .filter(|x| *x <= 365)
        .ok_or(Error::Invalid)?;
    let change = s["input"]["kind"] == "change";
    if change && b.data["use_fixture"] != true {
        return Err(Error::Forbidden);
    }
    let source = if change {
        json!({"path":"fixtures/idea-checklist/checklist.cjs","digest":hash(BASE),"contract":"v1 · array of names to name-only records"})
    } else {
        Value::Null
    };
    let mut tasks = Vec::new();
    for f in s["brief"]["features"]
        .as_array()
        .ok_or(Error::Conflict)?
        .iter()
        .filter(|f| f["bucket"] == "First release")
    {
        let (path, boundary, abuse) = match f["ac"].as_str() {
            Some("AC1") => (
                "ui/list",
                "Trim whitespace, reject empty strings and test a 100-character name.",
                "Render markup as plain text. Announce duplicate errors and retain focus.",
            ),
            Some("AC2") => (
                "storage/records",
                "Retry the same operation twice. State and record count must remain stable.",
                "Reject unknown record IDs. Verify visible keyboard focus after undo.",
            ),
            _ => return Err(Error::Conflict),
        };
        tasks.push(json!({"id":format!("W-{}",f["id"].as_str().ok_or(Error::Invalid)?),"feature":f["id"],"ac":f["ac"],"title":f["title"],"owner":f["owner"],"path":path,"after":f["after"],"days":f["days"],
 "test":{"id":format!("T-{}",f["ac"].as_str().ok_or(Error::Invalid)?),"status":"planned","owner":"qa","positive":f["pass"],"negative":f["fail"],"boundary":boundary,"abuse":abuse,"fixture":"Two fictional records. Compare visible count with the stored IDs after reload. Repeat with keyboard only."}}));
    }
    let low = 2 + delay + u64::from(change);
    let high = 5 + delay + 2 * u64::from(change);
    let mut blockers = vec![];
    if high > days {
        blockers.push("Product owner · increase capacity or reduce scope and repeat G1.")
    }
    if s["scope"] == "shared" {
        blockers.push("Security owner · review permission boundaries before G2.")
    }
    let plan = json!({"schema":"definition.v1","source":source,"architecture":if change{CHANGE}else{NEW},
 "flow":["Keyboard or touch","List view","Validated record command","Versioned local store","Visible status and undo"],
 "contract":"Record {id, name, done, version}. add, complete and undo require an operation ID. Reject stale versions. No remote API. UI and storage can be prototyped in parallel against this contract, then integrated in task order.",
 "privacy":"One device profile, one owner. Store no payment details. Provide clear-all and deletion. Shared access is excluded from this increment. Reject unauthorized reads and isolate users before adding sync.",
 "quality":"Proposed target p95 under 200 ms over 100 local edits. Reload after an interrupted update with zero lost records. Test screen reader announcements, focus and contrast.",
 "operations":"Documentation owner writes setup, undo and data removal instructions. Release owner pilots behind a flag, monitors anonymous error counts and rolls back on any lost record. Restore the prior snapshot and verify counts. Product owner checks completion after one week.",
 "tasks":tasks,"capacity":days,"delay":delay,"range":[low,high],"blockers":blockers});
    if !valid(&plan, &s["brief"]) {
        return Err(Error::Conflict);
    }
    s["technical"] = plan;
    s["stage"] = json!("planned");
    s.as_object_mut().unwrap().remove("security");
    Ok(s)
}
pub(super) fn valid(p: &Value, b: &Value) -> bool {
    let (Some(tasks), Some(features)) = (p["tasks"].as_array(), b["features"].as_array()) else {
        return false;
    };
    let expected: Vec<_> = features
        .iter()
        .filter(|f| f["bucket"] == "First release")
        .collect();
    if expected.len() != tasks.len() || tasks.is_empty() {
        return false;
    }
    let mut seen = BTreeSet::new();
    let mut coverage = BTreeSet::new();
    for (t, f) in tasks.iter().zip(expected) {
        let Some(id) = t["feature"].as_str() else {
            return false;
        };
        let test = &t["test"];
        if !t["after"].as_array().is_some_and(|xs| {
            xs.iter()
                .all(|x| x.as_str().is_some_and(|k| seen.contains(k)))
        }) || !seen.insert(id)
            || !t["ac"].as_str().is_some_and(|k| coverage.insert(k))
            || t["feature"] != f["id"]
            || t["ac"] != f["ac"]
            || t["after"] != f["after"]
            || t["owner"].as_str().is_none_or(|v| v.is_empty())
            || t["owner"] != f["owner"]
            || test["owner"] != "qa"
            || test["status"] != "planned"
            || ["positive", "negative", "abuse", "boundary", "fixture"]
                .iter()
                .any(|k| test[k].as_str().is_none_or(|x| x.is_empty()))
        {
            return false;
        }
    }
    p["source"].is_null() || p["source"]["digest"] == hash(BASE)
}

#[test]
fn coverage_requires_owned_acyclic_tasks() {
    let mut s = json!({"input":{"kind":"new"},"case":"supported"});
    s["brief"] = product::brief(&s);
    let cmd = Command {
        key: String::new(),
        id: None,
        version: 1,
        action: "plan".into(),
        data: json!({"capacity":5,"delay":0}),
    };
    let result = generate(s, &cmd).ok().unwrap();
    let p = &result["technical"];
    for (path, v) in [
        ("/tasks/0/after", json!(["F2"])),
        ("/tasks/1/after", json!(["missing"])),
        ("/tasks/0/owner", json!("")),
        ("/tasks/1/test", Value::Null),
        ("/tasks/1/ac", json!("AC1")),
    ] {
        let mut invalid = p.clone();
        *invalid.pointer_mut(path).unwrap() = v;
        assert!(!valid(&invalid, &result["brief"]));
    }
}
