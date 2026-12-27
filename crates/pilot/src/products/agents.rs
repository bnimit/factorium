//! Exact-request advisory turns. Model output never controls a worker or an approval.
use super::*;
use axum::extract::State;
use factorium_domain::agent::*;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lab: Option<tools::Lab>,
    pub worker: String,
    pub live: bool,
    pub run: i64,
    pub day: i64,
    pub evaluation: i64,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub models: BTreeMap<String, routing::Model>,
}

fn policy(app: &App) -> Api<&Policy> {
    app.policy
        .products
        .as_ref()
        .and_then(|p| p.agents.as_ref())
        .ok_or(S::NOT_FOUND)
}

pub(super) fn routes() -> Router<Arc<App>> {
    Router::new()
        .route(
            "/v1/products/{id}/lab",
            get(tools::view).post(tools::command),
        )
        .route(
            "/v1/agent-prompts/{agent}",
            get(prompts::read).post(prompts::edit),
        )
        .route(
            "/v1/products/{id}/agent-route",
            axum::routing::post(preview),
        )
        .route("/v1/products/{id}/agent-runs", axum::routing::post(create))
        .route("/v1/products/{id}/agent-runs/{run}", get(view))
        .route("/v1/products/{id}/agent-runs/{run}/events", get(events))
        .route(
            "/v1/products/{id}/agent-runs/{run}/commands",
            axum::routing::post(command),
        )
        .route("/v1/products/agent-worker", axum::routing::post(worker))
}
async fn scope(app: &App) -> Api<Session<'_>> {
    let (mut tx, on, generation) = scoped_lock(app).await?;
    sqlx::query("SELECT set_config('factorium.product_owner',$1,true)")
        .bind(&app.policy.operator)
        .execute(&mut *tx)
        .await
        .map_err(offline)?;
    Ok(Session {
        app,
        tx,
        on,
        generation,
        until: u64::MAX,
    })
}
pub(super) async fn access<'a>(
    app: &'a App,
    h: &HeaderMap,
    allowed: &[&str],
) -> Api<(Session<'a>, String, &'static str)> {
    let policy = policy(app)?;
    let actor = app.assertion(h)?;
    let role = if actor.sub == policy.worker {
        "worker"
    } else if policy.lab.as_ref().is_some_and(|l| l.worker == actor.sub) {
        "lab-worker"
    } else if policy.lab.as_ref().is_some_and(|l| l.verifier == actor.sub) {
        "lab-check"
    } else {
        app.auth(h)?.1
    };
    if !allowed.contains(&role) || h.get("sec-fetch-site").is_some_and(|v| v != "same-origin") {
        return Err(S::FORBIDDEN);
    }
    let mut s = scope(app).await?;
    s.until = actor.exp.min(actor.auth_time + 300);
    check(s.on && s.until > now())?;
    Ok((s, actor.sub, role))
}

async fn replay(s: &mut Session<'_>, key: &str, fp: &str) -> Api<Option<Value>> {
    if !uuid(key) {
        return Err(BAD);
    }
    let prior: Option<(String, Value)> =
        sqlx::query_as("SELECT fingerprint,receipt FROM agent_commands WHERE command=$1::uuid")
            .bind(key)
            .fetch_optional(&mut *s.tx)
            .await
            .map_err(offline)?;
    if let Some((saved, receipt)) = prior {
        check(saved == fp)?;
        return Ok(Some(receipt));
    }
    Ok(None)
}
async fn record(mut s: Session<'_>, r: &RunV1, key: &str, fp: &str) -> Api<Json<Value>> {
    let p = &s.app.policy;
    let value = json!({"run":r.run,"subject":r.subject,"sequence":r.sequence,"state":r.state});
    sqlx::query("INSERT INTO agent_commands VALUES($1,$2,$3,$4::uuid,$5,$6)")
        .bind(&p.tenant)
        .bind(&p.project)
        .bind(&p.operator)
        .bind(key)
        .bind(fp)
        .bind(&value)
        .execute(&mut *s.tx)
        .await
        .map_err(offline)?;
    s.finish(value).await
}
async fn change(s: &mut Session<'_>, r: &mut RunV1, who: &str, reason: &str) -> Api<()> {
    let p = &s.app.policy;
    r.sequence += 1;
    let event = EventV1 {
        run: r.run.clone(),
        sequence: r.sequence,
        at: now(),
        actor: who.to_owned(),
        status: r.state.clone(),
        reason: reason.to_owned(),
        origin: r.origin.clone(),
        attempt: r.dispatch.clone(),
        spent: r.spent,
        held: r.held,
        elapsed_ms: now().saturating_sub(r.started) * 1000,
        artifact: r.receipt.clone(),
    };
    sqlx::query("UPDATE agent_runs SET snapshot=$2 WHERE run=$1::uuid")
        .bind(&r.run)
        .bind(json!(r))
        .execute(&mut *s.tx)
        .await
        .map_err(offline)?;
    sqlx::query("INSERT INTO agent_events VALUES($1,$2,$3,$4::uuid,$5,$6)")
        .bind(&p.tenant)
        .bind(&p.project)
        .bind(&p.operator)
        .bind(&r.run)
        .bind(r.sequence)
        .bind(json!(event))
        .execute(&mut *s.tx)
        .await
        .map_err(offline)?;
    if matches!(r.grant.scope.as_str(), "offline-source.v1" | "creator.v1") {
        tasks::iteration::event(
            s,
            &r.product,
            if r.grant.scope == "creator.v1" {
                0
            } else {
                r.revision
            },
            &r.grant.agent,
            &r.state,
            r.grant.selection["source_task"].as_str(),
        )
        .await?;
    }
    audit(
        &mut s.tx,
        who,
        &format!("agent.{reason}"),
        &hash(json!([r.subject, event]).to_string()),
    )
    .await
}

pub(super) async fn load(s: &mut Session<'_>, id: &str, run: &str) -> Api<RunV1> {
    if !uuid(run) {
        return Err(S::NOT_FOUND);
    }
    let row: Option<sqlx::types::Json<RunV1>> =
        sqlx::query_scalar("SELECT snapshot FROM agent_runs WHERE run=$1::uuid AND product=$2")
            .bind(run)
            .bind(id)
            .fetch_optional(&mut *s.tx)
            .await
            .map_err(offline)?;
    Ok(row.ok_or(S::NOT_FOUND)?.0)
}

fn route_current(s: &Session<'_>, r: &RunV1) -> Api<bool> {
    Ok(policy(s.app)?
        .models
        .get(&r.grant.model)
        .is_some_and(routing::Model::fresh)
        && s.on
        && r.grant.policy == s.app.pin
        && r.grant.generation == s.generation)
}

// Recheck every generation and prompt against the same locked review.
// Reopening the sealed starter per historical attempt delays lease renewals.
pub(super) async fn source_current(
    s: &mut Session<'_>,
    r: &RunV1,
    d: &Value,
    review: &tasks::Review,
) -> Api<bool> {
    Ok(route_current(s, r)?
        && r.grant.scope == "offline-source.v1"
        && d["id"] == r.product
        && d["revision"] == r.revision
        && d["expired"] != true
        && d["admission"]["checks"]["graph"].is_object()
        && review.matches_turn(r, field(&r.grant.selection, "source_task")?)
        && prompts::active(s, &r.grant.agent).await?.0 == r.grant.prompt)
}
pub(super) async fn current(s: &mut Session<'_>, r: &RunV1) -> Api<bool> {
    if !route_current(s, r)? {
        return Ok(false);
    }
    let d = match s.snapshot(&r.product).await {
        Ok(d) => d,
        Err(S::NOT_FOUND | S::CONFLICT) => return Ok(false),
        Err(e) => return Err(e),
    };
    if r.grant.scope == "creator.v1"
        && (!creator::simulated(s.app)
            || d["creator"].is_null()
            || d["creator"]["phase"] == "paused"
            || d["creator"]["stale_advice"] == true
            || d["creator"]["expired_evidence"] == true)
    {
        return Ok(false);
    }
    if r.grant.scope == "creator.v1"
        && r.grant.selection["source_task"].is_string()
        && !authoring::matches(s.app, &d, r)
    {
        return Ok(false);
    }
    if r.grant.scope == "offline-source.v1" {
        return match tasks::Review::load(s, &d).await {
            Ok(review) => source_current(s, r, &d, &review).await,
            Err(S::CONFLICT | S::NOT_FOUND) => Ok(false),
            Err(e) => Err(e),
        };
    }
    if r.grant.scope == "offline-module.v1" {
        let w = tools::load(s, &r.product, &d).await?;
        if w["context"].is_null()
            || w["context"] != r.grant.selection["module"]
            || (w["state"] != "planning" && w["proposal"]["run"] != r.run)
        {
            return Ok(false);
        }
    }
    Ok(d["revision"] == r.revision
        && d["expired"] != true
        && prompts::turn(s, &r.grant.agent, r.grant.scope == "creator.v1")
            .await?
            .0
            == r.grant.prompt)
}
pub(super) async fn artifact(s: &mut Session<'_>, r: &RunV1) -> Api<Value> {
    let v: Option<Value> = sqlx::query_scalar("SELECT result FROM agent_runs WHERE run=$1::uuid")
        .bind(&r.run)
        .fetch_one(&mut *s.tx)
        .await
        .map_err(offline)?;
    previews::decode(s.app, &format!("answer/{}", r.run), &v.ok_or(S::CONFLICT)?)
}
async fn payload(s: &mut Session<'_>, r: &RunV1) -> Api<Value> {
    let v: Option<Value> = sqlx::query_scalar("SELECT payload FROM agent_runs WHERE run=$1::uuid")
        .bind(&r.run)
        .fetch_one(&mut *s.tx)
        .await
        .map_err(offline)?;
    let body = previews::decode(s.app, &format!("turn/{}", r.run), &v.ok_or(S::CONFLICT)?)?;
    check(hash(body.to_string()) == r.grant.request)?;
    Ok(body)
}

pub(super) async fn remaining(s: &mut Session<'_>, settings: &Settings, agent: &str) -> Api<i64> {
    let p = policy(s.app)?;
    let spent = settings::spend(&mut s.tx).await?;
    let (today,all):(i64,i64)=sqlx::query_as("SELECT coalesce(sum(coalesce(charged,maximum)) FILTER(WHERE created>=date_trunc('day',now(),'UTC')),0)::bigint,coalesce(sum(coalesce(charged,maximum)),0)::bigint FROM pilot_jobs WHERE kind='agent' AND state IN ('sending','uncertain','complete')")
        .fetch_one(&mut *s.tx).await.map_err(offline)?;
    Ok(p.run
        .min(crate::comparison::allowance(&mut s.tx, s.app).await?.left)
        .min(p.day - today)
        .min(p.evaluation - all)
        .min(settings.remaining(&s.app.policy, &spent, agent)))
}
async fn creator_capacity(s: &mut Session<'_>, id: &str) -> Api<bool> {
    let n:i64=sqlx::query_scalar("SELECT count(*) FROM agent_runs WHERE product=$1 AND snapshot#>>'{grant,scope}'='creator.v1' AND sent IS NOT NULL")
        .bind(id).fetch_one(&mut *s.tx).await.map_err(offline)?;
    Ok(n < 24)
}
struct Prepared {
    turn: u8,
    prompt: String,
    offer: Result<routing::Offer, &'static str>,
}
async fn prepare(s: &mut Session<'_>, id: &str, d: &Value, a: &RouteV1) -> Api<Prepared> {
    check(d["revision"] == a.expected_revision && d["expired"] != true)?;
    let context;
    let creating = d["creator"].is_object();
    let goal = if creating {
        check(
            creator::simulated(s.app)
                && d["creator"]["phase"] != "paused"
                && a.parent.is_none()
                && a.module.is_none(),
        )?;
        check(creator_capacity(s, id).await?)?;
        context = if a.source_task.is_some() {
            "Write the approved task only.".to_string()
        } else {
            memory::creator_context(d, &a.agent)?
        };
        context.as_str()
    } else {
        field(d, "goal")?
    };
    let excluded = field(d, "excluded")?;
    check(discovery::permitted(goal) && (excluded.is_empty() || discovery::permitted(excluded)))?;
    let (prompt, instruction) = prompts::turn(s, &a.agent, creating).await?;
    let (turn, previous) = if let Some(parent) = &a.parent {
        let prior = load(s, id, parent).await?;
        check(
            prior.grant.scope == "product-advice.v1"
                && prior.state == "accepted"
                && prior.turn < 8
                && current(s, &prior).await?,
        )?;
        let answer = artifact(s, &prior).await?;
        (
            prior.turn + 1,
            Some(ProposalV1 {
                summary: field(&answer, "summary")?.into(),
                next: field(&answer, "next")?.into(),
            }),
        )
    } else {
        (1, None)
    };
    let planning =
        creating && d["creator"]["walkthrough"]["state"] == "approved" && a.agent == "lead";
    let writing = creating && a.source_task.is_some();
    let module = if creating && let Some(task) = &a.source_task {
        let manifest = field(&d["creator"]["work"], "digest").map_err(|_| S::CONFLICT)?;
        let prior:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM agent_runs WHERE product=$1 AND snapshot#>>'{grant,selection,manifest}'=$2 AND snapshot#>>'{grant,selection,source_task}'=$3 AND (sent IS NOT NULL OR snapshot->>'state'='accepted'))")
            .bind(id).bind(manifest).bind(task).fetch_one(&mut *s.tx).await.map_err(offline)?;
        check(!prior)?;
        Some(authoring::context(s.app, d, task, &a.agent)?)
    } else if planning {
        Some(tasks::plan_input(d))
    } else if let Some(task) = &a.source_task {
        check(
            cfg!(debug_assertions)
                && !policy(s.app)?.live
                && a.parent.is_none()
                && a.module.is_none(),
        )?;
        let review = tasks::Review::load(s, d).await?;
        check(review.log.batch.as_ref().is_none_or(|b| b.available(task)))?;
        let context = review.source_context(task, &a.agent)?;
        // The project lock serializes creation. Replans and starter rollback
        // retain the same task identity, so neither replenishes the allowance.
        let used:i64=sqlx::query_scalar("SELECT count(*) FROM agent_runs WHERE product=$1 AND snapshot->'grant'->'selection'->>'source_task'=$2")
            .bind(id).bind(task).fetch_one(&mut *s.tx).await.map_err(offline)?;
        check(used < 8)?;
        Some(context)
    } else if let Some(context) = &a.module {
        check(a.agent == "frontend" && a.parent.is_none())?;
        Some(memory::context(s, id, d, context).await?)
    } else {
        None
    };
    let request = TurnRequestV1 {
        module,
        agent: a.agent.clone(),
        instruction,
        goal: goal.into(),
        excluded: excluded.into(),
        previous,
    };
    let settings = Settings::load(&mut s.tx).await?;
    let left = remaining(s, &settings, &a.agent).await?;

    if let Some(previous) = &request.previous {
        check(discovery::permitted(&previous.summary) && discovery::permitted(&previous.next))?;
    }
    let mut routed = a.clone();
    if writing {
        let route = &d["creator"]["work"]["subject"]["routes"][&a.agent];
        let model = field(route, "model")?;
        check(
            route["provider"] == a.provider
                && route["prompt"] == prompt
                && a.model.as_ref().is_none_or(|v| v == model),
        )?;
        routed.model = Some(model.into());
    }
    if planning
        && let Some(id) = s
            .app
            .policy
            .products
            .as_ref()
            .and_then(|p| p.work_model.as_ref())
    {
        check(a.model.as_ref().is_none_or(|v| v == id))?;
        routed.model = Some(id.clone());
    }
    let mut offer = routing::choose(s.app, policy(s.app)?, &settings, &routed, &request, left);
    if let Ok(o) = &mut offer {
        if writing {
            let work = &d["creator"]["work"];
            check(o.selection["maximum"] == work["subject"]["routes"][&a.agent]["maximum"])?;
            o.selection["manifest"] = work["digest"].clone();
        }
        if let Some(ctx) = &a.module {
            o.selection["module"] = json!(ctx);
        }
        if let Some(task) = &a.source_task {
            o.selection["source_task"] = json!(task);
            o.selection["source_context"] = json!(hash(json!(request.module).to_string()));
        }
        o.selection["quote"] = json!(hash(
            json!([id, a, prompt, s.generation, s.app.pin, o.body, o.selection]).to_string()
        ));
    }
    Ok(Prepared {
        turn,
        prompt,
        offer,
    })
}

async fn preview(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path(id): Path<String>,
    Json(a): Json<RouteV1>,
) -> Api<Json<Value>> {
    let (mut s, _, _) = access(&app, &h, &["operator"]).await?;
    let d = s.snapshot(&id).await?;
    let result = match prepare(&mut s, &id, &d, &a).await?.offer {
        Ok(mut o) => {
            if app.policy.comparison.is_some() {
                let settings = Settings::load(&mut s.tx).await?;
                if let Some(report) = crate::comparison::advice(
                    &app,
                    &settings,
                    &a.agent,
                    &o.selection,
                    a.model.as_deref(),
                ) {
                    o.selection["comparison"] = report;
                }
            }
            if d["creator"].is_object() {
                o.selection["body"] = o.body;
            }
            o.selection
        }
        Err(code) => json!({"blocked":code}),
    };
    s.finish(result).await
}
async fn create(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path(id): Path<String>,
    Json(a): Json<RequestV1>,
) -> Api<Json<Value>> {
    let (mut s, who, _) = access(&app, &h, &["operator"]).await?;
    let d = s.snapshot(&id).await?;
    let fp = hash(json!(["create", id, who, a]).to_string());
    if let Some(out) = replay(&mut s, &a.command_id, &fp).await? {
        return s.finish(out).await;
    }

    check(a.consent && (d["creator"].is_null() || a.quote.is_some()))?;
    if d["creator"].is_object() {
        let pending:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM agent_runs WHERE product=$1 AND revision=$2
          AND snapshot->'grant'->>'scope'='creator.v1' AND snapshot->'grant'->>'agent'=$3
          AND snapshot->>'state' IN ('review','ready','running','paused','complete') AND expires>clock_timestamp())")
          .bind(&id).bind(a.route.expected_revision).bind(&a.route.agent).fetch_one(&mut *s.tx).await.map_err(offline)?;
        check(!pending)?;
    }
    let Prepared {
        turn,
        prompt,
        offer,
    } = prepare(&mut s, &id, &d, &a.route).await?;
    let routing::Offer {
        tariff,
        selection,
        body,
    } = offer.map_err(|_| S::CONFLICT)?;
    check(a.quote.as_ref().is_none_or(|q| selection["quote"] == *q))?;
    let maximum = tariff.maximum().map_err(offline)?;
    let grant = GrantV1 {
        agent: a.route.agent,
        provider: tariff.provider.clone(),
        model: tariff.model.clone(),
        prompt,
        selection,
        generation: s.generation,
        tariff: json!(tariff),
        maximum,
        request: hash(body.to_string()),
        policy: app.pin.clone(),
        until: s.until,
        tools: vec![],
        scope: if d["creator"].is_object() {
            "creator.v1"
        } else if a.route.source_task.is_some() {
            "offline-source.v1"
        } else if a.route.module.is_some() {
            "offline-module.v1"
        } else {
            "product-advice.v1"
        }
        .into(),
    };
    let subject = hash(
        json!([
            id,
            a.route.expected_revision,
            a.command_id,
            a.route.parent,
            grant
        ])
        .to_string(),
    );
    let mut r = RunV1 {
        schema: "agent.run.v1".into(),
        run: a.command_id.clone(),
        product: id.clone(),
        revision: a.route.expected_revision,
        sequence: 0,
        parent: a.route.parent,
        turn,
        origin: if policy(&app)?.live {
            "live_model"
        } else {
            "simulated_model"
        }
        .into(),
        state: "review".into(),
        subject,
        grant,
        dispatch: None,
        approved_until: 0,
        held: 0,
        spent: 0,
        receipt: None,
        started: now(),
    };
    let p = &app.policy;
    let sealed = app
        .vault
        .seal(&format!("turn/{}", r.run), &body.to_string())?;
    sqlx::query("INSERT INTO agent_runs(tenant,project,owner,run,product,revision,snapshot,payload,expires) VALUES($1,$2,$3,$4::uuid,$5,$6,$7,$8,to_timestamp($9))")
        .bind(&p.tenant).bind(&p.project).bind(&p.operator).bind(&r.run).bind(id).bind(r.revision).bind(json!(r)).bind(json!(sealed)).bind(r.grant.until as f64)
        .execute(&mut *s.tx).await.map_err(offline)?;
    change(&mut s, &mut r, &who, "requested").await?;
    record(s, &r, &a.command_id, &fp).await
}
async fn view(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path((id, run)): Path<(String, String)>,
) -> Api<Json<Value>> {
    let (mut s, _, role) = access(&app, &h, &["operator", "reviewer", "admin"]).await?;
    let r = load(&mut s, &id, &run).await?;
    let mut out = json!(r);
    let valid = current(&mut s, &r).await?;
    out["current"] = json!(valid);
    if valid && role != "admin" {
        if r.grant.until > now() && matches!(r.state.as_str(), "review" | "ready" | "paused") {
            out["request"] = payload(&mut s, &r).await?;
        }
        if matches!(r.state.as_str(), "complete" | "accepted") {
            out["proposal"] = artifact(&mut s, &r).await?;
        }
    }
    s.finish(out).await
}
async fn events(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path((id, run)): Path<(String, String)>,
    RawQuery(q): RawQuery,
) -> Api<Json<Value>> {
    let (mut s, _, _) = access(&app, &h, &["operator", "reviewer"]).await?;
    let r = load(&mut s, &id, &run).await?;
    let after: i64 = q
        .as_deref()
        .unwrap_or("after=0")
        .strip_prefix("after=")
        .ok_or(BAD)?
        .parse()
        .map_err(|_| BAD)?;
    check((0..=r.sequence).contains(&after))?;
    let events: Vec<Value> = sqlx::query_scalar(
        "SELECT event FROM agent_events WHERE run=$1::uuid AND seq>$2 ORDER BY seq",
    )
    .bind(run)
    .bind(after)
    .fetch_all(&mut *s.tx)
    .await
    .map_err(offline)?;
    s.finish(json!({"cursor":r.sequence,"events":events})).await
}
async fn command(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path((id, run)): Path<(String, String)>,
    Json(a): Json<CommandV1>,
) -> Api<Json<Value>> {
    let role = match a.action.as_str() {
        "approve" | "decline" => "reviewer",
        "pause" | "resume" | "cancel" | "accept" | "revise" => "operator",
        "reconcile" => "admin",
        _ => return Err(BAD),
    };
    let (mut s, who, _) = access(&app, &h, &[role]).await?;
    let mut r = load(&mut s, &id, &run).await?;
    let fp = hash(json!([who, run, a]).to_string());
    if let Some(out) = replay(&mut s, &a.command_id, &fp).await? {
        return s.finish(out).await;
    }
    check(a.sequence == r.sequence && a.expected_revision == r.revision && a.subject == r.subject)?;
    if !matches!(a.action.as_str(), "cancel" | "reconcile" | "decline") {
        check(current(&mut s, &r).await?)?;
    }
    if a.action != "reconcile" && (a.charged.is_some() || a.proof.is_some()) {
        return Err(BAD);
    }
    let state = r.state.as_str();
    let new = match a.action.as_str() {
        "approve" if state == "review" && r.grant.until > now() => {
            r.dispatch = Some(a.command_id.to_ascii_lowercase());
            r.approved_until = s.until.min(r.grant.until);
            "ready"
        }
        "decline" if state == "review" => "declined",
        "pause" if matches!(state, "ready" | "review") => "paused",
        "resume" if state == "paused" && r.grant.until > now() => "review",
        "cancel" | "revise"
            if matches!(
                state,
                "ready" | "review" | "running" | "paused" | "complete" | "held"
            ) =>
        {
            if state == "running" {
                hold(&mut s, &r).await?;
            }
            if a.action == "cancel" {
                "cancelled"
            } else {
                "superseded"
            }
        }
        "accept" if state == "complete" => "accepted",
        "reconcile" if r.held > 0 && state != "running" => {
            // Cancellation can race a billable in-flight response. A verified
            // receipt wins until the maximum provider timeout has elapsed.
            if state != "held" {
                let elapsed:bool=sqlx::query_scalar("SELECT sent < clock_timestamp()-interval '95 seconds' FROM agent_runs WHERE run=$1::uuid")
                  .bind(&run).fetch_one(&mut *s.tx).await.map_err(offline)?;
                check(elapsed)?;
            }
            let cost = a.charged.filter(|v| (0..=r.held).contains(v)).ok_or(BAD)?;
            let proof = a
                .proof
                .filter(|v| v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()))
                .ok_or(BAD)?;
            settle(&mut s, &mut r, cost, json!({"proof":proof}), "uncertain").await?;
            if r.state == "cancelled" {
                "cancelled"
            } else {
                "reconciled"
            }
        }
        _ => return Err(S::CONFLICT),
    };
    r.state = new.into();
    change(&mut s, &mut r, &who, &a.action).await?;
    record(s, &r, &a.command_id, &fp).await
}

async fn hold(s: &mut Session<'_>, r: &RunV1) -> Api<()> {
    let updated=sqlx::query("UPDATE pilot_jobs SET state='uncertain' WHERE digest=$1 AND kind='agent' AND state='sending'")
        .bind(&r.subject).execute(&mut *s.tx).await.map_err(offline)?;
    check(updated.rows_affected() == 1)
}
async fn settle(
    s: &mut Session<'_>,
    r: &mut RunV1,
    cost: i64,
    proof: Value,
    from: &str,
) -> Api<()> {
    let updated=sqlx::query("UPDATE pilot_jobs SET state='complete',charged=$2,result=$3 WHERE digest=$1 AND state=$4 AND kind='agent'")
        .bind(&r.subject).bind(cost).bind(&proof).bind(from).execute(&mut *s.tx).await.map_err(offline)?;
    check(updated.rows_affected() == 1)?;
    r.held = 0;
    r.spent = cost;
    r.receipt = Some(hash(proof.to_string()));
    Ok(())
}
pub(in crate::pilot) async fn sweep(app: &App) -> Api<()> {
    let mut s = scope(app).await?;
    tools::purge(&mut s).await?;
    trials::purge(&mut s).await?;
    let rows:Vec<sqlx::types::Json<RunV1>>=sqlx::query_scalar("SELECT snapshot FROM agent_runs WHERE (snapshot->>'state'='running' AND sent<clock_timestamp()-interval '95 seconds') OR (snapshot->>'state' IN ('review','ready','paused') AND expires<=clock_timestamp()) LIMIT 50")
        .fetch_all(&mut *s.tx).await.map_err(offline)?;
    for sqlx::types::Json(mut r) in rows {
        if r.state == "running" {
            hold(&mut s, &r).await?;
            r.state = "held".into()
        } else {
            r.state = "expired".into()
        }
        change(&mut s, &mut r, "supervisor", "timeout").await?;
    }
    sqlx::query("UPDATE agent_runs r SET payload=NULL,result=NULL WHERE (payload IS NOT NULL OR result IS NOT NULL) AND NOT EXISTS(SELECT 1 FROM discovery_versions d WHERE d.owner=r.owner AND d.id=r.product AND d.revision=r.revision AND d.saved>clock_timestamp()-interval '30 days' AND d.content IS NOT NULL)")
       .execute(&mut *s.tx).await.map_err(offline)?;
    s.tx.commit().await.map_err(offline)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Work {
    action: String,
    run: Option<String>,
}
async fn worker(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Json(a): Json<Work>,
) -> Api<Json<Value>> {
    let (mut s, who, _) = access(&app, &h, &["worker"]).await?;
    if a.action == "next" {
        let id:Option<String>=sqlx::query_scalar("SELECT snapshot->>'dispatch' FROM agent_runs WHERE snapshot->>'state'='ready' ORDER BY expires LIMIT 1")
            .fetch_optional(&mut *s.tx).await.map_err(offline)?;
        return s.finish(json!({"run":id})).await;
    }
    let dispatch = a.run.ok_or(BAD)?;
    check(a.action == "dispatch" && uuid(&dispatch))?;
    let sqlx::types::Json(mut r):sqlx::types::Json<RunV1>=sqlx::query_scalar("SELECT snapshot FROM agent_runs WHERE snapshot->>'dispatch'=$1 AND snapshot->>'state'='ready'")
        .bind(&dispatch).fetch_optional(&mut *s.tx).await.map_err(offline)?.ok_or(S::CONFLICT)?;
    let settings = Settings::load(&mut s.tx).await?;
    let left = remaining(&mut s, &settings, &r.grant.agent).await?;
    // Marking a send uncertain on cancellation does not recall it. Keep the
    // slot through the same receipt window as manual reconciliation.
    let active: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pilot_jobs j WHERE j.kind='agent' AND (
            j.state='sending' OR (j.state='uncertain' AND EXISTS (
                SELECT 1 FROM agent_runs r WHERE r.run=(j.subject->>'run')::uuid
                AND r.snapshot->>'state' IN ('cancelled','superseded')
                AND r.sent >= clock_timestamp() - interval '95 seconds'
            )))",
    )
    .fetch_one(&mut *s.tx)
    .await
    .map_err(offline)?;
    // Never re-rank at dispatch. An unavailable key or changed tariff
    // closes this attempt so it cannot starve the queue.
    let g = &r.grant;
    let approved = current(&mut s, &r).await?
        && r.approved_until > now()
        && left >= g.maximum
        && active < 4
        && (g.scope != "creator.v1" || creator_capacity(&mut s, &r.product).await?);
    let provider = app
        .policy
        .tariffs
        .iter()
        .find(|t| {
            approved
                && t.provider == g.provider
                && t.model == g.model
                && json!(t) == g.tariff
                && t.maximum().ok() == Some(g.maximum)
        })
        .and_then(|t| settings.transport(&app, t).ok());
    let Some(provider) = provider else {
        r.state = "blocked".into();
        change(&mut s, &mut r, &who, "blocked").await?;
        return s.finish(json!({"state":r.state})).await;
    };
    let body = payload(&mut s, &r).await?;
    let subject = json!({"agent":g.agent,"grant":g,"attempt":dispatch,"run":r.run});
    sqlx::query("INSERT INTO pilot_jobs(kind,digest,subject,requested_by,maximum) VALUES('agent',$1,$2,$3,$4)")
        .bind(&r.subject).bind(subject).bind(&app.policy.operator).bind(g.maximum).execute(&mut *s.tx).await.map_err(offline)?;
    crate::pilot::reserve(&mut s.tx, &r.subject, Some(&app.policy.reviewer)).await?;
    sqlx::query("UPDATE agent_runs SET sent=clock_timestamp() WHERE run=$1::uuid")
        .bind(&r.run)
        .execute(&mut *s.tx)
        .await
        .map_err(offline)?;
    r.held = g.maximum;
    r.state = "running".into();
    change(&mut s, &mut r, &who, "dispatch").await?;
    check(
        s.until > now()
            && r.approved_until > now()
            && policy(&app)?
                .models
                .get(&r.grant.model)
                .is_some_and(routing::Model::fresh),
    )?;
    s.tx.commit().await.map_err(offline)?;
    let (sender, mut rx) = tokio::sync::mpsc::channel(2);
    let invocation = provider.turn(body, sender);
    tokio::pin!(invocation);
    let result = loop {
        tokio::select! {
            result=&mut invocation=>break result,
            Some(_)=rx.recv()=>{
                let mut progress=scope(&app).await?;
                let mut latest=load(&mut progress,&r.product,&r.run).await?;
                if latest.state=="running"&&current(&mut progress,&latest).await?{
                    change(&mut progress,&mut latest,&who,"stream").await?;
                    progress.tx.commit().await.map_err(offline)?;
                }
            }
        }
    };
    let mut s = scope(&app).await?;
    let mut r = load(&mut s, &r.product, &r.run).await?;
    let running = r.state == "running";
    if r.held == 0 {
        return s.finish(json!({"state":r.state})).await;
    }
    if let Ok(receipt) = result {
        let proof = json!({"id":hash(receipt.message_id),"input":receipt.input_tokens,"output":receipt.output_tokens,"answer":hash(receipt.answer.to_string())});
        settle(
            &mut s,
            &mut r,
            receipt.micros,
            proof,
            if running { "sending" } else { "uncertain" },
        )
        .await?;
        if running {
            let kind = field(&receipt.answer, "kind")?;
            if r.approved_until <= now() || !current(&mut s, &r).await? {
                r.state = "stale".into()
            } else if kind == "proposal" {
                let blob = app
                    .vault
                    .seal(&format!("answer/{}", r.run), &receipt.answer.to_string())?;
                sqlx::query("UPDATE agent_runs SET result=$2 WHERE run=$1::uuid")
                    .bind(&r.run)
                    .bind(json!(blob))
                    .execute(&mut *s.tx)
                    .await
                    .map_err(offline)?;
                r.state = "complete".into()
            } else {
                r.state = if kind == "refusal" {
                    "refused"
                } else {
                    "tool_denied"
                }
                .into()
            }
        }
    } else if running {
        hold(&mut s, &r).await?;
        r.state = "held".into();
    }
    change(&mut s, &mut r, &who, "result").await?;
    s.finish(json!({"state":r.state})).await
}
