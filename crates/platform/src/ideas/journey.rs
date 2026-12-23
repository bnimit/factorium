use super::*;
pub(super) async fn current(tx: &mut Tx, s: &Value, now: i64) -> Api<()> {
    let approver = s["g1"]["actor"].as_str().ok_or(Error::Conflict)?;
    if !sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT FROM memberships WHERE actor=$1 AND role='approver')",
    )
    .bind(approver)
    .fetch_one(&mut **tx)
    .await?
        || s["expires"].as_i64().unwrap_or(0) <= now
        || s["library"]
            != hash(factorium_experiment::ideas::library(
                s["case"].as_str().ok_or(Error::Conflict)?,
            ))
        || s["g1"]["run"] != s["run"]
        || s["g1"]["generation"] != s["generation"]
        || !matches!(s["g1"]["choice"].as_str(), Some("fund" | "experiment"))
    {
        return Err(Error::Conflict);
    }
    Ok(())
}
pub(super) fn start(mut s: Value, id: &str, version: i64, now: i64) -> Api<Value> {
    let revision = s["journey"]["revision"].as_i64().unwrap_or(0) + 1;
    if revision > 3 {
        return Err(Error::Conflict);
    }
    let label = if s["input"]["note"]
        .as_str()
        .unwrap_or_default()
        .to_lowercase()
        .contains("bill")
    {
        "Mark paid"
    } else {
        "Complete"
    };
    s["stage"] = json!("preview");
    s["definition"] = json!({"id":format!("definition-{id}-{version}"),"parent":s["run"],"g1":hash(s["g1"].to_string()),"cost":0,"at":now});
    s["journey"] = json!({"id":"UX1","revision":revision,"label":label,"states":{"AC1":["empty","added"],"AC2":["pending","error","retry","success","undo"]},"status":"Unvalidated",
 "script":"Invite only consenting intended users through an approved process. Give them two fictional records. Ask what remains outstanding after one change, then ask them to reverse it. Avoid hints.",
 "rule":"Record assistance, outstanding count and lost records. Revise if anyone misses a record, loses data or needs help. A successful task alone does not validate demand."});
    Ok(s)
}
fn advance(s: &mut Value) {
    s["stage"] = json!(if s["g1"]["choice"] == "fund" {
        "validated"
    } else {
        "investigate"
    });
}
pub(super) fn study(mut s: Value, b: &Command, now: i64) -> Api<Value> {
    let result = b.data["result"].as_str().ok_or(Error::Invalid)?;
    let note = b.data["observation"].as_str().ok_or(Error::Invalid)?;
    if s["expires"].as_i64().unwrap_or(0) <= now {
        return Err(Error::Conflict);
    }
    if b.data["consent"] != true
        || !matches!(result, "pass" | "fail")
        || note.trim().is_empty()
        || note.len() > 512
    {
        return Err(Error::Invalid);
    }
    let mut studies = s["studies"].as_array().cloned().unwrap_or_default();
    studies.push(json!({"revision":s["journey"]["revision"],"at":now,"observation":note,"result":result,"kind":"synthetic observation"}));
    s["studies"] = json!(studies);
    if result == "pass" {
        s["journey"]["status"] = json!("Simulated pass");
        advance(&mut s)
    } else {
        s["stage"] = json!("revise");
        s["journey"]["status"] = json!("Revise")
    }
    Ok(s)
}
pub(super) fn waive(mut s: Value, b: &Command, actor: &str, now: i64) -> Api<Value> {
    if s["g1"]["choice"] != "fund" || s["scope"] == "shared" || s["studies"].is_array() {
        return Err(Error::Conflict);
    }
    let risk = b.data["risk"]
        .as_str()
        .filter(|s| !s.trim().is_empty() && s.len() <= 512)
        .ok_or(Error::Invalid)?;
    let mut waiver = decision(&s, b, actor, now)?;
    waiver["risk"] = json!(risk);
    s["waiver"] = waiver;
    advance(&mut s);
    Ok(s)
}
