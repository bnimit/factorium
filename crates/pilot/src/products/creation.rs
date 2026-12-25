//! Signed, offline-only rehearsal. Reuse the locked workspace and advisory quote.
//! No credential lookup, provider job, or external dispatch is available here.
use super::*;
use axum::routing::post;
use factorium_domain::{
    agent::RouteV1,
    creation::{StateV1, SubjectV1, TrialV1},
};
use factorium_pilot::provider::{accounting::TrialBalance, offline_dispatch, review_trial};

pub(super) fn routes() -> Router<Arc<App>> {
    Router::new()
        .route("/v1/products/{id}/creations", post(create))
        .route("/v1/products/{id}/creations/{run}", get(view))
        .route("/v1/products/{id}/creations/{run}/events", get(events))
        .route("/v1/products/{id}/creations/{run}/commands", post(command))
        .route("/v1/products/creation-worker", post(worker))
}
fn trial(app: &App) -> Api<&TrialV1> {
    app.policy
        .products
        .as_ref()
        .and_then(|p| p.creation.as_ref())
        .filter(|_| cfg!(debug_assertions))
        .ok_or(S::NOT_FOUND)
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Run {
    product: String,
    run: String,
    revision: i64,
    sequence: i64,
    subject: String,
    maximum: i64,
    state: StateV1,
    expires: u64,
    origin: String,
    #[serde(flatten)]
    balance: TrialBalance,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Create {
    command_id: String,
    expected_revision: i64,
    note_ref: String,
    mode: String,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Command {
    command_id: String,
    expected_seq: i64,
    subject_digest: String,
    action: String,
    proof: Option<String>,
    amount: Option<i64>,
}

fn id(key: &str) -> Api<()> {
    if !uuid(key) || key != key.to_ascii_lowercase() {
        return Err(BAD);
    }
    Ok(())
}
async fn replay(s: &mut Session<'_>, key: &str, fp: &str) -> Api<Option<Value>> {
    id(key)?;
    let saved: Option<(String, Value)> =
        sqlx::query_as("SELECT fingerprint,receipt FROM creation_commands WHERE command=$1::uuid")
            .bind(key)
            .fetch_optional(&mut *s.tx)
            .await
            .map_err(offline)?;
    if let Some((old, receipt)) = saved {
        check(old == fp)?;
        return Ok(Some(receipt));
    }
    Ok(None)
}
async fn quote(s: &mut Session<'_>, r: &Run) -> Api<(String, i64)> {
    let d = s.snapshot(&r.product).await?;
    let route = RouteV1 {
        source_task: None,
        module: None,
        expected_revision: r.revision,
        agent: "intake".into(),
        provider: trial(s.app)?.provider.clone(),
        model: None,
        parent: None,
    };
    let p = &s.app.policy;
    check(d["creator"].is_null() && d["revision"] == r.revision && d["expired"] != true)?;
    let (prompt, instruction) = prompts::active(s, "intake").await?;
    let request = factorium_domain::agent::TurnRequestV1 {
        module: None,
        previous: None,
        agent: "intake".into(),
        instruction,
        goal: field(&d, "goal")?.into(),
        excluded: field(&d, "excluded")?.into(),
    };
    check(
        discovery::permitted(&request.goal)
            && (request.excluded.is_empty() || discovery::permitted(&request.excluded)),
    )?;
    let settings = Settings::load(&mut s.tx).await?;
    let left = agents::remaining(s, &settings, "intake").await?;
    let limits = p
        .products
        .as_ref()
        .and_then(|p| p.agents.as_ref())
        .ok_or(BAD)?;
    let o = routing::quote(s.app, limits, &settings, &route, &request, left)
        .map_err(|_| S::CONFLICT)?;
    let maximum = o.tariff.maximum().map_err(offline)?;
    let subject = SubjectV1 {
        trial: trial(s.app)?,
        policy: &s.app.pin,
        generation: s.generation,
        product: &r.product,
        revision: r.revision,
        run: &r.run,
        operator: &p.operator,
        reviewer: &p.reviewer,
        prompt: &prompt,
        endpoint: "offline://blocked",
        model: &o.tariff.model,
        tariff: &hash(json!(o.tariff).to_string()),
        body: &hash(o.body.to_string()),
        maximum,
    }
    .digest();
    Ok((subject, maximum))
}
async fn load(s: &mut Session<'_>, product: &str, run: &str) -> Api<Run> {
    id(run)?;
    let data: Value =
        sqlx::query_scalar("SELECT snapshot FROM creation_runs WHERE product=$1 AND run=$2::uuid")
            .bind(product)
            .bind(run)
            .fetch_optional(&mut *s.tx)
            .await
            .map_err(offline)?
            .ok_or(S::NOT_FOUND)?;
    let r: Run = serde_json::from_value(data).map_err(offline)?;
    check(r.run == run && r.product == product)?;
    Ok(r)
}
async fn record(
    mut s: Session<'_>,
    mut r: Run,
    actor: &str,
    command: Option<(&str, &str)>,
) -> Api<Json<Value>> {
    let p = &s.app.policy;
    r.sequence += 1;
    let receipt = json!(r);
    if r.sequence == 1 {
        let result = sqlx::query(
            "INSERT INTO creation_runs VALUES($1,$2,$3,$4,$5::uuid,$6,$7) ON CONFLICT DO NOTHING",
        )
        .bind(&p.tenant)
        .bind(&p.project)
        .bind(&p.operator)
        .bind(&r.product)
        .bind(&r.run)
        .bind(r.revision)
        .bind(&receipt)
        .execute(&mut *s.tx)
        .await
        .map_err(offline)?;
        check(result.rows_affected() == 1)?;
    } else {
        sqlx::query("UPDATE creation_runs SET snapshot=$1 WHERE product=$2 AND run=$3::uuid")
            .bind(&receipt)
            .bind(&r.product)
            .bind(&r.run)
            .execute(&mut *s.tx)
            .await
            .map_err(offline)?;
    }
    sqlx::query("INSERT INTO creation_events VALUES($1,$2,$3,$4,$5::uuid,$6,$7)")
        .bind(&p.tenant)
        .bind(&p.project)
        .bind(&p.operator)
        .bind(&r.product)
        .bind(&r.run)
        .bind(r.sequence)
        .bind(&receipt)
        .execute(&mut *s.tx)
        .await
        .map_err(offline)?;
    if let Some((key, fp)) = command {
        sqlx::query("INSERT INTO creation_commands VALUES($1,$2,$3,$4,$5::uuid,$6::uuid,$7,$8)")
            .bind(&p.tenant)
            .bind(&p.project)
            .bind(&p.operator)
            .bind(&r.product)
            .bind(&r.run)
            .bind(key)
            .bind(fp)
            .bind(&receipt)
            .execute(&mut *s.tx)
            .await
            .map_err(offline)?;
    }
    audit(
        &mut s.tx,
        actor,
        "creation.offline",
        &hash(receipt.to_string()),
    )
    .await?;
    s.finish(receipt).await
}
async fn create(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path(product): Path<String>,
    raw: Bytes,
) -> Api<Json<Value>> {
    trial(&app)?;
    let (mut s, who, _) = agents::access(&app, &h, &["operator"]).await?;
    let a: Create = serde_json::from_slice(&raw).map_err(|_| BAD)?;
    id(&product)?;
    check(a.note_ref == product && a.mode == "offline")?;
    let fp = hash(json!(["create", who, product, a]).to_string());
    if let Some(receipt) = replay(&mut s, &a.command_id, &fp).await? {
        return s.finish(receipt).await;
    }
    let mut r = Run {
        product,
        run: a.command_id.clone(),
        revision: a.expected_revision,
        sequence: 0,
        subject: String::new(),
        maximum: 0,
        state: StateV1::Waiting,
        expires: s.until,
        origin: "offline".into(),
        balance: TrialBalance::default(),
    };
    (r.subject, r.maximum) = quote(&mut s, &r).await?;
    record(s, r, &who, Some((&a.command_id, &fp))).await
}
async fn view(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path((product, run)): Path<(String, String)>,
) -> Api<Json<Value>> {
    trial(&app)?;
    let (mut s, _, _) = agents::access(&app, &h, &["operator", "reviewer"]).await?;
    let r = load(&mut s, &product, &run).await?;
    s.finish(json!(r)).await
}
async fn events(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path((product, run)): Path<(String, String)>,
    RawQuery(raw): RawQuery,
) -> Api<Json<Value>> {
    trial(&app)?;
    let (mut s, _, _) = agents::access(&app, &h, &["operator", "reviewer"]).await?;
    let r = load(&mut s, &product, &run).await?;
    let after = raw
        .as_deref()
        .unwrap_or("after=0")
        .strip_prefix("after=")
        .and_then(|v| v.parse::<i64>().ok())
        .ok_or(BAD)?;
    check((0..=r.sequence).contains(&after))?;
    let items:Vec<Value>=sqlx::query_scalar("SELECT event FROM creation_events WHERE run=$1::uuid AND product=$2 AND seq>$3 ORDER BY seq")
 .bind(run).bind(product).bind(after).fetch_all(&mut *s.tx).await.map_err(offline)?;
    s.finish(json!({"events":items})).await
}

async fn reserve(s: &mut Session<'_>, r: &mut Run, c: &Command) -> Api<()> {
    let t = trial(s.app)?;
    let p = &s.app.policy;
    check(r.state == StateV1::Waiting && r.expires > now())?;
    let proof = c.proof.as_deref().ok_or(S::FORBIDDEN)?;
    let exp = review_trial(
        &s.app.identity,
        &t.review_key,
        proof,
        &t.trial,
        &r.subject,
        now(),
    )
    .map_err(|_| S::FORBIDDEN)?;
    check(quote(s, r).await? == (r.subject.clone(), r.maximum))?;
    let limits = p
        .products
        .as_ref()
        .and_then(|v| v.agents.as_ref())
        .ok_or(BAD)?;
    // The pilot_control row is held FOR UPDATE across this calculation and all inserts.
    let (calls,used,day,total):(i64,i64,i64,i64)=sqlx::query_as(
 "WITH costs AS (SELECT trial,recorded,(balance->>'reserved')::bigint+(balance->>'held')::bigint+(balance->>'settled')::bigint AS n FROM creation_steps)
 SELECT count(*) FILTER(WHERE trial=$1::uuid),coalesce(sum(n) FILTER(WHERE trial=$1::uuid),0)::bigint,
 coalesce(sum(n) FILTER(WHERE recorded>=date_trunc('day',now(),'UTC')),0)::bigint,coalesce(sum(n),0)::bigint FROM costs")
 .bind(&t.trial).fetch_one(&mut *s.tx).await.map_err(offline)?;
    check(
        calls < t.calls
            && r.maximum <= limits.run
            && day <= limits.day - r.maximum
            && total <= limits.evaluation - r.maximum,
    )?;
    r.balance = TrialBalance::reserve(used, r.maximum, t.limit).map_err(|_| S::CONFLICT)?;
    r.expires = r.expires.min(s.until).min(exp);
    check(r.expires > now())?;
    r.state = StateV1::Ready;
    sqlx::query("INSERT INTO creation_steps(tenant,project,owner,product,run,trial,effect,approval,expires,balance) VALUES($1,$2,$3,$4,$5::uuid,$6::uuid,$7::uuid,$8,$9,$10)")
 .bind(&p.tenant).bind(&p.project).bind(&p.operator).bind(&r.product).bind(&r.run).bind(&t.trial).bind(&c.command_id)
 .bind(hash(proof)).bind(r.expires as i64).bind(json!(r.balance)).execute(&mut *s.tx).await.map_err(offline)?;
    sqlx::query("INSERT INTO creation_outbox(tenant,project,owner,product,run) VALUES($1,$2,$3,$4,$5::uuid)")
 .bind(&p.tenant).bind(&p.project).bind(&p.operator).bind(&r.product).bind(&r.run).execute(&mut *s.tx).await.map_err(offline)?;
    Ok(())
}

async fn close(s: &mut Session<'_>, r: &Run, result: &str) -> Api<()> {
    sqlx::query("UPDATE creation_steps SET balance=$1 WHERE product=$2 AND run=$3::uuid")
        .bind(json!(r.balance))
        .bind(&r.product)
        .bind(&r.run)
        .execute(&mut *s.tx)
        .await
        .map_err(offline)?;
    sqlx::query(
        "UPDATE creation_outbox SET result=$1 WHERE product=$2 AND run=$3::uuid AND result IS NULL",
    )
    .bind(result)
    .bind(&r.product)
    .bind(&r.run)
    .execute(&mut *s.tx)
    .await
    .map_err(offline)?;
    Ok(())
}

async fn command(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path((product, run)): Path<(String, String)>,
    Json(c): Json<Command>,
) -> Api<Json<Value>> {
    trial(&app)?;
    let roles: &[&str] = match c.action.as_str() {
        "approve" | "decline" | "hold" | "reconcile" => &["reviewer"],
        "cancel" => &["operator", "admin"],
        _ => return Err(BAD),
    };
    let (mut s, who, _) = agents::access(&app, &h, roles).await?;
    let mut r = load(&mut s, &product, &run).await?;
    let fp = hash(json!(["command", who, product, run, c]).to_string());
    if let Some(receipt) = replay(&mut s, &c.command_id, &fp).await? {
        return s.finish(receipt).await;
    }
    check(c.expected_seq == r.sequence && c.subject_digest == r.subject)?;
    check(c.amount.is_some() == (c.action == "reconcile"))?;
    if c.action == "hold" {
        check(c.proof.is_none() && r.state == StateV1::Ready)?;
        r.balance.hold().map_err(|_| S::CONFLICT)?;
        r.state = StateV1::Held;
        close(&mut s, &r, "held").await?;
    } else if c.action == "reconcile" {
        check(r.state == StateV1::Held)?;
        let amount = c.amount.ok_or(BAD)?;
        let t = trial(&app)?;
        let subject = hash(json!(["settle", r.subject, amount]).to_string());
        review_trial(
            &s.app.identity,
            &t.review_key,
            c.proof.as_deref().ok_or(S::FORBIDDEN)?,
            &t.trial,
            &subject,
            now(),
        )
        .map_err(|_| S::FORBIDDEN)?;
        r.balance.settle(amount).map_err(|_| S::CONFLICT)?;
        r.state = StateV1::Settled;
        close(&mut s, &r, "settled").await?;
    } else if c.action == "approve" {
        reserve(&mut s, &mut r, &c).await?;
    } else {
        check(
            c.proof.is_none()
                && (r.state == StateV1::Waiting
                    || (r.state == StateV1::Ready && c.action == "cancel")),
        )?;
        r.balance.stop();
        r.state = StateV1::Cancelled;
        close(&mut s, &r, "cancelled").await?;
    }
    record(s, r, &who, Some((&c.command_id, &fp))).await
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Work {
    Next {},
    Dispatch { run: String, lease: String },
}

async fn worker(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Json(a): Json<Work>,
) -> Api<Json<Value>> {
    trial(&app)?;
    let (mut s, who, _) = agents::access(&app, &h, &["worker"]).await?;
    let Work::Dispatch { run, lease } = a else {
        let item:Option<Value>=sqlx::query_scalar(
 "UPDATE creation_outbox SET
 lease=CASE WHEN deadline>clock_timestamp() THEN lease ELSE gen_random_uuid() END,
 deadline=CASE WHEN deadline>clock_timestamp() THEN deadline ELSE clock_timestamp()+interval '30 seconds' END
 WHERE run=(SELECT run FROM creation_outbox WHERE result IS NULL ORDER BY run LIMIT 1)
 RETURNING jsonb_build_object('run',run,'lease',lease)")
 .fetch_optional(&mut *s.tx).await.map_err(offline)?;
        return s.finish(item.unwrap_or(json!({"run":null}))).await;
    };
    id(&run)?;
    id(&lease)?;
    let (product,result,current):(String,Option<String>,bool)=sqlx::query_as("SELECT product,result,deadline>clock_timestamp() FROM creation_outbox WHERE run=$1::uuid AND lease=$2::uuid")
 .bind(&run).bind(&lease).fetch_optional(&mut *s.tx).await.map_err(offline)?.ok_or(S::CONFLICT)?;
    if let Some(state) = result {
        return s.finish(json!({"state":state})).await;
    }
    check(current)?;
    let mut r = load(&mut s, &product, &run).await?;
    check(r.state == StateV1::Ready && r.balance.reserved == r.maximum)?;
    let state = if r.expires > now()
        && quote(&mut s, &r)
            .await
            .is_ok_and(|v| v == (r.subject.clone(), r.maximum))
    {
        offline_dispatch(&mut r.balance)
    } else {
        r.balance.stop();
        StateV1::Cancelled
    };
    r.state = state;
    close(
        &mut s,
        &r,
        if state == StateV1::Blocked {
            "blocked"
        } else {
            "cancelled"
        },
    )
    .await?;
    record(s, r, &who, None).await
}
