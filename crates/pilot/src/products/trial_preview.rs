//! A disposable browser worker sends signed text observations only.
use super::*;

fn sample(r: &Value, key: &str, s: &str) -> bool {
    !s.chars().any(char::is_control)
        && (creator::safe(s.trim())
            || r["contract"]["examples"]
                .as_array()
                .is_some_and(|a| a.iter().any(|x| x[key] == s.trim())))
}

fn eligible(r: &Value) -> bool {
    let w = &r["tasks"];
    let v = &w["last_verified"];
    // Offline app leases have no product trial identity or evaluator.
    w["preview"]["profile"] != factorium_domain::profiles::LOCAL_WEB
        && w["state"] == "blocked"
        && w["recovery"]["state"] == "verified"
        && r["paused"] == false
        && r["incident"].is_null()
        && w["held"] == 0
        && w["restored"].is_null()
        && w["verdict"]["outcome"] == "pass"
        && v["tree"] == w["verdict"]["target"]["tree"]
        && w["versions"]
            .as_array()
            .and_then(|a| a.last())
            .is_some_and(|x| {
                x["inventory"]["digest"] == v["inventory"] && x["inventory"]["tree"] == v["tree"]
            })
        && (w["change"].is_null() || w["versions"].as_array().is_some_and(|v| v.len() == 2))
}

fn current(r: &Value, actor: &str, at: u64) -> bool {
    let w = &r["tasks"];
    let p = &w["preview"];
    p["until"].as_u64().is_some_and(|t| t > at && t <= at + 900)
        && p["actor"] == actor
        && p["product"] == r["product"]
        && p["run"] == r["run"]
        && p["base"] == w["accepted"]["digest"]
        && p["head"] == w["head"]
        && p["tree"] == w["last_verified"]["tree"]
        && p["inventory"] == w["last_verified"]["inventory"]
        && eligible(r)
}

pub(super) fn refresh(r: &mut Value, actor: &str) {
    if r["tasks"]["preview"].is_object() && !current(r, actor, now()) {
        r["tasks"]["preview"] = Value::Null;
    }
}

pub(super) fn action(app: &App, r: &mut Value, name: &str, payload: Value, key: &str) -> Api<()> {
    let actor = &app.policy.operator;
    let w = &r["tasks"];
    let v = &w["last_verified"];
    let p = &w["preview"];
    let e = verification::evaluator(app).ok_or(S::CONFLICT)?;
    check(eligible(r))?;
    if name == "open_preview" {
        check(
            w["accepted"]["tree"] != v["tree"]
                && p.is_null()
                && payload == json!({"tree":v["tree"]}),
        )?;
        let until = (now() + 900).min(w["graph"]["until"].as_u64().ok_or(BAD)?);
        let target = json!({"schema":"trial.preview.v2","actor":actor,"product":r["product"],"run":r["run"],
          "lease":key,"until":until,"tree":v["tree"],"inventory":v["inventory"],"distribution":v["distribution"],
          "base":w["accepted"]["digest"],"head":w["head"],"harness":e.harness,"revision":0,"inputs":[],"pending":false});
        r["tasks"]["preview"] = target;
        return Ok(());
    }
    check(current(r, actor, now()))?;
    match name {
        "close_preview" => {
            check(payload == json!({"lease":p["lease"]}))?;
            r["tasks"]["preview"] = Value::Null;
        }
        "try_input" => {
            check(
                p["pending"] == false
                    && payload == json!({"lease":p["lease"],"value":payload["value"]})
                    && payload["value"]
                        .as_str()
                        .is_some_and(|s| s.len() <= 256 && sample(r, "input", s)),
            )?;
            let inputs = &mut r["tasks"]["preview"]["inputs"];
            let list = inputs.as_array_mut().ok_or(BAD)?;
            check(list.len() < 8)?;
            list.push(payload["value"].clone());
            r["tasks"]["preview"]["pending"] = json!(true);
            r["tasks"]["preview"]["output"] = Value::Null;
        }
        "apply_frame" => {
            let report = &payload["report"];
            let out = &report["output"];
            check(
                p["pending"] == true
                    && payload.as_object().is_some_and(|x| x.len() == 2)
                    && report == &json!({"target":p,"checks":{"frame":"pass"},"output":out})
                    && out
                        .as_str()
                        .is_some_and(|s| s.len() <= 512 && sample(r, "expected", s)),
            )?;
            tasks::parallel::protected::trial_signatures(&e.key, report, &payload["signatures"])?;
            let revision = p["revision"].as_u64().ok_or(BAD)? + 1;
            let preview = &mut r["tasks"]["preview"];
            preview["revision"] = json!(revision);
            preview["output"] = out.clone();
            preview["pending"] = json!(false);
            preview["observation"] = json!(hash(payload.to_string()));
        }
        _ => return Err(BAD),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fence_expired_or_wrong_owner_even_after_pass() {
        let mut r = json!({"run":"r","product":"p","paused":false,"tasks":{"state":"blocked","held":0,"head":"h","verdict":{"outcome":"pass","target":{"tree":"x"}},"last_verified":{"tree":"x","inventory":"s"},"recovery":{"state":"verified"},"versions":[{"inventory":{"tree":"x","digest":"s"}}],"preview":{"tree":"x","inventory":"s","head":"h","run":"r","product":"p","actor":"owner","until":50}}});
        assert!(current(&r, "owner", 49));
        assert!(!current(&r, "owner", 50));
        assert!(!current(&r, "other", 49));
        r["product"] = json!("q");
        assert!(!current(&r, "owner", 49));
    }
}
