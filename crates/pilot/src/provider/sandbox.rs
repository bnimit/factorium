//! The standalone workbench needs separate decisions for usage and content.
//! Keep the streaming pilot's receipt rules unchanged.
use super::*;
use factorium_domain::{
    agent::TurnRequestV1,
    agent_workflow::{MAX_CANDIDATE_REPLY, MAX_SOURCE},
    discovery::text,
};

// Keep the higher caps local to typed workflow calls. Manual and pilot
// requests retain their existing transport and metering limits.
pub const FRONTEND_OUTPUT: u64 = 3072;
pub const WORKFLOW_CALL_LIMIT: Duration = Duration::from_secs(30);
const WORKFLOW_REQUEST: usize = 15 * 1024;
#[derive(Debug)]
pub struct WorkflowContextLimit(usize);
impl std::fmt::Display for WorkflowContextLimit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Request is {} UTF-8 bytes. Limit {WORKFLOW_REQUEST}. Reduce by at least {} bytes. Simplify the brief or use a smaller module.",
            self.0,
            self.0 - WORKFLOW_REQUEST
        )
    }
}
impl std::error::Error for WorkflowContextLimit {}
fn output_cap(role: Option<Role>) -> u64 {
    if role == Some(Role::Frontend) {
        FRONTEND_OUTPUT
    } else {
        MAX_OUTPUT
    }
}
fn workflow_charge(t: &Tariff, role: Option<Role>, input: u64, output: u64) -> Result<i64> {
    ensure!(input <= MAX_INPUT && output <= output_cap(role));
    accounting::Extras::default().total(
        (input, t.input_micros_per_million),
        (output, t.output_micros_per_million),
    )
}
pub fn workflow_maximum(t: &Tariff, role: Role) -> Result<i64> {
    t.maximum()?;
    workflow_charge(t, Some(role), MAX_INPUT, output_cap(Some(role)))
}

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

// A connector error can also be a timeout. Use the transport's evidence,
// never a guess from elapsed time or a missing HTTP status.
fn before_headers(e: reqwest::Error) -> &'static str {
    match (e.is_connect(), e.is_timeout()) {
        (true, true) => "connect_timeout",
        (true, false) => "connection",
        (false, true) => "response_timeout",
        (false, false) => "transport",
    }
}

impl Provider {
    pub async fn sandbox_turn(&self, body: Value) -> SandboxReply {
        let mut reply = SandboxReply::default();
        reply.problem = self.collect_sandbox(&body, &mut reply, None).await.err();
        reply
    }

    pub async fn workflow_turn(&self, turn: &WorkflowTurn) -> SandboxReply {
        let mut reply = SandboxReply::default();
        reply.problem = self
            .collect_sandbox(turn.body(), &mut reply, Some(turn.role))
            .await
            .err();
        reply
    }
    async fn collect_sandbox(
        &self,
        body: &Value,
        reply: &mut SandboxReply,
        role: Option<Role>,
    ) -> Check<()> {
        // Leave a second for the driver to observe a phase-specific error
        // before its hard deadline. Setup is included in both total budgets.
        let total = if role.is_some() {
            WORKFLOW_CALL_LIMIT - Duration::from_secs(1)
        } else {
            Duration::from_secs(90)
        };
        let mut response = self
            .prepare_bounded(
                body,
                if role.is_some() {
                    WORKFLOW_REQUEST
                } else {
                    8192
                },
            )
            .map_err(|_| "request")?
            .timeout(total)
            .send()
            .await
            .map_err(before_headers)?;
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
        while let Some(chunk) = response.chunk().await.map_err(|e| {
            if e.is_timeout() {
                "body_timeout"
            } else {
                "transport"
            }
        })? {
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
        let meter = measure(&self.tariff, &v, role);
        let max = if role == Some(Role::Frontend) {
            MAX_CANDIDATE_REPLY
        } else {
            8192
        };
        let answer = extract(&v, openai, reply, max);
        if let Ok(value) = answer {
            reply.answer = Some(value.to_owned());
        }
        reply.usage = Some(meter?);
        answer?;
        Ok(())
    }
}

fn measure(rate: &Tariff, v: &Value, role: Option<Role>) -> Check<Meter> {
    let u = &v["usage"];
    let input = u["input_tokens"]
        .as_u64()
        .filter(|n| (1..=MAX_INPUT).contains(n))
        .ok_or("usage")?;
    let output = u["output_tokens"]
        .as_u64()
        .filter(|n| *n <= output_cap(role))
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
        micros: workflow_charge(rate, role, input, output).map_err(|_| "usage")?,
    })
}

fn extract<'a>(v: &'a Value, openai: bool, reply: &mut SandboxReply, max: usize) -> Check<&'a str> {
    let partial = if openai {
        v["status"] == "incomplete"
    } else {
        matches!(
            v["stop_reason"].as_str(),
            Some("max_tokens" | "model_context_window_exceeded")
        )
    };
    if partial {
        if let Ok(text) = single_text(v, openai, true, max) {
            reply.answer = Some(text.to_owned());
        }
        return Err("truncated");
    }
    single_text(v, openai, false, max)
}
fn single_text(v: &Value, openai: bool, partial: bool, max: usize) -> Check<&str> {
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
    if answer.len() > max {
        return Err("oversized");
    }
    if !text(answer, max) {
        return Err("unsafe_text");
    }
    Ok(answer)
}

use factorium_domain::agent_workflow::{
    Artifacts, Event, NextEffect, OutputProblem, Receipt as WorkflowReceipt, Role, advance,
    workflow_schema,
};

const WORKFLOW: &str = include_str!("../../../../config/sandbox-workflow.json");

const CORRECT: &str = "Redo full JSON. ";

/// Pin all role templates at approval, including the shared module constraints.
pub fn workflow_templates() -> Result<Value> {
    workflow_templates_for(MAX_SOURCE)
}
pub fn workflow_templates_for(limit: usize) -> Result<Value> {
    ensure!((1024..=MAX_SOURCE).contains(&limit));
    let directives: Value = serde_json::from_str(WORKFLOW)?;
    let module: Value =
        serde_json::from_str(include_str!("../../../../config/module-prompt.json"))?;
    let mut templates = json!({});
    for stage in [
        Role::Intake,
        Role::Market,
        Role::Research,
        Role::Feasibility,
        Role::Frontend,
        Role::Automation,
        Role::Review,
    ] {
        let id = stage.id();
        let agent = role(id)?;
        let extra = match stage {
            Role::Frontend => module["instruction"].as_str().context("module prompt")?,
            Role::Intake | Role::Market | Role::Research | Role::Feasibility => "",
            _ => directives["assessment"]
                .as_str()
                .context("assessment prompt")?,
        };
        let mut system = format!(
            "Role {id} v{}, workflow v{}. {} {} {} {} {}",
            agent["version"],
            directives["version"],
            CATALOG["shared_instruction"].as_str().context("shared")?,
            if matches!(
                stage,
                Role::Intake | Role::Market | Role::Research | Role::Feasibility
            ) {
                ""
            } else {
                agent["system_prompt"].as_str().context("agent prompt")?
            },
            directives["shared"].as_str().context("workflow")?,
            directives[id].as_str().context("directive")?,
            extra
        );
        if stage == Role::Frontend {
            system = system.replace("{source_limit}", &limit.to_string());
            system.push_str(" Allowed JavaScript: ");
            system.push_str(&directives["javascript"].to_string());
        }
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
    correction: Option<OutputProblem>,
}

impl Tariff {
    pub fn workflow_body(&self, run: &Artifacts, role: Role) -> Result<WorkflowTurn> {
        self.workflow_attempt(run, role, None)
    }

    pub fn workflow_attempt(
        &self,
        run: &Artifacts,
        role: Role,
        problem: Option<OutputProblem>,
    ) -> Result<WorkflowTurn> {
        self.maximum()?;
        let mut template = workflow_templates_for(run.source_limit())?[role.id()].take();
        if matches!(role, Role::Review | Role::Automation) {
            template["schema"] = run.response_schema(role)?;
        }
        if let Some(problem) = &problem {
            let system = template["system"].as_str().context("role template")?;
            template["system"] = json!(format!(
                "{system} {CORRECT}{} ({})",
                problem.guidance(),
                problem.code()
            ));
        }
        // Intake receives only the note. Avoid escaping it twice inside JSON,
        // so even a quote-heavy note fits the same bounded request.
        let input = if role == Role::Intake {
            run.note().to_owned()
        } else {
            serde_json::to_string(&run.input(role)?)?
        };
        let output = output_cap(Some(role));
        let mut format = json!({"type":"json_schema","schema":template["schema"]});
        let body = if Adapter::direct(&self.provider)? == Adapter::Openai {
            format["name"] = json!("workflow_v11");
            format["strict"] = json!(true);
            json!({"model":self.model,"stream":false,"store":false,"max_output_tokens":output,
                "instructions":template["system"],"input":input,"text":{"format":format}})
        } else {
            json!({"model":self.model,"stream":false,"max_tokens":output,"system":template["system"],
                "messages":[{"role":"user","content":input}],"output_config":{"format":format}})
        };
        let size = serde_json::to_vec(&body)?.len();
        ensure!(size <= WORKFLOW_REQUEST, WorkflowContextLimit(size));
        Ok(WorkflowTurn {
            body,
            rate: self.clone(),
            role,
            input_digest: run.input_digest(role)?,
            prompt_digest: hash(serde_json::to_vec(&template)?),
            correction: problem,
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
        ensure!(
            meter.input > 0
                && meter.micros
                    == workflow_charge(&self.rate, Some(self.role), meter.input, meter.output)?
        );
        let answer = reply.answer.as_deref().context("missing result")?;
        if let Some(prior) = &self.correction {
            prior.check_correction(answer)?;
        }
        let receipt = WorkflowReceipt {
            role: self.role,
            model: self.rate.model,
            input_digest: self.input_digest,
            prompt_digest: self.prompt_digest,
            request_digest: hash(serde_json::to_vec(&self.body)?),
            micros: meter.micros,
        };
        advance(run, Event::Reply(receipt, answer))
    }
}

impl Provider {
    /// Reuse the bounded file-author allowance for both workspace engineers.
    pub async fn workspace_turn(&self, body: Value, code: bool) -> SandboxReply {
        let mut reply = SandboxReply::default();
        let role = if code { Role::Frontend } else { Role::Review };
        reply.problem = self
            .collect_sandbox(&body, &mut reply, Some(role))
            .await
            .err();
        reply
    }
}
