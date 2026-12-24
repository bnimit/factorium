use super::*;
pub fn projection(d: &Value, a: &Value) -> Api<Value> {
    check(
        d["confirmed"] == true
            && d["reports"].is_object()
            && evidence::current(d)
            && a["text"] == d["goal"],
    )?;
    let mut reports = d["reports"].clone();
    for k in evidence::ROLES {
        let report = reports[k].as_object_mut().ok_or(BAD)?;
        report.remove("quote");
        report.remove("reference");
    }
    Ok(json!({"untrusted_note":d["goal"],"excluded":d["excluded"],"reports":reports}))
}
fn filled(v: &Value, fields: &[&str]) -> bool {
    fields
        .iter()
        .all(|k| v[k].as_str().is_some_and(|s| safe(s, 350) && permitted(s)))
}
pub(super) fn reopen(d: &mut Value) {
    products::admission::reset(d);
    d["architecture"] = Value::Null;
    if let Some(mut spec) = d["definition"].get("spec").cloned() {
        if let Some(items) = spec["items"].as_array_mut() {
            for item in items {
                item["confirmed"] = json!(false)
            }
        }
        d["definition_input"] = spec;
        d["definition"] = Value::Null;
    }
}
pub fn invalidate(d: &mut Value) {
    reopen(d);
    for k in [
        "scope",
        "blockers",
        "brief",
        "review",
        "definition",
        "funding_plan",
    ] {
        d[k] = Value::Null;
    }
}
pub fn apply(d: &mut Value, s: &Value) -> Api<()> {
    check(d["confirmed"] == true && evidence::current(d) && d["reports"].is_object())?;
    let fields = [
        "recommendation",
        "alternative",
        "tradeoff",
        "counter",
        "experiment",
        "stop",
        "estimates",
        "owner",
        "platform",
        "access",
        "data",
        "risk",
        "metric",
        "unit",
        "condition",
        "method",
        "objections",
    ];
    check(
        s.as_object().is_some_and(|m| m.len() == fields.len() + 3)
            && filled(s, &fields)
            && s["personal"].is_boolean()
            && s["critical"].is_boolean()
            && permitted(field(d, "goal")?)
            && (d["excluded"] == "" || permitted(field(d, "excluded")?)),
    )?;
    let items = s["items"].as_array().ok_or(BAD)?;
    check(!items.is_empty() && items.len() <= 12)?;
    let mut seen = HashSet::new();
    let mut included = HashSet::new();
    let mut blockers = vec![];
    let mut brief = format!(
        "Goal · {}\nExclusions · {}\nProposed checks only. No execution or build authority.\n",
        d["goal"].as_str().unwrap(),
        d["excluded"].as_str().unwrap()
    );
    for item in items {
        let id = field(item, "id")?;
        let priority = field(item, "priority")?;
        check(
            item.as_object().is_some_and(|m| m.len() == 8)
                && filled(item, &["action", "benefit"])
                && matches!(priority, "first" | "later" | "excluded")
                && safe(id, 32)
                && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                && seen.insert(id),
        )?;
        let deps = item["depends"].as_array().ok_or(BAD)?;
        check(
            deps.len() <= 12
                && deps
                    .iter()
                    .all(|v| v.as_str().is_some_and(|k| included.contains(k))),
        )?;
        let action = field(item, "action")?;
        brief.push_str(&format!(
            "\n{id} · {priority} · {action} · {} · after {}\n",
            field(item, "benefit")?,
            item["depends"]
        ));
        let tests = ["success", "failure", "recovery"];
        if priority == "first" {
            check(
                filled(item, &tests)
                    && !field(d, "excluded")?
                        .lines()
                        .any(|line| line.trim().eq_ignore_ascii_case(action.trim())),
            )?;
            included.insert(id);
            for k in tests {
                brief.push_str(&format!("{id}/{k} · {}\n", field(item, k)?));
            }
        } else {
            check(tests.iter().all(|k| item[k] == "") && deps.is_empty())?;
        }
    }
    if included.is_empty() {
        blockers.push("scope")
    }
    if s["critical"] == true {
        blockers.push("unresolved critical issue")
    }
    if s["estimates"]
        .as_str()
        .unwrap()
        .to_lowercase()
        .contains("unknown")
    {
        blockers.push("cost")
    }
    for k in evidence::ROLES {
        let r = &d["reports"][k];
        let supported = d["cards"].as_array().is_some_and(|v| {
            v.iter().any(|x| {
                x["branch"] == k
                    && x["provenance"]["classification"] != "synthetic"
                    && x["id"] == r["reference"]
                    && match k {
                        "research" => {
                            x["kind"] == "observation"
                                && (x["provenance"].is_null()
                                    || x["provenance"]["position"] == "support")
                        }
                        "feasibility" => x["kind"] == "measurement",
                        _ => x["kind"] != "opposing",
                    }
            })
        });
        if !supported && s["personal"] != true && k == "research" {
            blockers.push("demand")
        }
        if !supported && k == "feasibility" {
            blockers.push("measured feasibility")
        }
        if !supported && k == "market" && s["personal"] != true {
            blockers.push("alternatives")
        }
        brief.push_str(&format!(
            "\n{k} · {} · reference {}\nOpposition · {}\nLimit · {}\nMethod · {}\n",
            field(r, "claim")?,
            field(r, "reference")?,
            field(r, "opposition")?,
            field(r, "limitation")?,
            field(r, "method")?
        ));
    }
    for k in fields {
        brief.push_str(&format!("{k} · {}\n", field(s, k)?));
    }
    d["scope"] = s.clone();
    d["blockers"] = json!(blockers);
    d["brief"] = json!(brief);
    Ok(())
}
