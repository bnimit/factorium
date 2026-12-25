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
