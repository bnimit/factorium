use super::*;
pub(super) fn fresh(d: &Value, app: &App, generation: i64) -> bool {
    let r = &d["review"];
    r["policy"] == app.pin
        && r["generation"] == generation
        && evidence::current(d)
        && r["until"].as_u64().is_some_and(|t| t > now())
}
fn safe_field<'a>(a: &'a Value, k: &str) -> Api<&'a str> {
    field(a, k).and_then(|s| {
        if permitted(s) && safe(s, 350) {
            Ok(s)
        } else {
            Err(BAD)
        }
    })
}
pub async fn reviewer(app: &App, c: &mut PgConnection, a: &Value, generation: i64) -> Api<Value> {
    check(app.policy.operator != app.policy.reviewer)?;
    if a["op"] == "reviews" {
        let ids:Vec<String>=sqlx::query_scalar("SELECT DISTINCT id FROM discovery_versions WHERE owner=$1 AND content IS NOT NULL AND saved>now()-interval '30 days' ORDER BY id LIMIT 100").bind(&app.policy.operator).fetch_all(&mut *c).await.map_err(offline)?;
        let mut out = vec![];
        for id in ids {
            let d = read(app, c, &id).await?;
            if fresh(&d, app, generation) && d["review"]["decision"] == "pending" {
                out.push(json!({"id":id,"revision":d["revision"],"brief":d["brief"],"blockers":d["blockers"],"review":d["review"],"personal":d["scope"]["personal"],"critical":d["scope"]["critical"]}))
            }
        }
        return Ok(json!(out));
    }
    if a["op"] != "decide" {
        return Err(S::FORBIDDEN);
    }
    let id = field(a, "id")?;
    let mut d = read(app, c, id).await?;
    check(
        fresh(&d, app, generation)
            && d["revision"] == a["revision"]
            && d["review"]["decision"] == "pending"
            && d["review"]["digest"] == a["digest"],
    )?;
    let decision = field(a, "decision")?;
    let reason = safe_field(a, "reason")?;
    let challenge = safe_field(a, "challenge")?;
    let owner = safe_field(a, "owner")?;
    let mut trial = Value::Null;
    match decision {
        "keep" | "stop" | "investigate" => {}
        "experiment" => {
            check(d["scope"]["critical"] == false && a["rights"] == true)?;
            let end = a["end"].as_u64().ok_or(BAD)?;
            check(end > now() && end <= now() + 30 * 86400 && a["cap"] == 0)?;
            trial = json!({"uncertainty":safe_field(a,"uncertainty")?,"method":safe_field(a,"method")?,"data":"fictional only","cap":0,"end":end,"pass":safe_field(a,"pass")?,"stop":safe_field(a,"stop")?});
        }
        "fund" => check(
            d["blockers"] == json!([])
                && a["rights"] == true
                && a["supported"] == true
                && a["low_risk"] == true
                && a["costed"] == true,
        )?,
        _ => return Err(BAD),
    }
    let receipt = &mut d["review"];
    receipt["decision"] = json!(decision);
    receipt["reason"] = json!(reason);
    receipt["challenge"] = json!(challenge);
    receipt["owner"] = json!(owner);
    receipt["trial"] = trial;
    receipt["decided"] = json!(now());
    receipt["limits"] = json!("Planning only. No authority for spending, building or release.");
    let digest = hash(receipt.to_string());
    receipt["receipt"] = json!(digest);
    d["feedback"] = json!(challenge);
    save(app, c, d).await?;
    audit(
        c,
        &app.policy.reviewer,
        &format!("discovery.{decision}"),
        &digest,
    )
    .await?;
    Ok(json!({"receipt":digest}))
}
async fn package(c: &mut PgConnection, d: &Value) -> Api<Value> {
    let id = field(d, "id")?;
    let spend:Value=sqlx::query_scalar("SELECT jsonb_build_object('charged',coalesce(sum(charged),0),'held',coalesce(sum(maximum) FILTER(WHERE state IN ('sending','uncertain')),0)) FROM pilot_jobs WHERE kind='discovery' AND subject->>'book'=$1").bind(id).fetch_one(c).await.map_err(offline)?;
    let mut receipt = d["review"].clone();
    if let Some(m) = receipt.as_object_mut() {
        m.remove("policy");
        m.remove("generation");
    }
    let manifest=json!({"schema":"factorium.discovery.v1","revision":d["revision"],"origin":hash(id),"goal":d["goal"],"scope":d["scope"],"blockers":d["blockers"],"review":receipt,"micros":spend,"expires":d["expires"],"limitations":"Planning only. Import creates a new unreviewed draft."}).to_string();
    let markdown = format!(
        "# Discovery brief\n\nPlanning only. Check the accompanying decision and limitations.\n\n{}\n",
        field(d, "brief")?
            .lines()
            .map(|line| format!("    {line}"))
            .collect::<Vec<_>>()
            .join("\n")
    );
    let checksum = hash(format!("{manifest}\n{markdown}"));
    Ok(json!({"manifest":manifest,"markdown":markdown,"checksum":checksum}))
}
pub async fn operator(
    app: &App,
    c: &mut PgConnection,
    a: &Value,
    mut d: Value,
    generation: i64,
    on: bool,
) -> Api<Value> {
    let id = field(&d, "id")?.to_owned();
    check(d["brief"].is_string() && evidence::current(&d))?;
    let owner = &app.policy.operator;
    match field(a, "op")? {
        "share" => {
            scope::reopen(&mut d);
            check(on && a["consent"] == true && d["review"]["decision"] != "pending")?;
            let response = if d["feedback"].is_string() {
                safe_field(a, "response")?
            } else {
                ""
            };
            let digest = hash(format!(
                "{id}:{}:{}:{}:{}:{response}:{generation}",
                d["revision"], d["brief"], d["scope"], app.pin
            ));
            let until = d["cards"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|x| x["expires"].as_u64())
                .fold(now() + 172800, u64::min);
            d["review"] = json!({"policy":app.pin,"generation":generation,"digest":digest,"until":until,"decision":"pending","response":response,"prior":d["feedback"]});
            audit(c, owner, "discovery.shared", &digest).await?;
        }
        "revoke" => {
            scope::reopen(&mut d);
            let digest = field(&d["review"], "digest")?.to_owned();
            d["review"] = Value::Null;
            audit(c, owner, "discovery.revoked", &digest).await?;
        }
        "export" | "verify" => {
            check(d["review"].is_null() || on && fresh(&d, app, generation))?;
            let packet = package(c, &d).await?;
            if a["op"] == "verify" {
                check(a["checksum"] == packet["checksum"])?;
                return Ok(json!({"current":true}));
            }
            audit(c, owner, "discovery.export", field(&packet, "checksum")?).await?;
            return Ok(packet);
        }
        _ => return Err(BAD),
    }
    save(app, c, d).await
}
