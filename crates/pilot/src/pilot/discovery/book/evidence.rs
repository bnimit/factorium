use super::*;
pub const ROLES: [&str; 3] = ["market", "research", "feasibility"];
#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Card {
    branch: String,
    kind: String,
    source: String,
    excerpt: String,
    expires: u64,
    allowed: bool,
}
pub fn current(doc: &Value) -> bool {
    doc["cards"].as_array().is_none_or(|v| {
        v.iter()
            .all(|x| x["expires"].as_u64().is_some_and(|t| t > now()) && x["allowed"] == true)
    })
}
pub fn cards(d: &mut Value, a: &Value) -> Api<()> {
    let cards: Vec<Card> = serde_json::from_value(a["cards"].clone()).map_err(|_| BAD)?;
    check(cards.len() <= 9)?;
    let mut unique = HashSet::new();
    let mut out = Vec::new();
    for card in cards {
        check(
            ROLES.contains(&card.branch.as_str())
                && matches!(
                    card.kind.as_str(),
                    "observation" | "report" | "workaround" | "price" | "measurement" | "opposing"
                )
                && card.allowed
                && card.expires > now()
                && card.expires <= now() + 2592000
                && safe(&card.source, 100)
                && safe(&card.excerpt, 600)
                && permitted(&card.source)
                && permitted(&card.excerpt)
                && unique.insert(card.excerpt.trim().to_lowercase()),
        )?;
        let mut v = json!(card);
        if let Some(prior) = d["cards"].as_array().and_then(|cs| {
            cs.iter()
                .find(|c| c["excerpt"] == v["excerpt"] && c["provenance"].is_object())
        }) {
            check(
                ["branch", "kind", "source", "expires", "allowed"]
                    .iter()
                    .all(|k| prior[*k] == v[*k]),
            )?;
            v["provenance"] = prior["provenance"].clone();
        }
        v["id"] = json!(hash(format!("{}:{}:{v}", d["id"], d["revision"]))[..16]);
        out.push(v)
    }
    d["cards"] = json!(out);
    d["reports"] = Value::Null;
    Ok(())
}
pub fn projection(d: &Value, a: &Value, task: &str) -> Api<Value> {
    check(d["confirmed"] == true && current(d) && ROLES.contains(&task) && a["text"] == d["goal"])?;
    let ids = a["refs"].as_array().ok_or(BAD)?;
    let mut cards = vec![];
    for id in ids {
        let card = d["cards"]
            .as_array()
            .and_then(|v| v.iter().find(|x| x["id"] == *id && x["branch"] == task))
            .ok_or(S::CONFLICT)?;
        check(!cards.iter().any(|v: &Value| v["id"] == *id))?;
        let mut projection = card.clone();
        projection.as_object_mut().ok_or(BAD)?.remove("provenance");
        cards.push(projection);
    }
    Ok(json!({"untrusted_note":a["text"],"branch":task,"exclusions":d["excluded"],"cards":cards}))
}
pub fn citation(cards: &Value, task: &str, r: &Value) -> bool {
    let (Some(id), Some(q)) = (r["reference"].as_str(), r["quote"].as_str()) else {
        return false;
    };
    if matches!(id, "" | "unknown") {
        return matches!(q, "" | "unknown");
    }
    !q.trim().is_empty()
        && cards.as_array().is_some_and(|v| {
            v.iter().any(|x| {
                x["branch"] == task
                    && x["id"] == id
                    && x["excerpt"].as_str().is_some_and(|s| s.contains(q))
            })
        })
}
pub fn join(d: &mut Value, a: &Value) -> Api<()> {
    let reports = &a["reports"];
    check(current(d) && reports.as_object().is_some_and(|v| v.len() == 3))?;
    let mut seen = HashSet::new();
    for k in ROLES {
        let r = &reports[k];
        check(
            r.as_object().is_some_and(|v| v.len() == 6)
                && ["claim", "opposition", "limitation", "method"]
                    .iter()
                    .all(|k| r[k].as_str().is_some_and(|s| safe(s, 450) && permitted(s)))
                && citation(&d["cards"], k, r)
                && seen.insert(field(r, "claim")?.trim().to_lowercase()),
        )?;
    }
    d["reports"] = reports.clone();
    Ok(())
}
