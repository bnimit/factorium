//! Owner-only discovery. A trial never issues a build grant or a provider request.
use super::*;
use axum::routing::post;
use factorium_domain::creation::IntentV1;

pub(super) fn routes() -> Router<Arc<App>> {
    Router::new()
        .route("/v1/products/{id}/trials", get(current).post(create))
        .route("/v1/products/{id}/trials/{run}", get(view))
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
    let mut s = Session::begin(app, h).await?;
    let d = s.snapshot(product).await?;
    if d["creator"].is_object() && !creator::enabled(app) {
        return Err(S::NOT_FOUND);
    }
    Ok((s, d))
}

pub(in crate::pilot) async fn retire_sources(
    db: &mut PgConnection,
    app: &App,
    id: &str,
) -> Api<()> {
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
    Ok(())
}

pub(in crate::pilot) async fn erase(db: &mut PgConnection, app: &App, id: &str) -> Api<()> {
    retire_sources(db, app, id).await?;
    sqlx::query("UPDATE trial_revisions SET sealed=NULL WHERE product=$1 AND sealed IS NOT NULL")
        .bind(id)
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
    let seq = r["seq"].as_i64().ok_or(BAD)? + 1;
    r["seq"] = json!(seq);
    let id = field(&r, "product")?;
    let run = field(&r, "run")?;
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
        check(seq <= 100 || action == "withdraw_source")?;
        Some(json!(
            s.app.vault.seal(&label(&s, id, run, seq), &r.to_string())?
        ))
    };
    let p = &s.app.policy;
    sqlx::query("INSERT INTO trial_revisions(tenant,project,owner,product,revision,run,seq,command,fingerprint,action,origin,sealed)
        VALUES($1,$2,$3,$4,$5,$6::uuid,$7,$8::uuid,$9,$10,$11,$12)")
        .bind(&p.tenant).bind(&p.project).bind(&p.operator).bind(id).bind(r["revision"].as_i64().ok_or(BAD)?)
        .bind(run).bind(seq).bind(key).bind(fp).bind(action).bind(field(&r,"origin")?).bind(sealed)
        .execute(&mut *s.tx).await.map_err(offline)?;
    audit(&mut s.tx, &p.operator, "trial.changed", fp).await?;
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
    let raw = s.app.vault.open(
        &label(s, id, &run, seq),
        &serde_json::from_value(sealed).map_err(offline)?,
    )?;
    let mut r: Value = serde_json::from_str(&raw).map_err(offline)?;
    check(
        r["revision"] == d["revision"] && r["product"] == id && r["run"] == run && r["seq"] == seq,
    )?;
    memory::project_evidence(s, &mut r).await?;
    contract::project_scope(&mut r);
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
    if !matches!(a.mode.as_str(), "manual" | "simulated" | "live")
        || !uuid(&a.note_ref)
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
    s.finish(json!({"current":current})).await
}
async fn view(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path((id, run)): Path<(String, String)>,
) -> Api<Json<Value>> {
    let (mut s, d) = access(&app, &h, &id, false).await?;
    let r = load(&mut s, &d, Some(&run)).await?;
    s.finish(r).await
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
        "SELECT jsonb_build_object('seq',seq,'action',action,'origin',origin,'at',saved)
        FROM trial_revisions WHERE product=$1 AND run=$2::uuid AND seq>$3 ORDER BY seq",
    )
    .bind(id)
    .bind(run)
    .bind(i64::from(after))
    .fetch_all(&mut *s.tx)
    .await
    .map_err(offline)?;
    s.finish(json!({"cursor":r["seq"],"events":items})).await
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
    if !matches!(c.action.as_str(), "withdraw" | "delete" | "withdraw_source") {
        check(d["expired"] != true && d["creator"]["phase"] != "paused")?;
        if r["origin"] == "simulated" && c.action != "correct" {
            check(
                r["suggestion"]["generation"] == s.generation
                    && r["suggestion"]["prompt"] == prompts::turn(&mut s, "intake", true).await?.0,
            )?;
        }
    }
    r.as_object_mut().ok_or(BAD)?.remove("subject_digest");
    match c.action.as_str() {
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
            if matches!(c.action.as_str(), "correct" | "withdraw" | "delete") {
                memory::forget_evidence(&mut s, &r, None).await?;
                contract::invalidate_scope(&mut r);
                r["assessment"] = Value::Null;
                r["needs"] = json!([]);
                r["hypotheses"] = json!([]);
            }
        }
    }
    // Source text is only in the separately erasable evidence records.
    r.as_object_mut().ok_or(BAD)?.remove("research");
    r.as_object_mut().ok_or(BAD)?.remove("terms");
    append(s, r, &c.command_id, &fp, &c.action).await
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
