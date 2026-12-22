use crate::{App, now};
use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode as S},
};
use factorium_domain::catalog::hash;
use jsonwebtoken::{Algorithm, Validation, decode};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Postgres, Transaction};
use std::sync::Arc;

type Api<T> = Result<T, S>;
type Tx<'a> = Transaction<'a, Postgres>;
fn offline<T>(_: T) -> S {
    S::SERVICE_UNAVAILABLE
}

#[derive(Deserialize)]
struct Claims {
    sub: String,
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
    Request { agent: String, provider: String },
    Approve { digest: String },
    Reject { digest: String },
    Stop,
    Resume,
}

impl App {
    fn auth(&self, headers: &HeaderMap) -> Api<(Claims, &'static str)> {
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
        if c.tenant != p.tenant {
            return Err(S::FORBIDDEN);
        }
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
            "SELECT enabled,generation FROM pilot_control WHERE policy=$1 FOR UPDATE",
        )
        .bind(&self.pin)
        .fetch_one(&mut *tx)
        .await
        .map_err(offline)?;
        Ok((tx, enabled, generation))
    }
    async fn subject(&self, agent: &str, name: &str, generation: i64) -> Api<(Value, usize, i64)> {
        let i = self
            .policy
            .tariffs
            .iter()
            .position(|t| t.provider == name)
            .ok_or(S::BAD_REQUEST)?;
        if !matches!(agent, "intake" | "feasibility") {
            return Err(S::BAD_REQUEST);
        }
        let _permit = self.reads.try_acquire().map_err(|_| S::TOO_MANY_REQUESTS)?;
        let src = tokio::time::timeout(
            std::time::Duration::from_secs(40),
            self.github.snapshot(&self.policy),
        )
        .await
        .map_err(|_| S::GATEWAY_TIMEOUT)?
        .map_err(|_| S::CONFLICT)?;
        let request = self.providers[i]
            .digest(agent, src["evidence"].as_str().ok_or(S::CONFLICT)?)
            .map_err(|_| S::UNPROCESSABLE_ENTITY)?;
        let tariff = &self.policy.tariffs[i];
        let mut value = json!({"agent":agent,"tariff":tariff,"policy":self.pin,"generation":generation,"request":request});
        value
            .as_object_mut()
            .unwrap()
            .extend(src.as_object().unwrap().clone());
        Ok((value, i, tariff.maximum().map_err(offline)?))
    }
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
async fn committed(conn: &mut PgConnection) -> Api<i64> {
    sqlx::query_scalar("SELECT coalesce(sum(coalesce(charged,maximum)),0)::bigint FROM pilot_jobs WHERE state IN ('complete','sending','uncertain')").fetch_one(conn).await.map_err(offline)
}
macro_rules! job_view {
    ($suffix:literal) => {
        concat!(
            "SELECT subject || jsonb_build_object(
             'digest',digest,'state',state,'maximum',maximum,'result',result,
             'requested_by',requested_by,'reviewer',reviewer,'expires',expires,
             'expired',expires<=clock_timestamp()) FROM pilot_jobs ",
            $suffix
        )
    };
}
async fn job(conn: &mut PgConnection, id: &str) -> Api<Value> {
    sqlx::query_scalar(job_view!("WHERE digest=$1"))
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
    Json(cmd): Json<Command>,
) -> Api<Json<Value>> {
    let (actor, role) = app.auth(&headers)?;
    let who = &actor.sub;
    let p = &app.policy;
    let (mut tx, enabled, generation) = app.lock().await?;
    match cmd {
        Command::List => {
            let jobs: Vec<Value> = sqlx::query_scalar(job_view!("ORDER BY created DESC LIMIT 50"))
                .fetch_all(&mut *tx)
                .await
                .map_err(offline)?;
            let spent = committed(&mut tx).await?;
            Ok(Json(json!({
            "simulation":cfg!(debug_assertions),
            "valid_for":actor.exp.min(actor.auth_time+300).saturating_sub(now()),
            "enabled":enabled, "generation":generation, "actor":who, "role":role,
            "project":p.project, "repository":p.name, "issue":p.issue,
            "share_body":p.share_body, "cap":p.cap_micros, "committed":spent,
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
        Command::Request { agent, provider } if role == "operator" => {
            if !enabled {
                return Err(S::CONFLICT);
            }
            drop(tx);
            let (subject, _, maximum) = app.subject(&agent, &provider, generation).await?;
            let digest = hash(subject.to_string());
            let (mut tx, on, current) = app.lock().await?;
            if !on
                || generation != current
                || actor.exp <= now()
                || now().saturating_sub(actor.auth_time) > 300
            {
                return Err(S::CONFLICT);
            }
            let row=sqlx::query("INSERT INTO pilot_jobs(digest,subject,requested_by,maximum) VALUES($1,$2,$3,$4) ON CONFLICT DO NOTHING")
 .bind(&digest).bind(subject).bind(who).bind(maximum).execute(&mut *tx).await.map_err(offline)?;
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
            let (subject, i, maximum) = app
                .subject(agent, field(&item["tariff"], "provider")?, generation)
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
                || committed(&mut tx).await? + maximum > p.cap_micros
            {
                return Err(S::CONFLICT);
            }
            sqlx::query("UPDATE pilot_jobs SET state='sending',reviewer=$2 WHERE digest=$1")
                .bind(digest)
                .bind(who)
                .execute(&mut *tx)
                .await
                .map_err(offline)?;
            audit(&mut tx, who, "sending", digest).await?;
            tx.commit().await.map_err(offline)?;
            let receipt = app.providers[i]
                .invoke(
                    agent,
                    field(&subject, "evidence")?,
                    field(&subject, "request")?,
                )
                .await;
            let (state, cost, result) = match receipt {
                Ok(r) => ("complete", Some(r.micros), Some(json!(r))),
                Err(_) => ("uncertain", None, None),
            };
            let mut tx = app.db.begin().await.map_err(offline)?;
            sqlx::query("UPDATE pilot_jobs SET state=$2,charged=$3,result=$4 WHERE digest=$1 AND state='sending'").bind(digest).bind(state).bind(cost).bind(result).execute(&mut *tx).await.map_err(offline)?;
            audit(&mut tx, who, state, digest).await?;
            let row = job(&mut tx, digest).await?;
            tx.commit().await.map_err(offline)?;
            Ok(Json(row))
        }
        _ => Err(S::FORBIDDEN),
    }
}
