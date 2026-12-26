//! Owner trials use a separate encrypted data channel. No record or backup
//! enters a work manifest, agent request, event stream or generated tree.
use super::*;
use axum::extract::State;
use factorium_domain::product_design::WalkthroughV1;

fn verified(w: &Value) -> bool {
    let e = &w["evaluation"];
    e["verified"] == true
        && e["state"] == "verified"
        && e["receipt"].is_string()
        && e["target"]["candidate"] == w["inventory"]["digest"]
        && e["target"]["tree"] == w["inventory"]["tree"]
        && e["target"]["distribution"] == w["build"]["distribution"]
        && w["subject"]["grader"] == verification::harness()
        && candidate::creator_tree(w).is_ok_and(|i| i == w["inventory"])
}

fn parent<'a>(app: &App, d: &'a Value) -> Api<&'a Value> {
    let c = &d["creator"];
    let work = &c["work"];
    check(
        creator::simulated(app)
            && c["phase"] == "confirmed"
            && c["walkthrough"]["state"] == "approved"
            && app.policy.products.as_ref().is_some_and(|p| p.preview)
            && work["at"] == d["revision"]
            && work["state"] != "blocked",
    )?;
    let w = if c["change"].is_object() {
        &c["predecessor"]
    } else {
        work
    };
    check(
        verified(w)
            && w["state"] == "approved"
            && w["approved_by"] == app.policy.operator
            && w["subject"]["review"] == c["walkthrough"]["review"]
            && w["subject"]["routes"] == work["subject"]["routes"]
            && w["subject"]["until"].as_u64().is_some_and(|t| t > now()),
    )?;
    Ok(w)
}
fn child(d: &Value) -> bool {
    let c = &d["creator"];
    let w = &c["work"];
    let change = &w["subject"]["change"];
    w["state"] == "approved"
        && w["changed"] == true
        && verified(w)
        && w["evaluation"]["checks"]["increment"] == "pass"
        && change["parent"] == c["predecessor"]["evaluation"]["receipt"]
        && change["tree"] != w["inventory"]["tree"]
}
async fn load(s: &mut Session<'_>, id: &str) -> Api<Value> {
    let row: Option<Value> = sqlx::query_scalar(
        "SELECT sealed FROM creator_previews WHERE product=$1 AND sealed IS NOT NULL FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *s.tx)
    .await
    .map_err(offline)?;
    match row {
        Some(v) => previews::decode(s.app, &format!("creator-preview/{id}"), &v),
        None => Ok(json!({})),
    }
}
async fn save(s: &mut Session<'_>, id: &str, p: &Value, event: &str) -> Api<()> {
    let sealed = json!(
        s.app
            .vault
            .seal(&format!("creator-preview/{id}"), &p.to_string())?
    );
    let policy = &s.app.policy;
    sqlx::query("INSERT INTO creator_previews VALUES($1,$2,$3,$4,$5) ON CONFLICT(tenant,project,owner,product) DO UPDATE SET sealed=excluded.sealed")
        .bind(&policy.tenant).bind(&policy.project).bind(&policy.operator).bind(id).bind(sealed)
        .execute(&mut *s.tx).await.map_err(offline)?;
    tasks::iteration::event(s, id, 0, "uat", event, None).await
}
pub(super) async fn erase(s: &mut Session<'_>, id: &str) -> Api<()> {
    sqlx::query("UPDATE creator_previews SET sealed=NULL WHERE product=$1")
        .bind(id)
        .execute(&mut *s.tx)
        .await
        .map_err(offline)?;
    Ok(())
}
pub(super) async fn suspend(s: &mut Session<'_>, id: &str) -> Api<()> {
    let mut p = load(s, id).await?;
    if p["root"].is_string() && p["state"] != "revoked" {
        p["job"] = Value::Null;
        p["state"] = json!("closed");
        p["until"] = Value::Null;
        save(s, id, &p, "closed").await?;
    }
    Ok(())
}
fn live(p: &Value) -> bool {
    p["until"].as_u64().is_some_and(|t| t > now()) && p["state"] != "revoked"
}
fn version(d: &Value, p: &Value) -> String {
    hash(json!([d["workspace"]["digest"], d["revision"], p]).to_string())
}
fn matched(d: &Value, p: &Value) -> bool {
    p["copy"].is_object()
        && p["copy"]["checks"].is_string()
        && p["copy"]["base"] == p["main"]["digest"]
        && p["copy"]["receipt"] == d["creator"]["work"]["evaluation"]["receipt"]
}
pub(super) async fn accepted(s: &mut Session<'_>, d: &Value) -> Api<(String, Value)> {
    let w = parent(s.app, d)?;
    let p = load(s, field(d, "id")?).await?;
    check(
        live(&p)
            && p["state"] == "ready"
            && p["root"] == w["evaluation"]["receipt"]
            && p["branch"] == "changed"
            && child(d)
            && p["accepted"] == d["creator"]["work"]["evaluation"]["receipt"]
            && p["main"]
                == snapshot(
                    d,
                    p["main"]["revision"].as_u64().ok_or(BAD)?,
                    field(&p["main"], "value")?,
                ),
    )?;
    Ok((version(d, &p), p["main"].clone()))
}

pub(super) async fn projection(s: &mut Session<'_>, d: &Value) -> Api<(String, Value)> {
    let Ok(w) = parent(s.app, d) else {
        return Ok((String::new(), json!({"state":"unavailable"})));
    };
    let p = load(s, field(d, "id")?).await?;
    let version = version(d, &p);
    let root = &w["evaluation"]["receipt"];
    if p["root"] != *root || !live(&p) {
        let state = if p["root"] != *root || p["state"] == "closed" {
            "closed"
        } else if p["state"] == "revoked" {
            "revoked"
        } else {
            "expired"
        };
        return Ok((version, json!({"state":state,"root":root})));
    }
    let ready = p["state"] == "ready";
    Ok((
        version,
        json!({"state":p["state"],"root":root,"until":p["until"],"job":p["job"]["kind"],
        "branch":p["branch"],"accepted":p["accepted"].is_string(),"portable":s.app.vault.creator_signer.is_some(),"checked_copy":matched(d,&p),"revision":p["main"]["revision"],"failure":p["failure"],"child":child(d),
        "value":ready.then_some(&p["main"]["value"]),"copy":ready.then_some(&p["copy"]["value"]),
        "conflict":p["copy"].is_object()&&!matched(d,&p),"backup":p["backup"].is_object()}),
    ))
}

pub(super) async fn branch(
    s: &mut Session<'_>,
    d: &mut Value,
    receipt: &str,
    note: &str,
) -> Api<()> {
    let prior = parent(s.app, d)?.clone();
    let c = &d["creator"];
    let p = load(s, field(d, "id")?).await?;
    check(
        live(&p)
            && p["state"] == "ready"
            && p["root"] == receipt
            && p["branch"] == "original"
            && c["change"].is_null()
            && prior["evaluation"]["receipt"] == receipt
            && c["walkthrough"]["plan"]["model"]["format"] == "count"
            && creator::safe(note)
            && (8..=240).contains(&note.len())
            && !p["accepted"].is_string(),
    )?;
    let tasks = prior["subject"]["nodes"]
        .as_array()
        .ok_or(BAD)?
        .iter()
        .map(|n| serde_json::from_value(n["task"].clone()).map_err(offline))
        .collect::<Api<_>>()?;
    d["creator"]["change"] = json!({"kind":"increment","note":note,"parent":receipt,"tree":prior["inventory"]["tree"],
        "criterion":"AC2","requirement":"Add one button increments the saved count by one, persists after reload and never exceeds 999999."});
    tasks::plan(s, d, tasks, "revision").await?;
    let w = &mut d["creator"]["work"];
    for name in ["completed", "patches", "edits"] {
        w[name] = prior[name].clone();
    }
    w["inventory"] = candidate::creator_tree(w)?;
    d["creator"]["predecessor"] = prior;
    Ok(())
}
pub(super) async fn reject(s: &mut Session<'_>, d: &mut Value, receipt: &str) -> Api<()> {
    let id = field(d, "id")?.to_owned();
    let mut p = load(s, &id).await?;
    check(
        d["creator"]["change"]["parent"] == receipt
            && p["root"] == receipt
            && !p["accepted"].is_string()
            && p["branch"] == "original"
            && p["job"].is_null(),
    )?;
    let mut restored = d["creator"]["predecessor"].take();
    d["creator"]["last_verified"] = json!({"revision":restored["at"],"receipt":receipt,"target":restored["evaluation"]["target"]});
    restored["at"] = json!(d["revision"].as_i64().ok_or(BAD)? + 1);
    d["creator"]["work"] = restored;
    d["creator"]["change"] = Value::Null;
    p["copy"] = Value::Null;
    save(s, &id, &p, "rejected").await
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Action {
    action: String,
    version: String,
    command_id: String,
    confirmed: bool,
    seconds: Option<u64>,
    value: Option<String>,
}
fn valid(d: &Value, value: &str) -> bool {
    serde_json::from_value::<WalkthroughV1>(d["creator"]["walkthrough"]["plan"].clone())
        .is_ok_and(|v| v.model.accepts(value))
}
fn snapshot(d: &Value, rev: u64, value: &str) -> Value {
    let mut b = json!({"product":d["id"],"schema":hash(d["creator"]["walkthrough"]["plan"]["model"].to_string()),"revision":rev,"value":value});
    b["digest"] = json!(hash(b.to_string()));
    b
}

pub(super) async fn command(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path(id): Path<String>,
    Json(a): Json<Action>,
) -> Api<Json<Value>> {
    let mut s = Session::begin(&app, &h).await?;
    let d = s.snapshot(&id).await?;
    let w = parent(&app, &d)?;
    let root = &w["evaluation"]["receipt"];
    let mut p = load(&mut s, &id).await?;
    check(
        uuid(&a.command_id)
            && a.confirmed
            && (a.action == "open" || a.seconds.is_none())
            && (a.action == "save" || a.value.is_none()),
    )?;
    let fingerprint = hash(json!(a).to_string());
    if p["command"] == fingerprint && p["root"] == *root && (live(&p) || a.action == "revoke") {
        return s.finish(json!({"received":true})).await;
    }
    check(a.version == version(&d, &p) && (p["root"] != *root || p["state"] != "revoked"))?;
    let action = a.action.as_str();
    // Idempotence for the most recent command, and no reuse of a job
    // identity with different inputs within this lease.
    let mut ids = p["commands"].as_array().cloned().unwrap_or_default();
    check(!ids.contains(&json!(a.command_id)))?;
    if action == "open" {
        ids.clear();
    }
    check(ids.len() < 100 || matches!(action, "revoke" | "cancel" | "pause"))?;
    ids.push(json!(a.command_id));
    if action == "open" {
        let seconds = a.seconds.unwrap_or(600);
        check((2..=900).contains(&seconds) && (p["root"] != *root || !live(&p)))?;
        if p["root"] != *root {
            p = json!({"root":root,"branch":"original","main":snapshot(&d,0,"")});
        }
        p["state"] = json!("ready");
        p["job"] = Value::Null;
        p["until"] = json!((now() + seconds).min(w["subject"]["until"].as_u64().ok_or(BAD)?));
    } else {
        check(p["root"] == *root && (live(&p) || action == "revoke"))?;
        let ready = p["state"] == "ready";
        match action {
            "revoke" => p = json!({"root":root,"state":"revoked"}),
            "cancel" | "pause" => {
                check((action == "pause" && p["state"] != "paused") || p["job"].is_object())?;
                p["job"] = Value::Null;
                p["state"] = json!(if action == "pause" { "paused" } else { "ready" });
            }
            "resume" => {
                check(p["state"] == "paused")?;
                p["state"] = json!("ready");
            }
            "save" | "reload" | "increment" | "migrate" | "promote" | "undo" => {
                check(ready)?;
                let changed = p["branch"] == "changed";
                match action {
                    "save" => check(a.value.as_deref().is_some_and(|v| valid(&d, v)))?,
                    "increment" => check(
                        changed
                            && p["main"]["value"]
                                .as_str()
                                .and_then(|v| v.parse::<u32>().ok())
                                .is_some_and(|n| n < 999999),
                    )?,
                    "migrate" => check(!changed && child(&d) && p["main"]["value"] != "")?,
                    "promote" => check(!changed && child(&d) && matched(&d, &p))?,
                    "undo" => check(changed && p["backup"].is_object())?,
                    _ => {}
                }
                let next = matches!(action, "migrate" | "promote") || (changed && action != "undo");
                if next {
                    check(child(&d))?;
                }
                let source = if next { &d["creator"]["work"] } else { w };
                p["job"] = json!({"id":a.command_id,"kind":action,"input":a.value,"base":p["main"]["digest"],
                    "revision":d["revision"],"receipt":source["evaluation"]["receipt"],"next":next});
                p["state"] = json!("queued");
            }
            _ => return Err(BAD),
        }
    }
    if action != "revoke" {
        p["commands"] = json!(ids);
    }
    p["command"] = json!(fingerprint);
    save(&mut s, &id, &p, action).await?;
    audit(
        &mut s.tx,
        &app.policy.operator,
        "creator.preview",
        &fingerprint,
    )
    .await?;
    s.finish(json!({"received":true})).await
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Render {
    Next {},
    Claim {
        id: String,
        job: String,
    },
    Complete {
        id: String,
        job: String,
        token: String,
        value: String,
        report: Option<Value>,
    },
    Fail {
        id: String,
        job: String,
        token: String,
    },
}
pub(super) async fn render(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Json(a): Json<Render>,
) -> Api<Json<Value>> {
    check(creator::simulated(&app))?;
    let mut s = Session::authenticate(&app, &h, Access::Evaluator).await?;
    let (id, job) = match &a {
        Render::Next {} => {
            let mut items = vec![];
            for row in s.book(json!({"op":"index"})).await?.as_array().ok_or(BAD)? {
                let id = field(row, "id")?;
                let p = load(&mut s, id).await?;
                if live(&p) && p["state"] == "queued" {
                    let d = s.snapshot(id).await?;
                    if let Ok(w) = parent(&app, &d)
                        && p["root"] == w["evaluation"]["receipt"]
                        && p["job"]["revision"] == d["revision"]
                    {
                        items.push(json!({"id":id,"job":p["job"]["id"]}));
                    }
                }
            }
            return s.finish(json!({"items":items})).await;
        }
        Render::Claim { id, job }
        | Render::Complete { id, job, .. }
        | Render::Fail { id, job, .. } => (id, job),
    };
    let d = s.snapshot(id).await?;
    let original = parent(&app, &d)?;
    let mut p = load(&mut s, id).await?;
    let j = &p["job"];
    let next = j["next"] == true;
    let w = if next {
        check(child(&d))?;
        &d["creator"]["work"]
    } else {
        original
    };
    let main = &p["main"];
    let rev = main["revision"].as_u64().ok_or(S::CONFLICT)?;
    let value = main["value"].as_str().ok_or(BAD)?;
    check(
        live(&p)
            && p["root"] == original["evaluation"]["receipt"]
            && j["id"] == *job
            && j["revision"] == d["revision"]
            && j["base"] == main["digest"]
            && *main == snapshot(&d, rev, value)
            && j["receipt"] == w["evaluation"]["receipt"],
    )?;
    let (output, event) = if matches!(a, Render::Claim { .. }) {
        check(p["state"] == "queued")?;
        let token: String = sqlx::query_scalar("SELECT gen_random_uuid()::text")
            .fetch_one(&mut *s.tx)
            .await
            .map_err(offline)?;
        let mut out = json!({"id":id,"job":job,"token":token,"inventory":w["inventory"],"patches":w["patches"],"edits":w["edits"],
            "distribution":w["build"]["distribution"],"plan":d["creator"]["walkthrough"]["plan"],"action":j["kind"],
            "harness":w["subject"]["grader"],"base":main["digest"],"input":j["input"],"saved":value,"origin":hash(json!([id,j["receipt"]]).to_string())});
        if matches!(j["kind"].as_str(), Some("migrate" | "undo")) {
            let design = &d["creator"]["walkthrough"];
            out["target"] = w["evaluation"]["target"].clone();
            out["change"] = w["subject"]["change"].clone();
            out["controls"] = design["controls"].clone();
            out["review"] = design["review"].clone();
            out["browser"] = verdicts::plan()["browser"].clone();
        }
        p["job"]["token"] = json!(hash(token));
        p["job"]["until"] = json!(now() + 120);
        p["state"] = json!("working");
        (out, "working")
    } else {
        let token = match &a {
            Render::Complete { token, .. } | Render::Fail { token, .. } => token,
            _ => return Err(BAD),
        };
        check(
            p["state"] == "working"
                && j["token"] == hash(token)
                && j["until"].as_u64().is_some_and(|t| t > now()),
        )?;
        let mut outcome = "failed";
        if let Render::Complete {
            value: seen,
            report,
            ..
        } = &a
        {
            if matches!(j["kind"].as_str(), Some("migrate" | "undo")) {
                let proof = report.as_ref().ok_or(S::CONFLICT)?;
                check(
                    proof["target"] == w["evaluation"]["target"]
                        && proof["base"] == main["digest"]
                        && proof["checks"] == w["evaluation"]["checks"]
                        && proof["checks"]
                            .as_object()
                            .is_some_and(|m| m.values().all(|v| v == "pass")),
                )?;
            } else {
                check(report.is_none())?;
            }
            let kind = field(j, "kind")?.to_owned();
            let expected = match kind.as_str() {
                "save" => j["input"].clone(),
                "increment" => json!((value.parse::<u32>().map_err(offline)? + 1).to_string()),
                _ => json!(value),
            };
            check(expected == *seen && (seen.is_empty() || valid(&d, seen)))?;
            match kind.as_str() {
                "save" | "increment" => p["main"] = snapshot(&d, rev + 1, seen),
                "migrate" => {
                    let copy = json!({"receipt":j["receipt"],"base":main["digest"],"value":seen,"checks":hash(json!(report).to_string())});
                    p["previous_copy"] = p["copy"].take();
                    p["copy"] = copy;
                }
                "promote" => {
                    check(matched(&d, &p) && p["copy"]["value"] == *seen)?;
                    let accepted = j["receipt"].clone();
                    p["backup"] = main.clone();
                    p["branch"] = json!("changed");
                    p["accepted"] = accepted;
                    p["copy"] = Value::Null;
                }
                "undo" => {
                    let b = &p["backup"];
                    check(
                        *b == snapshot(
                            &d,
                            b["revision"].as_u64().ok_or(BAD)?,
                            b["value"].as_str().ok_or(BAD)?,
                        ),
                    )?;
                    p["branch"] = json!("original");
                    p["recovery"] = p["main"].clone();
                }
                "reload" => {}
                _ => return Err(BAD),
            }
            outcome = "ready";
        }
        p["failure"] =
            json!((outcome == "failed").then_some("Check failed. The saved version is unchanged."));
        p["state"] = json!("ready");
        p["job"] = Value::Null;
        (json!({"state":outcome}), outcome)
    };
    save(&mut s, id, &p, event).await?;
    audit(
        &mut s.tx,
        &app.assertion(&h)?.sub,
        "creator.render",
        &hash(json!([id, job, event]).to_string()),
    )
    .await?;
    s.finish(output).await
}
