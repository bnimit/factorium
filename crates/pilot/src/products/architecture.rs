use super::*;
use factorium_domain::profiles::fit;

pub(in crate::pilot) fn approved(d: &Value) -> bool {
    let def = &d["definition"];
    book::eligible(d)
        && def["stale"] != true
        && def["digest"].is_string()
        && def["approval"]["digest"] == def["digest"]
        && def["source"]["receipt"] == d["review"]["receipt"]
        && def["approval"]["until"].as_u64().is_some_and(|t| t > now())
}

pub(in crate::pilot) fn comparison(d: &Value) -> Api<Value> {
    check(approved(d))?;
    let options = fit(&d["definition"]);
    let eligible = options["eligible"].as_array().ok_or(BAD)?;
    check(!eligible.is_empty())?;
    let subset:Vec<Value>=eligible.iter().map(|p|json!({"id":p["id"],"features":p["features"],"risks":p["risks"],"cost":p["cost"],"effort":p["effort"]})).collect();
    Ok(
        json!({"untrusted_note":d["goal"],"excluded":d["excluded"],"needs":d["definition"]["spec"]["needs"],"profiles":subset}),
    )
}
pub(super) async fn select(s: &mut Session<'_>, mut d: Value, a: &Value) -> Api<Value> {
    check(
        approved(&d)
            && a["definition"] == d["definition"]["digest"]
            && a["consent"] == true
            && d["revision"].as_u64().is_some_and(|v| v < 100),
    )?;
    let options = fit(&d["definition"]);
    let profile = options["eligible"]
        .as_array()
        .ok_or(BAD)?
        .iter()
        .find(|v| v["id"] == a["profile"])
        .ok_or(S::CONFLICT)?;
    let reason = field(a, "reason")?;
    if !text(reason, 350) || !discovery::permitted(reason) {
        return Err(BAD);
    }
    let mut record = json!({"schema":"factorium.architecture.v1","catalog":options["catalog"],"definition":a["definition"],"profile":profile,"rejected":options["rejected"],"reason":reason,"owner":s.app.policy.operator,"revision":d["revision"],"graph":profile["graph"],"risks":profile["risks"],"entities":d["definition"]["spec"]["entities"]});
    record["digest"] = json!(hash(record.to_string()));
    admission::reset(&mut d);
    d["architecture"] = record;
    book::save_definition(s.app, &mut s.tx, d).await
}
