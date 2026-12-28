//! Declarative prototype and an approval ledger. No runner, forge or provider effects.
use super::*;
use factorium_domain::{catalog::CATALOG, product_design, profiles};
use ring::rand::{SecureRandom, SystemRandom};

pub(in crate::pilot) fn reset(d: &mut Value) {
    for k in ["design", "admission", "alternatives"] {
        d.as_object_mut().unwrap().remove(k);
    }
}

pub(in crate::pilot) fn supported(d: &Value) -> bool {
    let a = &d["architecture"];
    if !architecture::approved(d)
        || a["definition"] != d["definition"]["digest"]
        || !a["digest"].is_string()
    {
        return false;
    }
    let fit = profiles::fit(&d["definition"]);
    fit["catalog"] == a["catalog"]
        && fit["eligible"]
            .as_array()
            .is_some_and(|v| v.contains(&a["profile"]))
}

pub(in crate::pilot) fn suggestion(d: &Value, a: &Value) -> Api<Value> {
    check(supported(d))?;
    let instruction = field(a, "instruction")?;
    if !text(instruction, 350)
        || !discovery::permitted(instruction)
        || !definition::safe_strings(&d["design"]["options"])
    {
        return Err(BAD);
    }
    Ok(
        json!({"untrusted_note":d["goal"],"instruction":instruction,"current":d["design"]["options"],"profile":d["architecture"]["profile"]["id"],"requirements":d["definition"]["spec"]["items"].as_array().ok_or(BAD)?.iter().filter(|r|r["priority"]=="first").map(|r|&r["action"]).collect::<Vec<_>>() }),
    )
}

async fn revise(s: &mut Session<'_>, d: &mut Value, a: &Value) -> Api<()> {
    check(a["architecture"] == d["architecture"]["digest"])?;
    let mut versions = d["alternatives"].as_array().cloned().unwrap_or_default();
    let design = if let Some(digest) = a.get("restore") {
        check(a.as_object().is_some_and(|m| m.len() == 5))?;
        versions
            .iter()
            .find(|x| x["digest"] == *digest)
            .cloned()
            .ok_or(S::CONFLICT)?
    } else {
        let mut fields = a.clone();
        let proposal = fields.as_object_mut().ok_or(BAD)?.remove("proposal");
        let mut saved = product_design::compose(d, &fields).ok_or(BAD)?;
        if let Some(key) = proposal {
            let reply = architecture::advice(s, d, "design", &key).await?;
            check(
                ["layout", "palette", "title", "control"]
                    .iter()
                    .all(|k| saved["options"][*k] == reply["candidate"][*k]),
            )?;
            saved.as_object_mut().unwrap().remove("digest");
            saved["advice"] = reply;
            saved["digest"] = json!(hash(saved.to_string()));
        }
        saved
    };
    if !definition::safe_strings(&design["options"]) {
        return Err(BAD);
    }
    check(design != d["design"])?;
    if d["design"].is_object() {
        versions.insert(0, d["design"].clone())
    }
    versions.retain(|v| v["digest"] != design["digest"]);
    versions.truncate(5);
    d["alternatives"] = json!(versions);
    d["design"] = design;
    d["admission"] = Value::Null;
    Ok(())
}

fn proof(app: &App, digest: &str, actor: &str, action: &str) -> Api<Value> {
    let claim = json!([actor, action, digest]);
    Ok(json!(app.vault.seal("admission/v1", &claim.to_string())?))
}
fn authentic(app: &App, digest: &str, actor: &str, action: &str, proof: &Value) -> bool {
    serde_json::from_value(proof.clone())
        .ok()
        .and_then(|v| app.vault.open("admission/v1", &v).ok())
        .is_some_and(|v| {
            serde_json::from_str::<Value>(&v).ok() == Some(json!([actor, action, digest]))
        })
}

fn visible_checks(d: &Value) -> Value {
    let mut frozen = json!({"examples":d["definition"]["checks"],"suite":d["architecture"]["profile"]["checks"],"baseline":{"metric":d["definition"]["spec"]["metric"],"unit":d["definition"]["spec"]["unit"],"target":d["definition"]["spec"]["target"],"states":product_design::STATES,"widths":[320,1280]}});
    if d["definition"]["spec"]["record"].is_object() {
        frozen["verification"] = verdicts::plan();
    }
    if d["definition"]["spec"]["plan"].is_object() {
        frozen["graph"] = factorium_domain::task_graph::compile(
            d,
            &hash(include_bytes!("../../../../config/product-starters.json")),
            d["review"]["until"].as_u64().unwrap_or_default(),
        )
        .unwrap_or_default();
    }
    frozen
}

pub(super) fn preview(d: &Value) -> Value {
    let plan = visible_checks(d);
    let digest = hash(
        json!([
            d["id"],
            d["revision"],
            d["review"]["receipt"],
            d["definition"]["digest"],
            d["architecture"]["digest"],
            d["design"]["digest"],
            plan
        ])
        .to_string(),
    );
    json!({"plan":plan,"digest":digest})
}

// The application only sees a commitment to the randomized evaluation set.
fn checks(app: &App, d: &Value) -> Api<(Value, Value)> {
    let mut nonce = [0u8; 16];
    SystemRandom::new().fill(&mut nonce).map_err(offline)?;
    let mut probes = vec![];
    for id in d["design"]["options"]["order"].as_array().ok_or(BAD)? {
        let sample = |n| hash(json!([nonce, id, n]).to_string())[..16].to_string();
        let original = sample(0);
        let replacement = sample(1);
        for (scenario, expected) in [
            ("interrupt before commit then restart", &original),
            ("commit then retry the same request", &replacement),
            ("deny write before retry", &original),
        ] {
            probes.push(json!({"requirement":id,"scenario":scenario,"initial":original,
                "value":replacement,"request_id":sample(2),"expected_value":expected,"expected_count":1}));
        }
    }
    probes.sort_by_key(|p| hash(json!([nonce, p]).to_string()));
    let cases = json!({"definition":d["definition"]["digest"],"probes":probes});
    let mut frozen = visible_checks(d);
    frozen["held_out"] = json!(hash(cases.to_string()));
    Ok((
        frozen,
        json!(app.vault.seal("evaluation/v1", &cases.to_string())?),
    ))
}
fn subject(
    app: &App,
    d: &Value,
    generation: i64,
    revision: u64,
    until: u64,
    checks: &Value,
    limit: i64,
) -> Value {
    let p = &app.policy;
    let a = &d["architecture"];
    json!({
 "starter":build::pin(app,d),
 "schema":"factorium.admission.v1","tenant":p.tenant,"project":p.project,"product":d["id"],
 "revision":revision,"decision":d["review"]["receipt"],"scope":hash(d["scope"].to_string()),
 "definition":d["definition"]["digest"],"definition_approval":d["definition"]["approval"],
 "architecture":a["digest"],"profile":a["profile"]["id"],"catalog":a["catalog"],
 "design":d["design"]["digest"],"evaluator":"independent-local-v1","checks":hash(checks.to_string()),
 "roles":hash(CATALOG.to_string()),"creator":p.operator,"lead":p.products.as_ref().and_then(|v|v.engineering_lead.as_ref()),
 "toolchain":a["profile"]["toolchain"],"resources":a["profile"]["resources"],
 "permissions":{"external_writes":false,"network":false,"production":false,"credentials":false},
 "data":"fictional only","project_ceiling_micros":p.cap_micros,"project_limit_micros":limit,"run_cap_micros":0,
 "prices":hash(json!(p.tariffs).to_string()),"generation":generation,"policy":app.pin,"until":until})
}
async fn accept(s: &mut Session<'_>, d: &mut Value, a: &Value) -> Api<()> {
    let policy = s.app.policy.products.as_ref().ok_or(BAD)?;
    check(
        policy.engineering_lead.is_some()
            && d["architecture"]["profile"]["planning_only"].is_null()
            && definition::safe_strings(&d["design"]["options"])
            && policy.trial_build_cap_micros == Some(0)
            && a["cap_micros"] == 0
            && a["digest"].is_string()
            && a["digest"] == d["design"]["digest"]
            && d["admission"]["state"] != "pending"
            && d["admission"]["state"] != "granted",
    )?;
    if d["definition"]["spec"]["plan"].is_object() || a.get("qa").is_some() {
        check(a["qa"] == preview(d)["digest"])?;
    }
    let (plan, held) = checks(s.app, d)?;
    check(!d["definition"]["spec"]["plan"].is_object() || plan["graph"].is_object())?;
    let until = (now() + 3600).min(d["review"]["until"].as_u64().ok_or(BAD)?);
    let input = subject(
        s.app,
        d,
        s.generation,
        d["revision"].as_u64().ok_or(BAD)?,
        until,
        &plan,
        Settings::load(&mut s.tx).await?.cap(&s.app.policy),
    );
    let digest = hash(input.to_string());
    let creator = proof(s.app, &digest, &s.app.policy.operator, "accept")?;
    d["admission"] = json!({"state":"pending","digest":digest,"subject":input,"checks":plan,"sealed_cases":held,"creator_proof":creator,"accepted":now()});
    Ok(())
}
// Keep both the private evaluation and the server's approval receipts off the wire.
pub(in crate::pilot) fn redact(doc: &mut Value) {
    if let Some(rows) = doc.as_array_mut() {
        rows.iter_mut().for_each(redact);
    } else if let Some(r) = doc.get_mut("admission").and_then(Value::as_object_mut) {
        for key in ["sealed_cases", "engineering_proof", "creator_proof"] {
            r.remove(key);
        }
    }
}

fn decision_steps(record: &Value, verify: impl Fn(&str, &Value) -> bool) -> Option<u64> {
    if !verify("accept", record.get("creator_proof")?) {
        return None;
    }
    match record["state"].as_str()? {
        "pending" => Some(1),
        "granted" if verify("grant", record.get("engineering_proof")?) => Some(2),
        "declined" if verify("decline", record.get("engineering_proof")?) => Some(2),
        _ => None,
    }
}

fn current(app: &App, d: &Value, generation: i64) -> bool {
    let record = &d["admission"];
    let input = &record["subject"];
    let (Some(digest), Some(until), Some(rev), Some(limit), Some(lead)) = (
        record["digest"].as_str(),
        input["until"].as_u64(),
        input["revision"].as_u64(),
        input["project_limit_micros"].as_i64(),
        app.policy
            .products
            .as_ref()
            .and_then(|v| v.engineering_lead.as_deref()),
    ) else {
        return false;
    };
    let Some(step) = decision_steps(record, |action, proof| {
        let actor = if action == "accept" {
            &app.policy.operator
        } else {
            lead
        };
        authentic(app, digest, actor, action, proof)
    }) else {
        return false;
    };
    if until <= now()
        || !definition::safe_strings(&d["design"]["options"])
        || !supported(d)
        || d["revision"] != rev + step
    {
        return false;
    }
    let Ok(blob) = serde_json::from_value(record["sealed_cases"].clone()) else {
        return false;
    };
    let Ok(cases) = app.vault.open("evaluation/v1", &blob) else {
        return false;
    };
    (!d["definition"]["spec"]["plan"].is_object()
        || record["checks"]["graph"].is_object()
            && record["checks"]["graph"] == visible_checks(d)["graph"])
        && record["checks"]["held_out"] == hash(cases.as_bytes())
        && *input == subject(app, d, generation, rev, until, &record["checks"], limit)
        && hash(input.to_string()) == digest
}

pub(in crate::pilot) fn refresh(app: &App, d: &mut Value, generation: i64) {
    if d["admission"].is_object() && !current(app, d, generation) {
        d["admission"]["state"] = json!("parked");
    }
    if d["architecture"].is_object() && !supported(d) {
        d["architecture"] = Value::Null;
        d["design"] = Value::Null;
        d["alternatives"] = Value::Null;
    }
}

pub(super) async fn change(
    s: &mut Session<'_>,
    mut d: Value,
    a: &Value,
    actor: &str,
) -> Api<Value> {
    let op = field(a, "action")?;
    check(supported(&d) && d["revision"].as_u64().is_some_and(|v| v < 100))?;
    if op != "design" {
        check(a["consent"] == true)?;
        let count = if op == "accept_design" {
            6 + usize::from(a.get("qa").is_some())
        } else {
            7
        };
        if a.as_object().is_none_or(|m| m.len() != count) {
            return Err(BAD);
        }
    }
    match op {
        "design" => revise(s, &mut d, a).await?,
        "accept_design" => {
            check(d["revision"].as_u64().is_some_and(|r| r < 99))?;
            accept(s, &mut d, a).await?;
        }
        "grant" | "decline" => {
            check(
                d["admission"]["state"] == "pending"
                    && a["digest"] == d["admission"]["digest"]
                    && current(s.app, &d, s.generation),
            )?;
            let reason = field(a, "reason")?;
            if !text(reason, 350) || !discovery::permitted(reason) {
                return Err(BAD);
            }
            d["admission"]["engineering_proof"] = proof(s.app, field(a, "digest")?, actor, op)?;
            d["admission"]["state"] = json!(if op == "grant" { "granted" } else { "declined" });
            d["admission"]["reason"] = json!(reason);
            d["admission"]["decided"] = json!(now());
        }
        _ => return Err(BAD),
    }
    if op != "design" {
        audit(
            &mut s.tx,
            actor,
            &format!("admission.{op}"),
            field(&d["admission"], "digest")?,
        )
        .await?
    }
    book::save_definition(s.app, &mut s.tx, d).await
}

pub(super) async fn queue(State(app): State<Arc<App>>, h: HeaderMap) -> Api<Json<Value>> {
    let mut s = Session::start(&app, &h, true).await?;
    let mut items = vec![];
    let mut designs = vec![];
    for row in s.book(json!({"op":"index"})).await?.as_array().ok_or(BAD)? {
        let d = s.snapshot(field(row, "id")?).await?;
        if creator::enabled(&app)
            && d["creator"]["walkthrough"]["state"] == "pending"
            && architecture::current(&s, &d)
        {
            designs.push(contract::review_item(&d));
        }
        let r = &d["admission"];
        if r["state"] == "pending" {
            items.push(json!({"id":d["id"],"revision":d["revision"],"digest":r["digest"],"subject":r["subject"],"checks":r["checks"],"design":d["design"],"spec":d["definition"]["spec"],"architecture":d["architecture"]}));
        }
    }
    let valid_for = s.until.saturating_sub(now());
    s.finish(json!({"trial_review":app.policy.products.as_ref().is_some_and(|p|p.trials),"items":items,"designs":designs,"valid_for":valid_for,"simulation":cfg!(debug_assertions)}))
        .await
}

pub(super) fn rehearsal(app: &App) -> bool {
    creator::enabled(app)
        && app
            .policy
            .products
            .as_ref()
            .is_some_and(|p| p.trials && p.agents.as_ref().is_none_or(|a| !a.live))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn requires_both_approval_receipts_for_a_grant() {
        let verify = |action: &str, proof: &Value| proof == action;
        let mut r = json!({"state":"granted","engineering_proof":"grant"});
        assert_eq!(decision_steps(&r, verify), None);
        r["creator_proof"] = json!("accept");
        assert_eq!(decision_steps(&r, verify), Some(2));
        r["engineering_proof"] = json!("decline");
        assert_eq!(decision_steps(&r, verify), None);
        r.as_object_mut().unwrap().remove("engineering_proof");
        assert_eq!(decision_steps(&r, verify), None);
        r["state"] = json!("pending");
        assert_eq!(decision_steps(&r, verify), Some(1));
    }
}
