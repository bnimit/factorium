//! Versioned, advisory-only product turn. No tool authority is granted by model output.
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProposalV1 {
    pub summary: String,
    pub next: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ToolCallV1 {
    pub name: String,
    pub path: String,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum TurnResultV1 {
    Proposal(ProposalV1),
    Tool(ToolCallV1),
    Refusal,
    Incomplete,
    Error,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TurnRequestV1 {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub module: Option<Value>,
    pub agent: String,
    pub instruction: String,
    pub goal: String,
    pub excluded: String,
    pub previous: Option<ProposalV1>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RequestV1 {
    pub command_id: String,
    pub consent: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quote: Option<String>,
    #[serde(flatten)]
    pub route: RouteV1,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RouteV1 {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_task: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub module: Option<String>,
    pub expected_revision: i64,
    pub agent: String,
    pub provider: String,
    pub model: Option<String>,
    pub parent: Option<String>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CommandV1 {
    pub command_id: String,
    pub expected_revision: i64,
    pub sequence: i64,
    pub subject: String,
    pub action: String,
    pub charged: Option<i64>,
    pub proof: Option<String>,
}
#[derive(Deserialize, Serialize)]
pub struct GrantV1 {
    pub agent: String,
    pub prompt: String,
    pub provider: String,
    pub model: String,
    pub policy: String,
    pub generation: i64,
    pub maximum: i64,
    pub request: String,
    pub until: u64,
    pub selection: Value,
    pub tariff: Value,
    pub tools: Vec<String>,
    pub scope: String,
}

#[derive(Deserialize, Serialize)]
pub struct RunV1 {
    pub schema: String,
    pub run: String,
    pub product: String,
    pub revision: i64,
    pub sequence: i64,
    pub parent: Option<String>,
    pub turn: u8,
    pub origin: String,
    pub state: String,
    pub subject: String,
    pub grant: GrantV1,
    pub dispatch: Option<String>,
    pub approved_until: u64,
    pub held: i64,
    pub spent: i64,
    pub receipt: Option<String>,
    pub started: u64,
}

#[derive(Deserialize, Serialize)]
pub struct EventV1 {
    pub run: String,
    pub sequence: i64,
    pub at: u64,
    pub actor: String,
    pub status: String,
    pub reason: String,
    pub origin: String,
    pub attempt: Option<String>,
    pub spent: i64,
    pub held: i64,
    pub elapsed_ms: u64,
    pub artifact: Option<String>,
}
