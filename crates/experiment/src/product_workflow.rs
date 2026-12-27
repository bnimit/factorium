//! Greenfield project queue. Only opaque run IDs and terminal states enter history.
use super::*;
use std::{
    io::{Read, Write},
    os::unix::net::UnixStream,
    sync::Arc,
};
use temporalio_macros::{activities, workflow, workflow_methods};
use temporalio_sdk::{
    ActivityCloseTimeouts, ActivityOptions, ApplicationFailure, WorkflowContext, WorkflowResult,
    activities::{ActivityContext, ActivityError},
};

pub struct BuildActivity {
    run: String,
    socket: String,
}
impl BuildActivity {
    fn exchange(&self) -> Result<String> {
        let mut stream = UnixStream::connect(&self.socket)?;
        stream.set_read_timeout(Some(Duration::from_secs(140)))?;
        stream.write_all(self.run.as_bytes())?;
        stream.shutdown(std::net::Shutdown::Write)?;
        let mut state = String::new();
        stream.take(16).read_to_string(&mut state)?;
        ensure!(
            matches!(
                state.as_str(),
                "created"
                    | "blocked"
                    | "cancelled"
                    | "complete"
                    | "held"
                    | "stale"
                    | "refused"
                    | "tool_denied"
                    | "superseded"
            ),
            "broker interrupted"
        );
        Ok(state)
    }
}
#[activities]
impl BuildActivity {
    #[activity]
    pub async fn assemble(
        self: Arc<Self>,
        _ctx: ActivityContext,
        id: String,
    ) -> Result<String, ActivityError> {
        if self.run != id {
            return Err(anyhow::anyhow!("run mismatch").into());
        }
        Ok(tokio::task::spawn_blocking(move || self.exchange())
            .await
            .map_err(anyhow::Error::from)??)
    }
}
#[workflow]
#[derive(Default)]
pub struct ProductBuildV1 {}
#[workflow_methods]
impl ProductBuildV1 {
    #[run]
    pub async fn run(ctx: &mut WorkflowContext<Self>, run: String) -> WorkflowResult<String> {
        let options =
            ActivityOptions::with_close_timeouts(ActivityCloseTimeouts::ScheduleAndStartToClose {
                schedule_to_close: Duration::from_secs(600),
                start_to_close: Duration::from_secs(150),
            })
            .activity_id("assemble-v1")
            .build();
        Ok(ctx
            .execute_activity(BuildActivity::assemble, run, options)
            .await
            .map_err(|_| ApplicationFailure::new("project unavailable"))?)
    }
}

#[workflow]
#[derive(Default)]
pub struct AgentTurnV1 {}
#[workflow_methods]
impl AgentTurnV1 {
    #[run]
    pub async fn run(ctx: &mut WorkflowContext<Self>, dispatch: String) -> WorkflowResult<String> {
        let options =
            ActivityOptions::with_close_timeouts(ActivityCloseTimeouts::ScheduleAndStartToClose {
                schedule_to_close: Duration::from_secs(300),
                start_to_close: Duration::from_secs(150),
            })
            .activity_id("turn-v1")
            .build();
        Ok(ctx
            .execute_activity(BuildActivity::assemble, dispatch, options)
            .await
            .map_err(|_| ApplicationFailure::new("turn unavailable"))?)
    }
}

#[workflow]
#[derive(Default)]
pub struct GraphBuildV1 {}
#[workflow_methods]
impl GraphBuildV1 {
    #[run]
    pub async fn run(ctx: &mut WorkflowContext<Self>, run: String) -> WorkflowResult<String> {
        let options =
            ActivityOptions::with_close_timeouts(ActivityCloseTimeouts::ScheduleAndStartToClose {
                schedule_to_close: Duration::from_secs(600),
                start_to_close: Duration::from_secs(150),
            })
            .activity_id("graph-build-v1")
            .build();
        Ok(ctx
            .execute_activity(BuildActivity::assemble, run, options)
            .await
            .map_err(|_| ApplicationFailure::new("project unavailable"))?)
    }
}

#[workflow]
#[derive(Default)]
pub struct CreationV1 {}
#[workflow_methods]
impl CreationV1 {
    #[run]
    pub async fn run(ctx: &mut WorkflowContext<Self>, run: String) -> WorkflowResult<String> {
        let options =
            ActivityOptions::with_close_timeouts(ActivityCloseTimeouts::ScheduleAndStartToClose {
                schedule_to_close: Duration::from_secs(600),
                start_to_close: Duration::from_secs(150),
            })
            .activity_id("creation-v1")
            .build();
        Ok(ctx
            .execute_activity(BuildActivity::assemble, run, options)
            .await
            .map_err(|_| ApplicationFailure::new("project unavailable"))?)
    }
}

#[workflow]
#[derive(Default)]
pub struct CreatorTrialV2 {}
#[workflow_methods]
impl CreatorTrialV2 {
    #[run]
    pub async fn run(ctx: &mut WorkflowContext<Self>, run: String) -> WorkflowResult<String> {
        let options =
            ActivityOptions::with_close_timeouts(ActivityCloseTimeouts::ScheduleAndStartToClose {
                schedule_to_close: Duration::from_secs(600),
                start_to_close: Duration::from_secs(150),
            })
            .activity_id("trial-v2")
            .build();
        Ok(ctx
            .execute_activity(BuildActivity::assemble, run, options)
            .await
            .map_err(|_| ApplicationFailure::new("project unavailable"))?)
    }
}

pub async fn run(command: &str, id: &str, socket: Option<&String>) -> Result<()> {
    ensure!(factorium_domain::discovery::uuid(id));
    let client = client().await?;
    let agent = command.starts_with("agent-");
    let graph = command.starts_with("graph-");
    let creation = command.starts_with("creation-");
    let trial = command.starts_with("trial-");
    let queue = if trial {
        format!("factorium-trial-v2-{id}")
    } else if creation {
        format!("factorium-creation-v1-{id}")
    } else if graph {
        format!("factorium-graph-v1-{id}")
    } else if agent {
        format!("factorium-agent-v1-{id}")
    } else {
        format!("factorium-product-v1-{id}")
    };
    if command.ends_with("-worker") {
        let runtime = Runtime::from_current_tokio(Default::default())?;
        let builder = WorkerOptions::new(queue);
        let builder = if trial {
            builder.register_workflow::<CreatorTrialV2>()?
        } else if creation {
            builder.register_workflow::<CreationV1>()?
        } else if graph {
            builder.register_workflow::<GraphBuildV1>()?
        } else if agent {
            builder.register_workflow::<AgentTurnV1>()?
        } else {
            builder.register_workflow::<ProductBuildV1>()?
        };
        let options = builder
            .register_activities(BuildActivity {
                run: id.into(),
                socket: socket
                    .cloned()
                    .ok_or_else(|| anyhow::anyhow!("missing broker"))?,
            })
            .build();
        Worker::new(&runtime, client, options)?.run().await?;
    } else {
        let options = WorkflowStartOptions::new(queue.clone(), queue.clone())
            .id_reuse_policy(WorkflowIdReusePolicy::RejectDuplicate)
            .build();
        if trial {
            let result = client
                .start_workflow(CreatorTrialV2::run, id.to_string(), options)
                .await;
            let handle = client.get_workflow_handle::<CreatorTrialV2>(queue);
            if let Err(e) = result
                && handle.describe(Default::default()).await.is_err()
            {
                return Err(e.into());
            }
            println!("{}", handle.get_result(Default::default()).await?);
            return Ok(());
        }
        if creation {
            let result = client
                .start_workflow(CreationV1::run, id.to_string(), options)
                .await;
            let handle = client.get_workflow_handle::<CreationV1>(queue);
            if let Err(e) = result
                && handle.describe(Default::default()).await.is_err()
            {
                return Err(e.into());
            }
            println!("{}", handle.get_result(Default::default()).await?);
            return Ok(());
        }
        if graph {
            let result = client
                .start_workflow(GraphBuildV1::run, id.to_string(), options)
                .await;
            let handle = client.get_workflow_handle::<GraphBuildV1>(queue);
            if let Err(e) = result
                && handle.describe(Default::default()).await.is_err()
            {
                return Err(e.into());
            }
            println!("{}", handle.get_result(Default::default()).await?);
            return Ok(());
        }
        if agent {
            let result = client
                .start_workflow(AgentTurnV1::run, id.to_string(), options)
                .await;
            let handle = client.get_workflow_handle::<AgentTurnV1>(queue);
            if let Err(e) = result
                && handle.describe(Default::default()).await.is_err()
            {
                return Err(e.into());
            }
            println!("{}", handle.get_result(Default::default()).await?);
            return Ok(());
        }
        let result = client
            .start_workflow(ProductBuildV1::run, id.to_string(), options)
            .await;
        // Resume the existing workflow on duplicate outbox delivery.
        let handle = client.get_workflow_handle::<ProductBuildV1>(queue);
        if let Err(e) = result
            && handle.describe(Default::default()).await.is_err()
        {
            return Err(e.into());
        }
        println!("{}", handle.get_result(Default::default()).await?);
    }
    Ok(())
}
