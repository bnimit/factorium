//! Exact-route discovery and synthetic receipt verification. No agent dispatch.
use super::*;
use anyhow::{Context, ensure};
use factorium_pilot::provider::{bounded, client};
use serde::Serialize;
use std::time::Duration;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Pin {
    model: String,
    tag: String,
    provider: String,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Config {
    ttl_seconds: u64,
    region: String,
    zdr_only: bool,
    valid_until: u64,
    routes: Vec<Pin>,
}
impl Config {
    pub(super) fn load(dir: &Path, p: &Policy) -> anyhow::Result<Option<Self>> {
        let path = dir.join("openrouter.json");
        if !cfg!(debug_assertions) || !path.try_exists()? {
            return Ok(None);
        }
        let cfg: Self = serde_json::from_slice(&fs::read(path)?)?;
        ensure!(
            cfg.zdr_only
                && cfg.region == p.region
                && crate::segment(&cfg.region)
                && (1..=3600).contains(&cfg.ttl_seconds)
                && (1..=8).contains(&cfg.routes.len())
        );
        for (i, pin) in cfg.routes.iter().enumerate() {
            let parts: Vec<_> = pin.model.split('/').collect();
            ensure!(
                parts.len() == 2
                    && parts.iter().all(|s| crate::segment(s))
                    && parts[0] != "openrouter"
                    && pin.model.len() >= 10
                    && !cfg.routes[..i].iter().any(|old| old.model == pin.model)
            );
            let suffix = &pin.model.as_bytes()[pin.model.len() - 10..];
            ensure!(suffix.iter().enumerate().all(|(i, c)| if i == 4 || i == 7 {
                *c == b'-'
            } else {
                c.is_ascii_digit()
            }));
            ensure!(
                pin.tag.split('/').all(crate::segment)
                    && pin.tag.ends_with(&format!("/{}", cfg.region))
                    && (2..=4).contains(&pin.tag.split('/').count())
                    && crate::segment(&pin.provider)
            );
        }
        Ok(Some(cfg))
    }
}

// Exact decimal USD to trillionths of a dollar. Reject unsupported precision.
fn pico(v: &Value) -> anyhow::Result<u64> {
    let raw = match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => anyhow::bail!("missing price"),
    };
    ensure!(raw.len() <= 40);
    let (base, exp) = match raw.split_once(['e', 'E']) {
        Some((b, e)) => (b, e.parse::<i32>()?),
        None => (raw.as_str(), 0),
    };
    let (whole, frac) = base.split_once('.').unwrap_or((base, ""));
    ensure!(
        !whole.is_empty()
            && (-20..=12).contains(&exp)
            && whole
                .bytes()
                .chain(frac.bytes())
                .all(|b| b.is_ascii_digit())
    );
    let digits = format!("{whole}{frac}").parse::<u64>()?;
    let power = 12 + exp - frac.len() as i32;
    if power < 0 {
        let scale = 10u64.checked_pow((-power) as u32).context("precision")?;
        ensure!(digits % scale == 0);
        return Ok(digits / scale);
    }
    digits
        .checked_mul(10u64.checked_pow(power as u32).context("scale")?)
        .context("overflow")
}

#[derive(Serialize, Deserialize)]
struct Route {
    model: String,
    tag: String,
    provider: String,
    input_micros_per_million: u64,
    output_micros_per_million: u64,
    context_length: u64,
    parameters: Vec<String>,
}
fn unique(v: &Value, selected: impl Fn(&Value) -> bool) -> anyhow::Result<&Value> {
    let mut entries = v.as_array().context("list")?.iter().filter(|e| selected(e));
    let first = entries.next().context("missing endpoint")?;
    ensure!(entries.next().is_none(), "ambiguous endpoint");
    Ok(first)
}
fn route(pin: &Pin, data: &Value) -> anyhow::Result<Route> {
    ensure!(data["id"] == pin.model);
    let prefix = format!("{}/", pin.tag);
    let ep = unique(&data["endpoints"], |e| {
        e["tag"]
            .as_str()
            .is_some_and(|s| s == pin.tag || s.starts_with(&prefix))
    })?;
    ensure!(ep["tag"] == pin.tag && ep["provider_name"] == pin.provider);
    let pricing = ep["pricing"].as_object().context("pricing")?;
    for (name, price) in pricing {
        if !matches!(name.as_str(), "prompt" | "completion") {
            ensure!(pico(price)? == 0)
        }
    }
    let rate = |name: &str| -> anyhow::Result<u64> {
        let n = pico(&ep["pricing"][name])?;
        ensure!((1..=1_000_000_000).contains(&n));
        Ok(n)
    };
    let context_length = ep["context_length"].as_u64().context("context")?;
    let supported = ep["supported_parameters"]
        .as_array()
        .context("parameters")?;
    ensure!(context_length >= 128 && supported.iter().any(|p| p == "max_tokens"));
    let parameters = ["max_tokens", "response_format", "tools"]
        .into_iter()
        .filter(|p| supported.iter().any(|v| v == *p))
        .map(str::to_owned)
        .collect();
    Ok(Route {
        model: pin.model.clone(),
        tag: pin.tag.clone(),
        provider: pin.provider.clone(),
        context_length,
        parameters,
        input_micros_per_million: rate("prompt")?,
        output_micros_per_million: rate("completion")?,
    })
}

struct Router<'a> {
    base: String,
    key: &'a str,
    http: reqwest::Client,
}
impl Router<'_> {
    async fn get(&self, path: &str, max: usize) -> anyhow::Result<Value> {
        let v = bounded(
            self.http
                .get(format!("{}/{}", self.base, path))
                .bearer_auth(self.key),
            max,
        )
        .await?;
        ensure!(v["error"].is_null());
        Ok(v)
    }
    async fn discover(&self, cfg: &Config) -> anyhow::Result<Vec<Route>> {
        let models = self.get("models", 4 * 1024 * 1024).await?;
        let mut out = Vec::new();
        for pin in &cfg.routes {
            let m = unique(&models["data"], |m| m["id"] == pin.model)?;
            ensure!(m["canonical_slug"] == pin.model);
            let v = self
                .get(&format!("models/{}/endpoints", pin.model), 256 * 1024)
                .await?;
            out.push(route(pin, &v["data"])?);
        }
        Ok(out)
    }
    async fn probe(&self, r: &Route, evidence: &mut Value) -> anyhow::Result<Value> {
        let body = json!({"model":r.model,"messages":[{"role":"user","content":"Reply OK"}],"max_tokens":8,"stream":false,"service_tier":"default",
            "provider":{"only":[r.tag],"allow_fallbacks":false,"require_parameters":true,"data_collection":"deny","zdr":true,
                "max_price":{"prompt":r.input_micros_per_million as f64/1e6,"completion":r.output_micros_per_million as f64/1e6,"request":0}}});
        let v = bounded(
            self.http
                .post(format!("{}/chat/completions", self.base))
                .bearer_auth(self.key)
                .json(&body),
            16384,
        )
        .await?;
        let id = v["id"]
            .as_str()
            .filter(|s| s.starts_with("gen-") && crate::segment(s))
            .context("generation")?;
        evidence["generation_hash"] = json!(hash(id));
        let receipt = self.get(&format!("generation?id={id}"), 32768).await?;
        let g = &receipt["data"];
        if g["id"] == id
            && g["is_byok"] == false
            && let Ok(reported) = pico(&g["total_cost"])
        {
            evidence["reported_micros"] = json!(reported.div_ceil(1_000_000));
        }
        let u = &v["usage"];
        let input = u["prompt_tokens"].as_u64().context("input")?;
        let output = u["completion_tokens"].as_u64().context("output")?;
        let cost = pico(&u["cost"])?;
        ensure!(
            v["error"].is_null()
                && v["provider"] == r.provider
                && v["model"] == r.model
                && g["id"] == id
                && g["model"] == r.model
                && g["provider_name"] == r.provider
                && g["is_byok"] == false
                && u["is_byok"] == false
                && g["native_tokens_prompt"] == input
                && g["native_tokens_completion"] == output
                && pico(&g["total_cost"])? == cost
                && (1..=120).contains(&input)
                && (1..=8).contains(&output)
                && u["total_tokens"] == input + output
                && cost
                    == input * r.input_micros_per_million + output * r.output_micros_per_million
        );
        let choice = unique(&v["choices"], |_| true)?;
        ensure!(
            choice["finish_reason"] == "stop"
                && choice["message"] == json!({"role":"assistant","content":"OK"})
        );
        Ok(
            json!({"generation_hash":hash(id),"account_micros":cost.div_ceil(1_000_000),"input":input,"output":output}),
        )
    }
}

async fn read(c: &mut PgConnection, row: &Connection, cfg: &Config, generation: i64) -> Api<Value> {
    let record: Option<(Value, bool, String, Option<Value>)> = sqlx::query_as(
        "SELECT snapshot,expires>clock_timestamp(),phase,receipt FROM pilot_catalogs
         WHERE connection=$1 AND revision=$2 AND snapshot IS NOT NULL",
    )
    .bind(&row.id)
    .bind(row.revision)
    .fetch_optional(c)
    .await
    .map_err(offline)?;
    let (mut snapshot, valid, phase, receipt) = record.ok_or(S::CONFLICT)?;
    let digest = hash(json!([row.id, row.revision, cfg, snapshot]).to_string());
    snapshot["fresh"] = json!(
        valid
            && matches!(phase.as_str(), "fresh" | "verified")
            && cfg.valid_until > now()
            && snapshot["generation"] == generation
            && snapshot["valid_until"].as_u64().is_some_and(|t| t > now())
            && snapshot["policy"] == hash(json!(cfg).to_string())
    );
    snapshot["digest"] = json!(digest);
    snapshot["status"] = json!(phase);
    snapshot["receipt"] = json!(receipt);
    Ok(snapshot)
}

pub(super) async fn handle(
    app: &App,
    e: &Enrollment,
    mut tx: Tx<'_>,
    actor: &Claims,
    row: Connection,
    cmd: Command,
    generation: i64,
) -> Api<Response> {
    let cfg = e
        .router
        .as_ref()
        .filter(|_| cfg!(debug_assertions))
        .ok_or(S::NOT_FOUND)?;
    if row.provider != "openrouter" || row.state != "saved" {
        return Err(S::CONFLICT);
    }
    if matches!(cmd, Command::Catalog { .. }) {
        return Ok(Json(read(&mut tx, &row, cfg, generation).await?).into_response());
    }
    if cfg.valid_until <= now() {
        return Err(S::CONFLICT);
    }
    let key = e
        .wrapper(&mut tx, row.key_version, false)
        .await?
        .open(&row.label(), row.secret.as_ref().ok_or(S::CONFLICT)?)?;
    let router = Router {
        base: format!("{}/api/v1", app.runtime.router_origin()),
        key: &key,
        http: client().map_err(offline)?,
    };
    let token = random()?;
    // Mark stale before fetching, and persist a non-retryable fence before a probe.
    // Never wait for the network while holding the project lock.
    let probe = if let Command::CheckRoute { model, digest, .. } = cmd {
        let snapshot = read(&mut tx, &row, cfg, generation).await?;
        if snapshot["fresh"] != true
            || snapshot["digest"] != digest
            || snapshot["status"] != "fresh"
        {
            return Err(S::CONFLICT);
        }
        let selected =
            unique(&snapshot["routes"], |r| r["model"] == model).map_err(|_| S::CONFLICT)?;
        let route: Route = serde_json::from_value(selected.clone()).map_err(offline)?;
        let held = sqlx::query(
            "UPDATE pilot_catalogs SET token=$3,phase='checking'
            WHERE connection=$1 AND revision=$2 AND phase='fresh' AND expires>clock_timestamp()",
        )
        .bind(&row.id)
        .bind(row.revision)
        .bind(&token)
        .execute(&mut *tx)
        .await
        .map_err(offline)?;
        if held.rows_affected() != 1 {
            return Err(S::CONFLICT);
        }
        Some(route)
    } else {
        let start = sqlx::query(
            "INSERT INTO pilot_catalogs(connection,revision,token,expires,phase)
            VALUES($1,$2,$3,now(),'refreshing')
            ON CONFLICT(connection,revision) DO UPDATE SET token=$3,expires=now(),phase='refreshing'
            WHERE pilot_catalogs.phase NOT IN ('checking','quarantined')",
        )
        .bind(&row.id)
        .bind(row.revision)
        .bind(&token)
        .execute(&mut *tx)
        .await
        .map_err(offline)?;
        if start.rows_affected() != 1 {
            return Err(S::CONFLICT);
        }
        None
    };
    let attempt = if let Some(route) = &probe
        && app.policy.comparison.is_some()
    {
        let maximum = factorium_pilot::provider::accounting::Extras::default()
            .total(
                (120, route.input_micros_per_million),
                (8, route.output_micros_per_million),
            )
            .map_err(offline)?;
        Some(
            hold_probe(
                &mut tx,
                app,
                actor,
                json!([row.id, row.revision, route, hash(&token)]),
                maximum,
            )
            .await?,
        )
    } else {
        None
    };
    let event = if probe.is_some() {
        "router.check"
    } else {
        "router.refresh"
    };
    audit(&mut tx, &actor.sub, event, &row.id).await?;
    tx.commit().await.map_err(offline)?;
    let timeout = Duration::from_secs(25);
    let mut evidence = json!({"reconciliation_required":true});
    let result = match &probe {
        Some(route) => tokio::time::timeout(timeout, router.probe(route, &mut evidence))
            .await
            .ok()
            .and_then(Result::ok),
        None => {
            let routes = tokio::time::timeout(timeout, router.discover(cfg))
                .await
                .ok()
                .and_then(Result::ok)
                .ok_or(S::BAD_GATEWAY)?;
            let ts = now();
            Some(
                json!({"routes":routes,"dispatch":false,"evidence":"advertised","last_success":ts,
                "region":cfg.region,"zdr_only":true,"currency":"USD","policy":hash(json!(cfg).to_string()),
                "revision":row.revision,"generation":generation,"snapshot":token,"valid_until":(ts+cfg.ttl_seconds).min(cfg.valid_until)}),
            )
        }
    };
    let (mut tx, on, current) = app.lock().await?;
    let active:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pilot_connections WHERE id=$1 AND revision=$2 AND state='saved')")
        .bind(&row.id).bind(row.revision).fetch_one(&mut *tx).await.map_err(offline)?;
    let current = on
        && active
        && generation == current
        && actor.exp > now()
        && actor.auth_time + 300 > now()
        && cfg.valid_until > now();
    let value = if probe.is_some() {
        let ok = current && result.is_some();
        let mut value = result.unwrap_or(evidence);
        let phase: String = sqlx::query_scalar(
            "UPDATE pilot_catalogs SET receipt=$4,
           phase=CASE WHEN $5 AND expires>clock_timestamp() THEN 'verified' ELSE 'quarantined' END
           WHERE connection=$1 AND revision=$2 AND token=$3 RETURNING phase",
        )
        .bind(&row.id)
        .bind(row.revision)
        .bind(&token)
        .bind(&value)
        .bind(ok)
        .fetch_one(&mut *tx)
        .await
        .map_err(offline)?;

        value["status"] = json!(phase);
        value["evidence"] = json!("fixture");
        settle_probe(&mut tx, attempt, &mut value).await?;
        sqlx::query(
            "INSERT INTO pilot_provider_receipts(attempt,connection,revision,evidence)
           VALUES($1,$2,$3,$4)",
        )
        .bind(&token)
        .bind(&row.id)
        .bind(row.revision)
        .bind(&value)
        .execute(&mut *tx)
        .await
        .map_err(offline)?;
        audit(&mut tx, &actor.sub, &format!("router.{phase}"), &row.id).await?;
        value
    } else {
        if !current {
            return Err(S::CONFLICT);
        }
        let saved=sqlx::query("UPDATE pilot_catalogs SET snapshot=$4,expires=to_timestamp($5),phase='fresh',receipt=NULL
            WHERE connection=$1 AND revision=$2 AND token=$3")
            .bind(&row.id).bind(row.revision).bind(&token).bind(result)
            .bind((now()+cfg.ttl_seconds).min(cfg.valid_until) as f64)
            .execute(&mut *tx).await.map_err(offline)?;
        if saved.rows_affected() != 1 {
            return Err(S::CONFLICT);
        }
        read(&mut tx, &row, cfg, generation).await?
    };
    tx.commit().await.map_err(offline)?;
    if !current {
        return Err(S::CONFLICT);
    }
    Ok(Json(value).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_decimal_prices() {
        assert_eq!(pico(&json!("0.0000025")).unwrap(), 2_500_000);
        assert_eq!(pico(&json!(1.5e-5)).unwrap(), 15_000_000);
        for bad in ["-1", "1e600", "0.0000000000001", "NaN"] {
            assert!(pico(&json!(bad)).is_err())
        }
    }
}
