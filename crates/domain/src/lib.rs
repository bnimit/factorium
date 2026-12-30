pub mod agent;
pub mod agent_workflow;
pub mod app_run;
pub mod catalog;
pub mod changeset;
pub mod creation;
pub mod discovery;
pub mod product;
pub mod product_design;
pub mod profiles;
pub mod task_graph;
// Only the synthetic AC3 pilot is supported. No connectors or credentials.
use serde::Deserialize;

pub const PROFILE: &str = include_str!("../../../config/local-pilot.json");

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pilot {
    pub schema: u32,
    pub tenant: String,
    pub project: String,
    pub workflow_version: u32,
    pub mode: String,
    pub network: String,
    pub external_writes: bool,
    pub allowed_data: Vec<String>,
    pub consent: String,
    pub risk: String,
    pub owners: Owners,
    pub rules: Vec<String>,
    pub run_usd_micros: u64,
    pub issue: Issue,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Owners {
    pub operator: String,
    pub product_owner: String,
    pub reviewer: String,
    pub on_call: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Issue {
    pub id: String,
    pub revision: u32,
    pub criterion: String,
    pub problem: String,
    pub documentation_impact: String,
    pub history: [Example; 2],
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Example {
    pub case: String,
    pub expected_layers: u32,
    pub observed_layers: u32,
}

pub fn validate(input: &str) -> Result<Pilot, String> {
    let p: Pilot = serde_json::from_str(input).map_err(|e| e.to_string())?;
    if p.schema != 1
        || p.tenant != "fixture_tenant"
        || p.project != "visualizer-import-pilot"
        || p.workflow_version != 1
        || p.mode != "simulation"
        || p.network != "fixture_only"
        || p.external_writes
        || p.allowed_data != ["synthetic"]
        || p.consent != "no_participants"
        || p.risk != "isolated_fixture"
    {
        return Err("only the isolated synthetic pilot is permitted".into());
    }
    let owners = &p.owners;
    if owners.operator != "fixture_operator"
        || owners.product_owner != "fixture_product_owner"
        || owners.reviewer != "fixture_maintainer"
        || owners.on_call != "fixture_on_call"
    {
        return Err("missing or unrecognized fixture owner".into());
    }
    if p.rules != ["C1", "C2", "C3", "C4", "C5", "C6"]
        || !(1..=15_000_000).contains(&p.run_usd_micros)
    {
        return Err("incomplete operating rules or invalid reservation ceiling".into());
    }
    let issue = &p.issue;
    let [failure, retry] = &issue.history;
    if issue.id != "synthetic-import-001"
        || issue.revision != 1
        || issue.criterion != "AC3"
        || issue.problem.trim().is_empty()
        || issue.documentation_impact.trim().is_empty()
        || (
            failure.case.as_str(),
            failure.expected_layers,
            failure.observed_layers,
        ) != ("failed_import", 0, 0)
        || (
            retry.case.as_str(),
            retry.expected_layers,
            retry.observed_layers,
        ) != ("corrected_retry", 1, 2)
    {
        return Err("expected the synthetic AC3 regression and documentation impact".into());
    }
    Ok(p)
}
pub mod adaptive;
pub mod workspace;
