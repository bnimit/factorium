//! Read-only comparison against an operator-reviewed fixture profile.
//! Neither the winner nor the comparison task can authorize a dispatch.
use crate::{
    App, now, segment,
    settings::{self, Routing, Settings},
};
use anyhow::{Result, ensure};
use axum::http::StatusCode as S;
use factorium_pilot::provider::{MAX_INPUT, MAX_OUTPUT, SAMPLE, accounting::Extras};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    version: u8,
    pub payer: String,
    payer_micros: i64,
    trial_micros: i64,
    trial_calls: i64,
    day_micros: i64,
    day_calls: i64,
    run_micros: i64,
    quality_floor: u8,
    models: BTreeMap<String, Profile>,
}
#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Task {
    Synthetic,
    Discovery,
    Engineering,
    Advice,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    region: String,
    healthy: bool,
    verified_until: u64,
    roles: Vec<String>,
    data: Vec<Task>,
    tools: Vec<String>,
    context: u64,
    output: u64,
    quality: Option<u8>,
    latency_ms: Option<u32>,
    extras: Option<Extras>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    task: Task,
    preference: Routing,
}
impl Policy {
    pub fn validate(&self, p: &crate::Policy) -> Result<()> {
        ensure!(
            cfg!(debug_assertions)
                && self.version == 1
                && segment(&self.payer)
                && self.quality_floor <= 100
        );
        ensure!(
            [
                self.payer_micros,
                self.trial_micros,
                self.trial_calls,
                self.day_micros,
                self.day_calls,
                self.run_micros
            ]
            .iter()
            .all(|v| (0..=1_000_000_000).contains(v))
        );
        for (id, m) in &self.models {
            ensure!(
                p.tariffs.iter().any(|t| &t.model == id)
                    && m.quality.unwrap_or(0) <= 100
                    && m.latency_ms != Some(0)
            );
            ensure!(
                m.roles
                    .iter()
                    .all(|r| factorium_domain::catalog::role(r).is_ok())
                    && m.tools.iter().all(|t| t == "read")
            );
        }
        Ok(())
    }

    pub fn compare(
        &self,
        app: &App,
        scope: Scope<'_>,
        provider: &str,
        request: &Request,
        remaining: i64,
    ) -> Value {
        let Scope {
            agent,
            pinned,
            selection,
        } = scope;
        let source = match request.task {
            Task::Engineering => json!({"evidence":SAMPLE,"inspection":{}}),
            _ => json!({"evidence":SAMPLE}),
        };
        let (mut target, reason) = settings::complexity(agent, &source);
        let reason = if let Some(s) = selection {
            target = serde_json::from_value(s["target"].clone()).unwrap_or(target);
            s["reason"].as_str().unwrap_or(reason)
        } else {
            reason
        };
        let mut denied = BTreeMap::new();
        let mut candidates = Vec::new();
        let mut reasons = BTreeSet::new();
        for t in app
            .policy
            .tariffs
            .iter()
            .filter(|t| t.provider == provider && pinned.is_none_or(|m| t.model == m))
        {
            let eligible = || {
                if let Some(s) = selection
                    && let Some(allowed) = s["shortlist"].as_array()
                    && !allowed.iter().any(|a| a["model"] == t.model)
                {
                    return Err("unapproved");
                }
                let m = self.models.get(&t.model).ok_or("unapproved")?;
                if !m.roles.iter().any(|r| r == agent) {
                    return Err("role");
                }
                if m.region != app.policy.region || !m.data.contains(&request.task) {
                    return Err("data");
                }
                if request.task == Task::Advice && !m.tools.iter().any(|t| t == "read") {
                    return Err("tools");
                }
                if !m.healthy {
                    return Err("health");
                }
                if m.verified_until <= now() {
                    return Err("expired_pricing");
                }
                if m.output < MAX_OUTPUT {
                    return Err("output");
                }
                let extras = m.extras.unwrap_or_default();
                if u128::from(m.context)
                    < u128::from(MAX_INPUT + MAX_OUTPUT)
                        + u128::from(extras.cache_read_tokens)
                        + u128::from(extras.cache_write_tokens)
                {
                    return Err("context");
                }
                let class = app.policy.tier(t);
                let quality = m.quality.unwrap_or([60, 75, 85][class as usize]);
                if quality < self.quality_floor {
                    return Err("quality_floor");
                }
                let latency = m.latency_ms.unwrap_or(5000);
                let maximum = extras
                    .total(
                        (MAX_INPUT, t.input_micros_per_million),
                        (MAX_OUTPUT, t.output_micros_per_million),
                    )
                    .map_err(|_| "unbounded_price")?;
                if maximum > remaining {
                    return Err("budget");
                }
                let distance = i64::from((class as u8).abs_diff(target as u8));
                let score = -i64::from(quality);
                let rank = match request.preference {
                    Routing::Economy => [maximum, distance, score],
                    Routing::Balanced => [distance, score, maximum],
                    Routing::Quality => [score, distance, maximum],
                };
                Ok((
                    (rank, latency, &t.model),
                    json!({"model":t.model,"class":class,"maximum":maximum,"quality":quality,"quality_default":m.quality.is_none(),"latency_ms":latency,"latency_default":m.latency_ms.is_none(),"verified_until":m.verified_until}),
                ))
            };
            match eligible() {
                Ok(row) => candidates.push(row),
                Err(reason) => {
                    reasons.insert(reason);
                    denied.insert(&t.model, reason);
                }
            }
        }
        candidates.sort_by_key(|v| v.0);
        let mut out = json!({"version":self.version,"payer":self.payer,"policy":request.preference,"task":request.task,
        "target":target,"reason":reason,"pinned":pinned,"provider":provider,"remaining":remaining,
        "quality_floor":self.quality_floor,"rejected":denied,"dispatch":false,
        "eligible":candidates.iter().map(|v|&v.1).collect::<Vec<_>>()});
        if let Some((_, winner)) = candidates.first() {
            out["model"] = winner["model"].clone();
            out["maximum"] = winner["maximum"].clone();
        } else {
            out["blocked"] = json!(if reasons.len() == 1 {
                reasons.pop_first().unwrap()
            } else {
                "no_eligible_model"
            });
        }
        out
    }
}

pub struct Allowance {
    pub left: i64,
    pub reason: &'static str,
}
/// The caller holds pilot_control through the transition to sending. One
/// project has one payer. Count all older payer revisions conservatively.
pub async fn allowance(conn: &mut PgConnection, app: &App) -> Result<Allowance, S> {
    let Some(p) = &app.policy.comparison else {
        return Ok(Allowance {
            left: i64::MAX,
            reason: "",
        });
    };
    let (held,total,calls,day,day_calls):(bool,i64,i64,i64,i64)=sqlx::query_as(
        "WITH ledger AS (SELECT coalesce(charged,maximum) AS cost,
           state='uncertain' OR (state='sending' AND (reserved_at IS NULL OR reserved_at<clock_timestamp()-interval '95 seconds')) AS unresolved,
           state<>'complete' OR coalesce(reserved_at,(SELECT accounting_since FROM pilot_control))>=date_trunc('day',statement_timestamp(),'UTC') AS today
         FROM pilot_jobs WHERE state IN ('sending','uncertain','complete'))
         SELECT coalesce(bool_or(unresolved),false),coalesce(sum(cost),0)::bigint,count(*),
           coalesce(sum(cost) FILTER(WHERE today),0)::bigint,count(*) FILTER(WHERE today) FROM ledger"
    ).fetch_one(conn).await.map_err(|_|S::SERVICE_UNAVAILABLE)?;
    let (left, reason) = if held {
        (0, "Unresolved provider charge. Reconcile before sending.")
    } else if calls >= p.trial_calls || day_calls >= p.day_calls {
        (0, "Call limit reached. Check trial and UTC daily limits.")
    } else {
        (
            p.run_micros
                .min(p.payer_micros - total)
                .min(p.trial_micros - total)
                .min(p.day_micros - day),
            "Insufficient run, payer, trial or daily allowance.",
        )
    };
    Ok(Allowance {
        left: left.max(0),
        reason,
    })
}

pub struct Scope<'a> {
    pub agent: &'a str,
    pub pinned: Option<&'a str>,
    pub selection: Option<&'a Value>,
}
impl<'a> Scope<'a> {
    pub fn direct(settings: &'a Settings, agent: &'a str) -> Self {
        Self {
            agent,
            pinned: settings.agents.get(agent).and_then(|a| a.model.as_deref()),
            selection: None,
        }
    }
}

/// Observe only an already-authorized preview. The comparison is separate
/// from its digest so a changing balance cannot cause a different send.
pub async fn observe(
    conn: &mut PgConnection,
    app: &App,
    settings: &Settings,
    subject: &Value,
) -> Result<Option<Value>, S> {
    let Some(policy) = &app.policy.comparison else {
        return Ok(None);
    };
    let agent = subject["agent"].as_str().ok_or(S::CONFLICT)?;
    let provider = subject["tariff"]["provider"].as_str().ok_or(S::CONFLICT)?;
    let mut scope = Scope::direct(settings, agent);
    scope.selection = Some(&subject["selection"]);
    if subject["selection"]["mode"] == "manual" {
        scope.pinned = subject["tariff"]["model"].as_str();
    }
    let task = if subject["test"] == true {
        Task::Synthetic
    } else if subject["inspection"].is_object() {
        Task::Engineering
    } else {
        Task::Discovery
    };
    let spent = settings::spend(conn).await?;
    let mut remaining =
        allowance(conn, app)
            .await?
            .left
            .min(settings.remaining(&app.policy, &spent, agent));
    if subject["purpose"].is_string() {
        let available:i64=sqlx::query_scalar("SELECT ($1 - coalesce(sum(coalesce(charged,maximum)),0))::bigint FROM pilot_jobs WHERE kind='discovery' AND state IN ('sending','uncertain','complete')")
            .bind(app.policy.discovery.as_ref().ok_or(S::CONFLICT)?.cap_micros).fetch_one(conn).await.map_err(|_|S::SERVICE_UNAVAILABLE)?;
        remaining = remaining.min(available)
    }
    Ok(Some(policy.compare(
        app,
        scope,
        provider,
        &Request {
            task,
            preference: settings.routing,
        },
        remaining,
    )))
}

pub fn advice(
    app: &App,
    settings: &Settings,
    agent: &str,
    selection: &Value,
    manual: Option<&str>,
) -> Option<Value> {
    let profile = app.policy.comparison.as_ref()?;
    let mut scope = Scope::direct(settings, agent);
    scope.pinned = scope.pinned.or(manual);
    scope.selection = Some(selection);
    Some(profile.compare(
        app,
        scope,
        selection["provider"].as_str()?,
        &Request {
            task: Task::Advice,
            preference: settings.routing,
        },
        selection["ceiling"].as_i64()?,
    ))
}
