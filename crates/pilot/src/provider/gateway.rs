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
        Self::with_client(tariff, key, client()?)
    }

    /// Only the interactive developer sandbox opts into a longer setup window.
    pub fn for_sandbox(tariff: Tariff, key: &str) -> Result<Self> {
        Self::with_client(
            tariff,
            key,
            client_with_connect_timeout(Duration::from_secs(15))?,
        )
    }

    fn with_client(tariff: Tariff, key: &str, client: reqwest::Client) -> Result<Self> {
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
            client,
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

    // A listener with no reply stalls TLS or HTTP according to the URL scheme.
    // Exercise the real sandbox setup deadline. Shorten only HTTP reads.
    async fn stall(phase: &str) -> sandbox::SandboxReply {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let mut provider = Provider::for_sandbox(
            Tariff {
                provider: "anthropic".into(),
                model: "claude-test".into(),
                input_micros_per_million: 3_000_000,
                output_micros_per_million: 15_000_000,
            },
            "test-only",
        )
        .unwrap();
        let tls = matches!(phase, "tls" | "reject");
        if !tls {
            provider.client = reqwest::Client::builder()
                .no_proxy()
                .read_timeout(Duration::from_secs(1))
                .retry(reqwest::retry::never())
                .build()
                .unwrap();
        }
        let scheme = if tls { "https" } else { "http" };
        provider.endpoint = format!("{scheme}://{addr}/");
        let server = async {
            let (mut socket, _) = listener.accept().await.unwrap();
            assert!(socket.read(&mut [0; 4096]).await.unwrap() > 0);
            if phase == "reject" {
                socket.write_all(b"not a TLS handshake").await.unwrap();
            } else if phase == "body" {
                let headers = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nRequest-Id: req_fixture\r\nContent-Length: 10\r\n\r\n{";
                socket.write_all(headers).await.unwrap();
            }
            let _duplicate = listener.accept().await.unwrap();
            panic!("unexpected second connection");
        };
        tokio::select! {
            reply = provider.sandbox_turn(json!({"model":"claude-test"})) => reply,
            _ = server => unreachable!(),
            _ = tokio::time::sleep(Duration::from_secs(22)) => panic!("sandbox did not stop"),
        }
    }

    #[tokio::test]
    #[ignore = "uses a loopback TLS listener"]
    async fn sandbox_tls_stall_is_a_connection_timeout() {
        let start = std::time::Instant::now();
        let reply = stall("tls").await;
        assert!(start.elapsed() >= Duration::from_secs(14));
        assert_eq!(reply.problem, Some("connect_timeout"));
        assert!(reply.http.is_none() && reply.usage.is_none());
    }

    #[tokio::test]
    #[ignore = "uses a loopback TLS listener"]
    async fn sandbox_tls_failure_is_distinct_from_timeout() {
        let reply = stall("reject").await;
        assert_eq!(reply.problem, Some("connection"));
        assert!(reply.http.is_none() && reply.usage.is_none());
    }

    #[tokio::test]
    #[ignore = "uses a loopback HTTP listener"]
    async fn sandbox_header_stall_is_a_response_timeout() {
        let reply = stall("headers").await;
        assert_eq!(reply.problem, Some("response_timeout"));
        assert!(reply.http.is_none() && reply.usage.is_none());
    }

    #[tokio::test]
    #[ignore = "uses a loopback HTTP listener"]
    async fn sandbox_body_stall_keeps_response_metadata() {
        let reply = stall("body").await;
        assert_eq!(reply.http, Some(200));
        assert_eq!(reply.request_id.as_deref(), Some("req_fixture"));
        assert_eq!(reply.problem, Some("body_timeout"));
        assert!(reply.answer.is_none() && reply.usage.is_none());
    }
}
