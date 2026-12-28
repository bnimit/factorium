//! The standalone workbench needs separate decisions for usage and content.
//! Keep the streaming pilot's receipt rules unchanged.
use super::*;
use factorium_domain::{agent::TurnRequestV1, discovery::text};

impl Tariff {
    pub fn sandbox_body(&self, request: &TurnRequestV1) -> Result<Value> {
        let mut body = self.turn_body(request)?;
        body["stream"] = json!(false);
        let schema = json!({
            "type":"object","additionalProperties":false,
            "required":["summary","next"],
            "properties":{"summary":{"type":"string"},"next":{"type":"string"}}
        });
        if Adapter::direct(&self.provider)? == Adapter::Openai {
            body["text"] = json!({"format":{"type":"json_schema","name":"proposal","strict":true,"schema":schema}});
        } else {
            body["output_config"] = json!({"format":{"type":"json_schema","schema":schema}});
        }
        ensure!(body.to_string().len() <= 8192);
        Ok(body)
    }
}

pub struct Meter {
    pub input: u64,
    pub output: u64,
    pub micros: i64,
}

/// No Debug or Serialize. Only selected metadata leaves the gateway automatically.
#[derive(Default)]
pub struct SandboxReply {
    pub http: Option<u16>,
    pub stop: Option<&'static str>,
    pub request_id: Option<String>,
    pub usage: Option<Meter>,
    pub problem: Option<&'static str>,
    pub answer: Option<String>,
}

type Check<T> = std::result::Result<T, &'static str>;

fn transport(e: reqwest::Error) -> &'static str {
    if e.is_timeout() {
        "timeout"
    } else if e.is_connect() {
        "connection"
    } else {
        "transport"
    }
}

impl Provider {
    pub async fn sandbox_turn(&self, body: Value) -> SandboxReply {
        let mut reply = SandboxReply::default();
        reply.problem = self.collect_sandbox(&body, &mut reply).await.err();
        reply
    }

    async fn collect_sandbox(&self, body: &Value, reply: &mut SandboxReply) -> Check<()> {
        let mut response = self
            .prepare(body)
            .map_err(|_| "request")?
            .timeout(Duration::from_secs(90))
            .send()
            .await
            .map_err(transport)?;
        reply.http = Some(response.status().as_u16());
        let openai = self.adapter == Adapter::Openai;
        reply.request_id = response
            .headers()
            .get(if openai { "x-request-id" } else { "request-id" })
            .and_then(|h| h.to_str().ok())
            .filter(|s| {
                text(s, 128)
                    && s.bytes()
                        .all(|x| x.is_ascii_alphanumeric() || b"_-".contains(&x))
            })
            .map(str::to_owned);
        if !response.status().is_success() {
            return Err("http");
        }
        if response
            .headers()
            .get("content-type")
            .and_then(|h| h.to_str().ok())
            .is_none_or(|v| v.split(';').next() != Some("application/json"))
        {
            return Err("envelope");
        }
        let mut data = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(transport)? {
            if data.len() + chunk.len() > 65536 {
                return Err("oversized");
            }
            data.extend_from_slice(&chunk);
        }
        let v: Value = serde_json::from_slice(&data).map_err(|_| "envelope")?;
        let expected = if openai { "resp_" } else { "msg_" };
        if v["model"] != self.tariff.model
            || !v["id"].as_str().is_some_and(|id| {
                id.starts_with(expected)
                    && id.len() > expected.len()
                    && id.len() < 160
                    && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            })
            || (if openai {
                v["object"] != "response"
            } else {
                v["type"] != "message" || v["role"] != "assistant"
            })
        {
            return Err("identity");
        }
        // Persist only known categories, never arbitrary strings from a reply.
        reply.stop = Some(
            match v[if openai { "status" } else { "stop_reason" }].as_str() {
                Some("completed") => "completed",
                Some("incomplete") => "incomplete",
                Some("end_turn") => "end_turn",
                Some("max_tokens") => "max_tokens",
                Some("model_context_window_exceeded") => "context_limit",
                Some("refusal") => "refusal",
                Some("stop_sequence") => "stop_sequence",
                Some("tool_use") => "tool_use",
                _ => "unknown",
            },
        );
        // A well-formed final meter survives an unusable proposal.
        let meter = measure(&self.tariff, &v);
        let answer = extract(&v, openai, reply);
        if let Ok(value) = answer {
            reply.answer = Some(value.to_owned());
        }
        reply.usage = Some(meter?);
        answer?;
        Ok(())
    }
}

fn measure(rate: &Tariff, v: &Value) -> Check<Meter> {
    let u = &v["usage"];
    let input = u["input_tokens"]
        .as_u64()
        .filter(|n| (1..=MAX_INPUT).contains(n))
        .ok_or("usage")?;
    let output = u["output_tokens"]
        .as_u64()
        .filter(|n| *n <= MAX_OUTPUT)
        .ok_or("usage")?;
    for extra in [
        &u["cache_creation_input_tokens"],
        &u["cache_read_input_tokens"],
        &u["server_tool_use"],
        &u["input_tokens_details"]["cached_tokens"],
    ] {
        if !extra.is_null() && *extra != 0 {
            return Err("unpriced_usage");
        }
    }
    for tier in [&v["service_tier"], &u["service_tier"]] {
        if !tier.is_null() && tier != "standard" && tier != "default" {
            return Err("unpriced_usage");
        }
    }
    let details = &u["input_tokens_details"];
    if !details.is_null() && !details.is_object() {
        return Err("unpriced_usage");
    }
    if rate.provider == "openai"
        && !matches!(v["status"].as_str(), Some("completed" | "incomplete"))
    {
        return Err("usage");
    }
    if rate.provider == "anthropic" && !v["stop_reason"].is_string() {
        return Err("usage");
    }
    Ok(Meter {
        input,
        output,
        micros: rate.charge(input, output).map_err(|_| "usage")?,
    })
}

fn extract<'a>(v: &'a Value, openai: bool, reply: &mut SandboxReply) -> Check<&'a str> {
    let partial = if openai {
        v["status"] == "incomplete"
    } else {
        matches!(
            v["stop_reason"].as_str(),
            Some("max_tokens" | "model_context_window_exceeded")
        )
    };
    if partial {
        if let Ok(text) = single_text(v, openai, true) {
            reply.answer = Some(text.to_owned());
        }
        return Err("truncated");
    }
    single_text(v, openai, false)
}
fn single_text(v: &Value, openai: bool, partial: bool) -> Check<&str> {
    let (message, kind) = if openai {
        if (!partial && v["status"] != "completed") || !v["error"].is_null() {
            return Err("completion");
        }
        let mut items = v["output"]
            .as_array()
            .ok_or("content")?
            .iter()
            .filter(|i| i["type"] != "reasoning");
        let item = items.next().ok_or("content")?;
        if items.next().is_some()
            || item["type"] != "message"
            || item["role"] != "assistant"
            || (!partial && item["status"] != "completed")
        {
            return Err("content");
        }
        (item, "output_text")
    } else {
        match v["stop_reason"].as_str() {
            Some("end_turn") => (),
            Some("refusal") => return Err("refusal"),
            Some("max_tokens" | "model_context_window_exceeded") if partial => (),
            _ => return Err("completion"),
        }
        (v, "text")
    };
    let [block] = message["content"].as_array().ok_or("content")?.as_slice() else {
        return Err("content");
    };
    if block["type"] == "refusal" {
        return Err("refusal");
    }
    if block["type"] != kind {
        return Err("content");
    }
    let answer = block["text"].as_str().ok_or("content")?;
    if answer.len() > 8192 {
        return Err("oversized");
    }
    if !text(answer, 8192) {
        return Err("unsafe_text");
    }
    Ok(answer)
}

use factorium_domain::agent_workflow::{
    Artifacts, Event, NextEffect, Receipt as WorkflowReceipt, Role, advance,
};

const WORKFLOW: &str = include_str!("../../../../config/sandbox-workflow.json");

fn workflow_schema(role: Role) -> Value {
    fn object(properties: Value) -> Value {
        let required = properties
            .as_object()
            .expect("schema object")
            .keys()
            .collect::<Vec<_>>();
        json!({"type":"object","additionalProperties":false,"required":required,"properties":properties})
    }
    let s = json!({"type":"string"});
    let list = json!({"type":"array","items":s});
    match role {
        Role::Intake => object(json!({
            "profile":{"type":"string","enum":["buttons","native","audio","network","other","unknown"]},"outcome":{"type":"string","enum":["ready","question","unsupported"]},
            "intent":s,"assumptions":list,"exclusions":list,
            "examples":{"type":"array","items":object(json!({"actions":list,"field":{"type":"string","enum":["title","body","actions"]},"comparison":{"type":"string","enum":["equals","contains"]},"expected":s}))}
        })),
        Role::Frontend => object(json!({"source":s,"addressed":list})),
        Role::Automation | Role::Review => object(json!({
            "verdict":{"type":"string","enum":["pass","revise","blocked"]},"resolved":list,
            "findings":{"type":"array","items":object(json!({
                "criterion":s,"severity":{"type":"string","enum":["blocker","suggestion"]},
                "category":s,"location":s,"actions":list,"expected":s,"observed":s,"evidence":s,"fix":s,"test":s
            }))}
        })),
    }
}

const CORRECT: &str = "Redo JSON. Fix: ";

/// Pin all role templates at approval, including the shared module constraints.
pub fn workflow_templates() -> Result<Value> {
    let directives: Value = serde_json::from_str(WORKFLOW)?;
    let module: Value =
        serde_json::from_str(include_str!("../../../../config/module-prompt.json"))?;
    let mut templates = json!({});
    for stage in [Role::Intake, Role::Frontend, Role::Automation, Role::Review] {
        let id = stage.id();
        let agent = role(id)?;
        let extra = match stage {
            Role::Frontend => module["instruction"].as_str().context("module prompt")?,
            Role::Intake => "",
            _ => directives["assessment"]
                .as_str()
                .context("assessment prompt")?,
        };
        let system = format!(
            "Role {id} v{}, workflow v{}. {} {} {} {} {}",
            agent["version"],
            directives["version"],
            CATALOG["shared_instruction"].as_str().context("shared")?,
            agent["system_prompt"].as_str().context("agent prompt")?,
            directives["shared"].as_str().context("workflow")?,
            directives[id].as_str().context("directive")?,
            extra
        );
        templates[id] =
            json!({"system":system,"schema":workflow_schema(stage),"correction":CORRECT});
    }
    Ok(templates)
}

pub struct WorkflowTurn {
    body: Value,
    rate: Tariff,
    role: Role,
    input_digest: String,
    prompt_digest: String,
}

impl Tariff {
    pub fn workflow_body(&self, run: &Artifacts, role: Role) -> Result<WorkflowTurn> {
        self.workflow_attempt(run, role, None)
    }

    pub fn workflow_attempt(
        &self,
        run: &Artifacts,
        role: Role,
        problem: Option<factorium_domain::agent_workflow::OutputProblem>,
    ) -> Result<WorkflowTurn> {
        self.maximum()?;
        let mut template = workflow_templates()?[role.id()].take();
        if let Some(problem) = problem {
            let system = template["system"].as_str().context("role template")?;
            template["system"] = json!(format!("{system} {CORRECT}{}", problem.code()));
        }
        let input = serde_json::to_string(&run.input(role)?)?;
        let mut format = json!({"type":"json_schema","schema":template["schema"]});
        let body = if Adapter::direct(&self.provider)? == Adapter::Openai {
            format["name"] = json!("workflow_v3");
            format["strict"] = json!(true);
            json!({"model":self.model,"stream":false,"store":false,"max_output_tokens":MAX_OUTPUT,
                "instructions":template["system"],"input":input,"text":{"format":format}})
        } else {
            json!({"model":self.model,"stream":false,"max_tokens":MAX_OUTPUT,"system":template["system"],
                "messages":[{"role":"user","content":input}],"output_config":{"format":format}})
        };
        ensure!(
            serde_json::to_vec(&body)?.len() <= 8192,
            "workflow request exceeds 8192 bytes"
        );
        Ok(WorkflowTurn {
            body,
            rate: self.clone(),
            role,
            input_digest: run.input_digest(role)?,
            prompt_digest: hash(serde_json::to_vec(&template)?),
        })
    }
}
impl WorkflowTurn {
    pub fn body(&self) -> &Value {
        &self.body
    }
    pub fn input_digest(&self) -> &str {
        &self.input_digest
    }
    pub fn capture(self, run: &mut Artifacts, reply: &SandboxReply) -> Result<()> {
        *run = self.complete(run.clone(), reply)?.0;
        Ok(())
    }
    pub fn complete(self, run: Artifacts, reply: &SandboxReply) -> Result<(Artifacts, NextEffect)> {
        let expected = if self.rate.provider == "openai" {
            "completed"
        } else {
            "end_turn"
        };
        ensure!(reply.http == Some(200) && reply.problem.is_none() && reply.stop == Some(expected));
        let meter = reply.usage.as_ref().context("missing usage")?;
        ensure!(meter.input > 0 && meter.micros == self.rate.charge(meter.input, meter.output)?);
        let receipt = WorkflowReceipt {
            role: self.role,
            model: self.rate.model,
            input_digest: self.input_digest,
            prompt_digest: self.prompt_digest,
            request_digest: hash(serde_json::to_vec(&self.body)?),
            micros: meter.micros,
        };
        advance(
            run,
            Event::Reply(receipt, reply.answer.as_deref().context("missing result")?),
        )
    }
}
