//! Bind the owner's editable specification to the actual discovery record.
use super::*;
use factorium_domain::product::Definition;

pub(super) fn safe_strings(v: &Value) -> bool {
    match v {
        Value::String(s) => s.is_empty() || (text(s, 350) && discovery::permitted(s)),
        Value::Array(a) => a.iter().all(safe_strings),
        Value::Object(m) => m.values().all(safe_strings),
        _ => true,
    }
}
fn matches_scope(d: &Value, spec: &Value) -> bool {
    let scope = &d["scope"];
    if ![
        ("owner", "owner"),
        ("platform", "platform"),
        ("metric", "metric"),
        ("unit", "unit"),
        ("accessibility", "access"),
        ("estimates", "estimates"),
        ("data", "data"),
    ]
    .iter()
    .all(|(a, b)| spec[a] == scope[b])
    {
        return false;
    }
    let mut items = spec["items"].clone();
    for i in items.as_array_mut().unwrap() {
        i.as_object_mut().unwrap().remove("confirmed");
    }
    items == scope["items"]
}
fn draft(d: &Value, a: &Value) -> Api<Value> {
    let v = &a["spec"];
    let spec: Definition = serde_json::from_value(v.clone()).map_err(|_| BAD)?;
    if !spec.valid() || !safe_strings(v) {
        return Err(BAD);
    }
    let (mut blockers, checks) = spec.findings(field(d, "excluded")?);
    if !book::eligible(d) {
        blockers.push("Current independent funding decision required")
    }
    if !matches_scope(d, v) {
        blockers.push("Review these changes in Discovery")
    }
    let opposition = d["cards"].as_array().is_some_and(|cards| {
        cards
            .iter()
            .any(|c| c["kind"] == "opposing" && c["provenance"]["classification"] != "synthetic")
    });
    if opposition
        && (spec.resolution.trim().chars().count() < 10
            || spec.resolution.split_whitespace().count() < 2)
    {
        blockers.push("Explain how contrary evidence was resolved")
    }
    let source = json!({"id":d["id"],"revision":d["revision"],"receipt":d["review"]["receipt"],"decision":d["review"]["decision"],"goal":d["goal"],"excluded":d["excluded"],"evidence":d["reports"],"personal":d["scope"]["personal"]});
    let mut record = json!({"schema":"factorium.definition.v1","source":source,"spec":spec,"checks":checks,"blockers":blockers});
    record["digest"] = json!(hash(record.to_string()));
    record["approval"] = Value::Null;
    Ok(record)
}
pub(super) async fn change(s: &mut Session<'_>, mut d: Value, a: &Value) -> Api<Value> {
    check(
        d["confirmed"] == true
            && d["review"]["decision"] != "pending"
            && d["revision"].as_u64().is_some_and(|r| r < 100),
    )?;
    if a["action"] == "define" {
        admission::reset(&mut d);
        d["architecture"] = Value::Null;
        d["definition"] = draft(&d, a)?;
        d["definition_input"] = Value::Null;
    } else {
        let def = &d["definition"];
        check(
            book::eligible(&d)
                && def["source"]["receipt"] == d["review"]["receipt"]
                && def["approval"].is_null()
                && def["blockers"] == json!([])
                && def["digest"].is_string()
                && def["digest"] == a["digest"]
                && a["consent"] == true
                && matches_scope(&d, &def["spec"]),
        )?;
        d["definition"]["approval"] = json!({"digest":a["digest"],"actor":s.app.policy.operator,"at":now(),"until":d["review"]["until"],"purpose":"definition only"});
    }
    book::save_definition(s.app, &mut s.tx, d).await
}
