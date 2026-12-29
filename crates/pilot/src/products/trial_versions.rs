//! Only the owner can advance the accepted snapshot, under the run's revision lock.
use super::*;

pub(super) fn begin(r: &mut Value, p: Value) -> Api<()> {
    let w = &r["tasks"];
    let a = &w["accepted"];
    let request = p["request"].as_str().unwrap_or_default();
    check(
        w["receipts"].as_array().is_some_and(|v| v.len() == 8)
            && r["contract"]["data"]["storage"] == "local"
            && w["change"].is_null()
            && w["preview"].is_null()
            && a["digest"].is_string()
            && a["tree"] == w["last_verified"]["tree"]
            && w["verdict"]["outcome"] == "pass"
            && w["held"] == 0
            && p == json!({"parent":a["tree"],"base":a["digest"],"request":request,
        "consent":true,"local_only":true,"example":p["example"],"expected":p["expected"]})
            && factorium_domain::product_design::label(request)
            && creator::safe(request)
            && ["example", "expected"].iter().all(|key| {
                p[*key]
                    .as_str()
                    .is_some_and(|v| creator::safe(v) && v.len() <= 100)
            }),
    )?;
    let mut change = p;
    let expected = change
        .as_object_mut()
        .ok_or(BAD)?
        .remove("expected")
        .ok_or(BAD)?;
    change["output"] = json!(hash(expected.as_str().ok_or(BAD)?));
    r["tasks"]["change"] = change;
    Ok(())
}

pub(super) fn action(r: &mut Value, name: &str, payload: Value) -> Api<()> {
    check(r["paused"] == false && r["incident"].is_null())?;
    let w = &mut r["tasks"];
    check(w["state"] == "blocked" && w["held"] == 0 && w["delivery"].is_null())?;
    let a = &w["accepted"];
    let p = &w["preview"];
    match name {
        "accept_version" => {
            check(
                p["pending"] == false
                    && p["observation"].is_string()
                    && p["until"].as_u64().is_some_and(|t| t > now())
                    && p["tree"] == w["last_verified"]["tree"]
                    && p["base"] == a["digest"]
                    && payload
                        == json!({"tree":p["tree"],"lease":p["lease"],"revision":p["revision"],"observation":p["observation"]}),
            )?;
            let changed = w["change"].is_object();
            if changed {
                check(
                    w["change"]["base"] == a["digest"]
                        && w["change"]["parent"] == a["tree"]
                        && p["inputs"].as_array().and_then(|a| a.last())
                            == Some(&w["change"]["example"])
                        && hash(field(p, "output")?) == w["change"]["output"]
                        && w["receipts"].as_array().is_some_and(|a| a.len() == 11),
                )?;
            } else {
                check(a.is_null() && w["receipts"].as_array().is_some_and(|a| a.len() == 8))?;
            }
            let mut accepted = json!({"schema":"trial.snapshot.v2","product":p["product"],"run":p["run"],"tree":p["tree"],
       "distribution":p["distribution"],"observation":p["observation"],"inputs":p["inputs"],"output":p["output"],
       "revision":if changed{2}else{1},"parent":p["base"]});
            accepted["digest"] = json!(hash(accepted.to_string()));
            if changed {
                let decision = json!({"snapshot":accepted["digest"],"tree":accepted["tree"]});
                w["previous"] = a.clone();
                tasks::trial_plan::advance(r, "acceptance", decision)?;
            }
            r["tasks"]["accepted"] = accepted;
            r["tasks"]["preview"] = Value::Null;
        }
        "backup_version" => {
            check(
                w["previous"].is_object()
                    && w["restored"].is_null()
                    && payload == json!({"snapshot":a["digest"]}),
            )?;
            w["backup"] = a.clone();
        }
        "restore_previous" => {
            check(
                w["previous"].is_object()
                    && w["restored"].is_null()
                    && w["backup"] == *a
                    && a["parent"] == w["previous"]["digest"]
                    && w["previous"]["tree"] == w["versions"][0]["inventory"]["tree"]
                    && payload
                        == json!({"backup":a["digest"],"revision":a["revision"],"accept_loss":true}),
            )?;
            let mut restored = w["previous"].clone();
            restored["revision"] = json!(a["revision"].as_u64().ok_or(BAD)? + 1);
            restored["parent"] = a["digest"].clone();
            restored.as_object_mut().ok_or(BAD)?.remove("digest");
            restored["digest"] = json!(hash(restored.to_string()));
            w["accepted"] = restored;
            w["restored"] = json!(true);
            w["preview"] = Value::Null;
        }
        _ => return Err(BAD),
    }
    Ok(())
}

pub(super) fn local_publish(b: &mut Value, e: &Value) -> Api<()> {
    let job = &b["job"];
    check(b["state"] == "joining")?;
    for role in ["frontend", "backend"] {
        check(b["lanes"][role] == tasks::parallel::local_receipt(job, role))?;
    }
    let url = field(e, "url")?;
    let (port, ticket) = url
        .strip_prefix("http://127.0.0.1:")
        .and_then(|v| v.split_once("/#"))
        .ok_or(BAD)?;
    let remaining = e["remaining"].as_u64().ok_or(BAD)?;
    check(
        port.parse::<u16>()
            .is_ok_and(|p| p > 1023 && port == p.to_string())
            && candidate::digest(ticket)
            && (1..=900).contains(&remaining)
            && candidate::digest(field(e, "binary")?)
            && candidate::digest(field(e, "assets")?)
            && e == &json!({
                "parent": job["id"], "interface": job["interface"],
                "files": job["files"]["integration"], "lanes": hash(b["lanes"].to_string()),
                "passed": true, "binary": e["binary"], "assets": e["assets"],
                "url": url, "remaining": remaining
            }),
    )?;
    if job["base"].is_string() {
        check(
            candidate::digest(field(job, "base")?)
                && candidate::digest(field(job, "parent")?)
                && matches!(
                    job["operation"].as_str(),
                    Some("request_tags" | "reopen_local")
                )
                && job["files"]["backend"]["server/migrations/002.sql"].is_string()
                    == (job["recipe"]["tags"] == true),
        )?;
    }
    let manifest = json!({
        "schema": "local.assembly.v1", "job": job, "lanes": b["lanes"],
        "integrated": e["files"], "binary": e["binary"], "assets": e["assets"], "passed": true
    });
    b["seal"] = json!(hash(manifest.to_string()));
    b["manifest"] = manifest;
    b["link_digest"] = json!(hash(url));
    b["lease"] = json!(now() + remaining);
    b["state"] = json!("checking");
    Ok(())
}
