//! Offline planning shares the trial transaction, idempotency key and erasure
//! boundary. No state here can become a legacy task, grant or product effect.
use super::*;
use factorium_pilot::provider::product_turn::{ProductTurnV1, responses};

fn turn(r: &mut Value, actor: &str, stage: &str, variant: &str) -> Api<Value> {
    let l = &r["local"];
    let prior = l["turns"].as_array().ok_or(BAD)?;
    let ordinal = 1 + prior
        .iter()
        .filter(|t| t["subject"]["scope"]["actor"] == actor)
        .count() as u64;
    let input = json!([
        l["intent"],
        l["head"],
        l["guidance"],
        l["edit"],
        l["amount"],
        l["skipped"],
        l["g1"],
        l["admission"],
        l["feedback"],
        r["design"]["digest"],
        r["design"]["engineering"]
    ]);
    let request = ProductTurnV1 {
        project: field(r, "product")?.into(),
        run: field(r, "run")?.into(),
        revision: r["revision"].as_i64().ok_or(BAD)?,
        stage: stage.into(),
        actor: actor.into(),
        prompt: field(&l["routes"]["prompts"], actor)?.into(),
        input: hash(input.to_string()),
        parent: field(l, "head")?.into(),
        until: l["until"].as_u64().ok_or(BAD)?,
        ordinal,
    };
    let (output, receipt) = request
        .consume(field(l, "kind")?, variant, now())
        .map_err(|_| BAD)?;
    let head = hash(receipt.to_string());
    let local = &mut r["local"];
    local["turns"].as_array_mut().ok_or(BAD)?.push(receipt);
    local["head"] = json!(head);
    local["quote"] = trial_plan::local_quote(
        local["turns"].as_array().ok_or(BAD)?.len() as u64,
        local["superseded"].as_u64().ok_or(BAD)?,
    )?;
    Ok(output)
}

pub(super) async fn start(s: &mut Session<'_>, r: &mut Value, alternate: bool) -> Api<()> {
    check(admission::rehearsal(s.app))?;
    let note = field(r, "note")?.to_lowercase();
    let fixtures = responses().map_err(|_| BAD)?;
    // These are signed rehearsal subjects. An unknown clause may be a hard
    // requirement, so never pick a scenario from a partial keyword match.
    let normalized = note.trim().trim_end_matches(['.', '!', '?']);
    let kind = ["journal", "expense"]
        .into_iter()
        .find(|kind| {
            r["planning_only"] == false
                && fixtures[kind]["notes"].as_array().is_some_and(|notes| {
                    notes.iter().any(|v| {
                        v.as_str()
                            .is_some_and(|s| s.eq_ignore_ascii_case(normalized))
                    })
                })
        })
        .unwrap_or("unsupported");
    let unsupported = kind == "unsupported";
    let routes = routing::local_routes(s).await?;
    let owner = hash_value(&json!([
        s.app.policy.tenant,
        s.app.policy.project,
        s.app.policy.operator
    ]));
    let intent = hash(json!([owner, r["product"], r["run"], r["revision"], r["note"]]).to_string());
    let until = now() + 86400;
    let guidance =
        json!({"pack":fixtures["guidance"],"digest":hash(fixtures["guidance"].to_string())});
    r["origin"] = json!("simulated");
    r["questions"] = json!([]);
    r["local"] = json!({"kind":kind,"until":until,"routes":routes,"guidance":guidance,"turns":[],
        "owner":owner,"head":intent,"intent":intent,"phase":"clarify","superseded":0,"quote":trial_plan::local_quote(0,0)?});
    if unsupported {
        r["planning_only"] = json!(true);
        r["local"]["phase"] = json!("unsupported");
        r["local"]["reason"] = json!(if questions(&note).0 {
            "Device features need a separate feasibility study. Confirm offline recording, microphone permission, transcription, privacy and grouping. All requested features remain in the note."
        } else {
            "These examples cannot represent the full request. Keep the original note and use manual discovery."
        });
    } else {
        let reply = turn(
            r,
            "intake",
            "interpretation",
            if alternate && kind == "journal" {
                "alternate"
            } else {
                "standard"
            },
        )?;
        r["summary"] = reply["summary"].clone();
        r["local"]["intake"] = reply;
    }
    Ok(())
}

pub(super) async fn refresh(s: &mut Session<'_>, r: &mut Value) -> Api<()> {
    let fresh = admission::rehearsal(s.app)
        && r["local"]["until"].as_u64().is_some_and(|v| v > now())
        && r["local"]["routes"] == routing::local_routes(s).await?;
    if !fresh {
        r["local"] = json!({"phase":"stale","stale":true,"turns":[]});
        r["design"] = Value::Null;
    }
    Ok(())
}

fn decide(r: &Value, actor: &str, subject: &Value, reason: &str) -> Value {
    json!({"actor":actor,"subject":subject,"parent":r["local"]["head"],"at":now(),
        "reason":reason,"revision":r["seq"].as_u64().unwrap_or_default()+1})
}

fn require_digest(p: &Value, d: &Value) -> Api<()> {
    check(d.is_string() && p == &json!({"digest":d}))
}

pub(super) fn action(app: &App, r: &mut Value, name: &str, p: Value) -> Api<()> {
    let actor = &app.policy.operator;
    if matches!(name, "withdraw" | "delete") {
        return check(p == json!({}));
    }
    check(r["local"]["stale"] != true && admission::rehearsal(app))?;
    if matches!(name, "pause" | "resume") {
        check(p == json!({}) && r["paused"] == (name == "resume"))?;
        if name == "pause" && r["local"]["build"].is_object() {
            local_build::stop(&mut r["local"]["build"], "stopped")?;
        }
        r["paused"] = json!(name == "pause");
        return Ok(());
    }
    check(r["paused"] == false)?;
    let l = &r["local"];
    let phase = field(l, "phase")?.to_owned();
    match (phase.as_str(), name) {
        ("ready", "build_local" | "approve_correction") => {
            local_build::queue(app, r, &p, name == "approve_correction")?
        }
        ("ready", "request_tags" | "reopen_local") => {
            check(local_build::enabled(app) && l["accepted"]["version"].is_string())?;
            require_digest(&p, &l["accepted"]["version"])?;
            let payload = json!({"digest":l["contract"]["digest"]});
            let state = l["build"]["state"].as_str().ok_or(BAD)?;
            check(
                matches!(state, "failed" | "stopped" | "expired")
                    || (state == "preview"
                        && name == "request_tags"
                        && l["build"]["bound"] == true)
                    || (matches!(state, "blocked" | "repair") && name == "reopen_local"),
            )?;
            // A blocked draft cannot be promoted. A fresh build of the earlier
            // accepted files still goes through both independent gates.
            if matches!(state, "blocked" | "repair") {
                r["local"]["build"]["state"] = json!("stopped");
            }
            local_build::stop(&mut r["local"]["build"], "stopped")?;
            local_build::queue(app, r, &payload, false)?;
            tasks::iteration::local_branch(&mut r["local"], name)?;
        }
        ("ready", "accept_local" | "accept_tags" | "restore_local" | "export_local") => {
            check(local_build::enabled(app))?;
            let seq = r["seq"].as_i64().ok_or(BAD)? + 1;
            match name {
                "restore_local" => local_revision::swap(&mut r["local"], &p, seq)?,
                "export_local" => export::consent_local(&mut r["local"], &p)?,
                _ => local_revision::accept(&mut r["local"], &p, seq, name == "accept_tags")?,
            }
        }
        ("ready", "stop_local") => {
            require_digest(&p, &l["build"]["job"]["id"])?;
            local_build::stop(&mut r["local"]["build"], "stopped")?;
        }
        ("clarify", "answer") => {
            let skip = p == json!({"skip":true});
            let amount = if skip {
                l["intake"]["default"].as_u64().ok_or(BAD)?
            } else {
                check(p.as_object().is_some_and(|o| o.len() == 1))?;
                p["value"].as_u64().ok_or(BAD)?
            };
            r["local"]["amount"] = json!(amount);
            r["local"]["skipped"] = json!(skip);
            let market = turn(r, "market", "scope", "standard")?;
            let research = turn(r, "research", "scope", "standard")?;
            r["local"]["evidence"] = research::local_evidence(&market, &research)?;
            let feasibility = turn(r, "feasibility", "feasibility", "standard")?;
            r["local"]["feasibility"] = feasibility;
            let product = turn(r, "product", "scope", "standard")?;
            r["local"]["scope"] = contract::local_scope(&product, &r["local"])?;
            r["local"]["phase"] = json!("scope");
        }
        ("scope", "confirm_scope") => {
            check(l["quote"]["blocked"] == false)?;
            check(p == json!({"digest":l["scope"]["digest"],"accept_limits":true}))?;
            r["local"]["g1"] = decide(
                r,
                actor,
                &l["scope"]["digest"],
                "Confirmed examples, assumptions and exclusions",
            );
            r["local"]["phase"] = json!("admission");
        }
        ("admission", "admit_design") => {
            require_digest(&p, &l["scope"]["digest"])?;
            r["local"]["admission"] = decide(
                r,
                actor,
                &hash_value(&json!([l["g1"], l["guidance"], l["quote"]])),
                "Offline design only",
            );
            design(r)?;
        }
        ("design" | "review" | "declined", "refine") => {
            let feedback = field(&p, "feedback")?;
            check(
                p == json!({"feedback":feedback,"digest":r["design"]["digest"]})
                    && creator::safe(feedback)
                    && l["feedback"].is_null(),
            )?;
            r["local"]["feedback"] = json!(feedback);
            r["local"]["previous"] = r["design"]["subject"].clone();
            r["local"]["previous_review"] = r["design"]["engineering"].clone();
            for k in ["contract", "g2", "execution", "inputs"] {
                r["local"][k] = Value::Null;
            }
            design(r)?;
        }
        ("design", "approve_design") => {
            let d = &r["design"]["digest"];
            check(
                p == json!({"digest":d,"share":true,"tested":true})
                    && app
                        .policy
                        .products
                        .as_ref()
                        .and_then(|v| v.engineering_lead.as_ref())
                        .is_some_and(|v| v != actor),
            )?;
            r["design"]["creator"] = json!({"actor":actor,"at":now(),"digest":d,"reason":"Tried the task and recovery and approved sharing"});
            r["design"]["state"] = json!("pending");
            r["local"]["phase"] = json!("review");
        }
        ("design" | "review", "decline") => {
            require_digest(&p, &r["design"]["digest"])?;
            r["design"]["state"] = json!("declined");
            r["local"]["phase"] = json!("declined");
        }
        ("architecture", "confirm_plan") => {
            require_digest(&p, &l["contract"]["digest"])?;
            r["local"]["g2"] = decide(
                r,
                actor,
                &l["contract"]["digest"],
                "Approved engineering contract",
            );
            r["local"]["phase"] = json!("approved");
        }
        ("approved", "authorize_handoff") => {
            require_digest(&p, &l["contract"]["digest"])?;
            let decision = decide(r, actor, &hash_value(&l["g2"]), "Offline handoff only");
            let inputs = trial_plan::local_inputs(&l["contract"], &decision)?;
            r["local"]["inputs"] = inputs;
            r["local"]["execution"] = decision;
            r["local"]["phase"] = json!("ready");
        }
        (_, "revise") if !matches!(phase.as_str(), "unsupported" | "clarify") => {
            check(l["accepted"].is_null() && p == json!({}) && l["quote"]["blocked"] == false)?;
            let old = l.clone();
            // Retain the signed intake. Earlier answers and approvals stay in the sealed revision log.
            let mut reset = json!({});
            for k in [
                "repairs", "owner", "kind", "until", "routes", "guidance", "intent", "intake",
            ] {
                reset[k] = old[k].clone();
            }
            reset["head"] = hash_value(&old["turns"][0]);
            reset["edit"] = hash_value(&json!([old["head"], r["seq"], "revise"]));
            reset["turns"] = json!([old["turns"][0]]);
            let superseded = old["superseded"].as_u64().ok_or(BAD)?
                + old["turns"].as_array().ok_or(BAD)?.len() as u64
                - 1;
            reset["superseded"] = json!(superseded);
            reset["quote"] = trial_plan::local_quote(1, superseded)?;
            reset["phase"] = json!("clarify");
            r["local"] = reset;
            r["design"] = Value::Null;
        }
        _ => return Err(S::CONFLICT),
    }
    Ok(())
}

fn hash_value(value: &Value) -> Value {
    json!(hash(value.to_string()))
}

fn design(r: &mut Value) -> Api<()> {
    let reply = turn(r, "design", "design", "standard")?;
    r["design"] = architecture::local_design(r, &reply)?;
    r["local"]["phase"] = json!("design");
    Ok(())
}

pub(super) fn reviewed(r: &mut Value, approved: bool) -> Api<()> {
    if approved {
        let lead = turn(r, "lead", "planning", "standard")?;
        let contract = architecture::local_contract(r, &lead)?;
        r["local"]["contract"] = contract;
        r["local"]["phase"] = json!("architecture");
    } else {
        r["local"]["phase"] = json!("declined");
    }
    Ok(())
}
