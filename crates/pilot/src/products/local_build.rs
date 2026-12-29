//! Offline job leases are scoped to the current sealed creator revision.
//! The builder receives only a bounded recipe and digests, never note text.
use super::*;
use tasks::parallel;
#[path = "local_quality.rs"]
mod quality;

pub(super) fn enabled(app: &App) -> bool {
    admission::rehearsal(app)
        && app.policy.products.as_ref().is_some_and(|p| {
            p.generation
                && p.build_broker.is_some()
                && p.evaluator.is_some()
                && p.design_evaluator.is_some()
                && p.trial_build_cap_micros == Some(0)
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
        Some("queued" | "parallel" | "joining" | "checking" | "reviewing" | "verified" | "preview")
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
pub(super) fn queue(app: &App, r: &mut Value, p: &Value, correcting: bool) -> Api<()> {
    // Reserve room through QA, independent critique, acceptance and stop.
    let seq = r["seq"].as_i64().ok_or(BAD)?;
    check(seq <= 90)?;
    let l = &r["local"];
    let c = &l["contract"];
    let old = &l["build"];
    let mut repairs = l["repairs"].as_array().cloned().unwrap_or_default();
    let (exercise, parent) = if correcting {
        let f = &old["finding"];
        check(
            old["state"] == "repair"
                && f["parent"] == old["job"]["id"]
                && p == &json!({"digest":f["digest"]})
                && repairs.len() < 2
                && f["evidence"] == old["qa_digest"]
                && old["job"]["contract"] == c["digest"],
        )?;
        repairs.push(f.clone());
        (Some(field(f, "next")?), f.clone())
    } else {
        let ex = p["exercise"].as_str();
        check(
            (ex.is_none() || repairs.len() < 2)
                && old["state"] != "repair"
                && old["state"] != "blocked"
                && (p == &json!({"digest":c["digest"]})
                    || (matches!(
                        ex,
                        Some("clip" | "focus" | "save" | "aggregate" | "pair" | "triple")
                    ) && p == &json!({"digest":c["digest"],"exercise":ex}))),
        )?;
        (ex, Value::Null)
    };
    check(
        enabled(app)
            && l["quote"]["blocked"] == false
            && l["phase"] == "ready"
            && !matches!(
                l["build"]["state"].as_str(),
                Some(
                    "queued"
                        | "parallel"
                        | "joining"
                        | "checking"
                        | "reviewing"
                        | "verified"
                        | "preview"
                )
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
    let job = authoring::trial_source::local_job(
        c,
        seq + 1,
        &l["execution"],
        exercise.filter(|s| !s.is_empty()),
        &r["design"]["subject"]["spec"],
        &parent,
    )?;
    if correcting {
        let mut expected = old["job"]["files"].clone();
        expected[field(&parent, "owner")?][field(&parent, "file")?] = parent["after"].clone();
        check(job["files"] == expected && job["interface"] == old["job"]["interface"])?;
    }
    let until = l["until"].as_u64().ok_or(BAD)?.min(now() + 300);
    let history = l["build"]["history"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let mut b = json!({"job":job,"repairs":repairs,"state":"queued","until":until,"lanes":{},"history":history});
    if correcting {
        event(&mut b, "correction")?;
    }
    event(&mut b, "queued")?;
    r["local"]["repairs"] = json!(repairs);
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
    let a: Report = serde_json::from_slice(&raw).map_err(|_| BAD)?;
    let (access, action) = match a.action.as_str() {
        "observe" => (Access::Evaluator, "local_qa"),
        "review" => (Access::DesignEvaluator, "local_critique"),
        _ => (Access::Builder, "local_worker"),
    };
    let mut s = Session::authenticate(&app, &h, access).await?;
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
                Some("parallel" | "joining" | "checking" | "reviewing" | "verified" | "preview")
            ),
    )?;
    check(b["lease"].as_u64().is_none_or(|v| v > now()))?;
    if a.action == "seed" {
        check(b["state"] == "verified")?;
        return s
            .finish(json!({"rows":local_revision::seed(&r["local"])?}))
            .await;
    }
    if a.action == "checkpoint" {
        let seq = r["seq"].as_i64().ok_or(BAD)? + 1;
        check(seq < 98)?;
        local_revision::checkpoint(&mut r["local"], &a.evidence, seq)?;
        let data = r["local"]["build"]["data"].clone();
        let _saved = append(s, r, &a.command, &fp, action).await?;
        return Ok(Json(json!({"data":data})));
    }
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
            trial_versions::local_publish(b, &a.evidence)?;
            event(b, "checking")?;
        }
        "observe" | "review" => {
            if a.action == "observe" {
                quality::observe(b, &a.evidence)?;
            } else {
                quality::review(b, &a.evidence)?;
            }
            let stage = field(b, "state")?.to_owned();
            event(b, &stage)?;
        }
        "release" => {
            let url = field(&a.evidence, "url")?;
            check(
                b["state"] == "verified"
                    && b["link_digest"] == hash(url)
                    && a.evidence
                        .as_object()
                        .is_some_and(|o| o.len() == 3 + usize::from(b["job"]["base"].is_string()))
                    && a.evidence["seal"] == b["seal"],
            )?;
            let service = &a.evidence["service"];
            check(
                service.as_object().is_some_and(|v| v.len() == 5)
                    && service["invalid"] == 422
                    && service["conflict"] == json!([200, 409])
                    && service["schema"]
                        == if b["job"]["recipe"]["tags"] == true {
                            2
                        } else {
                            1
                        }
                    && candidate::digest(field(service, "stored")?)
                    && candidate::digest(field(service, "api")?),
            )?;
            b["service"] = service.clone();
            local_revision::released(&mut r["local"], &a.evidence)?;
            let b = &mut r["local"]["build"];
            b["bound"] = json!(b["job"]["operation"] == "reopen_local");
            b["until"] = json!(deadline.min(b["lease"].as_u64().ok_or(BAD)?));
            b["state"] = json!("preview");
            b["url"] = json!(url);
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
    let b = &r["local"]["build"];
    let receipt = json!({"data":b["data"],"seal":b["seal"],"state":b["state"],"qa":b["qa_digest"]});
    let _saved = append(s, r, &a.command, &fp, action).await?;
    Ok(Json(receipt))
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
