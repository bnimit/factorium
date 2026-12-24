//! Operator-only endpoint registry. Profile data never comes from a request.
use super::*;
use anyhow::{Context, ensure};
use serde::Serialize;
use std::{
    net::{IpAddr, SocketAddr},
    time::Duration,
};

#[path = "compatible.rs"]
mod compatible;

#[derive(Serialize, Deserialize, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub(super) enum Feature {
    Text,
    Structured,
    Stream,
    Tools,
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Compatible,
    Ollama,
    Vllm,
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Network {
    Fixture,
    Private,
    Public,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
enum Billing {
    Unmetered,
    Metered {
        input_micros_per_million: u64,
        output_micros_per_million: u64,
        trusted: bool,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Endpoint {
    id: String,
    kind: Kind,
    model: String,
    base: String,
    ip: IpAddr,
    network: Network,
    features: Vec<Feature>,
    daily_calls: i64,
    timeout_ms: u64,
    valid_until: u64,
    cloud_disabled: bool,
    isolated: bool,
    billing: Billing,
}
pub(super) fn load(dir: &Path) -> anyhow::Result<Vec<Endpoint>> {
    let path = dir.join("endpoints.json");
    if !path.try_exists()? {
        return Ok(vec![]);
    }
    let entries: Vec<Endpoint> = serde_json::from_slice(&fs::read(path)?)?;
    ensure!(entries.len() <= 32);
    for (i, endpoint) in entries.iter().enumerate() {
        ensure!(!entries[..i].iter().any(|p| p.id == endpoint.id));
        endpoint.validate()?;
    }
    Ok(entries)
}

impl Endpoint {
    fn validate(&self) -> anyhow::Result<()> {
        ensure!(
            crate::segment(&self.id)
                && self.model.len() <= 128
                && self.model.split('/').all(crate::segment)
                && !self.model.ends_with("latest")
                && !self.model.ends_with("-cloud")
        );
        ensure!(
            self.isolated
                && self.cloud_disabled
                && (1..=24).contains(&self.daily_calls)
                && (100..=10000).contains(&self.timeout_ms)
                && self.features.contains(&Feature::Text)
                && self
                    .features
                    .iter()
                    .enumerate()
                    .all(|(i, f)| !self.features[..i].contains(f))
        );
        match self.billing {
            Billing::Unmetered => ensure!(self.network != Network::Public),
            Billing::Metered {
                input_micros_per_million: i,
                output_micros_per_million: o,
                trusted,
            } => {
                ensure!(
                    trusted && (1..=1_000_000_000).contains(&i) && (1..=1_000_000_000).contains(&o)
                )
            }
        }
        let url = reqwest::Url::parse(&self.base)?;
        let IpAddr::V4(ip) = self.ip else {
            anyhow::bail!("IPv4 pin required")
        };
        if self.network == Network::Fixture {
            ensure!(
                cfg!(debug_assertions)
                    && ip == std::net::Ipv4Addr::LOCALHOST
                    && self.base == format!("http://127.0.0.1:{}/v1", env::var("PILOT_TEST_PORT")?)
            );
        } else {
            let host = url.domain().context("DNS host required")?;
            ensure!(
                host.contains('.')
                    && host.split('.').all(crate::segment)
                    && url.scheme() == "https"
                    && self.base == format!("{}/v1", url.origin().ascii_serialization())
                    && url.port_or_known_default().is_some_and(|p| p > 0)
            );
            if self.network == Network::Private {
                ensure!(ip.is_private());
            } else {
                ensure!(
                    self.kind == Kind::Compatible
                        && !ip.is_private()
                        && !ip.is_documentation()
                        && !matches!(
                            ip.octets(),
                            [0 | 127 | 224..=255, ..]
                                | [100, 64..=127, ..]
                                | [169, 254, ..]
                                | [192, 0, 0, ..]
                                | [192, 88, 99, ..]
                                | [198, 18..=19, ..]
                                | [168, 63, 129, 16]
                        )
                );
            }
        }
        Ok(())
    }
    fn pin(&self, answers: &[SocketAddr], port: u16) -> anyhow::Result<SocketAddr> {
        let fixed = SocketAddr::new(self.ip, port);
        ensure!(
            !answers.is_empty() && answers.iter().all(|a| *a == fixed),
            "unapproved resolution"
        );
        Ok(fixed)
    }
    async fn client(&self) -> anyhow::Result<reqwest::Client> {
        let url = reqwest::Url::parse(&self.base)?;
        let host = url.host_str().context("missing host")?;
        let port = url.port_or_known_default().context("port")?;
        let addresses = tokio::net::lookup_host((host, port))
            .await?
            .collect::<Vec<_>>();
        let pin = self.pin(&addresses, port)?;
        // Use the approved IP directly after resolution, preserving TLS SNI and
        // the standard root store. Never re-resolve or follow a redirect.
        let mut builder = reqwest::Client::builder();
        if self.network == Network::Fixture {
            // Keep the transport on loopback even on a host with external routes.
            builder = builder.local_address(self.ip);
        }
        Ok(builder
            .no_proxy()
            .resolve(host, pin)
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .https_only(self.network != Network::Fixture)
            .timeout(Duration::from_millis(self.timeout_ms))
            .build()?)
    }
    fn digest(&self, app: &App, generation: i64, day: i64) -> String {
        hash(json!([app.pin, generation, day, self]).to_string())
    }
    fn charge(&self, input: u64, output: u64) -> Value {
        match self.billing {
            Billing::Unmetered => json!({"infrastructure_cost":"unknown","billing":"unmetered"}),
            Billing::Metered {
                input_micros_per_million: i,
                output_micros_per_million: o,
                ..
            } => {
                json!({"account_micros":(i*input+o*output).div_ceil(1_000_000),"billing":"fixture"})
            }
        }
    }
}

pub(super) async fn handle(
    app: &App,
    e: &Enrollment,
    mut tx: Tx<'_>,
    actor: &Claims,
    cmd: Command,
    generation: i64,
) -> Api<Response> {
    let day = (now() / 86400) as i64;
    let Command::CheckEndpoint {
        id,
        digest,
        feature,
    } = cmd
    else {
        let mut entries = vec![];
        for ep in &e.endpoints {
            let digest = ep.digest(app, generation, day);
            let (used, checks): (i64, Value) = sqlx::query_as(
                "SELECT count(*),
                    coalesce(jsonb_object_agg(feature,coalesce(result->>'status','pending'))
                        FILTER (WHERE digest=$1),'{}')
                 FROM pilot_endpoint_checks WHERE endpoint=$2 AND day=$3",
            )
            .bind(&digest)
            .bind(&ep.id)
            .bind(day)
            .fetch_one(&mut *tx)
            .await
            .map_err(offline)?;
            let remaining = (ep.daily_calls - used).max(0);
            let testable = cfg!(debug_assertions)
                && ep.network == Network::Fixture
                && ep.valid_until > now()
                && remaining > 0
                && checks
                    .as_object()
                    .is_some_and(|m| m.len() < ep.features.len());
            entries.push(json!({
                "id":ep.id,"model":ep.model,"kind":ep.kind,"features":ep.features,
                "digest":digest,"checks":checks,"dispatch":false,"billing":ep.billing,
                "valid_until":ep.valid_until,"daily_calls":ep.daily_calls,"timeout_ms":ep.timeout_ms,
                "testable":testable,"remaining_today":remaining
            }));
        }
        return Ok(Json(json!({"endpoints":entries})).into_response());
    };
    let ep = e
        .endpoints
        .iter()
        .find(|v| v.id == id)
        .ok_or(S::NOT_FOUND)?;
    if !cfg!(debug_assertions)
        || ep.network != Network::Fixture
        || ep.valid_until <= now()
        || ep.digest(app, generation, day) != digest
        || !ep.features.contains(&feature)
    {
        return Err(S::CONFLICT);
    }
    let name = json!(feature).as_str().ok_or(S::BAD_REQUEST)?.to_owned();
    let held = sqlx::query(
        "INSERT INTO pilot_endpoint_checks(endpoint,day,digest,feature)
        SELECT $1,$2,$3,$4 WHERE (SELECT count(*) FROM pilot_endpoint_checks
        WHERE endpoint=$1 AND day=$2)<$5 ON CONFLICT DO NOTHING",
    )
    .bind(&id)
    .bind(day)
    .bind(&digest)
    .bind(&name)
    .bind(ep.daily_calls)
    .execute(&mut *tx)
    .await
    .map_err(offline)?;
    if held.rows_affected() != 1 {
        return Err(S::CONFLICT);
    }
    let attempt = if let Some(maximum) = ep.charge(512, 32)["account_micros"].as_i64()
        && app.policy.comparison.is_some()
    {
        Some(hold_probe(&mut tx, app, actor, json!([digest, name]), maximum).await?)
    } else {
        None
    };
    audit(&mut tx, &actor.sub, "endpoint.attempt", &digest).await?;
    tx.commit().await.map_err(offline)?;
    let result = tokio::time::timeout(
        Duration::from_millis(ep.timeout_ms),
        compatible::probe(ep, feature),
    )
    .await
    .ok()
    .and_then(Result::ok);
    let (mut tx, on, current) = app.lock().await?;
    let authorized = on
        && current == generation
        && actor.exp > now()
        && actor.auth_time + 300 > now()
        && ep.valid_until > now();
    let mut report = match result {
        Some((input, output)) if authorized => ep.charge(input, output),
        _ => json!({"status":"blocked"}),
    };
    if report["status"].is_null() {
        report["status"] = json!("verified")
    }
    report["dispatch"] = json!(false);
    report["evidence"] = json!("fixture");
    report["feature"] = json!(feature);
    settle_probe(&mut tx, attempt, &mut report).await?;
    let saved = sqlx::query(
        "UPDATE pilot_endpoint_checks SET result=$3
         WHERE digest=$1 AND feature=$2 AND result IS NULL",
    )
    .bind(&digest)
    .bind(name)
    .bind(&report)
    .execute(&mut *tx)
    .await
    .map_err(offline)?;
    if saved.rows_affected() != 1 {
        return Err(S::CONFLICT);
    }
    audit(
        &mut tx,
        &actor.sub,
        "endpoint.result",
        &hash(json!([digest, report]).to_string()),
    )
    .await?;
    tx.commit().await.map_err(offline)?;
    if !authorized {
        return Err(S::CONFLICT);
    }
    Ok(Json(report).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mixed_or_changed_dns_cannot_move_a_private_service() {
        let mut ep:Endpoint=serde_json::from_value(json!({"id":"reviewed","kind":"vllm","model":"pinned-1",
        "base":"https://models.internal:8443/v1","ip":"10.0.0.5","network":"private","features":["text"],
        "daily_calls":1,"timeout_ms":1000,"valid_until":1,"cloud_disabled":true,"isolated":true,
        "billing":{"mode":"unmetered"}})).unwrap();
        ep.validate().unwrap();
        let fixed = "10.0.0.5:8443".parse().unwrap();
        let changed = "10.0.0.6:8443".parse().unwrap();
        assert!(ep.pin(&[fixed], 8443).is_ok());
        for records in [vec![fixed, changed], vec![changed], vec![]] {
            assert!(ep.pin(&records, 8443).is_err());
        }
        for bad in ["169.254.169.254", "::1", "127.0.0.1", "100.100.100.200"] {
            ep.ip = bad.parse().unwrap();
            assert!(ep.validate().is_err());
        }
    }
}
