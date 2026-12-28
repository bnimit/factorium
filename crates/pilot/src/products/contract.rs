//! Separate evaluator and engineering decisions. Only commitments and control
//! outcomes cross the evaluator boundary. No generated application runs here.
use super::*;
use axum::extract::State;
use axum::routing::post;

pub(super) fn routes() -> Router<Arc<App>> {
    Router::new()
        .route("/v1/products/design-evaluation", post(evaluate))
        .route("/v1/products/design-review", post(review))
        .layer(axum::extract::DefaultBodyLimit::max(4096))
}
pub(super) fn harness() -> String {
    #[cfg(debug_assertions)]
    {
        hash(
            [
                include_bytes!("../../../../apps/console/design-controls.mjs").as_slice(),
                include_bytes!("../../../../tools/design_evaluator.py").as_slice(),
                include_bytes!("../../../../apps/console/package-lock.json").as_slice(),
            ]
            .concat(),
        )
    }
    #[cfg(not(debug_assertions))]
    {
        String::new()
    }
}
pub(super) fn review_digest(w: &Value) -> String {
    hash(json!(["engineering.v1", w["digest"], w["chosen_by"], w["controls"]]).to_string())
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Controls {
    subject: String,
    starter: String,
    harness: String,
    cases: [String; 3],
    blank: String,
    mutant: String,
    reference: String,
}
#[derive(Deserialize, Serialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Command {
    Next {},
    Commit {
        id: String,
        expected_revision: i64,
        command_id: String,
        controls: Controls,
    },
    Decide {
        id: String,
        expected_revision: i64,
        command_id: String,
        review: String,
        approve: bool,
        reason: String,
    },
}
pub(super) fn review_item(d: &Value) -> Value {
    let c = &d["creator"];
    let w = &c["walkthrough"];
    json!({"id":d["id"],"revision":d["revision"],"until":w["subject"]["until"],
        "walkthrough":w,"scope":c["release"]["scope"],"exclusions":c["intent"]["exclusions"],
        "uncertainties":c["intent"]["uncertainties"]})
}
async fn evaluate(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Json(a): Json<Command>,
) -> Api<Json<Value>> {
    handle(&app, &h, a, true).await
}
async fn review(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Json(a): Json<Command>,
) -> Api<Json<Value>> {
    handle(&app, &h, a, false).await
}
async fn handle(app: &App, h: &HeaderMap, a: Command, evaluator: bool) -> Api<Json<Value>> {
    if !creator::enabled(app) {
        return Err(S::NOT_FOUND);
    }
    let mut s = Session::authenticate(
        app,
        h,
        if evaluator {
            Access::DesignEvaluator
        } else {
            Access::DesignLead
        },
    )
    .await?;
    let actor = app.assertion(h)?.sub;
    let state = if evaluator { "checking" } else { "pending" };
    if matches!(a, Command::Next {}) {
        let mut items = vec![];
        for row in s.book(json!({"op":"index"})).await?.as_array().ok_or(BAD)? {
            let d = s.snapshot(field(row, "id")?).await?;
            let c = &d["creator"];
            let w = &c["walkthrough"];
            if w["state"] != state || !architecture::current(&s, &d) {
                continue;
            }
            let mut item = json!({"id":d["id"],"revision":d["revision"],"digest":w["digest"],"until":w["subject"]["until"]});
            if evaluator {
                item["starter"] = w["subject"]["starter"].clone();
                item["harness"] = w["subject"]["harness"].clone();
                item["format"] = w["plan"]["model"]["format"].clone();
                item["profile"] = w["subject"]["profile"].clone();
                let test = &w["plan"]["criteria"][0];
                item["examples"] = json!([test["input"], test["boundary"], test["negative"]]);
            } else {
                item = review_item(&d);
            }
            items.push(item);
        }
        let valid_for = s.until.saturating_sub(now());
        return s.finish(json!({"items":items,"valid_for":valid_for})).await;
    }
    let fp = hash(json!(["design.v1", actor, a]).to_string());
    let (id, version, key) = match &a {
        Command::Commit {
            id,
            expected_revision,
            command_id,
            ..
        } if evaluator => (id, *expected_revision, command_id),
        Command::Decide {
            id,
            expected_revision,
            command_id,
            ..
        } if !evaluator => (id, *expected_revision, command_id),
        _ => return Err(S::FORBIDDEN),
    };
    if !uuid(key) {
        return Err(BAD);
    }
    let mut d = s.snapshot(id).await?;
    let old: Option<(String, i32)> = sqlx::query_as(
        "SELECT fingerprint,revision FROM product_commands WHERE command_id=$1::uuid",
    )
    .bind(key)
    .fetch_optional(&mut *s.tx)
    .await
    .map_err(offline)?;
    if let Some((prior, revision)) = old {
        check(prior == fp)?;
        return s.finish(json!({"id":id,"revision":revision})).await;
    }
    check(d["revision"] == version && version < 100 && architecture::current(&s, &d))?;
    let w = &mut d["creator"]["walkthrough"];
    check(w["state"] == state)?;
    let event = match &a {
        Command::Commit { controls, .. } => {
            check(
                w["digest"] == controls.subject
                    && w["subject"]["starter"] == controls.starter
                    && w["subject"]["harness"] == controls.harness
                    && controls.blank == "missing_form"
                    && controls.mutant == "lost_on_reload"
                    && controls.reference == "passed"
                    && controls.cases.iter().all(|v| candidate::digest(v))
                    && controls
                        .cases
                        .iter()
                        .collect::<std::collections::BTreeSet<_>>()
                        .len()
                        == 3,
            )?;
            w["controls"] = json!(controls);
            w["review"] = json!(review_digest(w));
            w["state"] = json!("pending");
            "design.controls"
        }
        Command::Decide {
            review,
            approve,
            reason,
            ..
        } => {
            check(w["review"] == *review && creator::safe(reason))?;
            w["reviewer"] = json!(actor);
            w["reason"] = json!(reason);
            w["state"] = json!(if *approve { "approved" } else { "declined" });
            if *approve {
                "design.granted"
            } else {
                "design.declined"
            }
        }
        _ => return Err(BAD),
    };
    w["updated"] = json!(now());
    let saved = book::save_definition(app, &mut s.tx, d).await?;
    let revision = saved["revision"].as_i64().ok_or(BAD)?;
    sqlx::query("INSERT INTO product_commands(tenant,project,owner,command_id,fingerprint,product,revision,action) VALUES($1,$2,$3,$4::uuid,$5,$6,$7,$8)")
        .bind(&app.policy.tenant)
        .bind(&app.policy.project)
        .bind(&app.policy.operator)
        .bind(key)
        .bind(&fp)
        .bind(id)
        .bind(revision)
        .bind(event)
        .execute(&mut *s.tx)
        .await
        .map_err(offline)?;
    audit(&mut s.tx, &actor, event, &fp).await?;
    s.finish(json!({"id":id,"revision":revision})).await
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Example {
    goal: String,
    operation: String,
    unit: String,
    input: String,
    expected: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Scope {
    terms: Value,
    examples: Vec<Example>,
    storage: String,
    risk: String,
    smaller: String,
}

fn number(value: &str) -> Option<u32> {
    let n = value.parse::<u32>().ok()?;
    (n <= 1_000_000_000 && n.to_string() == value).then_some(n)
}

// A small executable specification language. No user expressions or code.
fn outcome(op: &str, input: &str) -> Option<String> {
    match op {
        "save" if input.trim() == input && !input.is_empty() => Some(input.to_owned()),
        "sum" => {
            let mut total = 0u32;
            for item in input.split(',') {
                total = total.checked_add(number(item)?)?;
            }
            Some(total.to_string())
        }
        "split" => {
            let (amount, mask) = input.split_once(':')?;
            let amount = number(amount)?;
            if mask.is_empty() || mask.len() > 32 || !mask.bytes().all(|v| matches!(v, b'0' | b'1'))
            {
                return None;
            }
            let count = mask.matches('1').count() as u32;
            if count == 0 {
                return Some("reject".to_owned());
            }
            let mut extra = amount % count;
            Some(
                mask.bytes()
                    .map(|bit| {
                        if bit == b'0' {
                            return "0".to_owned();
                        }
                        let share = amount / count + u32::from(extra > 0);
                        extra = extra.saturating_sub(1);
                        share.to_string()
                    })
                    .collect::<Vec<_>>()
                    .join(","),
            )
        }
        _ => None,
    }
}

pub(super) fn project_scope(r: &mut Value) {
    if r["state"] == "confirmed" {
        r["terms"] = definition::trial_terms(r);
    }
    if r["contract"].is_object()
        && (r["assessment"].is_null()
            || r["contract"]["basis"] != r["research"]["basis"]
            || r["contract"]["terms"] != r["terms"])
    {
        invalidate_scope(r);
    }
}
pub(super) fn invalidate_scope(r: &mut Value) {
    for key in ["contract", "design", "tasks", "quote"] {
        r[key] = Value::Null;
    }
}

pub(super) fn trial_scope(r: &mut Value, action: &str, payload: Value) -> Api<()> {
    check(r["state"] == "confirmed" && r["paused"] == false && r["assessment"].is_object())?;
    if action == "confirm_scope" {
        let c = &mut r["contract"];
        check(
            c["confirmed"] == false
                && payload == json!({"digest":c["digest"],"accept_limits":true}),
        )?;
        c["confirmed"] = json!(true);
        return Ok(());
    }
    let draft: Scope = serde_json::from_value(payload).map_err(|_| BAD)?;
    check(draft.terms == r["terms"])?;
    let goals = draft.terms["goals"].as_array().ok_or(BAD)?;
    if goals.is_empty()
        || draft.examples.len() > 24
        || !matches!(draft.storage.as_str(), "session" | "local")
        || !creator::safe(&draft.risk)
        || !creator::safe(&draft.smaller)
        || draft.smaller == r["summary"]
    {
        return Err(BAD);
    }
    let mut examples = Vec::new();
    let mut stories = Vec::new();
    for g in goals {
        let goal = field(g, "id")?;
        let title = field(g, "text")?;
        let mut rows = draft.examples.iter().filter(|x| x.goal == goal).peekable();
        let first = *rows.peek().ok_or(BAD)?;
        if g["operation"] != first.operation || g["unit"] != first.unit {
            return Err(BAD);
        }
        let story = format!("story-{goal}");
        stories.push(json!({"id":story,"goal":goal,"text":title,"operation":first.operation,"unit":first.unit}));
        for row in rows {
            if row.operation != first.operation
                || row.unit != first.unit
                || !text(&row.input, 120)
                || !(if row.operation == "save" {
                    discovery::permitted(&row.input)
                } else {
                    row.input.split([',', ':']).all(discovery::permitted)
                })
                || outcome(&row.operation, &row.input).as_deref() != Some(&row.expected)
            {
                return Err(BAD);
            }
            let id = format!(
                "check-{}",
                &hash(json!([goal, row.operation, row.unit, row.input]).to_string())[..16]
            );
            if examples.iter().any(|v: &Value| v["id"] == id) {
                return Err(BAD);
            }
            let mut example = json!(row);
            example["id"] = json!(id);
            example["story"] = json!(story);
            examples.push(example);
        }
    }
    if examples.len() != draft.examples.len() {
        return Err(BAD);
    }
    let version = r["scope_version"].as_u64().unwrap_or_default() + 1;
    let mut c = json!({"schema":"scope.v1","version":version,"run":r["run"],"revision":r["revision"],
        "terms":draft.terms,"stories":stories,"examples":examples,"basis":r["research"]["basis"],
        "assessment":r["assessment"],"gap":r["research"]["gap"],"conflict":r["research"]["conflict"],
        "data":{"id":format!("data-{}",draft.storage),"storage":draft.storage},
        "risk":draft.risk,"smaller":draft.smaller,"origin":"manual","dispatch":false});
    c["digest"] = json!(hash(c.to_string()));
    c["confirmed"] = json!(false);
    invalidate_scope(r);
    r["scope_version"] = json!(version);
    r["contract"] = c;
    Ok(())
}

pub(super) fn local_scope(product: &Value, local: &Value) -> Api<Value> {
    let mut scope = product.clone();
    let goals = scope["goals"].as_array_mut().ok_or(BAD)?;
    let ids = match local["kind"].as_str() {
        Some("journal") => ["record", "history"],
        Some("expense") => ["items", "shares"],
        _ => return Err(BAD),
    };
    check(goals.len() == ids.len())?;
    for (g, id) in goals.iter_mut().zip(ids) {
        check(g["id"] == id && creator::safe(field(g, "check")?))?;
        g["acceptance"] = json!(format!("AC-{id}"));
    }
    let n = local["amount"].as_u64().ok_or(BAD)?;
    check(
        (local["intake"]["min"].as_u64().ok_or(BAD)?
            ..=local["intake"]["max"].as_u64().ok_or(BAD)?)
            .contains(&n),
    )?;
    let extra = if ids[0] == "record" {
        format!("Show {n} recent days.")
    } else {
        format!("Use {n} people.")
    };
    scope["goals"][1]["example"] =
        json!(format!("{} {extra}", field(&scope["goals"][1], "example")?));
    scope["setting"] =
        json!({"amount":n,"unit":local["intake"]["unit"],"skipped":local["skipped"]});
    scope["intent"] = local["intent"].clone();
    scope["evidence"] = local["evidence"].clone();
    scope["feasibility"] = local["feasibility"].clone();
    scope["digest"] = json!(hash(scope.to_string()));
    Ok(scope)
}

#[cfg(test)]
mod scenario_tests {
    use super::*;
    #[test]
    fn integer_examples_are_bounded_and_deterministic() {
        assert_eq!(outcome("split", "1001:101").as_deref(), Some("501,0,500"));
        assert_eq!(outcome("split", "1001:000").as_deref(), Some("reject"));
        assert_eq!(outcome("sum", "2,3").as_deref(), Some("5"));
        assert!(outcome("sum", "1.5,3").is_none());
        assert!(outcome("split", "1:12").is_none());
        assert!(outcome("sum", &["1000000000"; 5].join(",")).is_none());
    }
}
