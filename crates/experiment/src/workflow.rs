use crate::{
    provider::FakeProvider,
    state::{Decision, Run},
};
use sha2::{Digest, Sha256};
use std::time::Duration;
use temporalio_macros::{workflow, workflow_methods};
use temporalio_sdk::{
    ActivityCloseTimeouts, ActivityOptions, ApplicationFailure, WorkflowContext,
    WorkflowContextView, WorkflowResult,
};

#[workflow]
#[derive(Default)]
pub struct PilotWorkflow {
    pub(crate) run: Run,
}

pub(crate) fn options(id: &str, timeout: bool) -> ActivityOptions {
    ActivityOptions::with_close_timeouts(ActivityCloseTimeouts::ScheduleAndStartToClose {
        schedule_to_close: Duration::from_secs(if timeout { 3 } else { 30 }),
        start_to_close: Duration::from_secs(3),
    })
    .activity_id(id)
    .build()
}

fn job_options(id: &str) -> ActivityOptions {
    ActivityOptions::with_close_timeouts(ActivityCloseTimeouts::ScheduleAndStartToClose {
        schedule_to_close: Duration::from_secs(35),
        start_to_close: Duration::from_secs(25),
    })
    .activity_id(id)
    .build()
}

async fn reports(ctx: &mut WorkflowContext<PilotWorkflow>, id: &str, roles: &[&str]) -> bool {
    for role in roles {
        ctx.state_mut(|s| {
            s.run.record(
                "assignment",
                role,
                "Validate synthetic evidence and return a typed report",
            )
        });
        let result = ctx
            .execute_activity(
                FakeProvider::report,
                (id.to_owned(), role.to_string()),
                options(role, false),
            )
            .await;
        match result {
            Ok(v) if v["role"] == *role && v["status"] == "pass" => ctx.state_mut(|s| {
                s.run.reports.push(v);
                s.run.record("checked", role, "Fixture report validated");
            }),
            _ => {
                ctx.state_mut(|s| {
                    s.run
                        .transition("blocked", "Report unavailable · fixture_on_call")
                });
                return false;
            }
        }
    }
    true
}

#[workflow_methods]
impl PilotWorkflow {
    #[run]
    pub async fn run(
        ctx: &mut WorkflowContext<Self>,
        input: (String, String),
    ) -> WorkflowResult<Run> {
        let (profile, scenario) = input;
        if let Some(packet) = scenario.strip_prefix("ideas/v1/") {
            return crate::ideas::execute(ctx, packet).await;
        }
        if let Some(packet) = scenario.strip_prefix("factory/") {
            return crate::factory::execute(ctx, packet).await;
        }
        let (scenario, plan_digest, discovery_only) = match scenario
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["plan", profile @ ("discovery" | "feature"), digest, case] if digest.len() == 64 => (
                format!("repair/{case}"),
                Some(digest.to_string()),
                *profile == "discovery",
            ),
            _ => (scenario, None, false),
        };
        let planned = plan_digest.is_some();
        let repairing = scenario.starts_with("repair/");
        let scenario = scenario.replacen("repair/", "candidate/", 1);
        let pilot = factorium_domain::validate(&profile).map_err(ApplicationFailure::new)?;
        let id = ctx.workflow_id().to_owned();
        let mut run = Run {
            id: id.clone(),
            simulation: true,
            plan_digest,
            project: pilot.project,
            issue: pilot.issue.id.clone(),
            revision: pilot.issue.revision,
            criterion: pilot.issue.criterion,
            documentation_impact: pilot.issue.documentation_impact,
            rules: pilot.rules,
            budget_usd_micros: pilot.run_usd_micros,
            ..Run::default()
        };
        run.record("admitted", &pilot.owners.operator, &pilot.issue.id);
        if let Some(case) = scenario
            .strip_prefix("discovery/")
            .or_else(|| scenario.strip_prefix("candidate/"))
        {
            run.phase = "queued".into();
            run.record("discovery", "intake", "Read synthetic issue revision 1");
            ctx.state_mut(|s| s.run = run.clone());
            let task = |role: &str, inputs: Vec<serde_json::Value>| {
                ctx.execute_activity(
                    FakeProvider::discover,
                    (id.clone(), case.to_owned(), role.to_owned(), inputs),
                    options(role, false),
                )
            };
            let result = async {
                let intake = task("intake", vec![]).await.ok()?;
                run.discovery.push(intake.clone());
                run.record(
                    "discovery",
                    "workflow",
                    "Compare alternatives, user evidence and feasibility",
                );
                ctx.state_mut(|s| s.run = run.clone());
                let (market, research, feasibility) = temporalio_sdk::workflows::join!(
                    task("market", vec![intake.clone()]),
                    task("research", vec![intake.clone()]),
                    task("feasibility", vec![intake])
                );
                let reports = vec![market.ok()?, research.ok()?, feasibility.ok()?];
                run.discovery.extend(reports.clone());
                run.record(
                    "discovery",
                    "product",
                    "Review the evidence and unresolved claims",
                );
                ctx.state_mut(|s| s.run = run.clone());
                let brief = task("product", reports).await.ok()?;
                let pass = brief["status"] == "pass";
                run.discovery.push(brief);
                Some(pass)
            }
            .await;
            if result != Some(true) {
                run.transition(
                    "blocked",
                    if result.is_none() {
                        "Discovery unavailable · fixture_on_call"
                    } else {
                        "Evidence question · fixture_product_owner"
                    },
                );
                ctx.state_mut(|s| s.run = run.clone());
                return Ok(run);
            }
            if planned {
                run.record("checked", "G1", "Synthetic scope accepted");
                if discovery_only {
                    run.transition("completed", "Discovery complete at G1");
                    ctx.state_mut(|s| s.run = run.clone());
                    return Ok(run);
                }
                ctx.state_mut(|s| s.run = run.clone());
                if !reports(ctx, &id, &["design", "lead", "qa"]).await {
                    return Ok(ctx.state(|s| s.run.clone()));
                }
                run = ctx.state(|s| s.run.clone());
                run.record("checked", "G2", "Fixture engineering plan accepted");
            } else {
                run.record(
                    "discovery",
                    "workflow",
                    "Synthetic scope and build checkpoints accepted for AC3",
                );
            }
        }
        if repairing {
            run.fail_candidate(4, "proof_17", pilot.issue.history[1].observed_layers);
        }
        // Check capacity for two synthetic 0.50 USD calls before scheduling either task.
        if run.budget_usd_micros < 1_000_000 {
            run.transition("blocked", "insufficient fixture budget");
            ctx.state_mut(|s| s.run = run.clone());
            return Ok(run);
        }
        run.transition("building", "AC3: backend and frontend dispatched");
        ctx.state_mut(|s| s.run = run);
        let build = |role: &str| {
            ctx.execute_activity(
                FakeProvider::patch,
                (id.clone(), role.to_owned(), scenario.clone()),
                if scenario.starts_with("candidate/") {
                    job_options(role)
                } else {
                    options(role, scenario == "timeout" && role == "backend")
                },
            )
        };
        let (backend, frontend) =
            temporalio_sdk::workflows::join!(build("backend"), build("frontend"));
        let ready = ctx.state_mut(|s| {
            let r = &mut s.run;
            for (role, output) in [("backend", backend), ("frontend", frontend)] {
                match output {
                    Ok(patch) if patch.verified_for(role) => {
                        r.record("checked", role, &patch.file);
                        r.patches.push(patch);
                    }
                    Ok(_) => r.record("missing_check", role, "required evidence missing"),
                    Err(_) => r.record("activity_failed", role, "provider failed or timed out"),
                }
            }
            if r.patches.len() != 2 {
                r.transition("blocked", "incomplete independent results");
                return false;
            }
            true
        });
        if !ready {
            return Ok(ctx.state(|s| s.run.clone()));
        }
        if scenario.starts_with("candidate/") {
            if planned && !reports(ctx, &id, &["integration"]).await {
                return Ok(ctx.state(|s| s.run.clone()));
            }
            let patches = ctx.state_mut(|s| {
                s.run.record(
                    "verification",
                    "automation",
                    "Check the exact patch in fresh containers",
                );
                s.run.patches.clone()
            });
            let verified = ctx
                .execute_activity(
                    FakeProvider::verify,
                    (id.clone(), patches),
                    job_options("verify"),
                )
                .await;
            match verified {
                Ok(proof) if proof["verdict"] == "pass" => {
                    ctx.state_mut(|s| {
                        if repairing {
                            s.run.verification=Some(serde_json::json!({"candidate":5,"verifier":"automation","subject":proof["digest"],"tests":proof["tests"],"criterion":"AC3","verdict":"pass","observations":[0,1],"optional_study":"unassessed"}));
                        }
                        s.run.manifest = Some(proof)
                    })
                }
                _ => {
                    ctx.state_mut(|s| {
                        s.run
                            .transition("blocked", "Independent verification unavailable or failed")
                    });
                    return Ok(ctx.state(|s| s.run.clone()));
                }
            }
        }
        if planned
            && !reports(
                ctx,
                &id,
                &[
                    "review",
                    "security",
                    "performance",
                    "docs",
                    "uat",
                    "marketing",
                    "release",
                ],
            )
            .await
        {
            return Ok(ctx.state(|s| s.run.clone()));
        }
        ctx.state_mut(|s| {
            let r = &mut s.run;
            let bytes = if planned {
                serde_json::to_vec(&(
                    &id,
                    &profile,
                    &r.plan_digest,
                    &r.patches,
                    &r.discovery,
                    &r.reports,
                    &r.manifest,
                    &r.failures,
                    &r.verification,
                ))
            } else if repairing {
                serde_json::to_vec(&(
                    &id,
                    &profile,
                    &r.patches,
                    &r.discovery,
                    &r.manifest,
                    &r.failures,
                    &r.verification,
                ))
            } else if let Some(proof) = &r.manifest {
                serde_json::to_vec(&(&id, &profile, &r.patches, &r.discovery, proof))
            } else if r.discovery.is_empty() {
                serde_json::to_vec(&(&id, &profile, &r.patches))
            } else {
                serde_json::to_vec(&(&id, &profile, &r.patches, &r.discovery))
            }
            .expect("serializable patch manifest");
            r.subject = Some(format!("{:x}", Sha256::digest(bytes)));
            r.transition("waiting", "review simulated AC3 patch manifest");
        });
        {
            ctx.wait_condition(|s| s.run.phase != "waiting").await?;
            if ctx.state(|s| s.run.phase == "recording") {
                let subject = ctx.state(|s| s.run.subject.clone().expect("reviewed manifest"));
                let result = ctx
                    .execute_activity(
                        FakeProvider::record,
                        (id, subject.clone()),
                        options("receipt", false),
                    )
                    .await;
                ctx.state_mut(|s| match result {
                    Ok(receipt) if receipt.subject == subject => {
                        s.run.receipt = Some(receipt);
                        s.run.transition("completed", "simulated receipt confirmed");
                    }
                    _ => s
                        .run
                        .transition("blocked", "receipt uncertain, reconcile the local effect"),
                });
            }
        }
        Ok(ctx.state(|s| s.run.clone()))
    }

    #[query]
    pub fn snapshot(&self, _ctx: &WorkflowContextView) -> Run {
        self.run.clone()
    }

    #[update_validator(decide)]
    fn validate_gate(
        &self,
        _ctx: &WorkflowContextView,
        _cmd: &Decision,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if self.run.subject.is_none() {
            return Err("no manifest is ready for review".into());
        }
        Ok(())
    }

    #[update]
    pub async fn decide(ctx: &mut WorkflowContext<Self>, cmd: Decision) -> String {
        // A replay may deliver an accepted update in the same activation as the
        // last activity result. Apply it only after the join publishes its subject.
        if ctx
            .wait_condition(|s| s.run.subject.is_some())
            .await
            .is_err()
        {
            return "denied".into();
        }
        ctx.state_mut(|s| s.run.decide(cmd))
    }
}
