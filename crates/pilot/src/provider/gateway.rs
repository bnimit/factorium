//! The sole authenticated HTTP boundary for direct model calls.
use super::*;
pub struct Provider {
    pub(super) adapter: Adapter,
    client: reqwest::Client,
    endpoint: String,
    key: reqwest::header::HeaderValue,
    pub(super) tariff: Tariff,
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
            endpoint: if openai {
                "https://api.openai.com/v1/responses"
            } else {
                "https://api.anthropic.com/v1/messages"
            }
            .into(),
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
        ensure!(
            body["model"] == self.tariff.model && body.to_string().len() <= 8192,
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
