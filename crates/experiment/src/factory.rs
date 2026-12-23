//! Deterministic, text-only project planning. Never interpret a brief as code.
use crate::{
    provider::FakeProvider,
    state::{Receipt, Run},
    workflow::{PilotWorkflow, options},
};
use anyhow::{Context, Result, ensure};
use factorium_domain::catalog::{PRACTICES, hash};
use serde_json::{Value, json};
use temporalio_sdk::{ApplicationFailure, WorkflowContext, WorkflowResult};

pub fn compile(role: &str, binding: &Value, data: &Value) -> Result<(Value, Value)> {
    let b = &data["issue"];
    let o = &b["onboarding"];
    let source = hash(b.to_string());
    ensure!(
        b["synthetic"] == true && data["policy"]["constitution"] == PRACTICES["constitution"],
        "unapproved input"
    );
    let criteria = b["criteria"]
        .as_str()
        .context("criteria")?
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>();
    ensure!(!criteria.is_empty(), "missing criteria");
    let checks: Vec<_> = criteria
        .iter()
        .enumerate()
        .map(|(i, text)| json!({"id":format!("AC{}",i+1),"expected":text,"status":"untested"}))
        .collect();
    let count = checks.len();
    let title = b["title"].as_str().context("title")?;
    let (summary, payload) = match role {
        "intake" => (
            format!("Captured {title} with {count} acceptance checks."),
            json!({"problem":b["problem"],"owner":o["owner"],"issue":b["source"]}),
        ),
        "market" => (
            "Compare the status quo with a scoped change. Competitive evidence is outstanding."
                .into(),
            json!({"baseline":b["problem"],"target":o["success"]}),
        ),
        "research" => (
            "Validate the stated need with the intended users.".into(),
            json!({"participants":o["users"],"evidence":"unverified"}),
        ),
        "feasibility" => (
            "Confirm dependencies and architecture against the repository before estimating work."
                .into(),
            json!({"stack":o["stack"],"constraints":b["constraints"],"inspection":false}),
        ),
        "product" => (
            format!("Review scope and success measures for {title}."),
            json!({"outcome":o["success"],"criteria":criteria}),
        ),
        "design" => (
            "Plan the user journey, including errors and keyboard access.".into(),
            json!({"audience":o["users"],"experience":b["problem"]}),
        ),
        "lead" => (
            "Sequence implementation and independent verification.".into(),
            json!({"branch":o["branch"],"build":o["build"],"constraints":b["constraints"]}),
        ),
        "qa" => (
            format!("Mapped {count} acceptance checks to evidence slots."),
            json!({"checks":checks,"strategy":o["quality"]}),
        ),
        "backend" => (
            format!("Prepared the data and service contract for {title}."),
            json!({"task":b["problem"],"stack":o["stack"],"data":o["privacy"],"failure_cases":["invalid input","concurrent requests","retry"]}),
        ),
        "frontend" => (
            format!("Prepared interaction states for {title}."),
            json!({"criteria":criteria,"states":["loading","empty","success","error"],"audience":o["users"]}),
        ),
        "integration" => (
            "Joined the client and service handoffs.".into(),
            json!({"base":o["branch"],"build":o["build"],"dependencies":data["refs"]}),
        ),
        "review" => (
            "Require independent review of change scope and supply chain.".into(),
            json!({"controls":o["controls"],"supply":o["supply"]}),
        ),
        "automation" => {
            ensure!(
                checks
                    .iter()
                    .zip(&criteria)
                    .all(|(v, c)| v["expected"] == **c),
                "coverage"
            );
            (
                format!("Verified {count} checklist mappings. Product tests still required."),
                json!({"checks":checks,"command_reference":o["build"]}),
            )
        }
        "security" => (
            "Review privacy boundaries and threats before implementation.".into(),
            json!({"threats":o["threats"],"privacy":o["privacy"]}),
        ),
        "performance" => (
            "Measure the baseline and compare it with the proposed service targets.".into(),
            json!({"targets":o["service"],"signals":o["telemetry"]}),
        ),
        "docs" => (
            format!("Drafted the documentation scope for {title}."),
            json!({"updates":o["documentation"],"user_problem":b["problem"]}),
        ),
        "uat" => (
            format!("Prepared {count} user checks. No sign-off recorded."),
            json!({"checks":checks,"participants":o["users"]}),
        ),
        "marketing" => (
            "Keep claims internal until release evidence exists.".into(),
            json!({"draft":o["success"],"publish":false}),
        ),
        "release" => (
            "Prepared rollback and incident responsibilities for handoff.".into(),
            json!({"rollback":o["rollback"],"contacts":o["contacts"],"deploy":false}),
        ),
        _ => anyhow::bail!("unsupported role"),
    };
    let input = json!([role, source, binding["compiled"], data["refs"], payload]).to_string();
    ensure!(input.len() <= 12000, "planning input over budget");
    let manifest = json!({"id":hash(&input),"input":input.len(),"cap":12000,"reserved_output":2000,"role":role,"contract":{"producer":role,"verifier":"fixture_validator","check":"Planning artifact tied to brief and prerequisites","schema":"factory.plan.v1"},"sources":data["refs"]});
    let result = json!({"source":source,"role":role,"version":binding["version"],"prompt":binding["digest"],"model":binding["profile"],"inputs":data["refs"],"summary":summary,"payload":payload});
    Ok((manifest, result))
}

pub async fn execute(ctx: &mut WorkflowContext<PilotWorkflow>, raw: &str) -> WorkflowResult<Run> {
    let input: Value = serde_json::from_str(raw).map_err(ApplicationFailure::new)?;
    let id = ctx.workflow_id().to_owned();
    let plan = &input["plan"];
    let digest = hash(input["brief"].to_string());
    let mut run = Run {
        id: id.clone(),
        project: "visualizer-import-pilot".into(),
        issue: input["issue"].as_str().unwrap_or_default().into(),
        revision: 1,
        simulation: true,
        plan_digest: plan["digest"].as_str().map(str::to_owned),
        budget_usd_micros: input["brief"]["cap"].as_u64().unwrap_or_default(),
        phase: "queued".into(),
        documentation_impact: "Planning package only. No repository changes.".into(),
        ..Run::default()
    };
    run.record("admitted", "G0", "Scope, source and local budget pinned");
    if !id.starts_with("factory-")
        || plan["inputs"]["factory"] != digest
        || !plan["steps"].is_array()
    {
        run.transition("blocked", "Unrecognized plan");
        ctx.state_mut(|s| s.run = run.clone());
        return Ok(run);
    }
    for step in plan["steps"].as_array().unwrap() {
        if let Some(role) = step["agent"].as_str() {
            run.record(
                "assignment",
                role,
                "Prepare the role-specific planning artifact",
            );
            ctx.state_mut(|s| s.run = run.clone());
            let result = ctx
                .execute_activity(
                    FakeProvider::factory_report,
                    (id.clone(), role.to_string(), digest.clone()),
                    options(role, false),
                )
                .await;
            match result {
                Ok(report) if report["source"] == digest && report["role"] == role => {
                    run.record(
                        "checked",
                        role,
                        report["summary"].as_str().unwrap_or("Artifact recorded"),
                    );
                    run.reports.push(report);
                }
                _ => {
                    run.transition("blocked", "Check workspace status, budget and input size");
                    break;
                }
            }
        } else if let Some(gate) = step["gate"].as_str() {
            if gate == "G0" {
                continue;
            }
            let packet = json!({"format":"factorium.planning.v1","brief":input["brief"],"source":digest,"plan":plan["digest"],"gate":gate,"reports":run.reports,"external_writes":false});
            run.subject = Some(hash(json!([id, packet]).to_string()));
            run.gate = Some(gate.into());
            run.packet = Some(packet);
            run.decision = None;
            run.transition("waiting", &format!("{gate} · independent review required"));
            ctx.state_mut(|s| s.run = run.clone());
            ctx.wait_condition(|s| s.run.phase != "waiting").await?;
            run = ctx.state(|s| s.run.clone());
            if run.phase != "recording" {
                return Ok(run);
            }
            run.record("checked", gate, "Independent review accepted");
            if gate == "G3" || plan["termination"] == gate {
                run.receipt = Some(Receipt {
                    id: format!("local-{id}"),
                    subject: run.subject.clone().unwrap(),
                });
                run.transition("completed", "Local handoff ready. No external changes.");
                break;
            }
            run.subject = None;
            run.gate = None;
            run.packet = None;
            run.decision = None;
            run.phase = "building".into();
        }
    }
    ctx.state_mut(|s| s.run = run.clone());
    Ok(run)
}
