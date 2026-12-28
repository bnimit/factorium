use super::*;
use factorium_domain::product_design::{AcceptanceV1, InterfaceV1, SketchV1, WalkthroughV1};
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
    let subset:Vec<Value>=eligible.iter().map(|p|json!({"id":p["id"],"features":p["features"],"setup":p["setup"],"schema":p["schema"],"api":p["api"],"planning_only":p["planning_only"],"risks":p["risks"],"cost":p["cost"],"effort":p["effort"]})).collect();
    Ok(
        json!({"untrusted_note":d["goal"],"excluded":d["excluded"],"needs":d["definition"]["spec"]["needs"],"profiles":subset}),
    )
}
// Resolve the current reviewed reply inside the product transaction.
// The client can reference advice but cannot supply it or change catalog facts.
pub(super) async fn advice(
    s: &mut Session<'_>,
    d: &Value,
    task: &str,
    digest: &Value,
) -> Api<Value> {
    let result = s
        .book(json!({"op":"suggestion","task":task,"id":d["id"],"revision":d["revision"]}))
        .await?;
    check(
        digest.is_string()
            && result["digest"] == *digest
            && result["candidate"].is_object()
            && definition::safe_strings(&result["candidate"]),
    )?;
    Ok(result)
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
    if let Some(key) = a.get("proposal") {
        let reply = advice(s, &d, "lead", key).await?;
        check(reply["candidate"]["profile"] == profile["id"])?;
        record["advice"] = reply;
    }
    record["digest"] = json!(hash(record.to_string()));
    admission::reset(&mut d);
    d["architecture"] = record;
    book::save_definition(s.app, &mut s.tx, d).await
}

// Only the selected, inert components are carried into the design contract.
pub(super) fn propose(c: &mut Value, role: &str, raw: &str) -> Api<()> {
    let r = &c["release"];
    let proposal = match role {
        "design" => {
            let sketch: SketchV1 = serde_json::from_str(raw).map_err(|_| BAD)?;
            if !sketch.valid(r) {
                return Err(BAD);
            }
            json!(sketch)
        }
        "lead" => {
            let model: InterfaceV1 = serde_json::from_str(raw).map_err(|_| BAD)?;
            if !model.valid(r) {
                return Err(BAD);
            }
            json!(model)
        }
        "qa" => {
            let criteria: Vec<AcceptanceV1> = serde_json::from_str(raw).map_err(|_| BAD)?;
            let plan = WalkthroughV1 {
                sketch: serde_json::from_value(c["components"]["design"]["proposal"].clone())
                    .map_err(|_| BAD)?,
                model: serde_json::from_value(c["components"]["lead"]["proposal"].clone())
                    .map_err(|_| BAD)?,
                criteria,
            };
            if !plan.valid(r) {
                return Err(BAD);
            }
            json!(plan.criteria)
        }
        _ => return Err(BAD),
    };
    if !definition::safe_strings(&proposal) {
        return Err(BAD);
    }
    c["components"][role] = json!({"proposal":proposal,"origin":"simulated_model"});
    c["walkthrough"] = Value::Null;
    Ok(())
}

fn subject(
    app: &App,
    c: &Value,
    id: &Value,
    plan: &Value,
    revision: i64,
    until: u64,
) -> Api<Value> {
    build::shell()?;
    let r = &c["release"];
    let profile = c["fit"]["eligible"]
        .as_array()
        .and_then(|v| v.iter().find(|p| p["id"] == r["profile"]))
        .ok_or(S::CONFLICT)?;
    let policy = app.policy.products.as_ref().ok_or(BAD)?;
    check(
        profile["planning_only"].is_null()
            && matches!(r["profile"].as_str(), Some("compact" | "workspace")),
    )?;
    Ok(
        json!({"schema":"design.review.v1","product":id,"revision":revision,
        "release":r["subject"],"runtime":"browser-local-v1","profile":r["profile"],"catalog":r["catalog"],
        "starter":hash(include_bytes!("../../../../config/product-starters.json")),
        "harness":contract::harness(),"requirement":{"id":"R1","text":r["scope"]["requirement"]},
        "design":hash(plan.to_string()),"advice":hash(c["components"].to_string()),
        "cost_micros":{"min":0,"max":0},"generation":r["generation"],"policy":app.pin,"until":until,
        "owner":app.policy.operator,"reviewer":policy.engineering_lead,"evaluator":policy.design_evaluator}),
    )
}
pub(super) fn draft(s: &Session<'_>, d: &mut Value, plan: WalkthroughV1) -> Api<()> {
    definition::design_release(d, s.generation)?;
    let c = &d["creator"];
    if !plan.valid(&c["release"]) || !definition::safe_strings(&json!(plan)) {
        return Err(BAD);
    }
    let plan = json!(plan);
    let until = (now() + 3600).min(c["evidence"]["expires"].as_u64().unwrap_or(u64::MAX));
    let basis = subject(
        s.app,
        c,
        &d["id"],
        &plan,
        d["revision"].as_i64().ok_or(BAD)? + 1,
        until,
    )?;
    d["creator"]["walkthrough"] =
        json!({"state":"draft","plan":plan,"subject":basis,"digest":hash(basis.to_string())});
    Ok(())
}
pub(super) fn current(s: &Session<'_>, d: &Value) -> bool {
    let c = &d["creator"];
    let w = &c["walkthrough"];
    let sub = &w["subject"];
    let (Some(revision), Some(until)) = (sub["revision"].as_i64(), sub["until"].as_u64()) else {
        return false;
    };
    let delta = match w["state"].as_str() {
        Some("draft") => 0,
        Some("checking") => 1,
        Some("pending") => 2,
        Some("approved" | "declined") => 3,
        _ => return false,
    };
    until > now()
        && d["expired"] != true
        && serde_json::from_value::<WalkthroughV1>(w["plan"].clone())
            .is_ok_and(|plan| plan.valid(&c["release"]))
        && (d["revision"] == revision + delta
            || (w["state"] == "approved"
                && c["work"]["subject"]["review"] == w["review"]
                && c["work"]["at"] == d["revision"]
                && c["work"]["subject"]["revision"]
                    .as_i64()
                    .is_some_and(|v| v > revision + delta)))
        && definition::design_release(d, s.generation).is_ok()
        && subject(s.app, c, &d["id"], &w["plan"], revision, until)
            .is_ok_and(|v| v == *sub && w["digest"] == hash(v.to_string()))
        && (delta < 1 || w["chosen_by"] == s.app.policy.operator)
        && (delta < 2 || w["review"] == contract::review_digest(w))
        && (delta < 3 || w["reviewer"] == sub["reviewer"])
}
pub(super) fn choose(s: &Session<'_>, d: &mut Value, digest: &str, confirmed: bool) -> Api<()> {
    let p = s.app.policy.products.as_ref().ok_or(BAD)?;
    check(
        confirmed
            && p.design_evaluator.is_some()
            && p.engineering_lead.is_some()
            && p.trial_build_cap_micros == Some(0)
            && current(s, d),
    )?;
    let w = &mut d["creator"]["walkthrough"];
    check(w["state"] == "draft" && w["digest"] == digest)?;
    w["state"] = json!("checking");
    w["chosen_by"] = json!(s.app.policy.operator);
    Ok(())
}

/// A manual feasibility opinion cannot approve a build. Only claims whose
/// source permits this purpose can support or contradict this opinion.
pub(super) fn trial_assessment(r: &Value, payload: Value) -> Api<Value> {
    let needs: Vec<String> = serde_json::from_value(payload["needs"].clone()).map_err(|_| BAD)?;
    if payload != json!({"needs":needs})
        || needs.iter().any(|s| {
            !matches!(
                s.as_str(),
                "native" | "microphone" | "device" | "sync" | "inference" | "service"
            )
        })
        || needs
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            != needs.len()
    {
        return Err(BAD);
    }
    let study = &r["research"];
    let claims: Vec<_> = study["claims"]
        .as_array()
        .ok_or(BAD)?
        .iter()
        .filter(|v| v["purpose"] == "feasibility")
        .collect();
    let mut sources = std::collections::BTreeSet::new();
    for claim in &claims {
        check(claim["expires"].as_u64().is_some_and(|exp| exp > now()))?;
        sources.insert(field(claim, "source_id")?);
    }
    let state = if r["planning_only"] == true || !needs.is_empty() {
        "planning_only"
    } else if claims.iter().any(|v| v["position"] == "contrary") {
        "conflict"
    } else if claims.is_empty() {
        "unverified"
    } else {
        "candidate"
    };
    Ok(
        json!({"state":state,"needs":needs,"sources":sources,"basis":study["basis"],
        "origin":"manual","dispatch":false}),
    )
}

fn new_subject(r: &Value, layout: &str, seq: i64, until: u64) -> Option<Value> {
    factorium_domain::product_design::trial_sketch(&r["contract"], layout, seq, until)
}

pub(super) fn current_sketch(r: &Value) -> bool {
    let d = &r["design"];
    let subject = &d["subject"];
    let Some(until) = subject["until"].as_u64().filter(|t| *t > now()) else {
        return false;
    };
    let (Some(layout), Some(seq)) = (subject["layout"].as_str(), subject["seq"].as_i64()) else {
        return false;
    };
    d["digest"] == hash(subject.to_string())
        && new_subject(r, layout, seq, until).as_ref() == Some(subject)
}

pub(super) fn trial_design(
    r: &mut Value,
    action: &str,
    payload: Value,
    owner: &str,
    lead: Option<&str>,
) -> Api<()> {
    check(r["contract"]["confirmed"] == true && r["paused"] == false)?;
    match action {
        "draft_design" => {
            let layout = field(&payload, "layout")?;
            if !matches!(layout, "guided" | "overview")
                || payload != json!({"layout":layout,"digest":payload["digest"]})
            {
                return Err(BAD);
            }
            check(payload["digest"] == r["contract"]["digest"])?;
            let mut until = now() + 86400;
            for src in r["research"]["sources"].as_array().ok_or(BAD)? {
                until = until.min(src["expires"].as_u64().ok_or(BAD)?);
            }
            check(until > now())?;
            let subject = new_subject(r, layout, r["seq"].as_i64().ok_or(BAD)? + 1, until)
                .ok_or(S::CONFLICT)?;
            r["design"] = json!({"digest":hash(subject.to_string()),"state":"draft","subject":subject,"dispatch":false});
        }
        "approve_design" => {
            check(
                lead.is_some_and(|l| l != owner)
                    && current_sketch(r)
                    && r["design"]["state"] == "draft"
                    && payload == json!({"digest":r["design"]["digest"],"share":true}),
            )?;
            r["design"]["creator"] = json!({"digest":payload["digest"],"actor":owner,"at":now()});
            r["design"]["state"] = json!("pending");
        }
        "withdraw_design" => {
            check(payload == json!({}) && r["design"].is_object())?;
            r["design"] = Value::Null;
        }
        _ => return Err(BAD),
    }
    r["tasks"] = Value::Null;
    r["quote"] = Value::Null;
    Ok(())
}

pub(super) fn trial_runtime(r: &Value, profile: &Value) -> Api<()> {
    check(
        profile == build::RUNTIME
            || (profile == build::RECORDS
                && r["contract"]["data"]["storage"] == "local"
                && r["planning_only"] == false
                && r["needs"] == json!([])),
    )
}

/// This immutable subject is all the independent reviewer receives.
pub(super) fn local_design(r: &Value, reply: &Value) -> Api<Value> {
    let l = &r["local"];
    let spec = factorium_domain::product_design::DesignSpecV2::propose(
        &l["scope"],
        reply,
        l["feedback"].is_string(),
    )
    .ok_or(BAD)?;
    let subject = json!({"schema":"ux_spec.v2","spec":spec,"brief":l["scope"]["digest"],"settings":l["scope"]["setting"],
        "project":r["product"],"run":r["run"],"version":r["seq"].as_i64().ok_or(BAD)?+1,
        "objection":l["feasibility"],"excluded":l["scope"]["excluded"],"guidance":l["guidance"],
        "renderer":l["routes"]["renderer"],"parent":l["head"],"until":l["until"]});
    Ok(json!({"state":"draft","subject":subject,"digest":hash(subject.to_string())}))
}

pub(super) fn local_current(r: &Value) -> bool {
    let l = &r["local"];
    let design = &r["design"];
    let s = &design["subject"];
    l["phase"] == "review"
        && r["paused"] == false
        && design["state"] == "pending"
        && design["creator"]["digest"] == design["digest"]
        && design["digest"] == hash(s.to_string())
        && s["run"] == r["run"]
        && s["project"] == r["product"]
        && s["brief"] == l["scope"]["digest"]
        && s["until"].as_u64().is_some_and(|v| v > now())
        && l["stale"] != true
}

pub(super) fn local_contract(r: &Value, lead: &Value) -> Api<Value> {
    let l = &r["local"];
    let design = &r["design"];
    let scope = &l["scope"];
    let spec: factorium_domain::product_design::DesignSpecV2 =
        serde_json::from_value(design["subject"]["spec"].clone()).map_err(|_| BAD)?;
    check(
        spec.matches(scope)
            && design["engineering"]["approve"] == true
            && design["creator"]["actor"] != design["engineering"]["actor"]
            && design["creator"]["digest"] == design["digest"]
            && design["engineering"]["digest"] == design["digest"]
            && design["subject"]["brief"] == scope["digest"]
            && design["digest"] == hash(design["subject"].to_string()),
    )?;
    let paths = factorium_domain::task_graph::local_owners();
    let recipe =
        json!({"kind":l["kind"],"amount":l["amount"],"layout":design["subject"]["spec"]["layout"]});
    let bundle = factorium_pilot::provider::local_source::render(&recipe).map_err(|_| BAD)?;
    let mut contract = json!({"schema":"LocalProductV1","profile":factorium_domain::profiles::LOCAL_WEB,
        "project":r["product"],"run":r["run"],"revision":r["revision"],"parent":l["head"],
        "scope":scope,"scope_approval":l["g1"],"admission":l["admission"],"design":design["digest"],"approval":design["creator"],"engineering":design["engineering"],
        "routes":l["routes"],"until":l["until"],"quote":l["quote"],"owners":paths,"recipe":recipe,"starter":bundle["starter"],"catalog":bundle["catalog"],
        "api":{"operations":["GET","POST"],"path":lead["path"],"request":lead["request"],"response":lead["response"],
        "rule":lead["rule"],"error":lead["error"]},
        "storage":{"engine":"PostgreSQL 17","table":lead["entity"],"columns":lead["columns"],"constraint":lead["constraint"],
        "migration":"Apply the versioned migration to a copy in one transaction. Verify old rows and retain the prior snapshot for rollback."}});
    contract["digest"] = json!(hash(contract.to_string()));
    Ok(contract)
}
