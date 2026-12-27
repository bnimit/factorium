//! One exact request for the module evaluation gateway. No alternate endpoints,
//! tool calls, redirects, ambient credentials or response retries.
use super::*;
use factorium_domain::creation::TrialScopeV2;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewedTurnV2 {
    pub schema: String,
    pub scope: String,
    pub tenant: String,
    pub project: String,
    pub product: String,
    pub assignment: String,
    pub role: String,
    pub task: String,
    pub prompt: String,
    pub input: String,
    pub permitted_files: Vec<String>,
    pub request: String,
    pub endpoint: String,
    pub model: String,
    pub tariff: String,
    pub binding: String,
    pub binding_generation: u64,
    pub approver: String,
    pub maximum: i64,
    pub expires_ms: u64,
    pub origin: String,
}

impl ReviewedTurnV2 {
    pub fn validate(
        &self,
        scope: &TrialScopeV2,
        tariff: &Tariff,
        body: &Value,
        now_ms: u64,
    ) -> Result<()> {
        ensure!(
            self.schema == "trial.turn.v2"
                && self.role == "frontend"
                && matches!(self.task.as_str(), "original" | "change")
                && self.permitted_files == ["app.mjs"]
                && self.scope == hash(json!(scope).to_string())
                && self.tenant == scope.tenant
                && self.project == scope.project
                && self.product == scope.product
                && self.origin == scope.origin
                && self.expires_ms == scope.expires_ms
                && scope.issued_ms <= now_ms
                && now_ms < self.expires_ms
                && scope.actors.get("reviewer") == Some(&self.approver)
                && self.binding_generation > 0
                && self.binding_generation == scope.binding_generation
                && self.model == tariff.model
                && self.tariff == hash(json!(tariff).to_string())
                && self.maximum == tariff.maximum()?
                && body["model"] == self.model
                && self.request == hash(body.to_string())
        );
        Ok(())
    }
}

/// Unknown delivery has no invented provider ID, usage or price. Keep the
/// committed maximum on hold for independent reconciliation in either case.
#[derive(Serialize)]
pub struct TurnReceiptV2<'a> {
    schema: &'static str,
    subject: String,
    effect: &'a str,
    origin: &'a str,
    provider_id: Option<&'a str>,
    response: Option<String>,
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    micros: Option<i64>,
    outcome: &'static str,
}

impl<'a> TurnReceiptV2<'a> {
    pub fn new(review: &'a ReviewedTurnV2, effect: &'a str, result: Option<&'a Receipt>) -> Self {
        Self {
            schema: "trial.receipt.v2",
            subject: hash(json!(review).to_string()),
            effect,
            origin: &review.origin,
            provider_id: result.map(|r| r.message_id.as_str()),
            response: result.map(|r| hash(json!(r).to_string())),
            input_tokens: result.map(|r| r.input_tokens),
            output_tokens: result.map(|r| r.output_tokens),
            micros: result.map(|r| r.micros),
            outcome: if result.is_some() {
                "received"
            } else {
                "uncertain"
            },
        }
    }
}

impl Provider {
    /// Called under the assignment lock, only after the durable hold commits.
    pub async fn trial_turn(
        self,
        review: &ReviewedTurnV2,
        scope: &TrialScopeV2,
        body: &Value,
        before_send: impl FnOnce() -> Result<()>,
    ) -> Result<Receipt> {
        self.exchange(review, scope, body, |client, request| async move {
            before_send()?;
            Ok(client.execute(request).await?)
        })
        .await
    }

    async fn exchange<F, Fut>(
        self,
        review: &ReviewedTurnV2,
        scope: &TrialScopeV2,
        body: &Value,
        send: F,
    ) -> Result<Receipt>
    where
        F: FnOnce(reqwest::Client, reqwest::Request) -> Fut,
        Fut: std::future::Future<Output = Result<reqwest::Response>>,
    {
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_millis();
        review.validate(scope, &self.tariff, body, u64::try_from(now_ms)?)?;
        ensure!(self.endpoint == review.endpoint);
        match review.origin.as_str() {
            "live" => ensure!(
                self.endpoint == self.adapter.direct_endpoint()
                    && !self.tariff.model.to_ascii_lowercase().contains("test")
            ),
            #[cfg(debug_assertions)]
            "fixture" => ensure!(
                self.endpoint.starts_with("http://127.0.0.1:") && self.tariff.model == "gpt-test"
            ),
            _ => anyhow::bail!("invalid trial origin"),
        }
        // Compare unsigned wire bytes first. Only then attach the credential.
        let bytes = serde_json::to_vec(body)?;
        ensure!(bytes.len() <= 8192 && hash(&bytes) == review.request);
        let (client, request) = self.prepare(body)?.build_split();
        let request = request?;
        ensure!(
            request.url().as_str() == review.endpoint
                && request.body().and_then(|b| b.as_bytes()) == Some(bytes.as_slice())
        );
        let res = send(client, request).await?;
        ensure!(res.status() == reqwest::StatusCode::OK);
        let r = self.read_turn(res, turn::TurnMode::Reviewed).await?;
        ensure!(r.answer["kind"] == "proposal" && r.micros <= review.maximum);
        Ok(r)
    }
}

// Test control signatures can never enter a release evidence chain.
pub const PRODUCT_ORIGIN: &str = if cfg!(debug_assertions) {
    "offline_control"
} else {
    "live"
};

/// Offline verification of a product turn. A reviewer signs the exact
/// request before the independent gateway attests its result. Neither
/// signature authorizes transport or supplies a signing key.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProductKeys {
    reviewer: String,
    gateway: String,
}

impl ProductKeys {
    pub fn independent(&self, key: &str) -> bool {
        use base64::{Engine, engine::general_purpose::STANDARD};
        key != self.reviewer
            && key != self.gateway
            && STANDARD.decode(key).is_ok_and(|k| k.len() == 32)
    }

    pub fn valid(&self) -> bool {
        use base64::{Engine, engine::general_purpose::STANDARD};
        self.reviewer != self.gateway
            && [&self.reviewer, &self.gateway]
                .into_iter()
                .all(|s| STANDARD.decode(s).is_ok_and(|k| k.len() == 32))
    }
    pub fn verify(&self, request: &Value, receipt: &Value, proof: &Value) -> bool {
        receipt["outcome"] == "received" && self.signed(request, receipt, proof)
    }

    pub fn incident(&self, request: &Value, proof: &Value) -> bool {
        let receipt = &proof["receipt"];
        matches!(receipt["outcome"].as_str(), Some("uncertain" | "rejected"))
            && [
                "response",
                "micros",
                "input_tokens",
                "output_tokens",
                "provider_id",
            ]
            .iter()
            .all(|k| receipt.get(k) == Some(&Value::Null))
            && self.signed(request, receipt, proof)
    }

    fn signed(&self, request: &Value, receipt: &Value, proof: &Value) -> bool {
        use base64::{Engine, engine::general_purpose::STANDARD};
        use ring::signature::{ED25519, UnparsedPublicKey};
        let verify = |key: &str, doc: &Value, name: &str| {
            let Some(sig) = proof[name].as_str().and_then(|s| STANDARD.decode(s).ok()) else {
                return false;
            };
            STANDARD.decode(key).is_ok_and(|k| {
                UnparsedPublicKey::new(&ED25519, k)
                    .verify(doc.to_string().as_bytes(), &sig)
                    .is_ok()
            })
        };
        self.valid()
            && proof.as_object().is_some_and(|p| p.len() == 3)
            && receipt.as_object().is_some_and(|p| p.len() == 10)
            && request["schema"] == "product.turn.v2"
            && request["origin"] == PRODUCT_ORIGIN
            && receipt["schema"] == "product.receipt.v2"
            && receipt["origin"] == PRODUCT_ORIGIN
            && receipt["subject"] == hash(request.to_string())
            && verify(&self.reviewer, request, "review")
            && verify(&self.gateway, receipt, "signature")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use factorium_domain::agent::TurnRequestV1;

    fn fixture(provider: &str) -> (Provider, TrialScopeV2, ReviewedTurnV2, Value) {
        let model = if provider == "openai" {
            "gpt-pinned"
        } else {
            "claude-pinned"
        };
        let tariff = Tariff {
            provider: provider.into(),
            model: model.into(),
            input_micros_per_million: 3_000_000,
            output_micros_per_million: 15_000_000,
        };
        let body = tariff
            .turn_body(&TurnRequestV1 {
                agent: "frontend".into(),
                instruction: "Generate the requested module.".into(),
                goal: "Count items".into(),
                excluded: "No tools".into(),
                previous: None,
                module: Some(json!({"schema":"module.v1","source":"blank","change":""})),
            })
            .unwrap();
        let scope: TrialScopeV2 = serde_json::from_value(json!({
            "schema":"trial.scope.v2","kind":"module","origin":"live",
            "module_scope":hash("grant"),"actors":{"reviewer":"reviewer"},
            "tenant":"team","project":"project","product":"product",
            "binding_generation":3,"revocation_epoch":4,"policy":hash("policy"),
            "images":{"builder":"builder","verifier":"verifier"},
            "host":"first","restore_host":"second","artifact":hash("package"),
            "tools":[],"disclosure":["brief","source","change"],
            "issued_ms":1,"expires_ms":4102444800000_u64
        }))
        .unwrap();
        let review = ReviewedTurnV2 {
            schema: "trial.turn.v2".into(),
            scope: hash(json!(scope).to_string()),
            tenant: "team".into(),
            project: "project".into(),
            product: "product".into(),
            assignment: "assignment".into(),
            role: "frontend".into(),
            task: "original".into(),
            prompt: hash("prompt"),
            input: hash("input"),
            permitted_files: vec!["app.mjs".into()],
            request: hash(body.to_string()),
            endpoint: Adapter::direct(provider).unwrap().direct_endpoint().into(),
            model: model.into(),
            tariff: hash(json!(tariff).to_string()),
            binding: "key".into(),
            binding_generation: 3,
            approver: "reviewer".into(),
            maximum: tariff.maximum().unwrap(),
            expires_ms: scope.expires_ms,
            origin: "live".into(),
        };
        (
            Provider::new(tariff, "fictional-key").unwrap(),
            scope,
            review,
            body,
        )
    }

    fn stream(model: &str) -> String {
        let text = r#"{"summary":"Review","next":"export const n = 2;"}"#;
        let usage = json!({"input_tokens":25,"output_tokens":5});
        let events = if model.starts_with("gpt-") {
            vec![
                json!({"type":"response.created","response":{"id":"local-id"}}),
                json!({"type":"response.output_text.delta","delta":text}),
                json!({"type":"response.completed","response":{"id":"local-id","model":model,"status":"completed","usage":usage,
                    "output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":text}]}]}}),
            ]
        } else {
            vec![
                json!({"type":"message_start","message":{"id":"local-id","model":model,"usage":usage}}),
                json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
                json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":text}}),
                json!({"type":"content_block_stop","index":0}),
                json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":5}}),
                json!({"type":"message_stop"}),
            ]
        };
        events
            .into_iter()
            .map(|event| format!("data: {event}\n\n"))
            .collect()
    }

    fn reply(status: u16, content: String) -> reqwest::Response {
        axum::http::Response::builder()
            .status(status)
            .header("content-type", "text/event-stream")
            .body(content)
            .unwrap()
            .into()
    }

    #[tokio::test]
    async fn exact_bytes_reach_only_the_pinned_recipient() {
        for provider in ["openai", "anthropic"] {
            let (p, s, r, body) = fixture(provider);
            let r = &r;
            let result = p
                .exchange(r, &s, &body, |_, req| async move {
                    let (endpoint, header) = if provider == "openai" {
                        ("https://api.openai.com/v1/responses", "authorization")
                    } else {
                        ("https://api.anthropic.com/v1/messages", "x-api-key")
                    };
                    assert_eq!(req.url().as_str(), endpoint);
                    assert!(req.headers()[header].is_sensitive());
                    assert_eq!(hash(req.body().unwrap().as_bytes().unwrap()), r.request);
                    Ok(reply(200, stream(&r.model)))
                })
                .await
                .unwrap();
            assert_eq!(result.message_id, "local-id");
            assert_eq!(result.micros, 150);
        }
    }

    #[tokio::test]
    async fn changed_authority_never_reaches_transport() {
        for field in [
            "body",
            "model",
            "endpoint",
            "binding",
            "tenant",
            "tariff",
            "origin",
            "expiry",
            "permission",
        ] {
            let (p, mut s, mut r, mut body) = fixture("openai");
            match field {
                "body" => body["input"] = json!("different"),
                "model" => r.model.push('x'),
                "endpoint" => r.endpoint = "http://127.0.0.1:8080/v1/responses".into(),
                "binding" => s.binding_generation += 1,
                "tenant" => r.tenant.push('x'),
                "tariff" => r.tariff = hash("changed"),
                "origin" => r.origin = "fixture".into(),
                "expiry" => r.expires_ms = 0,
                _ => r.permitted_files.push("other".into()),
            }
            assert!(
                p.exchange(&r, &s, &body, |_, _| async {
                    panic!("unexpected dispatch")
                })
                .await
                .is_err()
            );
        }
    }

    #[tokio::test]
    async fn absent_reviewer_is_a_denial_even_for_a_matching_scope_digest() {
        let (p, mut s, mut r, body) = fixture("openai");
        s.actors.clear();
        r.scope = hash(json!(s).to_string());
        assert!(
            p.exchange(&r, &s, &body, |_, _| async {
                panic!("unexpected dispatch")
            })
            .await
            .is_err()
        );
    }

    #[tokio::test]
    async fn unversioned_binding_is_never_dispatchable() {
        let (p, mut s, mut r, body) = fixture("openai");
        s.binding_generation = 0;
        r.binding_generation = 0;
        r.scope = hash(json!(s).to_string());
        assert!(
            p.exchange(&r, &s, &body, |_, _| async {
                panic!("unexpected dispatch")
            })
            .await
            .is_err()
        );
    }

    #[tokio::test]
    async fn untrusted_responses_have_no_invented_usage() {
        let text = stream("gpt-pinned");
        for (status, content) in [
            (307, text.clone()),
            (200, " ".repeat(262145)),
            (200, "data: {}\n".into()),
            (200, text.replace("gpt-pinned", "gpt-other")),
            (200, text.replace("summary", "other")),
            (200, text + "unexpected trailing data\n"),
        ] {
            let (p, s, r, body) = fixture("openai");
            let result = p
                .exchange(
                    &r,
                    &s,
                    &body,
                    |_, _| async move { Ok(reply(status, content)) },
                )
                .await;
            assert!(result.is_err(), "accepted incompatible provider reply");
            let receipt = json!(TurnReceiptV2::new(&r, "effect", result.as_ref().ok()));
            assert_eq!(receipt["outcome"], "uncertain");
            assert!(receipt["micros"].is_null());
        }
    }
}
