//! A reviewed product graph is a planning record, never a dispatch grant.
use super::*;
use task_graph::{TRIAL_STAGES, trial_budget, trial_nodes};

fn eligible(r: &Value) -> bool {
    let d = &r["design"];
    d["state"] == "reviewed"
        && d["creator"]["digest"] == d["digest"]
        && d["engineering"]["digest"] == d["digest"]
        && d["engineering"]["approve"] == true
        && d["creator"]["actor"] != d["engineering"]["actor"]
        && architecture::current_sketch(r)
}

async fn graph(s: &mut Session<'_>, r: &Value, revision: i64, limits: &Value) -> Api<Value> {
    check(eligible(r))?;
    let seconds = limits["seconds"].as_u64().ok_or(BAD)?;
    let calls = limits["calls"].as_u64().ok_or(BAD)?;
    let mut input = limits.clone();
    let profile = input
        .as_object_mut()
        .ok_or(BAD)?
        .remove("profile")
        .unwrap_or_else(|| json!(build::RUNTIME));
    architecture::trial_runtime(r, &profile)?;
    if input != json!({"seconds":seconds,"calls":calls}) {
        return Err(BAD);
    }
    let routes = routing::trial_routes(s, r).await?;
    let ceiling = routing::ceiling(s.app);
    let per_call = routes
        .as_object()
        .ok_or(BAD)?
        .values()
        .filter_map(|v| v["maximum"].as_i64())
        .max()
        .ok_or(BAD)?;
    let budget = trial_budget(seconds, calls, per_call).ok_or(S::CONFLICT)?;
    check(budget["maximum"].as_i64().is_some_and(|v| v <= ceiling))?;
    let nodes = trial_nodes(&r["contract"]).ok_or(S::CONFLICT)?;
    let until = routes
        .as_object()
        .ok_or(BAD)?
        .values()
        .filter_map(|r| r["until"].as_u64())
        .fold(
            r["design"]["subject"]["until"].as_u64().ok_or(BAD)?,
            u64::min,
        );
    Ok(
        json!({"schema":"creator.trial.v2","version":revision,"run":r["run"],"product":r["product"],
        "generation":s.generation,"policy":s.app.pin,"limits":limits,"scope":r["contract"]["digest"],
        "design":r["design"]["digest"],"until":until,"routes":routes,"budget":budget,"nodes":nodes,
        "starter":hash(build::trial_shell(&profile)?.to_string()),"profile":profile,"recipe":build::trial_recipe(&profile),"image":build::shell_image(),"stages":TRIAL_STAGES,
        "ceiling":ceiling,"verification":verification::trial_policy(s.app)}),
    )
}

pub(in crate::pilot::products) async fn refresh(s: &mut Session<'_>, r: &mut Value) -> Api<()> {
    let w = &r["tasks"];
    if !w.is_object() {
        return Ok(());
    }
    let g = &w["graph"];
    if !eligible(r)
        || g["until"].as_u64().is_none_or(|t| t <= now())
        || g.get("verification").is_none()
        || g["verification"] != verification::trial_policy(s.app)
        || g["generation"] != s.generation
        || g["policy"] != s.app.pin
        || g["scope"] != r["contract"]["digest"]
        || g["design"] != r["design"]["digest"]
        || g["routes"] != routing::trial_routes(s, r).await?
        || g["starter"] != hash(build::trial_shell(&g["profile"])?.to_string())
        || (g["profile"].is_string() && g["recipe"] != build::trial_recipe(&g["profile"]))
        || g["image"] != build::shell_image()
        || g["stages"] != json!(TRIAL_STAGES)
        || g["nodes"] != trial_nodes(&r["contract"]).ok_or(BAD)?
        || w["digest"] != hash(g.to_string())
    {
        r["tasks"] = Value::Null;
        r["quote"] = Value::Null;
    }
    Ok(())
}

fn qualified(r: &Value) -> bool {
    r["origin"] != "simulated"
        && r["tasks"]["graph"]["routes"]
            .as_object()
            .is_some_and(|m| m.values().all(|v| v["model"].is_string()))
}

fn stage_input(r: &Value, stage: &str) -> Value {
    match stage {
        "interpretation" => json!([r["note"], r["summary"], r["answers"]]),
        "scope" => r["contract"].clone(),
        "feasibility" => r["assessment"].clone(),
        "design" => r["design"]["subject"].clone(),
        "planning" => r["tasks"]["graph"].clone(),
        _ => Value::Null,
    }
}

pub(in crate::pilot::products) fn request(
    r: &Value,
    stage: &str,
    role: &str,
    input: &Value,
    files: &Value,
) -> Value {
    let w = &r["tasks"];
    let route = &w["graph"]["routes"][role];
    json!({"schema":"product.turn.v2","origin":factorium_pilot::provider::trial::PRODUCT_ORIGIN,"plan":w["digest"],"role":role,"task":stage,
        "prompt":route["prompt"],"route":route,"input":hash(input.to_string()),"permitted_files":files,
        "parent":w["head"],"expires":w["graph"]["until"]})
}

// Shared receipt boundary for discovery, planning and source. Only consume
// independently signed results. The local worker never calls a provider.
pub(in crate::pilot::products) fn verify(
    app: &App,
    r: &Value,
    request: &Value,
    proof: &Value,
    output: &str,
) -> Api<i64> {
    let gate = app
        .policy
        .products
        .as_ref()
        .and_then(|p| p.trial_gate.as_ref())
        .ok_or(S::CONFLICT)?;
    let receipt = &proof["receipt"];
    let price = receipt["micros"].as_i64().ok_or(BAD)?;
    let effect = field(receipt, "effect")?;
    let route = &request["route"];
    let input = receipt["input_tokens"].as_u64().ok_or(BAD)?;
    let output_tokens = receipt["output_tokens"].as_u64().ok_or(BAD)?;
    let tariff = app
        .policy
        .tariffs
        .iter()
        .find(|t| route["model"] == t.model && route["provider"] == t.provider)
        .ok_or(S::CONFLICT)?;
    check(
        qualified(r)
            && uuid(effect)
            && !r["tasks"]["effects"]
                .as_array()
                .ok_or(BAD)?
                .contains(&json!(effect))
            && receipt["response"] == output
            && receipt["provider_id"]
                .as_str()
                .is_some_and(|id| id.len() <= 128 && !id.trim().is_empty())
            && input > 0
            && output_tokens > 0
            && tariff.charge(input, output_tokens).ok() == Some(price)
            && !r["tasks"]["messages"]
                .as_array()
                .ok_or(BAD)?
                .contains(&json!(hash(receipt["provider_id"].to_string())))
            && request["expires"].as_u64().is_some_and(|v| v > now())
            && (0..=route["maximum"].as_i64().ok_or(BAD)?).contains(&price)
            && route["until"].as_u64().is_some_and(|v| v > now())
            && gate.keys.verify(request, receipt, proof),
    )?;
    Ok(price)
}

pub(in crate::pilot::products) fn charge(r: &mut Value, proof: &Value, price: i64) -> Api<()> {
    let w = &mut r["tasks"];
    let cost = w["settled"]
        .as_i64()
        .ok_or(BAD)?
        .checked_add(price)
        .ok_or(BAD)?;
    check(
        cost <= w["graph"]["ceiling"].as_i64().ok_or(BAD)?
            && (w["effects"].as_array().ok_or(BAD)?.len() as u64)
                < w["graph"]["budget"]["required_calls"].as_u64().ok_or(BAD)?,
    )?;
    w["settled"] = json!(cost);
    w["effects"]
        .as_array_mut()
        .ok_or(BAD)?
        .push(proof["receipt"]["effect"].clone());
    w["messages"]
        .as_array_mut()
        .ok_or(BAD)?
        .push(json!(hash(proof["receipt"]["provider_id"].to_string())));
    r["usage"] = json!({"effects":w["effects"],"messages":w["messages"],"settled":cost});
    Ok(())
}

pub(in crate::pilot::products) fn advance(r: &mut Value, stage: &str, record: Value) -> Api<()> {
    let w = &mut r["tasks"];
    let index = w["receipts"].as_array().ok_or(BAD)?.len();
    check(
        TRIAL_STAGES
            .get(index)
            .is_some_and(|(name, _)| *name == stage),
    )?;
    w["head"] = json!(hash(json!([w["head"], stage, record]).to_string()));
    w["receipts"]
        .as_array_mut()
        .ok_or(BAD)?
        .push(json!({"stage":stage,"record":record}));
    Ok(())
}

pub(in crate::pilot::products) async fn action(
    s: &mut Session<'_>,
    r: &mut Value,
    name: &str,
    payload: Value,
    key: &str,
) -> Api<()> {
    check(eligible(r) && r["paused"] == false && r["incident"].is_null())?;
    let seq = r["seq"].as_i64().ok_or(BAD)?;
    match name {
        "plan_work" => {
            let g = graph(s, r, seq + 1, &payload).await?;
            let digest = hash(g.to_string());
            let usage = &r["usage"];
            let settled = usage["settled"].as_i64().unwrap_or(0);
            let effects = usage["effects"].as_array().cloned().unwrap_or_default();
            let messages = usage["messages"].as_array().cloned().unwrap_or_default();
            check(
                (effects.len() as u64)
                    .checked_add(g["budget"]["required_calls"].as_u64().ok_or(BAD)?)
                    .ok_or(BAD)?
                    <= g["limits"]["calls"].as_u64().ok_or(BAD)?
                    && settled
                        .checked_add(g["budget"]["maximum"].as_i64().ok_or(BAD)?)
                        .is_some_and(|n| Some(n) <= g["ceiling"].as_i64()),
            )?;
            r["tasks"] = json!({"digest":digest,"graph":g,"state":"review","dispatch":false,
              "settled":settled,"held":0,"head":digest,"receipts":[],"pending":{},"versions":[],"effects":effects,"messages":messages,"worker":s.app.policy.products.as_ref().is_some_and(|p|p.agents.is_some())});
        }
        "review_work" => {
            let w = &r["tasks"];
            check(
                w["state"] == "review"
                    && payload == json!({"graph":w["graph"],"digest":w["digest"]}),
            )?;
            let g = graph(
                s,
                r,
                w["graph"]["version"].as_i64().ok_or(BAD)?,
                &w["graph"]["limits"],
            )
            .await?;
            check(
                w["graph"] == g
                    && g["until"].as_u64().is_some_and(|u| {
                        u > now()
                            + g["budget"]["required_seconds"]
                                .as_u64()
                                .unwrap_or(u64::MAX / 2)
                    }),
            )?;
            let p = &s.app.policy;
            if w["worker"] == true {
                sqlx::query("INSERT INTO trial_outbox(tenant,project,owner,product,run,effect,plan,seq) VALUES($1,$2,$3,$4,$5::uuid,$6::uuid,$7,$8)")
                    .bind(&p.tenant).bind(&p.project).bind(&p.operator).bind(field(r,"product")?).bind(field(r,"run")?).bind(key)
                    .bind(field(w,"digest")?).bind(seq+1).execute(&mut *s.tx).await.map_err(offline)?;
                r["tasks"]["state"] = json!("queued");
            } else {
                r["tasks"]["state"] = json!("blocked");
            }
            r["tasks"]["effect"] = json!(key);
        }
        "record_stage" => {
            check(
                qualified(r)
                    && r["tasks"]["state"] == "blocked"
                    && payload == json!({"proof":payload["proof"]}),
            )?;
            let index = r["tasks"]["receipts"].as_array().ok_or(BAD)?.len();
            let (stage, role) = *TRIAL_STAGES.get(index).ok_or(S::CONFLICT)?;
            let input = stage_input(r, stage);
            check(!input.is_null())?;
            let request = request(r, stage, role, &input, &json!([]));
            let proof = &payload["proof"];
            let cost = verify(s.app, r, &request, proof, &hash(input.to_string()))?;
            charge(r, proof, cost)?;
            advance(r, stage, proof.clone())?;
        }
        _ => return Err(BAD),
    }
    Ok(())
}

pub(in crate::pilot::products) fn local_quote(completed: u64, superseded: u64) -> Api<Value> {
    // Synthetic time and zero-cost rates are restricted to the rehearsal.
    let mut budget = task_graph::JourneyBudget {
        planned: 23,
        completed,
        extra: 0,
        extra_approved: false,
        repairs: 0,
        seconds_per_call: 30,
        tool_seconds: 360 + 300 + 240 + 120,
        token_max: 0,
        image_max: Some(0),
        settled: 0,
        held: 0,
        ceiling: 0,
    };
    let mut quote = budget.quote().ok_or(S::CONFLICT)?;
    budget.extra = superseded;
    budget.completed += superseded;
    // Never authorize a conditional call. Show the shortfall even when
    // the creator can still inspect an edited scope without any paid work.
    quote["blocked"] = json!(budget.quote().is_none());
    quote["calls"] = json!(budget.planned + superseded);
    quote["completed"] = json!(budget.completed);
    quote["seconds"] =
        json!((budget.planned + superseded) * budget.seconds_per_call + budget.tool_seconds);
    Ok(quote)
}

pub(in crate::pilot::products) fn local_inputs(contract: &Value, decision: &Value) -> Api<Value> {
    let mut inputs = json!({});
    for role in ["frontend", "backend", "integration"] {
        let files = &contract["owners"][role];
        check(files.is_array())?;
        inputs[role] = json!({"contract":contract["digest"],"approval":decision,"files":files,
           "after":if role=="integration"{vec!["backend","frontend"]}else{vec![]}});
    }
    Ok(inputs)
}
