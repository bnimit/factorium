//! Offline job leases are scoped to the current sealed creator revision.
//! The builder receives only a bounded recipe and digests, never note text.
use super::*;
use tasks::parallel;

pub(super) fn enabled(app: &App) -> bool {
    admission::rehearsal(app)
        && app.policy.products.as_ref().is_some_and(|p| {
            p.generation && p.build_broker.is_some() && p.trial_build_cap_micros == Some(0)
        })
}
fn event(b: &mut Value, stage: &str) -> Api<()> {
    // Expiry is projected on reads. Its timestamp must not change the
    // subject digest between loading a revision and submitting a rebuild.
    let at = if stage == "expired" {
        b["until"].as_u64().ok_or(BAD)?
    } else {
        now()
    };
    b["history"]
        .as_array_mut()
        .ok_or(BAD)?
        .push(json!({"at":at,"stage":stage}));
    Ok(())
}
pub(super) fn stop(b: &mut Value, reason: &str) -> Api<()> {
    if matches!(
        b["state"].as_str(),
        Some("queued" | "parallel" | "joining" | "preview")
    ) {
        b["state"] = json!(reason);
        b["url"] = Value::Null;
        event(b, reason)?;
    }
    Ok(())
}
pub(super) fn expire(b: &mut Value) -> Api<()> {
    if b["until"].as_u64().is_some_and(|v| v <= now()) {
        stop(b, "expired")?;
    }
    Ok(())
}
pub(super) fn queue(app: &App, r: &mut Value, p: &Value) -> Api<()> {
    // Reserve room for queue, claim, two lanes, publication and stop.
    let seq = r["seq"].as_i64().ok_or(BAD)?;
    check(seq <= 94)?;
    let l = &r["local"];
    let c = &l["contract"];
    check(
        enabled(app)
            && p == &json!({"digest":c["digest"]})
            && l["phase"] == "ready"
            && !matches!(
                l["build"]["state"].as_str(),
                Some("queued" | "parallel" | "joining" | "preview")
            )
            && l["g2"]["subject"] == c["digest"]
            && l["execution"]["subject"] == hash(l["g2"].to_string())
            && l["execution"]["actor"] == app.policy.operator
            && c["design"] == r["design"]["digest"]
            && c["approval"]["digest"] == c["design"]
            && c["engineering"]["digest"] == c["design"]
            && c["engineering"]["approve"] == true
            && c["routes"] == l["routes"]
            && c["project"] == r["product"]
            && c["run"] == r["run"]
            && c["revision"] == r["revision"]
            && l["inputs"] == trial_plan::local_inputs(c, &l["execution"])?,
    )?;
    let job = authoring::trial_source::local_job(c, seq + 1, &l["execution"])?;
    let until = l["until"].as_u64().ok_or(BAD)?.min(now() + 300);
    let history = l["build"]["history"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let mut b = json!({"job":job,"state":"queued","until":until,"lanes":{},"history":history});
    event(&mut b, "queued")?;
    r["local"]["build"] = b;
    Ok(())
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Report {
    action: String,
    command: String,
    #[serde(default)]
    product: String,
    #[serde(default)]
    run: String,
    #[serde(default)]
    id: String,
    #[serde(default)]
    role: String,
    #[serde(default)]
    evidence: Value,
}

pub(super) async fn worker(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    raw: Bytes,
) -> Api<Json<Value>> {
    headers(&app, &h, true)?;
    if !enabled(&app) {
        return Err(S::NOT_FOUND);
    }
    let mut s = Session::authenticate(&app, &h, Access::Builder).await?;
    let a: Report = serde_json::from_slice(&raw).map_err(|_| BAD)?;
    check(uuid(&a.command))?;
    let fp = hash(json!(["local.builder", a]).to_string());
    if a.action == "claim" {
        // A lost claim may expire but is never reassigned automatically.
        for row in s.book(json!({"op":"index"})).await?.as_array().ok_or(BAD)? {
            let d = s.snapshot(field(row, "id")?).await?;
            let mut r = load(&mut s, &d, None).await?;
            if d["expired"] == true
                || d["creator"]["phase"] == "paused"
                || r["paused"] != false
                || r["local"]["build"]["state"] != "queued"
            {
                continue;
            }
            let build = &mut r["local"]["build"];
            build["state"] = json!("parallel");
            event(build, "parallel")?;
            let job = build["job"].clone();
            let _receipt = append(s, r, &a.command, &fp, "local_worker").await?;
            return Ok(Json(job));
        }
        return s.finish(json!({})).await;
    }
    let d = s.snapshot(&a.product).await?;
    let mut r = load(&mut s, &d, Some(&a.run)).await?;
    check(
        d["expired"] != true
            && d["creator"]["phase"] != "paused"
            && r["paused"] == false
            && r["local"]["phase"] == "ready",
    )?;
    let deadline = r["local"]["until"].as_u64().ok_or(BAD)?;
    let b = &mut r["local"]["build"];
    check(
        b["job"]["id"] == a.id
            && matches!(
                b["state"].as_str(),
                Some("parallel" | "joining" | "preview")
            ),
    )?;
    match a.action.as_str() {
        "check" => return s.finish(json!({"active":true})).await,
        "lane" => {
            parallel::local_lane(b, &a.role, &a.evidence)?;
            event(b, &a.role)?;
            if b["lanes"].as_object().is_some_and(|v| v.len() == 2) {
                b["state"] = json!("joining");
                event(b, "joining")?;
            }
        }
        "publish" => {
            trial_versions::local_publish(b, &a.evidence, deadline)?;
            event(b, "preview")?;
        }
        "failed" => {
            check(matches!(
                a.role.as_str(),
                "backend" | "frontend" | "integration"
            ))?;
            b["owner"] = json!(a.role);
            stop(b, "failed")?;
        }
        _ => return Err(BAD),
    }
    append(s, r, &a.command, &fp, "local_worker").await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expired_preview_is_stable_and_revoked() {
        let stored = json!({"state":"preview","until":1,"url":"private","history":[]});
        let mut first = stored.clone();
        let mut next = stored;
        expire(&mut first).unwrap();
        expire(&mut first).unwrap();
        expire(&mut next).unwrap();
        assert_eq!(first, next);
        assert!(first["url"].is_null());
        assert_eq!(first["state"], "expired");
        assert_eq!(first["history"], json!([{"stage":"expired","at":1}]));
    }
}
