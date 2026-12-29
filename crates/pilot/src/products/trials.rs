//! Owner-only discovery. Offline previews do not issue production grants or provider requests.
#[path = "local_build.rs"]
mod local_build;
#[path = "local_plan.rs"]
mod local_plan;
#[path = "local_revision.rs"]
mod local_revision;
use super::tasks::{iteration::repair, trial_plan};
use super::*;
use axum::routing::post;
use factorium_domain::creation::IntentV1;

pub(super) fn routes() -> Router<Arc<App>> {
    Router::new()
        .route("/v1/products/local-builder", post(local_build::worker))
        .route("/v1/products/trial-worker", post(preflight))
        .route(
            "/v1/products/trial-review",
            get(review_queue).post(review_design),
        )
        .route("/v1/products/{id}/trials", get(current).post(create))
        .route("/v1/products/{id}/trials/{run}", get(view))
        .route("/v1/products/{id}/trials/{run}/package", get(package))
        .route("/v1/products/{id}/trials/{run}/events", get(events))
        .route("/v1/products/{id}/trials/{run}/commands", post(command))
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Start {
    command_id: String,
    expected_revision: i64,
    note_ref: String,
    confirmed: bool,
    mode: String,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Command {
    command_id: String,
    expected_seq: i64,
    subject_digest: String,
    action: String,
    payload: Value,
}

async fn access<'a>(
    app: &'a App,
    h: &HeaderMap,
    product: &str,
    write: bool,
) -> Api<(Session<'a>, Value)> {
    headers(app, h, write)?;
    let mut s = Session::begin(app, h).await?;
    let d = s.snapshot(product).await?;
    if d["creator"].is_object() && !creator::enabled(app) {
        return Err(S::NOT_FOUND);
    }
    Ok((s, d))
}

fn headers(app: &App, h: &HeaderMap, write: bool) -> Api<()> {
    if !app.policy.products.as_ref().is_some_and(|p| p.trials) {
        return Err(S::NOT_FOUND);
    }
    for name in [
        "origin",
        "host",
        "x-factorium",
        "authorization",
        "sec-fetch-site",
        "content-type",
    ] {
        if h.get_all(name).iter().count() > 1 {
            return Err(S::FORBIDDEN);
        }
    }
    if let Some(origin) = h.get("origin") {
        let host = h
            .get("host")
            .and_then(|v| v.to_str().ok())
            .ok_or(S::FORBIDDEN)?;
        let scheme = if cfg!(debug_assertions) {
            "http"
        } else {
            "https"
        };
        if origin.as_bytes() != format!("{scheme}://{host}").as_bytes() {
            return Err(S::FORBIDDEN);
        }
    }
    if write
        && h.get("content-type")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(';').next())
            != Some("application/json")
    {
        return Err(S::UNSUPPORTED_MEDIA_TYPE);
    }
    Ok(())
}

pub(in crate::pilot) async fn retire_sources(
    db: &mut PgConnection,
    app: &App,
    id: &str,
) -> Api<()> {
    clear_material(db, app, id, false).await
}

pub(in crate::pilot) async fn erase(db: &mut PgConnection, app: &App, id: &str) -> Api<()> {
    clear_material(db, app, id, true).await
}

// Parent writes can be authorized by an engineer. Scope only the erasure to
// the product owner. The caller's command receipt uses its original RLS role.
async fn clear_material(
    db: &mut PgConnection,
    app: &App,
    id: &str,
    include_intake: bool,
) -> Api<()> {
    let prior: Option<String> =
        sqlx::query_scalar("SELECT current_setting('factorium.product_owner',true)")
            .fetch_one(&mut *db)
            .await
            .map_err(offline)?;
    sqlx::query("SELECT set_config('factorium.product_owner',$1,true)")
        .bind(&app.policy.operator)
        .execute(&mut *db)
        .await
        .map_err(offline)?;
    sqlx::query("UPDATE trial_evidence SET sealed=NULL WHERE product=$1 AND sealed IS NOT NULL")
        .bind(id)
        .execute(&mut *db)
        .await
        .map_err(offline)?;
    if include_intake {
        sqlx::query(
            "UPDATE trial_revisions SET sealed=NULL WHERE product=$1 AND sealed IS NOT NULL",
        )
        .bind(id)
        .execute(&mut *db)
        .await
        .map_err(offline)?;
    }
    sqlx::query("SELECT set_config('factorium.product_owner',$1,true)")
        .bind(prior)
        .execute(db)
        .await
        .map_err(offline)?;
    Ok(())
}

pub(super) async fn purge(s: &mut Session<'_>) -> Api<()> {
    sqlx::query("UPDATE trial_revisions r SET sealed=NULL WHERE sealed IS NOT NULL AND NOT EXISTS
        (SELECT 1 FROM discovery_versions d WHERE d.id=r.product AND d.owner=r.owner
          AND d.revision=r.revision AND d.content IS NOT NULL AND d.saved>now()-interval '30 days')")
        .execute(&mut *s.tx).await.map_err(offline)?;
    sqlx::query("UPDATE trial_evidence e SET sealed=NULL WHERE e.sealed IS NOT NULL AND
        (expires<=extract(epoch from clock_timestamp()) OR NOT EXISTS
        (SELECT 1 FROM trial_revisions r WHERE r.product=e.product AND r.run=e.run AND r.sealed IS NOT NULL))")
        .execute(&mut *s.tx).await.map_err(offline)?;
    Ok(())
}

// Hints select clarification questions only. Never infer permission or replace a requirement.
fn questions(note: &str) -> (bool, Vec<&'static str>) {
    let lower = note.to_lowercase();
    let has = |terms: &[&str]| terms.iter().any(|t| lower.contains(t));
    let audio = lower
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| matches!(word, "voice" | "voices" | "voicenotes" | "voicenote"))
        || has(&[
            "recording",
            "audio",
            "microphone",
            "speak ",
            "spoken",
            "dictat",
            "transcri",
        ]);
    let device = has(&[
        "android",
        "ios app",
        "iphone",
        "native app",
        "bluetooth",
        "camera",
        "gps",
        "cloud sync",
    ]);
    let mut q = Vec::new();
    if has(&["tomorrow", "next week", "next friday", "yesterday"])
        || lower
            .as_bytes()
            .windows(3)
            .any(|w| w[0].is_ascii_digit() && matches!(w[1], b'/' | b'-') && w[2].is_ascii_digit())
    {
        q.push("Which exact date and time zone do you mean?");
    }
    if audio {
        q.extend([
            "Must recording work offline?",
            "Should transcription be excluded, optional or required?",
            "Which recordings and labels must stay private on the device?",
            "How should automatic grouping work and how can you correct a label?",
        ]);
    }
    if device {
        q.push("Which device features are essential, and which must stay out?");
    }
    if has(&["split", "currency", "cents", "expenses"]) {
        q.extend([
            "Which currency and rounding rule should apply?",
            "Who is eligible for each share?",
        ]);
    }
    q.extend([
        "Who will use this and what should they accomplish first?",
        "What would a successful example look like?",
        "What must the product never do?",
    ]);
    (audio || device, q)
}

fn update_questions(r: &mut Value) -> Api<()> {
    let answers = r["answers"].as_array().ok_or(BAD)?;
    let qs = r["questions"].as_array().ok_or(BAD)?;
    let skipped = answers.iter().filter(|v| v.is_null()).count();
    let device_answer = answers
        .iter()
        .filter_map(Value::as_str)
        .any(|a| questions(a).0);
    let next = qs.get(answers.len()).filter(|_| skipped < 3).cloned();
    let unknowns: Vec<_> = qs
        .iter()
        .enumerate()
        .filter(|(i, _)| answers.get(*i).is_none_or(Value::is_null))
        .map(|(_, q)| q.clone())
        .collect();
    if device_answer {
        r["planning_only"] = json!(true);
    }
    r["state"] = json!(if next.is_some() {
        "asking"
    } else if unknowns.is_empty() {
        "review"
    } else {
        "provisional"
    });
    r["question"] = json!(next);
    r["unknowns"] = json!(unknowns);
    Ok(())
}

fn apply(r: &mut Value, c: &Command) -> Api<()> {
    let payload = &c.payload;
    let text_action = matches!(c.action.as_str(), "answer" | "correct" | "resolve");
    let text = payload["text"].as_str().unwrap_or_default();
    if (text_action && (!creator::safe(text) || payload != &json!({"text":text})))
        || (!text_action && payload != &json!({}))
    {
        return Err(BAD);
    }
    let unsure = matches!(
        text.trim().to_ascii_lowercase().as_str(),
        "unsure" | "skip" | "unknown" | "not sure" | "i don't know" | "i’m unsure"
    );
    if unsure && c.action != "answer" {
        return Err(BAD);
    }
    match c.action.as_str() {
        "delete" | "withdraw" => return Ok(()),
        "resume" => {
            check(r["paused"] == true)?;
            r["paused"] = json!(false);
            return Ok(());
        }
        "pause" => {
            check(r["paused"] == false)?;
            r["paused"] = json!(true);
            return Ok(());
        }
        _ => check(r["paused"] == false)?,
    }
    match c.action.as_str() {
        "answer" | "skip" => {
            check(r["state"] == "asking")?;
            r["answers"].as_array_mut().ok_or(BAD)?.push(if unsure {
                Value::Null
            } else {
                payload["text"].clone()
            });
        }
        "resolve" => {
            let slot = r["answers"]
                .as_array_mut()
                .ok_or(BAD)?
                .iter_mut()
                .find(|a| a.is_null())
                .ok_or(S::CONFLICT)?;
            *slot = json!(text);
        }
        "correct" => {
            r["prior_exclusions"] = definition::trial_terms(r)["exclusions"].clone();
            r["summary"] = json!(text);
            r["origin"] = json!("manual");
            r["confidence"] = json!("unconfirmed");
            let (device, qs) = questions(&format!("{} {text}", field(r, "note")?));
            r["questions"] = json!(qs);
            r["planning_only"] = json!(device);
            r["answers"] = json!([]);
            r["quotes"] = json!(IntentV1::draft(field(r, "note")?).quotes);
            r["suggestion"] = Value::Null;
        }
        "confirm" => {
            check(r["state"] == "review" && r["unknowns"] == json!([]))?;
            r["state"] = json!("confirmed");
            r["confidence"] = json!("owner_confirmed");
            return Ok(());
        }
        _ => return Err(BAD),
    }
    update_questions(r)
}

pub(super) fn label(s: &Session<'_>, product: &str, run: &str, seq: i64) -> String {
    let p = &s.app.policy;
    format!(
        "trial/{}/{}/{}/{product}/{run}/{seq}",
        p.tenant, p.project, p.operator
    )
}

async fn replay(s: &mut Session<'_>, key: &str, fp: &str) -> Api<Option<Value>> {
    if !uuid(key) || key != key.to_ascii_lowercase() {
        return Err(BAD);
    }
    let old: Option<(String, String, i64)> = sqlx::query_as(
        "SELECT fingerprint,run::text,seq FROM trial_revisions WHERE command=$1::uuid",
    )
    .bind(key)
    .fetch_optional(&mut *s.tx)
    .await
    .map_err(offline)?;
    if let Some((fingerprint, run, seq)) = old {
        check(fingerprint == fp)?;
        return Ok(Some(json!({"run":run,"seq":seq})));
    }
    Ok(None)
}

async fn append(
    mut s: Session<'_>,
    mut r: Value,
    key: &str,
    fp: &str,
    action: &str,
) -> Api<Json<Value>> {
    // Never persist transient evidence or read digests in any command path.
    for key in [
        "terms",
        "research",
        "subject_digest",
        "source_work",
        "verification_target",
        "handoff",
        "repair_work",
        "can_sketch",
        "has_reviewer",
        "can_build_local",
    ] {
        r.as_object_mut().ok_or(BAD)?.remove(key);
    }
    let seq = r["seq"].as_i64().ok_or(BAD)? + 1;
    r["seq"] = json!(seq);
    let id = field(&r, "product")?;
    let run = field(&r, "run")?;
    if action != "review_work" {
        sqlx::query("UPDATE trial_outbox SET result='cancelled' WHERE product=$1 AND run=$2::uuid AND result IS NULL")
            .bind(id).bind(run).execute(&mut *s.tx).await.map_err(offline)?;
    } else {
        sqlx::query("UPDATE trial_outbox SET result='cancelled' WHERE product=$1 AND run=$2::uuid AND result IS NULL AND effect<>$3::uuid")
            .bind(id).bind(run).bind(key).execute(&mut *s.tx).await.map_err(offline)?;
    }
    let terminal = matches!(action, "withdraw" | "delete");
    let sealed = if terminal {
        sqlx::query("UPDATE trial_revisions SET sealed=NULL WHERE product=$1 AND run=$2::uuid")
            .bind(id)
            .bind(run)
            .execute(&mut *s.tx)
            .await
            .map_err(offline)?;
        None
    } else {
        check(seq <= 100 || matches!(action, "withdraw_source" | "withdraw_design" | "preflight"))?;
        Some(json!(
            s.app.vault.seal(&label(&s, id, run, seq), &r.to_string())?
        ))
    };
    let p = &s.app.policy;
    let effect = match action {
        "preflight" | "review_work" => r["tasks"]["effect"].as_str(),
        "repair_incident" => r["incident"]["proof"]["receipt"]["effect"].as_str(),
        "record_stage" | "submit_patch" | "critique" | "diagnose" | "repair_patch" => {
            r["tasks"]["effects"]
                .as_array()
                .and_then(|a| a.last())
                .and_then(Value::as_str)
        }
        _ => None,
    };
    sqlx::query("INSERT INTO trial_revisions(tenant,project,owner,product,revision,run,seq,command,fingerprint,action,origin,sealed,effect)
        VALUES($1,$2,$3,$4,$5,$6::uuid,$7,$8::uuid,$9,$10,$11,$12,$13::uuid)")
        .bind(&p.tenant).bind(&p.project).bind(&p.operator).bind(id).bind(r["revision"].as_i64().ok_or(BAD)?)
        .bind(run).bind(seq).bind(key).bind(fp).bind(action).bind(field(&r,"origin")?).bind(sealed).bind(effect)
        .execute(&mut *s.tx).await.map_err(offline)?;
    let actor = if action == "preflight" {
        &p.products
            .as_ref()
            .and_then(|p| p.agents.as_ref())
            .ok_or(BAD)?
            .worker
    } else if action == "local_qa" {
        p.products
            .as_ref()
            .and_then(|v| v.evaluator.as_deref())
            .ok_or(BAD)?
    } else if action == "local_critique" {
        p.products
            .as_ref()
            .and_then(|v| v.design_evaluator.as_deref())
            .ok_or(BAD)?
    } else if action == "local_worker" {
        p.products
            .as_ref()
            .and_then(|v| v.build_broker.as_deref())
            .ok_or(BAD)?
    } else if action == "engineering_review" {
        field(&r["design"]["engineering"], "actor")?
    } else {
        &p.operator
    };
    audit(&mut s.tx, actor, "trial.changed", fp).await?;
    s.finish(json!({"run":run,"seq":seq})).await
}

async fn load(s: &mut Session<'_>, d: &Value, requested: Option<&str>) -> Api<Value> {
    let id = field(d, "id")?;
    if requested.is_some_and(|r| !uuid(r)) {
        return Err(S::NOT_FOUND);
    }
    let row: Option<(String, i64, Value)> = sqlx::query_as(
        "SELECT run::text,seq,sealed FROM trial_revisions
        WHERE product=$1 AND revision=$2 AND ($3::uuid IS NULL OR run=$3::uuid)
        AND sealed IS NOT NULL ORDER BY seq DESC LIMIT 1",
    )
    .bind(id)
    .bind(d["revision"].as_i64().ok_or(BAD)?)
    .bind(requested)
    .fetch_optional(&mut *s.tx)
    .await
    .map_err(offline)?;
    let Some((run, seq, sealed)) = row else {
        return if requested.is_some() {
            Err(S::NOT_FOUND)
        } else {
            Ok(Value::Null)
        };
    };
    let continuous: bool = sqlx::query_scalar(
        "SELECT count(*)=$3 AND max(seq)=$3 FROM trial_revisions WHERE product=$1 AND run=$2::uuid",
    )
    .bind(id)
    .bind(&run)
    .bind(seq)
    .fetch_one(&mut *s.tx)
    .await
    .map_err(offline)?;
    check(continuous)?;
    let raw = s.app.vault.open(
        &label(s, id, &run, seq),
        &serde_json::from_value(sealed).map_err(offline)?,
    )?;
    let mut r: Value = serde_json::from_str(&raw).map_err(offline)?;
    check(
        r["revision"] == d["revision"] && r["product"] == id && r["run"] == run && r["seq"] == seq,
    )?;
    if r["local"].is_object() || r["contract"]["confirmed"] == true {
        r["has_reviewer"] = json!(
            s.app
                .policy
                .products
                .as_ref()
                .and_then(|p| p.engineering_lead.as_ref())
                .is_some_and(|who| who != &s.app.policy.operator)
        );
    }
    if r["local"].is_object() {
        local_plan::refresh(s, &mut r).await?;
        r["can_build_local"] = json!(local_build::enabled(s.app));
        if r["local"]["build"].is_object() {
            local_build::expire(&mut r["local"]["build"])?;
        }
        r["subject_digest"] = json!(hash(json!([s.app.pin, s.generation, r]).to_string()));
        return Ok(r);
    }
    memory::project_evidence(s, &mut r).await?;
    contract::project_scope(&mut r);
    if r["design"].is_object() && !architecture::current_sketch(&r) {
        for k in ["design", "tasks", "quote"] {
            r[k] = Value::Null;
        }
    }
    if r["contract"]["confirmed"] == true {
        r["can_sketch"] = json!(
            factorium_domain::product_design::trial_sketch(
                &r["contract"],
                "guided",
                seq + 1,
                now() + 1
            )
            .is_some()
        );
    }
    trial_plan::refresh(s, &mut r).await?;
    if r["tasks"].is_object() {
        repair::refresh(&mut r["tasks"]);
    }
    trial_preview::refresh(&mut r, &s.app.policy.operator);
    r["source_work"] = authoring::trial_source::contexts(&r)?;
    r["verification_target"] = verification::trial_target(s.app, &r)?;
    r["repair_work"] = repair::context(&r)?;
    r["handoff"] = export::trial_package(s.app, &r).map_or(Value::Null, |p| p.info);
    r["subject_digest"] = json!(hash(json!([s.app.pin, s.generation, r]).to_string()));
    Ok(r)
}

async fn create(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path(id): Path<String>,
    raw: Bytes,
) -> Api<Json<Value>> {
    let (mut s, d) = access(&app, &h, &id, true).await?;
    let a: Start = serde_json::from_slice(&raw).map_err(|_| BAD)?;
    let fp = hash(json!(["trial.start", id, a]).to_string());
    if let Some(receipt) = replay(&mut s, &a.command_id, &fp).await? {
        return s.finish(receipt).await;
    }
    if !matches!(
        a.mode.as_str(),
        "manual" | "simulated" | "live" | "local_web" | "local_history"
    ) || !uuid(&a.note_ref)
        || a.expected_revision < 1
    {
        return Err(BAD);
    }
    check(
        a.confirmed
            && a.note_ref == id
            && d["revision"] == a.expected_revision
            && d["expired"] != true
            && d["creator"]["phase"] != "paused",
    )?;
    check(load(&mut s, &d, None).await?.is_null())?;
    let note = field(&d, "note")?;
    if !discovery::permitted(note) {
        return Err(BAD);
    }
    if sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM trial_revisions WHERE product=$1 AND action='start'",
    )
    .bind(&id)
    .fetch_one(&mut *s.tx)
    .await
    .map_err(offline)?
        >= 100
    {
        return Err(S::INSUFFICIENT_STORAGE);
    }
    let (device, qs) = questions(note);
    let mut r = json!({"schema":"trial.intake.v1","run":a.command_id,"product":id,"revision":a.expected_revision,"seq":0,
        "note":note,"summary":note,"quotes":IntentV1::draft(note).quotes,"questions":qs,"answers":[],"paused":false,
        "confidence":"unconfirmed","planning_only":device,"dispatch":false,"origin":"manual","requested":a.mode,
        "blocked":a.mode=="live"});
    if matches!(a.mode.as_str(), "local_web" | "local_history") {
        check(d["creator"].is_object())?;
        // Never silently replace requirements from a separately edited brief.
        if d["creator"]["intent"] != json!(IntentV1::draft(note))
            || d["creator"]["answers"]
                .as_array()
                .is_none_or(|a| !a.is_empty())
        {
            r["planning_only"] = json!(true);
        }
        local_plan::start(&mut s, &mut r, a.mode == "local_history").await?;
        return append(s, r, &a.command_id, &fp, "start").await;
    }
    if a.mode == "simulated" {
        let q = &d["creator"]["suggestion"];
        check(
            creator::simulated(&app)
                && q["run"].is_string()
                && q["generation"] == s.generation
                && q["prompt"] == prompts::turn(&mut s, "intake", true).await?.0,
        )?;
        r["origin"] = json!("simulated");
        r["suggestion"] = q.clone();
        r["summary"] = q["summary"].clone();
        r["quotes"] = q["quotes"].clone();
        r["questions"]
            .as_array_mut()
            .ok_or(BAD)?
            .insert(0, q["question"].clone());
    }
    update_questions(&mut r)?;
    append(s, r, &a.command_id, &fp, "start").await
}

async fn current(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path(id): Path<String>,
) -> Api<Json<Value>> {
    let (mut s, d) = access(&app, &h, &id, false).await?;
    let current = load(&mut s, &d, None).await?;
    s.finish(json!({"current":local_revision::project(current)}))
        .await
}
async fn view(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path((id, run)): Path<(String, String)>,
) -> Api<Json<Value>> {
    let (mut s, d) = access(&app, &h, &id, false).await?;
    let r = load(&mut s, &d, Some(&run)).await?;
    s.finish(local_revision::project(r)).await
}
async fn package(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path((id, run)): Path<(String, String)>,
) -> Api<Json<Value>> {
    let (mut s, d) = access(&app, &h, &id, false).await?;
    let r = load(&mut s, &d, Some(&run)).await?;
    check(d["expired"] != true && d["creator"]["phase"] != "paused")?;
    if r["local"].is_object() {
        check(
            local_build::enabled(&app)
                && r["paused"] == false
                && r["local"]["delivery"].is_string(),
        )?;
        let mut package = export::local_package(&r["local"]["accepted"])?;
        check(package.info["digest"] == r["local"]["delivery"])?;
        package.info["archive"] = json!(package.archive);
        return s.finish(package.info).await;
    }
    let package = export::trial_package(&app, &r)?;
    check(r["tasks"]["delivery"] == package.info["digest"])?;
    let mut out = package.info;
    out["archive"] = json!(package.archive);
    s.finish(out).await
}
async fn events(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path((id, run)): Path<(String, String)>,
    RawQuery(q): RawQuery,
) -> Api<Json<Value>> {
    let (mut s, d) = access(&app, &h, &id, false).await?;
    let after = match q {
        None => 0,
        Some(q) => q
            .strip_prefix("after=")
            .and_then(|v| v.parse::<u32>().ok())
            .ok_or(BAD)?,
    };
    let r = load(&mut s, &d, Some(&run)).await?;
    check(i64::from(after) <= r["seq"].as_i64().ok_or(BAD)?)?;
    let items: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('seq',seq,'action',action,'origin',origin,'at',saved,
        'role',CASE action WHEN 'engineering_review' THEN 'lead' WHEN 'preflight' THEN 'worker'
        WHEN 'local_qa' THEN 'qa' WHEN 'local_critique' THEN 'review' WHEN 'local_worker' THEN 'builder' ELSE 'creator' END,
        'decision',fingerprint,'effect',effect)
        FROM trial_revisions WHERE product=$1 AND run=$2::uuid AND seq>$3 ORDER BY seq",
    )
    .bind(id)
    .bind(run)
    .bind(i64::from(after))
    .fetch_all(&mut *s.tx)
    .await
    .map_err(offline)?;
    s.finish(json!({"schema":"creator.trial.v2","cursor":r["seq"],"events":items}))
        .await
}
async fn command(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path((id, run)): Path<(String, String)>,
    raw: Bytes,
) -> Api<Json<Value>> {
    let (mut s, d) = access(&app, &h, &id, true).await?;
    let c: Command = serde_json::from_slice(&raw).map_err(|_| BAD)?;
    let fp = hash(json!(["trial.command", id, run, c]).to_string());
    if let Some(receipt) = replay(&mut s, &c.command_id, &fp).await? {
        return s.finish(receipt).await;
    }
    if c.expected_seq < 1 || !candidate::digest(&c.subject_digest) {
        return Err(BAD);
    }
    let mut r = load(&mut s, &d, Some(&run)).await?;
    check(r["seq"] == c.expected_seq && r["subject_digest"] == c.subject_digest)?;
    if r["local"].is_object() {
        if !matches!(c.action.as_str(), "withdraw" | "delete") {
            check(d["expired"] != true && d["creator"]["phase"] != "paused")?;
        }
        local_plan::action(&app, &mut r, &c.action, c.payload)?;
        return append(s, r, &c.command_id, &fp, &c.action).await;
    }
    if !matches!(
        c.action.as_str(),
        "withdraw" | "delete" | "withdraw_source" | "withdraw_design"
    ) {
        check(d["expired"] != true && d["creator"]["phase"] != "paused")?;
        if r["origin"] == "simulated" && c.action != "correct" {
            check(
                r["suggestion"]["generation"] == s.generation
                    && r["suggestion"]["prompt"] == prompts::turn(&mut s, "intake", true).await?.0,
            )?;
        }
    }
    match c.action.as_str() {
        "export_version" => {
            let info = r["handoff"].clone();
            check(
                info.is_object()
                    && r["tasks"]["delivery"].is_null()
                    && c.payload == json!({"digest":info["digest"],"consent":true}),
            )?;
            trial_plan::advance(&mut r, "documentation", json!({"guide":info["guide"]}))?;
            trial_plan::advance(&mut r, "export", json!({"archive":info["digest"]}))?;
            r["tasks"]["delivery"] = info["digest"].clone();
        }
        "share_replay" => {
            let w = &r["tasks"];
            check(
                r["handoff"].is_object()
                    && w["delivery"] == r["handoff"]["digest"]
                    && w["replay_consent"].is_null()
                    && c.payload == json!({"snapshot":w["accepted"]["digest"],"consent":true}),
            )?;
            r["tasks"]["replay_consent"] = json!(true);
        }
        "confirm_reproduction" => {
            let info = r["handoff"].clone();
            check(
                info["independent"] == "attested"
                    && r["tasks"]["delivery"] == info["digest"]
                    && r["tasks"]["replay_consent"] == true
                    && c.payload == json!({"digest":info["digest"],"statement":info["statement"]}),
            )?;
            trial_plan::advance(
                &mut r,
                "reproduction",
                json!({"statement":hash(info["statement"].to_string())}),
            )?;
        }
        "accept_version" | "backup_version" | "restore_previous" => {
            trial_versions::action(&mut r, &c.action, c.payload)?
        }
        "open_preview" | "try_input" | "apply_frame" | "close_preview" => {
            trial_preview::action(s.app, &mut r, &c.action, c.payload, &c.command_id)?;
        }
        "diagnose" | "approve_repair" | "repair_patch" | "retry_checks" | "repair_incident" => {
            repair::action(s.app, &mut r, &c.action, c.payload)?
        }
        "critique" | "evaluate_source" => {
            verification::trial_action(s.app, &mut r, &c.action, c.payload)?
        }
        "submit_patch" | "begin_change" => {
            authoring::trial_source::action(s.app, &mut r, &c.action, c.payload)?;
        }
        "plan_work" | "review_work" | "record_stage" => {
            trial_plan::action(&mut s, &mut r, &c.action, c.payload, &c.command_id).await?;
        }
        "draft_design" | "approve_design" | "withdraw_design" => {
            let p = &app.policy;
            architecture::trial_design(
                &mut r,
                &c.action,
                c.payload,
                &p.operator,
                p.products
                    .as_ref()
                    .and_then(|p| p.engineering_lead.as_deref()),
            )?;
        }
        "save_scope" | "confirm_scope" => {
            contract::trial_scope(&mut r, &c.action, c.payload)?;
        }
        "approve_snapshot" | "cite" | "hypothesis" | "withdraw_source" | "assess" => {
            check(
                r["state"] == "confirmed"
                    && (r["paused"] == false || c.action == "withdraw_source"),
            )?;
            research::trial_action(&mut s, &mut r, &c.action, c.payload).await?;
            contract::invalidate_scope(&mut r);
        }
        _ => {
            apply(&mut r, &c)?;
            if c.action == "pause" && r["tasks"]["state"] == "queued" {
                r["tasks"]["state"] = json!("cancelled");
            }
            if matches!(c.action.as_str(), "correct" | "withdraw" | "delete") {
                memory::forget_evidence(&mut s, &r, None).await?;
                contract::invalidate_scope(&mut r);
                r["assessment"] = Value::Null;
                r["needs"] = json!([]);
                r["hypotheses"] = json!([]);
            }
        }
    }
    trial_preview::refresh(&mut r, &s.app.policy.operator);
    append(s, r, &c.command_id, &fp, &c.action).await
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Decision {
    product: String,
    run: String,
    expected_seq: i64,
    command_id: String,
    digest: String,
    approve: bool,
    reason: String,
}

async fn reviewer<'a>(app: &'a App, h: &HeaderMap, write: bool) -> Api<(Session<'a>, String)> {
    headers(app, h, write)?;
    let s = Session::authenticate(app, h, Access::DesignLead).await?;
    let who = app.assertion(h)?.sub;
    if who == app.policy.operator {
        return Err(S::FORBIDDEN);
    }
    Ok((s, who))
}

async fn pending(s: &mut Session<'_>, d: &Value, r: &Value) -> Api<bool> {
    if r["local"].is_object() {
        return Ok(d["expired"] != true
            && d["creator"]["phase"] != "paused"
            && architecture::local_current(r));
    }
    if d["expired"] == true
        || d["creator"]["phase"] == "paused"
        || (d["creator"].is_object() && !creator::enabled(s.app))
        || r["paused"] != false
        || r["design"]["state"] != "pending"
        || r["design"]["creator"]["digest"] != r["design"]["digest"]
        || !architecture::current_sketch(r)
    {
        return Ok(false);
    }
    if r["origin"] == "simulated"
        && (r["suggestion"]["generation"] != s.generation
            || r["suggestion"]["prompt"] != prompts::turn(s, "intake", true).await?.0)
    {
        return Ok(false);
    }
    Ok(true)
}

async fn review_queue(State(app): State<Arc<App>>, h: HeaderMap) -> Api<Json<Value>> {
    let (mut s, _) = reviewer(&app, &h, false).await?;
    let mut items = vec![];
    for row in s.book(json!({"op":"index"})).await?.as_array().ok_or(BAD)? {
        let d = s.snapshot(field(row, "id")?).await?;
        let r = load(&mut s, &d, None).await?;
        if pending(&mut s, &d, &r).await? {
            items.push(json!({"product":r["product"],"run":r["run"],"expected_seq":r["seq"],"design":r["design"]}));
        }
    }
    let valid_for = s.until.saturating_sub(now());
    s.finish(json!({"items":items,"valid_for":valid_for})).await
}

async fn review_design(State(app): State<Arc<App>>, h: HeaderMap, raw: Bytes) -> Api<Json<Value>> {
    let (mut s, who) = reviewer(&app, &h, true).await?;
    let a: Decision = serde_json::from_slice(&raw).map_err(|_| BAD)?;
    let fp = hash(json!(["trial.review", who, a]).to_string());
    let d = s.snapshot(&a.product).await?;
    if let Some(receipt) = replay(&mut s, &a.command_id, &fp).await? {
        return s.finish(receipt).await;
    }
    if !creator::safe(&a.reason) {
        return Err(BAD);
    }
    let mut r = load(&mut s, &d, Some(&a.run)).await?;
    check(
        pending(&mut s, &d, &r).await?
            && r["seq"] == a.expected_seq
            && r["design"]["digest"] == a.digest,
    )?;
    r["design"]["state"] = json!(if a.approve { "reviewed" } else { "declined" });
    r["design"]["engineering"] =
        json!({"digest":a.digest,"actor":who,"at":now(),"reason":a.reason,"approve":a.approve});
    if r["local"].is_object() {
        local_plan::reviewed(&mut r, a.approve)?;
    }
    append(s, r, &a.command_id, &fp, "engineering_review").await
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Job {
    Next {},
    Dispatch { run: String, lease: String },
}

async fn preflight(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Json(job): Json<Job>,
) -> Api<Json<Value>> {
    headers(&app, &h, true)?;
    let (mut s, _, _) = agents::access(&app, &h, &["worker"]).await?;
    let Job::Dispatch { run: effect, lease } = job else {
        let item:Option<Value>=sqlx::query_scalar("UPDATE trial_outbox SET
            lease=CASE WHEN deadline>clock_timestamp() THEN lease ELSE gen_random_uuid() END,
            deadline=CASE WHEN deadline>clock_timestamp() THEN deadline ELSE clock_timestamp()+interval '30 seconds' END
            WHERE effect=(SELECT effect FROM trial_outbox WHERE result IS NULL ORDER BY deadline NULLS FIRST, effect LIMIT 1)
            RETURNING jsonb_build_object('run',effect,'lease',lease)")
            .fetch_optional(&mut *s.tx).await.map_err(offline)?;
        return s.finish(item.unwrap_or(json!({"run":null}))).await;
    };
    if !uuid(&effect) || !uuid(&lease) {
        return Err(BAD);
    }
    let (product,run,seq,plan,result,current):(String,String,i64,String,Option<String>,bool)=sqlx::query_as(
        "SELECT product,run::text,seq,plan,result,deadline>clock_timestamp() FROM trial_outbox WHERE effect=$1::uuid AND lease=$2::uuid")
        .bind(&effect).bind(&lease).fetch_optional(&mut *s.tx).await.map_err(offline)?.ok_or(S::CONFLICT)?;
    if let Some(result) = result {
        return s.finish(json!({"state":result})).await;
    }
    check(current)?;
    let mut valid = None;
    match s.snapshot(&product).await {
        Ok(d) => match load(&mut s, &d, Some(&run)).await {
            Ok(r)
                if r["seq"] == seq
                    && r["tasks"]["digest"] == plan
                    && r["tasks"]["state"] == "queued"
                    && r["tasks"]["effect"] == effect
                    && r["paused"] == false
                    && d["expired"] != true =>
            {
                valid = Some(r)
            }
            Err(e) if e != S::NOT_FOUND && e != S::CONFLICT => return Err(e),
            _ => {}
        },
        Err(e) if e != S::NOT_FOUND => return Err(e),
        _ => {}
    }
    let state = if valid.is_some() {
        "blocked"
    } else {
        "cancelled"
    };
    let done=sqlx::query("UPDATE trial_outbox SET result=$3 WHERE effect=$1::uuid AND lease=$2::uuid AND deadline>clock_timestamp() AND result IS NULL")
        .bind(&effect).bind(&lease).bind(state).execute(&mut *s.tx).await.map_err(offline)?;
    check(done.rows_affected() == 1)?;
    if let Some(mut r) = valid {
        r["tasks"]["state"] = json!("blocked");
        let fp = hash(json!(["preflight", effect, plan, state]).to_string());
        let _ = append(s, r, &lease, &fp, "preflight").await?;
        Ok(Json(json!({"state":state})))
    } else {
        s.finish(json!({"state":state})).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clarify_device_and_date_without_inventing_requirements() {
        let (device, qs) = questions("🎧 Speak into a journal on Android, never transcribe.");
        assert!(device && qs[0].contains("offline") && qs[1].contains("excluded"));
        assert!(questions("Delivery due 03/04").1[0].contains("date"));
        assert!(!questions("Count library books").0);
        assert!(!questions("Send an invoice").0);
        let mut draft = json!({"answers":["Require an Android microphone"], "questions":["What is essential?"],"planning_only":false});
        update_questions(&mut draft).unwrap();
        assert_eq!(draft["planning_only"], true);
    }
}
