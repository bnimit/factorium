//! Only enumerated cases reach the synthetic evidence adapter.
use crate::{
    provider::FakeProvider,
    state::Run,
    workflow::{PilotWorkflow, options},
};
use factorium_domain::catalog::hash;
use serde_json::{Value, json};
use temporalio_sdk::{WorkflowContext, WorkflowResult};
pub const LIBRARY: &str = include_str!("../../../config/idea-research.json");
pub const STUDIO: &str = include_str!("../../../config/idea-studio.json");
pub fn library(case: &str) -> &'static str {
    match case {
        "studio-loan" | "studio-missing" => STUDIO,
        _ => LIBRARY,
    }
}
pub fn report(role: &str, case: &str, shared: bool) -> Value {
    let sources: Value = serde_json::from_str(library(case)).expect("reviewed evidence");
    let ids: &[&str] = match role {
        "market" if case == "outage" => &[],
        "market" => &["M1", "M2"],
        "research" => match case {
            "supported" | "studio-loan" => &["U1"],
            "disputed" => &["U1", "U2"],
            "existing" => &["U3"],
            _ => &[],
        },
        "feasibility" if shared => &["T1", "T2"],
        "feasibility" => &["T1"],
        _ => &[],
    };
    let claims:Vec<_>=sources["library"].as_array().unwrap().iter().filter(|x|ids.iter().any(|k|x[0]==*k)&&x[1]==role)
 .map(|x|json!({"id":x[0],"source":x[2],"excerpt":x[3],"date":sources["date"],"digest":hash(x.to_string()),"class":"synthetic","status":if case=="disputed"&&role=="research"{"disputed"}else{"reported"}})).collect();
    let finding = match role {
        "intake" => "Only synthetic reference data was authorized.",
        "market" if case == "outage" => "Search unavailable. Retry before recommending a build.",
        "market" => {
            "Compare the current workaround with two illustrative alternatives. Market demand remains unknown."
        }
        "research" if case == "disputed" => {
            "Disputed observations. Test repeat use before funding."
        }
        "research" if claims.is_empty() => {
            "Unknown. Observe a consenting participant using the current method."
        }
        "research" if case == "existing" => "The existing option met the need in this exercise.",
        "research" => "One favorable demonstration. Validate repeat use separately.",
        _ if shared => "Investigate permissions before sharing records.",
        _ => "Try a reversible local prototype first. Repository compatibility is unknown.",
    };
    json!({"role":role,"finding":finding,"claims":claims,"instruction":sources["roles"][role],"model":"fixture-v1","cost":0})
}
pub async fn execute(
    ctx: &mut WorkflowContext<PilotWorkflow>,
    packet: &str,
) -> WorkflowResult<Run> {
    let mut run = Run {
        id: ctx.workflow_id().to_string(),
        simulation: true,
        phase: "collecting".into(),
        ..Default::default()
    };
    let (case, scope) = packet.split_once('/').unwrap_or(("missing", "solo"));
    let task = |role: &str| {
        ctx.execute_activity(
            FakeProvider::idea_research,
            (role.to_owned(), case.to_owned(), scope == "shared"),
            options(role, false),
        )
    };
    let result = async {
        let intake = task("intake").await.ok()?;
        let (m, u, f) =
            temporalio_sdk::workflows::join!(task("market"), task("research"), task("feasibility"));
        Some(vec![intake, m.ok()?, u.ok()?, f.ok()?])
    }
    .await;
    if let Some(reports) = result {
        run.discovery = reports;
        run.transition("completed", "Evidence collected")
    } else {
        run.transition("blocked", "Evidence unavailable")
    }
    ctx.state_mut(|s| s.run = run.clone());
    Ok(run)
}
