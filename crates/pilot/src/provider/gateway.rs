//! The sole authenticated HTTP boundary for direct model calls.
use super::*;
pub struct Provider {
    pub(super) adapter: Adapter,
    client: reqwest::Client,
    pub(super) endpoint: String,
    key: reqwest::header::HeaderValue,
    pub(super) tariff: Tariff,
}
impl Adapter {
    pub fn direct_endpoint(self) -> &'static str {
        match self {
            Self::Openai => "https://api.openai.com/v1/responses",
            Self::Anthropic => "https://api.anthropic.com/v1/messages",
        }
    }
}
impl Provider {
    pub fn new(tariff: Tariff, key: &str) -> Result<Self> {
        tariff.maximum()?;
        ensure!(!key.trim().is_empty(), "missing provider secret");
        let adapter = Adapter::direct(&tariff.provider)?;
        ensure!(
            !key.trim().starts_with("sk-or-"),
            "invalid direct credential"
        );
        let openai = adapter == Adapter::Openai;
        let value = if openai {
            format!("Bearer {}", key.trim())
        } else {
            key.trim().to_owned()
        };
        let mut key = reqwest::header::HeaderValue::from_str(&value)?;
        key.set_sensitive(true);
        Ok(Self {
            adapter,
            client: client()?,
            endpoint: adapter.direct_endpoint().into(),
            tariff,
            key,
        })
    }
    #[cfg(debug_assertions)]
    pub fn loopback(tariff: Tariff, port: u16) -> Result<Self> {
        Self::loopback_with_key(tariff, port, "test-only")
    }
    #[cfg(debug_assertions)]
    pub fn loopback_with_key(tariff: Tariff, port: u16, key: &str) -> Result<Self> {
        ensure!(key == "test-only" || key.starts_with("fixture-"));
        let mut p = Self::new(tariff, key)?;
        p.endpoint = format!(
            "http://127.0.0.1:{port}/v1/{}",
            if p.adapter == Adapter::Openai {
                "responses"
            } else {
                "messages"
            }
        );
        Ok(p)
    }
    pub(super) fn prepare(&self, body: &Value) -> Result<reqwest::RequestBuilder> {
        self.prepare_bounded(body, 8192)
    }
    pub(super) fn prepare_bounded(
        &self,
        body: &Value,
        max_bytes: usize,
    ) -> Result<reqwest::RequestBuilder> {
        ensure!(
            body["model"] == self.tariff.model && body.to_string().len() <= max_bytes,
            "route mismatch"
        );
        let req = self.client.post(&self.endpoint).json(body);
        Ok(match self.adapter {
            Adapter::Openai => req.header("authorization", self.key.clone()),
            Adapter::Anthropic => req
                .header("x-api-key", self.key.clone())
                .header("anthropic-version", "2023-06-01"),
        })
    }
    pub fn guided(&self, agent: &str, evidence: &str) -> Result<Value> {
        request(self.adapter, &self.tariff.model, agent, evidence)
    }
    pub fn discovery_envelope(&self, evidence: &str) -> Result<Value> {
        request(
            self.adapter,
            &self.tariff.model,
            "discovery_intake",
            evidence,
        )
    }
    pub fn digest(&self, agent: &str, evidence: &str) -> Result<String> {
        Ok(hash(
            request(self.adapter, &self.tariff.model, agent, evidence)?.to_string(),
        ))
    }
    pub async fn invoke(&self, agent: &str, evidence: &str, digest: &str) -> Result<Receipt> {
        let model = &self.tariff.model;
        let body = request(self.adapter, model, agent, evidence)?;
        ensure!(hash(body.to_string()) == digest, "stale request");
        let req = self.prepare(&body)?;
        let openai = self.adapter == Adapter::Openai;
        let v = bounded(req, 65536).await?;
        // Discovery must account for known usage even when a candidate is unusable.
        let answer = match validate(self.adapter, model, agent, &v) {
            Some(v) => v,
            None if (agent == "discovery_intake" || agent.starts_with("discover_"))
                && v["model"] == *model
                && v["usage"]["input_tokens"]
                    .as_u64()
                    .is_some_and(|n| (1..=MAX_INPUT).contains(&n))
                && v["usage"]["output_tokens"]
                    .as_u64()
                    .is_some_and(|n| (1..=MAX_OUTPUT).contains(&n))
                && ["cache_creation_input_tokens", "cache_read_input_tokens"]
                    .iter()
                    .all(|k| v["usage"][k].is_null() || v["usage"][k] == 0) =>
            {
                Value::Null
            }
            _ => anyhow::bail!("incomplete provider result"),
        };
        let id = v["id"]
            .as_str()
            .filter(|id| {
                id.starts_with(if openai { "resp_" } else { "msg_" })
                    && id.len() < 160
                    && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            })
            .context("missing provider receipt")?;
        let input = v["usage"]["input_tokens"].as_u64().unwrap();
        let output = v["usage"]["output_tokens"].as_u64().unwrap();
        Ok(Receipt {
            message_id: id.into(),
            input_tokens: input,
            output_tokens: output,
            micros: self.tariff.charge(input, output)?,
            answer,
        })
    }
}

/// Separate approval authority for the offline trial. This path owns no HTTP client.
pub fn review_trial(
    identity: &jsonwebtoken::DecodingKey,
    pem: &str,
    proof: &str,
    trial: &str,
    subject: &str,
    now: u64,
) -> Result<u64> {
    use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode};
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Review {
        iss: String,
        aud: String,
        trial: String,
        subject: String,
        iat: u64,
        exp: u64,
    }
    let mut v = Validation::new(Algorithm::RS256);
    v.leeway = 0;
    v.set_issuer(&["creation-review"]);
    v.set_audience(&["offline"]);
    // Reject the assertion signer even if its PEM uses another encoding.
    ensure!(decode::<Review>(proof, identity, &v).is_err());
    let r = decode::<Review>(proof, &DecodingKey::from_rsa_pem(pem.as_bytes())?, &v)?.claims;
    ensure!(
        r.iss == "creation-review"
            && r.aud == "offline"
            && r.trial == trial
            && r.subject == subject
            && r.iat <= now
            && now < r.exp
            && r.exp - r.iat <= 300
    );
    Ok(r.exp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_router_keys_on_the_direct_endpoints() {
        for (provider, model) in [("openai", "gpt-test"), ("anthropic", "claude-test")] {
            let tariff = Tariff {
                provider: provider.into(),
                model: model.into(),
                input_micros_per_million: 1,
                output_micros_per_million: 1,
            };
            assert!(Provider::new(tariff, "sk-or-fixture-only").is_err());
        }
    }
}
