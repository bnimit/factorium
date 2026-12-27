//! Authenticated, immutable owner revisions. All writes run under the project lock.
use super::*;
mod activity;
mod evidence;
mod review;
mod scope;
use std::collections::HashSet;
const BAD: S = S::UNPROCESSABLE_ENTITY;
const FIELDS: [&str; 6] = [
    "privacy",
    "audience",
    "outcome",
    "scope",
    "cost",
    "experience",
];
fn check(b: bool) -> Api<()> {
    b.then_some(()).ok_or(S::CONFLICT)
}
fn label(app: &App, id: &str, n: i64) -> String {
    format!(
        "draft/{}/{}/{}/{id}/{n}",
        app.policy.tenant, app.policy.project, app.policy.operator
    )
}
async fn read(app: &App, c: &mut PgConnection, id: &str) -> Api<Value> {
    let (n,v,expiry):(i32,Value,i64)=sqlx::query_as("SELECT revision,content,extract(epoch from saved+interval '30 days')::bigint FROM discovery_versions WHERE owner=$1 AND id=$2 AND content IS NOT NULL AND saved>clock_timestamp()-interval '30 days' ORDER BY revision DESC LIMIT 1")
 .bind(&app.policy.operator).bind(id).fetch_optional(c).await.map_err(offline)?.ok_or(S::NOT_FOUND)?;
    let mut doc = open(app, &label(app, id, n.into()), &v)?;
    doc["expires"] = json!(expiry);
    Ok(doc)
}
async fn save(app: &App, c: &mut PgConnection, mut doc: Value) -> Api<Value> {
    let n = doc["revision"].as_i64().ok_or(BAD)? + 1;
    check(n <= 102)?;
    doc["revision"] = json!(n);
    if app.policy.products.is_some() {
        doc.as_object_mut().ok_or(BAD)?.remove("workspace");
        let generation: i64 =
            sqlx::query_scalar("SELECT generation FROM pilot_control WHERE policy=$1")
                .bind(&app.pin)
                .fetch_one(&mut *c)
                .await
                .map_err(offline)?;
        doc["workspace"] = json!({"schema":"factorium.workspace.v1","parent":n-1,"generation":generation,"digest":hash(doc.to_string())});
    }
    let id = field(&doc, "id")?;
    if n > 1 {
        // A replaced note can no longer authorize access to the previous trial.
        products::trials::retire_sources(c, app, id).await?;
    }
    let sealed = seal(app, &label(app, id, n), &doc)?;
    sqlx::query("INSERT INTO discovery_versions(tenant,project,owner,id,revision,content) VALUES($1,$2,$3,$4,$5,$6)").bind(&app.policy.tenant).bind(&app.policy.project).bind(&app.policy.operator).bind(id).bind(n as i32).bind(sealed).execute(&mut *c).await.map_err(offline)?;
    audit(
        c,
        &app.policy.operator,
        "draft.saved",
        &hash(format!("{id}/{n}")),
    )
    .await?;
    read(app, c, id).await
}
pub(in crate::pilot) async fn replace_research(
    app: &App,
    c: &mut PgConnection,
    mut d: Value,
    action: &str,
) -> Api<Value> {
    let id = field(&d, "id")?;
    cancel(c, id).await?;
    if action == "withdraw_sources" {
        sqlx::query("UPDATE discovery_versions SET content=NULL WHERE id=$1 AND owner=$2")
            .bind(id)
            .bind(&app.policy.operator)
            .execute(&mut *c)
            .await
            .map_err(offline)?;
    }
    if action != "research_plan" {
        d["reports"] = Value::Null;
        d["feedback"] = Value::Null;
    }
    scope::invalidate(&mut d);
    if action == "withdraw_sources" {
        d["definition_input"] = Value::Null;
    }
    save(app, c, d).await
}
pub(in crate::pilot) fn eligible(d: &Value) -> bool {
    d["review"]["decision"] == "fund"
        && d["review"]["receipt"].is_string()
        && d["review"]["until"].as_u64().is_some_and(|t| t > now())
        && d["blockers"] == json!([])
        && evidence::current(d)
}
pub(in crate::pilot) async fn save_definition(
    app: &App,
    c: &mut PgConnection,
    d: Value,
) -> Api<Value> {
    cancel(c, field(&d, "id")?).await?;
    save(app, c, d).await
}
async fn cancel(c: &mut PgConnection, id: &str) -> Api<()> {
    let keys:Vec<String>=sqlx::query_scalar("SELECT digest FROM pilot_jobs j JOIN pilot_discovery USING(digest) WHERE kind='discovery' AND subject->>'book'=$1 AND phase IN ('review','queued','sending','complete')").bind(id).fetch_all(&mut *c).await.map_err(offline)?;
    for k in keys {
        close(c, &k, "withdrawn").await?;
    }
    Ok(())
}
pub(super) async fn bound(app: &App, c: &mut PgConnection, r: &Value) -> Api<bool> {
    let s = &r["subject"];
    let Some(id) = s["book"].as_str() else {
        return Ok(true);
    };
    let d = match read(app, c, id).await {
        Ok(d) => d,
        Err(S::NOT_FOUND) => return Ok(false),
        Err(e) => return Err(e),
    };
    if (s["agent"] != "intake" && !evidence::current(&d)) || d["revision"] != s["revision"] {
        return Ok(false);
    }
    if (s["agent"] == "lead" || s["agent"] == "design")
        && (!review::fresh(&d, app, s["generation"].as_i64().unwrap_or(-1))
            || !products::architecture::approved(&d)
            || (s["agent"] == "design" && !products::admission::supported(&d))
            || !app.policy.products.as_ref().is_some_and(|p| p.workspace))
    {
        return Ok(false);
    }
    if let Some(root) = s["grant"].as_str().filter(|x| !x.is_empty()) {
        let original = row(c, root).await?;
        return Ok(original["state"] == "complete"
            && original["authorized"] == true
            && original["fresh"] == true
            && original["subject"]["scope"] == s["scope"]
            && original["subject"]["book"] == id
            && original["reviewer"] == app.policy.reviewer
            && d["grant"] == root);
    }
    Ok(true)
}
pub(super) fn rebuild(
    app: &App,
    settings: &Settings,
    generation: i64,
    s: &Value,
    payload: &Value,
) -> Api<Plan> {
    let key = field(s, "key")?;
    let agent = field(s, "agent")?;
    let adapter = if agent == "product" && payload["workspace"] == true {
        "discover_brief".to_owned()
    } else {
        format!("discover_{agent}")
    };
    let provider = field(&s["tariff"], "provider")?;
    let input = &payload["input"];
    let evidence = input.to_string();
    let (tariff, transport, selection) =
        settings.route(app, agent, provider, None, &json!({"evidence":evidence}))?;
    let envelope = transport.guided(&adapter, &evidence).map_err(|_| BAD)?;
    let maximum = tariff.maximum().map_err(offline)?;
    let scope = if s["mode"] == "session" {
        check(
            cfg!(debug_assertions)
                && app.policy.discovery.as_ref().is_some_and(|d| d.sessions)
                && agent == "intake",
        )?;
        json!({"projection":hash(field(input,"untrusted_note")?),"fields":FIELDS,"max_requests":3,"max_micros":maximum*3,"model":tariff,"policy":app.pin,"generation":generation,"prompt":hash(format!("{}{}{}",envelope["system"],envelope["instructions"],envelope["text"]))})
    } else {
        Value::Null
    };
    let mut subject = json!({"purpose":"guided.v2","adapter":adapter,"key":key,"agent":agent,"book":s["book"],"revision":s["revision"],"mode":s["mode"],"grant":s["grant"],"scope":scope,"tariff":tariff,"maximum":maximum,"selection":selection,"policy":app.pin,"generation":generation,"request":hash(envelope.to_string())});
    if payload["workspace"] == true {
        subject["workspace"] = json!(true);
    }
    Ok(Plan {
        digest: hash(subject.to_string()),
        subject,
        envelope,
        evidence,
        transport,
        maximum,
    })
}
pub(super) fn validate(p: &Plan, v: &mut Value) -> bool {
    let Ok(input) = serde_json::from_str::<Value>(&p.evidence) else {
        return false;
    };
    if !v.is_object()
        || v.as_object()
            .unwrap()
            .iter()
            .any(|(k, val)| k != "questions" && !val.as_str().is_some_and(|s| safe(s, 800)))
    {
        return false;
    }
    if p.subject["agent"] == "design" {
        return factorium_domain::product_design::suggestion(v)
            && products::definition::safe_strings(v);
    }
    if p.subject["agent"] == "lead" {
        return products::definition::safe_strings(v)
            && matches!(
                v["sequence"].as_str(),
                Some("backend-first" | "independent")
            )
            && input["profiles"]
                .as_array()
                .is_some_and(|profiles| profiles.iter().any(|p| p["id"] == v["profile"]));
    }
    if p.subject["adapter"] == "discover_brief" {
        return products::definition::proposal(v).is_some();
    }
    if p.subject["agent"] == "product" {
        return v["counter"].is_string();
    }
    if p.subject["agent"] != "intake" {
        if !v["query"]
            .as_str()
            .is_some_and(|q| safe(q, 200) && permitted(q))
            || !matches!(v["confidence"].as_str(), Some("low" | "medium" | "high"))
        {
            return false;
        }
        return evidence::citation(
            &input["cards"],
            p.subject["agent"].as_str().unwrap_or_default(),
            v,
        );
    }
    if !matches!(v["confidence"].as_str(), Some("low" | "medium" | "high")) {
        return false;
    }
    let quote = v["quote"].as_str().unwrap_or_default();
    v["grounded"] = json!(
        !quote.trim().is_empty()
            && input["untrusted_note"]
                .as_str()
                .is_some_and(|s| s.contains(quote))
    );
    let Some(q) = v["questions"].as_array_mut() else {
        return false;
    };
    let mut seen = HashSet::new();
    if q.len() > 3
        || q.iter().any(|x| {
            !matches!(
                x["kind"].as_str(),
                Some("requirement" | "technical" | "scope" | "evidence")
            ) || !x["field"].as_str().is_some_and(|f| FIELDS.contains(&f))
                || x.as_object().is_none_or(|m| m.len() != 8)
                || [
                    "field",
                    "kind",
                    "why",
                    "question",
                    "decision",
                    "consequence",
                    "recommendation",
                    "alternatives",
                ]
                .iter()
                .any(|k| !x[k].as_str().is_some_and(|s| safe(s, 350)))
        })
    {
        return false;
    }
    q.sort_by_key(|x| FIELDS.iter().position(|f| x["field"] == *f));
    q.retain(|x| {
        let f = x["field"].as_str().unwrap();
        input["answers"][f].is_null()
            && input["round"] != 2
            && seen.insert(f.to_string())
            && seen.insert(x["question"].as_str().unwrap().trim().to_lowercase())
    });
    if p.subject["workspace"] == true {
        q.truncate(1);
    }
    v["routing"] = json!(
        "Suggestion only. Server policy and existing model pins take precedence. No extra routing call."
    );
    true
}
fn paused(doc: &Value) -> bool {
    doc["answers"].as_object().is_some_and(|m| {
        m.values()
            .filter(|v| matches!(v.as_str(), Some("Unsure" | "Skipped")))
            .count()
            >= 3
    })
}

async fn request(
    app: &App,
    c: &mut PgConnection,
    doc: &Value,
    a: &Value,
    generation: i64,
    until: u64,
) -> Api<Value> {
    let key = field(a, "key")?;
    let task = field(a, "task")?;
    let mode = field(a, "mode")?;
    let grant = field(a, "grant")?;
    let text = field(a, "text")?;
    if !uuid(key)
        || !permitted(text)
        || !matches!(mode, "session" | "exact")
        || (task != "intake" && mode != "exact")
    {
        return Err(BAD);
    }
    if a["workspace"] == true && task == "intake" {
        check(doc["note"] == text && !paused(doc))?;
    }
    let mut payload =
        json!({"input":{"untrusted_note":text,"answers":doc["answers"],"round":doc["round"]}});
    if a["workspace"] == true {
        check(app.policy.products.as_ref().is_some_and(|p| p.workspace))?;
        check(
            task == "intake"
                || matches!(task, "product" | "lead" | "design")
                || (evidence::ROLES.contains(&task) && a["refs"] == json!([])),
        )?;
        payload["workspace"] = json!(true);
    }
    if task != "intake" {
        check(doc["excluded"] == "" || permitted(field(doc, "excluded")?))?;
        payload["input"] = if task == "design" {
            check(
                app.policy.products.as_ref().is_some_and(|p| p.workspace) && text == doc["goal"],
            )?;
            products::admission::suggestion(doc, a)?
        } else if task == "lead" {
            check(
                app.policy.products.as_ref().is_some_and(|p| p.workspace) && text == doc["goal"],
            )?;
            products::architecture::comparison(doc)?
        } else if task == "product" {
            if a["workspace"] == true {
                check(
                    doc["confirmed"] == true
                        && doc["goal"] == text
                        && doc["intent"].as_object().is_none_or(|m| {
                            m.values()
                                .all(|s| s.as_str().is_some_and(|s| s.is_empty() || permitted(s)))
                        }),
                )?;
                json!({"untrusted_note":text,"excluded":doc["excluded"],"intent":doc["intent"],"draft_release":true})
            } else {
                scope::projection(doc, a)?
            }
        } else {
            evidence::projection(doc, a, task)?
        };
    } else {
        check(doc["confirmed"] == false)?;
    }
    if !permitted(&serde_json::to_string(&payload["input"]["answers"]).map_err(offline)?) {
        return Err(BAD);
    }
    let settings = Settings::load(c).await?;
    let p = rebuild(
        app,
        &settings,
        generation,
        &json!({"book":doc["id"],"revision":doc["revision"],"mode":mode,"agent":task,"key":key,"tariff":{"provider":a["provider"]},"grant":grant}),
        &payload,
    )?;
    let digest = &p.digest;
    let send = a["op"] == "send";
    if send {
        check(a["consent"] == true && a["digest"] == *digest)?;
        let prior: Option<String> =
            sqlx::query_scalar("SELECT digest FROM pilot_discovery WHERE command_id=$1")
                .bind(key)
                .fetch_optional(&mut *c)
                .await
                .map_err(offline)?;
        if let Some(old) = prior {
            check(old == *digest)?;
            return Ok(json!({"digest":digest}));
        }
    }
    let id = field(doc, "id")?;
    let (count,repeats,active):(i64,i64,i64)=sqlx::query_as("SELECT count(*),count(*) FILTER(WHERE subject->>'agent'=$2),count(*) FILTER(WHERE subject->>'agent'=$2 AND subject->'revision'=$3 AND phase IN ('queued','review','sending','complete')) FROM pilot_jobs JOIN pilot_discovery USING(digest) WHERE kind='discovery' AND subject->>'book'=$1 AND (sent IS NOT NULL OR phase IN ('review','queued'))").bind(id).bind(task).bind(&doc["revision"]).fetch_one(&mut *c).await.map_err(offline)?;
    check(
        count < 8
            && active == 0
            && repeats < if task == "intake" { 4 } else { 2 }
            && available(c, app, &settings, task, p.maximum).await?,
    )?;
    let mut approval = None;
    if !grant.is_empty() {
        check(mode == "session" && doc["grant"] == grant)?;
        let root = row(c, grant).await?;
        check(
            current(app, &root, true, generation)
                && bound(app, c, &json!({"subject":p.subject})).await?
                && root["subject"]["grant"] == ""
                && root["subject"]["mode"] == "session",
        )?;
        let used:i64=sqlx::query_scalar("SELECT count(*) FROM pilot_jobs WHERE kind='discovery' AND (digest=$1 OR subject->>'grant'=$1)").bind(grant).fetch_one(&mut *c).await.map_err(offline)?;
        check(used < 3)?;
        approval = Some(
            sqlx::query_scalar::<_, i64>(
                "SELECT least(reviewer_until,owner_until) FROM pilot_discovery WHERE digest=$1",
            )
            .bind(grant)
            .fetch_one(&mut *c)
            .await
            .map_err(offline)?,
        );
    } else if mode == "session" {
        check(doc["round"] == 0)?;
    }
    if !send {
        let mut result = json!({"digest":digest,"scope":p.subject["scope"],"envelope":p.envelope,"maximum":p.maximum,"tariff":p.subject["tariff"],"selection":p.subject["selection"],"used":count});
        if let Some(report) = crate::comparison::observe(c, app, &settings, &p.subject).await? {
            result["comparison"] = report;
        }
        return Ok(result);
    }
    payload["envelope"] = p.envelope;
    sqlx::query("INSERT INTO pilot_jobs(kind,digest,subject,requested_by,maximum) VALUES('discovery',$1,$2,$3,$4)").bind(digest).bind(&p.subject).bind(&app.policy.operator).bind(p.maximum).execute(&mut *c).await.map_err(offline)?;
    sqlx::query("INSERT INTO pilot_discovery(digest,command_id,payload,owner_until,tenant,project,phase,reviewer_until) VALUES($1,$2,$3,$4,$5,$6,$7,$8)").bind(digest).bind(key).bind(seal(app,digest,&payload)?).bind(until as i64).bind(&app.policy.tenant).bind(&app.policy.project).bind(if approval.is_some(){"queued"}else{"review"}).bind(approval).execute(&mut *c).await.map_err(offline)?;
    if approval.is_some() {
        sqlx::query("UPDATE pilot_jobs SET reviewer=$1 WHERE digest=$2")
            .bind(&app.policy.reviewer)
            .bind(digest)
            .execute(&mut *c)
            .await
            .map_err(offline)?;
    }
    audit(c, &app.policy.operator, "guided.consent", digest).await?;
    Ok(json!({"digest":digest}))
}
fn refresh_plan(c: &mut Value, generation: i64, at: u64) {
    if c["evidence"].is_object() && c["evidence"]["expires"].as_u64().is_none_or(|t| t <= at) {
        c["evidence"] = Value::Null;
        c["advice"] = Value::Null;
        c["release"] = Value::Null;
        c["expired_evidence"] = json!(true);
    }
    if c["release"].is_object()
        && (c["release"]["generation"] != generation
            || c["release"]["catalog"] != hash(factorium_domain::profiles::CATALOG))
    {
        c["release"]["decision"] = json!("stale");
    }
}
#[cfg(test)]
#[test]
fn source_deadline_retires_approval() {
    let mut c = json!({"evidence":{"expires":50},"advice":{"market":{}},"release":{"generation":3,"catalog":hash(factorium_domain::profiles::CATALOG),"decision":"approved"}});
    refresh_plan(&mut c, 3, 49);
    assert_eq!(c["release"]["decision"], "approved");
    refresh_plan(&mut c, 4, 49);
    assert_eq!(c["release"]["decision"], "stale");
    refresh_plan(&mut c, 4, 50);
    assert!(
        c["expired_evidence"] == true
            && c["advice"].is_null()
            && c["release"].is_null()
            && c["evidence"].is_null()
    );
}
pub(in crate::pilot) async fn create_draft(
    app: &App,
    c: &mut PgConnection,
    a: &Value,
    creator: Option<Value>,
) -> Api<Value> {
    let owner = &app.policy.operator;
    let total:i64=sqlx::query_scalar("SELECT count(DISTINCT id) FROM discovery_versions WHERE owner=$1 AND content IS NOT NULL AND saved>now()-interval '30 days'").bind(owner).fetch_one(&mut *c).await.map_err(offline)?;
    if total >= 100 {
        return Err(S::INSUFFICIENT_STORAGE);
    }
    let note = field(a, "note")?;
    if !safe(note, 4096) {
        return Err(BAD);
    }
    let mut excluded = "";
    if let Some(v) = a.get("excluded") {
        excluded = v.as_str().ok_or(BAD)?;
        check(excluded.is_empty() || safe(excluded, 800))?;
    }
    let goal = a["goal"].as_str().unwrap_or("");
    check(goal.is_empty() || safe(goal, 1000))?;
    let id: String = sqlx::query_scalar("SELECT gen_random_uuid()::text")
        .fetch_one(&mut *c)
        .await
        .map_err(offline)?;
    let mut d = json!({"id":id,"revision":0,"note":note,"goal":goal,"excluded":excluded,"answers":{},"round":0,"grant":"","confirmed":false});
    if let Some(plan) = creator {
        d["creator"] = plan;
    }
    save(app, c, d).await
}
pub(in crate::pilot) async fn handle(
    app: &App,
    c: &mut PgConnection,
    role: &str,
    on: bool,
    generation: i64,
    until: u64,
    a: &Value,
) -> Api<Value> {
    let op = field(a, "op")?;
    if role == "reviewer" && on && matches!(op, "reviews" | "decide") {
        return review::reviewer(app, c, a, generation).await;
    }
    if role != "operator" {
        return Err(S::FORBIDDEN);
    }
    let owner = &app.policy.operator;
    if op == "index" {
        let rows:Vec<Value>=sqlx::query_scalar("SELECT DISTINCT ON (id) jsonb_build_object('id',id,'revision',revision,'saved',saved) FROM discovery_versions WHERE owner=$1 AND content IS NOT NULL AND saved>now()-interval '30 days' ORDER BY id,revision DESC LIMIT 100").bind(owner).fetch_all(c).await.map_err(offline)?;
        return Ok(json!(rows));
    }
    if op == "create" {
        return create_draft(app, c, a, None).await;
    }
    let id = field(a, "id")?;
    let mut d = read(app, c, id).await?;
    if d["creator"].is_object() {
        check(op == "read")?;
        let c = &mut d["creator"];
        refresh_plan(c, generation, now());
        return Ok(d);
    }
    if !evidence::current(&d) && !matches!(op, "sources" | "delete") {
        if op == "read" {
            return Ok(
                json!({"id":id,"revision":d["revision"],"note":d["note"],"goal":d["goal"],"excluded":d["excluded"],"confirmed":true,"answers":{},"expired":true,"expires":d["expires"]}),
            );
        }
        return Err(S::CONFLICT);
    }
    if d["review"].is_object() && (!on || !review::fresh(&d, app, generation)) {
        d["review"]["decision"] = json!("stale");
        if d["definition"].is_object() {
            d["definition"]["approval"] = Value::Null;
            d["definition"]["stale"] = json!(true);
        }
    }
    products::admission::refresh(app, &mut d, generation);
    if op == "read" {
        return Ok(d);
    }
    if op == "history" {
        let rs:Vec<(i32,Value)>=sqlx::query_as("SELECT revision,content FROM discovery_versions WHERE id=$1 AND owner=$2 AND content IS NOT NULL AND saved>now()-interval '30 days' ORDER BY revision DESC").bind(id).bind(owner).fetch_all(c).await.map_err(offline)?;
        return Ok(Value::Array(
            rs.into_iter()
                .map(|(n, v)| open(app, &label(app, id, n.into()), &v))
                .collect::<Api<_>>()?,
        ));
    }
    check(d["revision"] == a["revision"])?;
    if matches!(op, "clarify" | "review_intent" | "suggestion") {
        check(app.policy.products.as_ref().is_some_and(|p| p.workspace))?;
    }
    if op == "planning_export" {
        check(
            app.policy.products.as_ref().is_some_and(|p| p.workspace)
                && d["confirmed"] == true
                && evidence::current(&d),
        )?;
        let spec = d["definition"]
            .get("spec")
            .unwrap_or(&d["definition_input"]);
        check(spec.is_object())?;
        let decision = if spec["plan"].is_object()
            && d["funding_plan"] != products::definition::subject(spec)
        {
            json!("unreviewed")
        } else {
            d["review"]["decision"].clone()
        };
        let packet = json!({"schema":"planning-only.v1","revision":d["revision"],"goal":d["goal"],"excluded":d["excluded"],"spec":spec,"decision":decision,"limitations":"Unverified planning copy. No build or release permission. Recheck all evidence rights."});
        audit(
            c,
            owner,
            "product.planning_export",
            &hash(packet.to_string()),
        )
        .await?;
        return Ok(packet);
    }
    if op == "suggestion" {
        let task = field(a, "task")?;
        check(
            (task == "intake" && !paused(&d))
                || ((matches!(task, "product" | "lead" | "design")
                    || evidence::ROLES.contains(&task))
                    && d["confirmed"] == true),
        )?;
        let key:Option<String>=sqlx::query_scalar("SELECT digest FROM pilot_jobs JOIN pilot_discovery USING(digest) WHERE kind='discovery' AND subject->>'book'=$1 AND subject->'revision'=$2 AND subject->>'agent'=$3 AND phase IN ('review','queued','sending','complete') ORDER BY created DESC LIMIT 1")
        .bind(id).bind(&d["revision"]).bind(task).fetch_optional(&mut *c).await.map_err(offline)?;
        let Some(key) = key else { return Ok(json!({})) };
        let r = row(c, &key).await?;
        check(
            on && r["owner"] == *owner
                && r["subject"]["policy"] == app.pin
                && r["subject"]["generation"] == generation
                && r["retained"] == true
                && bound(app, c, &r).await?,
        )?;
        let mut result =
            json!({"digest":key,"state":r["state"],"simulation":cfg!(debug_assertions)});
        if r["state"] == "complete" {
            let v = open(app, &format!("candidate/{key}"), &r["candidate"])?;
            if (r["subject"]["workspace"] != true && !matches!(task, "lead" | "design"))
                || (task == "intake" && v["grounded"] != true)
            {
                result["state"] = json!("check source");
            } else {
                result["candidate"] = if task == "product" {
                    products::definition::proposal(&v).ok_or(BAD)?
                } else {
                    v
                };
            }
        }
        return Ok(result);
    }
    if op == "activity" {
        return activity::view(c, &d, on).await;
    }
    if d["revision"].as_u64().unwrap_or(100) >= 100
        && !matches!(op, "delete" | "export" | "verify" | "revoke")
    {
        return Err(S::INSUFFICIENT_STORAGE);
    }
    if matches!(op, "share" | "revoke" | "verify" | "export") {
        return review::operator(app, c, a, d, generation, on).await;
    }
    if op == "prepare_scope" {
        check(
            on && app.policy.products.as_ref().is_some_and(|p| p.workspace)
                && d["review"]["decision"] != "pending"
                && d["confirmed"] == true
                && d["definition"]["digest"].is_string()
                && d["definition"]["digest"] == a["digest"],
        )?;
        let spec = d["definition"]["spec"].clone();
        let (proposal, reports) = products::definition::scope(&d, &spec, a)?;
        scope::invalidate(&mut d);
        evidence::join(&mut d, &json!({"reports":reports}))?;
        scope::apply(&mut d, &proposal)?;
        d["funding_plan"] = json!(products::definition::subject(&spec));
        let brief = field(&d, "brief")?;
        d["brief"] = json!(format!(
            "{brief}\nProduct definition for review\n{}",
            products::definition::summary(&spec)
        ));
        cancel(c, id).await?;
        return save(app, c, d).await;
    }
    if !matches!(op, "preview" | "send") {
        scope::invalidate(&mut d);
    }
    match op {
        "scope" => {
            scope::apply(&mut d, &a["scope"])?;
            cancel(c, id).await?;
        }
        "delete" => {
            products::trials::erase(c, app, id).await?;
            cancel(c, id).await?;
            sqlx::query("UPDATE discovery_versions SET content=NULL WHERE id=$1 AND owner=$2")
                .bind(id)
                .bind(owner)
                .execute(&mut *c)
                .await
                .map_err(offline)?;
            audit(c, owner, "draft.deleted", &hash(id)).await?;
            return Ok(json!({}));
        }
        "preview" | "send" => {
            check(on)?;
            return request(app, c, &d, a, generation, until).await;
        }
        "clarify" => {
            let k = field(a, "field")?;
            let value = field(a, "value")?;
            check(
                d["confirmed"] == false
                    && FIELDS.contains(&k)
                    && safe(value, 350)
                    && d["answers"][k].is_null()
                    && !paused(&d),
            )?;
            d["answers"][k] = json!(value);
            d["grant"] = json!("");
            d["intent"] = Value::Null;
            cancel(c, id).await?;
        }
        "review_intent" => {
            check(d["confirmed"] == false && a["confirmed"].is_boolean())?;
            let mut brief = json!({});
            for k in [
                "outcome",
                "audience",
                "constraints",
                "exclusions",
                "unknowns",
            ] {
                let text = field(&a["brief"], k)?;
                if !(text.is_empty() && k != "outcome"
                    || safe(text, if k == "outcome" { 1000 } else { 800 }))
                {
                    return Err(BAD);
                }
                brief[k] = json!(text);
            }
            if a["confirmed"] == true {
                check(a["accept"] == true)?;
                d["definition_input"] = Value::Null;
                d["goal"] = brief["outcome"].clone();
                d["excluded"] = brief["exclusions"].clone();
                d["confirmed"] = json!(true);
            }
            d["intent"] = brief;
            d["grant"] = json!("");
            cancel(c, id).await?;
        }
        "answer" => {
            d["intent"] = Value::Null;
            let source = field(a, "source")?;
            let r = row(c, source).await?;
            check(
                on && r["owner"] == app.policy.operator
                    && r["subject"]["generation"] == generation
                    && r["subject"]["policy"] == app.pin
                    && bound(app, c, &r).await?
                    && r["retained"] == true
                    && r["state"] == "complete"
                    && r["subject"]["agent"] == "intake"
                    && r["subject"]["book"] == id
                    && r["subject"]["revision"] == d["revision"]
                    && d["round"].as_u64().unwrap_or(2) < 2,
            )?;
            let v = open(app, &format!("candidate/{source}"), &r["candidate"])?;
            let entries = if a["answers"].is_object() {
                a["answers"].clone()
            } else {
                json!({(field(a,"field")?):a["value"]})
            };
            let map = entries.as_object().ok_or(BAD)?;
            check(!map.is_empty())?;
            if r["subject"]["workspace"] == true {
                check(
                    v["grounded"] == true
                        && !paused(&d)
                        && map.len() == 1
                        && v["questions"][0]["field"]
                            .as_str()
                            .is_some_and(|k| map.contains_key(k)),
                )?;
            }
            for (k, val) in map {
                check(
                    d["answers"][k].is_null()
                        && v["questions"]
                            .as_array()
                            .is_some_and(|q| q.iter().any(|x| x["field"] == *k))
                        && val.as_str().is_some_and(|s| safe(s, 350)),
                )?;
                d["answers"][k] = val.clone();
            }
            d["round"] = json!(d["round"].as_u64().unwrap() + 1);
            d["grant"] = if r["subject"]["mode"] != "session" {
                json!("")
            } else if r["subject"]["grant"] == "" {
                json!(source)
            } else {
                r["subject"]["grant"].clone()
            };
            d["confirmed"] = json!(false);
        }
        "sources" | "join" => {
            check(d["confirmed"] == true || (op == "sources" && a["cards"] == json!([])))?;
            if op == "sources" {
                if d["cards"].as_array().is_some_and(|v| !v.is_empty()) {
                    d["definition_input"] = Value::Null;
                }
                evidence::cards(&mut d, a)?;
                d["research"] = Value::Null;
                d["feedback"] = Value::Null;
                sqlx::query("UPDATE discovery_versions SET content=NULL WHERE id=$1 AND owner=$2 AND revision <= $3").bind(id).bind(owner).bind(d["revision"].as_i64().unwrap()).execute(&mut *c).await.map_err(offline)?;
            } else {
                evidence::join(&mut d, a)?;
            }
            cancel(c, id).await?;
        }
        "edit" => {
            d["research"] = Value::Null;
            d["intent"] = Value::Null;
            if let Some(note) = a.get("note") {
                check(note.as_str().is_some_and(|s| safe(s, 4096)))?;
                if *note != d["note"] {
                    if d["cards"].as_array().is_some_and(|v| !v.is_empty()) {
                        sqlx::query(
                            "UPDATE discovery_versions SET content=NULL WHERE id=$1 AND owner=$2",
                        )
                        .bind(id)
                        .bind(owner)
                        .execute(&mut *c)
                        .await
                        .map_err(offline)?;
                    }
                    d["definition_input"] = Value::Null;
                    d["note"] = note.clone();
                    d["answers"] = json!({});
                    d["round"] = json!(0);
                    d["cards"] = json!([]);
                }
            }
            d["reports"] = Value::Null;
            let goal = field(a, "goal")?;
            let excluded = field(a, "excluded")?;
            if !(goal.is_empty() || safe(goal, 1000))
                || !(excluded.is_empty() || safe(excluded, 800))
            {
                return Err(BAD);
            }
            check(a["confirmed"] == false || a["confirmed"] == true && !goal.trim().is_empty())?;
            d["goal"] = json!(goal);
            d["excluded"] = json!(excluded);
            d["confirmed"] = a["confirmed"].clone();
            d["grant"] = json!("");
            if a["reset"] == true {
                d["answers"] = json!({});
                d["round"] = json!(0);
            }
            cancel(c, id).await?;
        }
        _ => return Err(BAD),
    }
    save(app, c, d).await
}
