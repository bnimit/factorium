//! Fixed local probe. This queue only accepts the compiled fixture digest.
use super::*;
use sha2::{Digest, Sha256};
use std::{
    io::Write,
    process::{Command, Stdio},
    sync::Arc,
};
use temporalio_macros::{activities, workflow, workflow_methods};
use temporalio_sdk::{
    ActivityCloseTimeouts, ActivityOptions, ApplicationFailure, WorkflowContext, WorkflowResult,
    activities::{ActivityContext, ActivityError},
};
const QUEUE_NAME: &str = "factorium-smoke-v1";
const STARTER: &[u8] = include_bytes!("../../../fixtures/product-starters/smoke/index.cjs");
const PIN: &str = "b7d06222d8e9385b9dc626004d5bd8575f107b4c9f7f697a8341a242c987952f";

pub struct Smoke;
#[activities]
impl Smoke {
    #[activity]
    pub async fn probe(
        self: Arc<Self>,
        _ctx: ActivityContext,
        digest: String,
    ) -> Result<String, ActivityError> {
        if digest != PIN || format!("{:x}", Sha256::digest(STARTER)) != PIN {
            return Err(anyhow::anyhow!("unexpected starter").into());
        }
        Ok(tokio::task::spawn_blocking(isolated)
            .await
            .map_err(anyhow::Error::from)??)
    }
}
fn isolated() -> Result<String> {
    let mut child=Command::new("docker").args(["--host","unix:///var/run/docker.sock","run","-i","--rm","--pull=never","--network=none","--cap-drop=ALL","--security-opt=no-new-privileges","--read-only","--tmpfs","/tmp:rw,noexec,nosuid,size=1m","--user=65534:65534","--pids-limit=32","--memory=256m","--cpus=1","--entrypoint=/usr/bin/timeout","node@sha256:83d923b3c7447fd998cbada9d918d67f64efc7375a104f4ce681f0e8cd496400","-k","1","8","sh","-ec","cat >/tmp/index.cjs && node --check /tmp/index.cjs && node /tmp/index.cjs save && node /tmp/index.cjs read"]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
    child.stdin.take().unwrap().write_all(STARTER)?;
    let result = child.wait_with_output()?;
    ensure!(
        result.status.success() && result.stdout == b"saved",
        "probe failed"
    );
    Ok("saved".into())
}
#[workflow]
#[derive(Default)]
pub struct ProbeWorkflow {}
#[workflow_methods]
impl ProbeWorkflow {
    #[run]
    pub async fn run(ctx: &mut WorkflowContext<Self>, digest: String) -> WorkflowResult<String> {
        let opts =
            ActivityOptions::with_close_timeouts(ActivityCloseTimeouts::ScheduleAndStartToClose {
                schedule_to_close: Duration::from_secs(30),
                start_to_close: Duration::from_secs(20),
            })
            .activity_id("probe")
            .build();
        Ok(ctx
            .execute_activity(Smoke::probe, digest, opts)
            .await
            .map_err(|_| ApplicationFailure::new("probe unavailable"))?)
    }
}
pub async fn run(command: &str, id: &str) -> Result<()> {
    let client = client().await?;
    if command == "smoke-worker" {
        let runtime = Runtime::from_current_tokio(Default::default())?;
        let options = WorkerOptions::new(QUEUE_NAME)
            .register_workflow::<ProbeWorkflow>()?
            .register_activities(Smoke)
            .build();
        Worker::new(&runtime, client, options)?.run().await?;
    } else {
        let handle = client
            .start_workflow(
                ProbeWorkflow::run,
                PIN.to_string(),
                WorkflowStartOptions::new(QUEUE_NAME, id.to_string())
                    .id_reuse_policy(WorkflowIdReusePolicy::RejectDuplicate)
                    .build(),
            )
            .await?;
        ensure!(
            handle.get_result(Default::default()).await? == "saved",
            "readback mismatch"
        );
    }
    Ok(())
}
