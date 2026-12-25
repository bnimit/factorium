#[path = "provider/connections.rs"]
pub mod connections;
mod delivery;
pub mod discovery;
#[path = "products.rs"]
pub mod products;
use crate::{
    App, Provider, now,
    settings::{self, Choice, Settings},
};
use axum::body::Bytes;
use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode as S},
};
use factorium_domain::catalog::hash;
use factorium_pilot::provider::SAMPLE;
use jsonwebtoken::{Algorithm, Validation, decode};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Postgres, Transaction};
use std::collections::BTreeMap;
use std::sync::Arc;

type Api<T> = Result<T, S>;
type Tx<'a> = Transaction<'a, Postgres>;
fn offline<T>(_: T) -> S {
    S::SERVICE_UNAVAILABLE
}

#[derive(Deserialize)]
struct Claims {
    sub: String,
    project: Option<String>,
    tenant: String,
    iat: u64,
    exp: u64,
    auth_time: u64,
    amr: Vec<String>,
}
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
pub enum Command {
    List,
    Inspect {},
    Propose {
        digest: String,
        kind: String,
    },
    Decide {
        digest: String,
        subject: String,
        approve: bool,
        reason: String,
    },
    Reconcile {
        digest: String,
        subject: String,
    },
    Settings,
    Settle {
        #[serde(default)]
        probe: bool,
        digest: String,
        charged: i64,
        evidence: String,
    },
    Preview {
        comparison: Option<crate::comparison::Request>,
        generation: i64,
        agent: String,
        provider: String,
    },
    Configure {
        routing: Option<settings::Routing>,
        generation: i64,
        cap: i64,
        agents: BTreeMap<String, Choice>,
        keys: BTreeMap<String, String>,
    },
    Request {
        agent: String,
        provider: String,
        model: Option<String>,
        intent: Option<Intent>,
        #[serde(default)]
        test: bool,
    },
    Approve {
        digest: String,
    },
    Reject {
        digest: String,
    },
    Stop,
    Resume,
}

#[derive(serde::Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Intent {
    Studio {
        revision: String,
        mode: String,
        goal: String,
        consent: bool,
    },
    Idea {
        note: String,
    },
    Build {
        plan: String,
        answers: String,
    },
}
impl App {
    fn assertion(&self, headers: &HeaderMap) -> Api<Claims> {
        let p = &self.policy;
        if headers.get("x-factorium").and_then(|h| h.to_str().ok()) != Some("pilot") {
            return Err(S::FORBIDDEN);
        }
        let token = headers
            .get("authorization")
            .and_then(|h| h.to_str().ok())
            .and_then(|s| s.strip_prefix("Bearer "))
            .ok_or(S::UNAUTHORIZED)?;
        let mut v = Validation::new(Algorithm::RS256);
        v.leeway = 0;
        v.validate_nbf = true;
        v.set_issuer(&[&p.issuer]);
        v.set_audience(&[&p.audience]);
        v.set_required_spec_claims(&["sub", "exp", "iss", "aud"]);
        let c = decode::<Claims>(token, &self.identity, &v)
            .map_err(|_| S::UNAUTHORIZED)?
            .claims;
        let t = now();
        if c.iat > t
            || c.exp <= t
            || c.exp - c.iat > 300
            || c.auth_time > c.iat
            || t - c.auth_time > 300
            || !c.amr.iter().any(|a| a == "mfa")
        {
            return Err(S::UNAUTHORIZED);
        }
        if c.tenant != p.tenant || (p.products.is_some() && c.project.as_ref() != Some(&p.project))
        {
            return Err(S::FORBIDDEN);
        }
        Ok(c)
    }
    fn auth(&self, headers: &HeaderMap) -> Api<(Claims, &'static str)> {
        let c = self.assertion(headers)?;
        let p = &self.policy;
        let role = if c.sub == p.operator {
            "operator"
        } else if c.sub == p.reviewer {
            "reviewer"
        } else if c.sub == p.admin {
            "admin"
        } else {
            return Err(S::FORBIDDEN);
        };
        Ok((c, role))
    }
    async fn lock(&self) -> Api<(Tx<'_>, bool, i64)> {
        let mut tx = self.db.begin().await.map_err(offline)?;
        let (enabled, generation) = sqlx::query_as(
            "SELECT enabled,generation FROM pilot_control WHERE policy=$1 AND direct_catalog=$2 FOR UPDATE",
        )
        .bind(&self.pin).bind(sqlx::types::Json(&self.catalog))
        .fetch_one(&mut *tx)
        .await
        .map_err(offline)?;
        Ok((tx, enabled, generation))
    }
    async fn subject(
        &self,
        settings: &Settings,
        agent: &str,
        name: &str,
        model: Option<&str>,
        input: (bool, Option<Intent>),
        generation: i64,
    ) -> Api<(Value, Provider, i64)> {
        let (test, intent) = input;
        let planning = matches!(intent, Some(Intent::Idea { .. }));
        let studio = matches!(intent, Some(Intent::Studio { .. }));
        if !studio
            && intent.is_some()
            && (test
                || self.policy.engineering.is_none()
                || if planning {
                    agent != "product"
                } else {
                    agent != "backend"
                })
        {
            return Err(S::BAD_REQUEST);
        }
        if factorium_domain::catalog::role(agent).is_err() {
            return Err(S::BAD_REQUEST);
        }
        if test && !self.policy.allow_agent_tests {
            return Err(S::FORBIDDEN);
        }
        let edit = !test && agent == "backend" && self.policy.engineering.is_some();
        if !studio && !test && !edit && !planning && !matches!(agent, "intake" | "feasibility") {
            return Err(S::BAD_REQUEST);
        }
        let src = if let Some(Intent::Studio {
            revision,
            mode,
            goal,
            consent,
        }) = &intent
        {
            if self.policy.studio_operator.as_ref() != Some(&self.policy.operator) || !consent {
                return Err(S::FORBIDDEN);
            }
            if test
                || agent != "product"
                || revision.len() != 64
                || !revision
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
                || !matches!(mode.as_str(), "loan" | "reserve" | "track")
                || !matches!(goal.as_str(), "find" | "enter" | "monitor")
            {
                return Err(S::BAD_REQUEST);
            }
            json!({"intent":intent,"evidence":json!({"mode":mode,"goal":goal}).to_string()})
        } else if test {
            json!({"test":true,"evidence":SAMPLE})
        } else if edit || planning {
            let mut source = self.inspect().await?;
            let mut request = json!({"untrusted_issue":source["evidence"],"path":source["inspection"]["source"],"untrusted_module":source["inspection"]["content"]});
            if let Some(task) = &intent {
                source["intent"] = json!(task);
                match task {
                    Intent::Studio { .. } => return Err(S::BAD_REQUEST),
                    Intent::Idea { note } => {
                        if note.trim().is_empty() || note.len() > 1500 || note.contains('\0') {
                            return Err(S::UNPROCESSABLE_ENTITY);
                        }
                        request["untrusted_idea"] = json!(note);
                    }
                    Intent::Build { plan, answers } => {
                        if answers.trim().is_empty()
                            || answers.len() > 1000
                            || answers.contains('\0')
                        {
                            return Err(S::UNPROCESSABLE_ENTITY);
                        }
                        let mut conn = self.db.acquire().await.map_err(offline)?;
                        let prior = job(&mut conn, plan).await?;
                        let sent: Value = serde_json::from_str(field(&prior, "evidence")?)
                            .map_err(|_| S::CONFLICT)?;
                        if prior["agent"] != "product"
                            || prior["intent"]["kind"] != "idea"
                            || prior["state"] != "complete"
                            || prior["generation"] != generation
                            || prior["policy"] != self.pin
                            || prior["branch"] != source["branch"]
                            || prior["revision"] != source["revision"]
                            || prior["inspection"] != source["inspection"]
                            || prior["issue_id"] != source["issue_id"]
                            || prior["updated"] != source["updated"]
                            || sent["untrusted_issue"] != source["evidence"]
                        {
                            return Err(S::CONFLICT);
                        }
                        request["untrusted_idea"] = prior["intent"]["note"].clone();
                        request["proposed_plan"] = prior["result"]["answer"].clone();
                        request["operator_answers"] = json!(answers);
                        source["complexity"] = request["proposed_plan"]["complexity"].clone();
                    }
                }
            }
            source["evidence"] = json!(request.to_string());
            source
        } else {
            let _permit = self.reads.try_acquire().map_err(|_| S::TOO_MANY_REQUESTS)?;
            tokio::time::timeout(
                std::time::Duration::from_secs(40),
                self.github
                    .as_ref()
                    .ok_or(S::FORBIDDEN)?
                    .snapshot(&self.policy),
            )
            .await
            .map_err(|_| S::GATEWAY_TIMEOUT)?
            .map_err(|_| S::CONFLICT)?
        };
        let (tariff, transport, selection) = settings.route(self, agent, name, model, &src)?;
        let request = transport
            .digest(
                if studio {
                    "studio_view"
                } else if planning {
                    "idea_plan"
                } else if edit {
                    "backend_edit"
                } else {
                    agent
                },
                field(&src, "evidence")?,
            )
            .map_err(|_| S::UNPROCESSABLE_ENTITY)?;
        let mut value = json!({"agent":agent,"selection":selection,"tariff":tariff,"policy":self.pin,"generation":generation,"request":request});
        value
            .as_object_mut()
            .unwrap()
            .extend(src.as_object().unwrap().clone());
        Ok((value, transport, tariff.maximum().map_err(offline)?))
    }
}
// All call sites hold the project lock through budget checks and commit.
// No HTTP request may leave without exactly one durable reservation.
async fn reserve(conn: &mut PgConnection, digest: &str, reviewer: Option<&str>) -> Api<()> {
    let changed = sqlx::query(
        "UPDATE pilot_jobs SET state='sending',reviewer=$2,reserved_at=clock_timestamp()
        WHERE digest=$1 AND state='review' AND reserved_at IS NULL
        AND ((kind='probe' AND $2 IS NULL) OR
             (kind<>'probe' AND requested_by<>$2 AND (reviewer IS NULL OR reviewer=$2)))
        AND EXISTS (SELECT 1 FROM pilot_control WHERE enabled)",
    )
    .bind(digest)
    .bind(reviewer)
    .execute(conn)
    .await
    .map_err(offline)?;
    if changed.rows_affected() != 1 {
        return Err(S::CONFLICT);
    }
    Ok(())
}
async fn audit(conn: &mut PgConnection, actor: &str, event: &str, digest: &str) -> Api<()> {
    sqlx::query("INSERT INTO pilot_audit(actor,event,subject) VALUES($1,$2,$3)")
        .bind(actor)
        .bind(event)
        .bind(digest)
        .execute(conn)
        .await
        .map_err(offline)?;
    Ok(())
}
macro_rules! job_view {
    ($suffix:literal) => {
        concat!(
            "SELECT subject || CASE WHEN comparison IS NULL THEN '{}'::jsonb ELSE jsonb_build_object('comparison',comparison) END || jsonb_build_object(
             'digest',digest,'state',CASE WHEN result ? 'proof' THEN 'reconciled' ELSE state END,
             'maximum',maximum,'result',CASE WHEN result ? 'proof' THEN NULL ELSE result END,
             'requested_by',requested_by,'reviewer',reviewer,'expires',expires,
             'delivery',(SELECT coalesce(jsonb_agg(to_jsonb(d) || jsonb_build_object('expired',expires<=clock_timestamp()) ORDER BY expires DESC),'[]') FROM pilot_delivery d WHERE d.job=pilot_jobs.digest),
             'verification',(SELECT evidence FROM pilot_checks WHERE digest=pilot_jobs.digest),
             'expired',expires<=clock_timestamp()) FROM pilot_jobs WHERE kind='legacy' ",
            $suffix
        )
    };
}
async fn job(conn: &mut PgConnection, id: &str) -> Api<Value> {
    sqlx::query_scalar(job_view!("AND digest=$1"))
        .bind(id)
        .fetch_optional(conn)
        .await
        .map_err(offline)?
        .ok_or(S::NOT_FOUND)
}
fn field<'a>(v: &'a Value, k: &str) -> Api<&'a str> {
    v[k].as_str().ok_or(S::CONFLICT)
}

pub async fn handle(
    State(app): State<Arc<App>>,
    headers: HeaderMap,
    body: Bytes,
) -> Api<Json<Value>> {
    let (actor, role) = app.auth(&headers)?;
    if headers
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(';').next())
        != Some("application/json")
    {
        return Err(S::UNSUPPORTED_MEDIA_TYPE);
    }
    let cmd: Command = serde_json::from_slice(&body).map_err(|_| S::BAD_REQUEST)?;
    let who = &actor.sub;
    let p = &app.policy;
    let (mut tx, enabled, generation) = app.lock().await?;
    let mut settings = Settings::load(&mut tx).await?;
    let billing = if role == "admin" && matches!(cmd, Command::Settings | Command::Configure { .. })
    {
        sqlx::query_scalar::<_,Value>("SELECT jsonb_build_object(
            'settled',coalesce(sum(charged) FILTER (WHERE state='complete'),0),
            'held',coalesce(sum(maximum) FILTER (WHERE state IN ('uncertain','sending')),0)) FROM pilot_jobs")
            .fetch_one(&mut *tx).await.map_err(offline)?
    } else {
        Value::Null
    };
    let holds = if p.comparison.is_some() && !billing.is_null() {
        sqlx::query_scalar::<_,Value>("SELECT jsonb_build_object('attempt',digest,'kind',kind,'maximum',maximum,'state',state)
            FROM pilot_jobs WHERE state IN ('sending','uncertain') ORDER BY reserved_at LIMIT 100")
            .fetch_all(&mut *tx).await.map_err(offline)?
    } else {
        vec![]
    };
    let public = |settings: &Settings, spent: &settings::Spend, revision: i64| {
        let mut data = settings.public(&app, spent);
        data["generation"] = json!(revision);
        data["simulation"] = json!(cfg!(debug_assertions));
        data["billing"] = billing.clone();
        if let Some(profile) = &p.comparison {
            data["holds"] = json!(holds);
            data["comparison_payer"] = json!(profile.payer);
        }
        data["enrollment"] = json!(app.enrollment.is_some());
        data["enabled"] = json!(enabled);
        data["project"] = json!(p.project);
        data["valid_for"] = json!(actor.exp.min(actor.auth_time + 300).saturating_sub(now()));
        Json(data)
    };
    match cmd {
        Command::Propose { .. } | Command::Decide { .. } | Command::Reconcile { .. } => {
            drop(tx);
            delivery::handle(&app, &actor, role, cmd).await.map(Json)
        }
        Command::Inspect {} if role == "operator" && enabled => {
            drop(tx);
            let report = app.inspect().await?;
            let (mut tx, on, current) = app.lock().await?;
            if !on
                || generation != current
                || actor.exp <= now()
                || now().saturating_sub(actor.auth_time) > 300
            {
                return Err(S::CONFLICT);
            }
            audit(&mut tx, who, "inspected", &hash(report.to_string())).await?;
            tx.commit().await.map_err(offline)?;
            Ok(Json(report))
        }
        Command::Settle {
            probe,
            digest,
            charged,
            evidence,
        } if (role == "admin" || (role == "reviewer" && probe)) && p.comparison.is_some() => {
            if actor.exp <= now()
                || now().saturating_sub(actor.auth_time) > 300
                || evidence.len() != 64
                || !evidence.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return Err(S::BAD_REQUEST);
            }
            let changed=sqlx::query("UPDATE pilot_jobs SET state='complete',charged=$2,result=jsonb_build_object('proof',$3::text)
                WHERE digest=$1 AND kind=$5 AND requested_by<>$4 AND reviewer IS DISTINCT FROM $4 AND $2 BETWEEN 0 AND maximum AND
                (state='uncertain' OR (state='sending' AND coalesce(reserved_at,(SELECT accounting_since FROM pilot_control))<clock_timestamp()-interval '95 seconds'))")
              .bind(&digest).bind(charged).bind(&evidence).bind(who).bind(if probe{"probe"}else{"legacy"}).execute(&mut *tx).await.map_err(offline)?;
            if changed.rows_affected() != 1 {
                return Err(S::CONFLICT);
            }
            audit(&mut tx, who, "charge.reconciled", &digest).await?;
            tx.commit().await.map_err(offline)?;
            Ok(Json(json!({"settled":true})))
        }
        Command::Preview {
            comparison,
            generation: expected,
            agent,
            provider,
        } if role == "admin" => {
            if expected != generation
                || actor.exp <= now()
                || now().saturating_sub(actor.auth_time) > 300
            {
                return Err(S::CONFLICT);
            }
            factorium_domain::catalog::role(&agent).map_err(|_| S::BAD_REQUEST)?;
            let spent = settings::spend(&mut tx).await?;
            let sample = json!({"test":true,"evidence":SAMPLE});
            let reason = if !enabled {
                "Pilot stopped. Resume in the review queue."
            } else if !p.allow_agent_tests {
                "Synthetic tests disabled by project policy."
            } else if !matches!(
                settings.public(&app, &spent)["keys"][&provider].as_str(),
                Some("mounted" | "saved")
            ) {
                "Add a direct key in AI Connections and save changes."
            } else if let Ok((tariff, _, selection)) =
                settings.route(&app, &agent, &provider, None, &sample)
            {
                let maximum = tariff.maximum().map_err(offline)?;
                let limit = crate::comparison::allowance(&mut tx, &app).await?;
                let left = limit.left.min(settings.remaining(p, &spent, &agent));
                let mut result = if maximum <= left {
                    json!({"provider":provider,"model":tariff.model,"maximum":maximum,"selection":selection})
                } else if maximum > limit.left {
                    json!({"blocked":limit.reason})
                } else {
                    json!({"blocked":"Insufficient budget. Check the project and agent limits."})
                };
                if let Some(request) = comparison {
                    let policy = p.comparison.as_ref().ok_or(S::FORBIDDEN)?;
                    result["comparison"] = policy.compare(
                        &app,
                        crate::comparison::Scope::direct(&settings, &agent),
                        &provider,
                        &request,
                        left,
                    );
                }
                return Ok(Json(result));
            } else {
                "Check this agent’s pinned model, provider and connection revision."
            };
            Ok(Json(json!({"blocked":reason})))
        }
        Command::Settings if role == "admin" => {
            let spent = settings::spend(&mut tx).await?;
            Ok(public(&settings, &spent, generation))
        }
        Command::Configure {
            routing,
            generation: expected,
            cap,
            agents,
            keys,
        } if role == "admin" => {
            if expected != generation
                || actor.exp <= now()
                || now().saturating_sub(actor.auth_time) > 300
            {
                return Err(S::CONFLICT);
            }
            let spent = settings::spend(&mut tx).await?;
            let changes: Vec<_> = keys
                .iter()
                .map(|(k, v)| format!("{k}.{}", if v.is_empty() { "removed" } else { "replaced" }))
                .collect();
            if let Some(mode) = routing {
                if app
                    .policy
                    .products
                    .as_ref()
                    .is_none_or(|p| p.agents.is_none())
                {
                    return Err(S::UNPROCESSABLE_ENTITY);
                }
                settings.routing = mode;
            }
            settings.apply(&app, cap, agents, keys, &spent)?;
            sqlx::query("UPDATE pilot_control SET settings=$1,generation=generation+1")
                .bind(sqlx::types::Json(&settings))
                .execute(&mut *tx)
                .await
                .map_err(offline)?;
            let output = public(&settings, &spent, generation + 1);
            let fingerprint = hash(
                json!([
                    generation + 1,
                    cap,
                    settings.routing,
                    output.0["agents"],
                    app.pin
                ])
                .to_string(),
            );
            audit(&mut tx, who, "settings", &fingerprint).await?;
            for event in changes {
                audit(&mut tx, who, &event, &fingerprint).await?;
            }
            tx.commit().await.map_err(offline)?;
            Ok(output)
        }
        Command::List => {
            let jobs: Vec<Value> = sqlx::query_scalar(job_view!("ORDER BY created DESC LIMIT 50"))
                .fetch_all(&mut *tx)
                .await
                .map_err(offline)?;
            let spent = settings::spend(&mut tx).await?;
            let routing = settings.public(&app, &spent);
            Ok(Json(json!({
            "simulation":cfg!(debug_assertions),
            "valid_for":actor.exp.min(actor.auth_time+300).saturating_sub(now()),
            "creator":cfg!(debug_assertions)&&p.products.as_ref().is_some_and(|p|p.creator)&&role=="operator","products":p.products.as_ref().is_some_and(|p|p.workspace)&&role=="operator","discovery":p.discovery.is_some(),"studio":p.studio_operator.as_ref()==Some(&p.operator), "enabled":enabled, "generation":generation, "actor":who, "role":role,
            "project":p.project, "repository":p.name, "issue":p.issue,
            "publishing":p.engineering.as_ref().is_some_and(|s|s.delivery.is_some()),"engineering":p.engineering.is_some(),"share_body":p.share_body, "cap":settings.cap(p), "committed":spent.values().sum::<i64>(), "routing":routing,
            "providers":p.tariffs, "jobs":jobs
            })))
        }
        Command::Stop | Command::Resume if role == "admin" => {
            let on = matches!(cmd, Command::Resume);
            if enabled != on {
                sqlx::query("UPDATE pilot_control SET enabled=$1,generation=generation+1")
                    .bind(on)
                    .execute(&mut *tx)
                    .await
                    .map_err(offline)?;
                audit(&mut tx, who, if on { "resume" } else { "stop" }, &app.pin).await?;
            }
            tx.commit().await.map_err(offline)?;
            Ok(Json(json!({"enabled":on})))
        }
        Command::Request {
            agent,
            provider,
            model,
            intent,
            test,
        } if role == "operator" => {
            if !enabled {
                return Err(S::CONFLICT);
            }
            drop(tx);
            let (subject, _, maximum) = app
                .subject(
                    &settings,
                    &agent,
                    &provider,
                    model.as_deref(),
                    (test, intent),
                    generation,
                )
                .await?;
            let digest = hash(subject.to_string());
            let (mut tx, on, current) = app.lock().await?;
            if !on
                || generation != current
                || actor.exp <= now()
                || now().saturating_sub(actor.auth_time) > 300
            {
                return Err(S::CONFLICT);
            }
            let comparison = crate::comparison::observe(&mut tx, &app, &settings, &subject).await?;
            let row=sqlx::query("INSERT INTO pilot_jobs(digest,subject,requested_by,maximum,comparison) VALUES($1,$2,$3,$4,$5) ON CONFLICT DO NOTHING")
 .bind(&digest).bind(subject).bind(who).bind(maximum).bind(comparison).execute(&mut *tx).await.map_err(offline)?;
            if row.rows_affected() == 1 {
                audit(&mut tx, who, "request", &digest).await?
            }
            let value = job(&mut tx, &digest).await?;
            tx.commit().await.map_err(offline)?;
            Ok(Json(value))
        }
        Command::Approve { ref digest } | Command::Reject { ref digest } if role == "reviewer" => {
            let item = job(&mut tx, digest).await?;
            if item["state"] != "review" {
                return Ok(Json(item));
            }
            if !enabled
                || item["generation"] != generation
                || item["expired"] == true
                || item["requested_by"] == *who
            {
                return Err(S::CONFLICT);
            }
            if matches!(cmd, Command::Reject { .. }) {
                sqlx::query("UPDATE pilot_jobs SET state='rejected',reviewer=$2 WHERE digest=$1")
                    .bind(digest)
                    .bind(who)
                    .execute(&mut *tx)
                    .await
                    .map_err(offline)?;
                audit(&mut tx, who, "reject", digest).await?;
                let row = job(&mut tx, digest).await?;
                tx.commit().await.map_err(offline)?;
                return Ok(Json(row));
            }
            drop(tx);
            let agent = field(&item, "agent")?;
            let (subject, transport, maximum) = app
                .subject(
                    &settings,
                    agent,
                    field(&item["tariff"], "provider")?,
                    if item["selection"]["mode"] == "manual" {
                        Some(field(&item["tariff"], "model")?)
                    } else {
                        None
                    },
                    (
                        item["test"] == true,
                        serde_json::from_value(item["intent"].clone()).map_err(|_| S::CONFLICT)?,
                    ),
                    generation,
                )
                .await?;
            if hash(subject.to_string()) != *digest {
                return Err(S::CONFLICT);
            }
            let (mut tx, on, current) = app.lock().await?;
            let latest = job(&mut tx, digest).await?;
            if latest["state"] != "review" {
                return Ok(Json(latest));
            }
            if !on
                || current != generation
                || latest["expired"] == true
                || actor.exp <= now()
                || now().saturating_sub(actor.auth_time) > 300
                || !settings.allows(p, &settings::spend(&mut tx).await?, agent, maximum)
                || maximum > crate::comparison::allowance(&mut tx, &app).await?.left
            {
                return Err(S::CONFLICT);
            }
            reserve(&mut tx, digest, Some(who)).await?;
            audit(&mut tx, who, "sending", digest).await?;
            tx.commit().await.map_err(offline)?;
            let receipt = transport
                .invoke(
                    if subject["intent"]["kind"] == "studio" {
                        "studio_view"
                    } else if subject["intent"]["kind"] == "idea" {
                        "idea_plan"
                    } else if subject["inspection"].is_object() {
                        "backend_edit"
                    } else {
                        agent
                    },
                    field(&subject, "evidence")?,
                    field(&subject, "request")?,
                )
                .await;
            let (mut tx, on, current) = app.lock().await?;
            let stale = subject["intent"]["kind"] == "studio"
                && (!on || current != generation || job(&mut tx, digest).await?["expired"] == true);
            let (state, cost, result) = match receipt {
                Ok(_) if stale => ("uncertain", None, None),
                Ok(r) => ("complete", Some(r.micros), Some(json!(r))),
                Err(_) => ("uncertain", None, None),
            };
            sqlx::query("UPDATE pilot_jobs SET state=$2,charged=$3,result=$4 WHERE digest=$1 AND state='sending'").bind(digest).bind(state).bind(cost).bind(result).execute(&mut *tx).await.map_err(offline)?;
            audit(&mut tx, who, state, digest).await?;
            let row = job(&mut tx, digest).await?;
            tx.commit().await.map_err(offline)?;
            Ok(Json(row))
        }
        _ => Err(S::FORBIDDEN),
    }
}
