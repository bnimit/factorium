//! Loopback-only Rust/Temporal decision experiment. No real provider or Git access.
#[cfg(debug_assertions)]
mod product_smoke;
#[cfg(unix)]
mod product_workflow;
use factorium_experiment::{QUEUE, client, provider, state, workflow};

use anyhow::{Result, bail, ensure};
use axum::{
    Router,
    http::{HeaderMap, StatusCode},
    response::sse::{Event, Sse},
    routing::get,
};
use factorium_domain::{PROFILE, validate};
use provider::FakeProvider;
use state::{Choice, Decision};
use std::{convert::Infallible, env, time::Duration};
use temporalio_client::{Client, WorkflowIdReusePolicy, WorkflowStartOptions};
use temporalio_sdk::{
    Runtime, Worker, WorkerOptions,
    workflow_replayer::{WorkflowReplayer, WorkflowReplayerOptions},
};
use workflow::PilotWorkflow;

// Temporary observation endpoint for F02. F05 replaces query polling with the
// committed event projection. Each connection owns only its own resume cursor.
async fn serve(client: Client, id: String, port: u16) -> Result<()> {
    let events = get(move |headers: HeaderMap| async move {
        let mut cursor = match headers.get("last-event-id") {
            Some(value) => value
                .to_str()
                .ok()
                .and_then(|v| v.parse::<usize>().ok())
                .ok_or(StatusCode::BAD_REQUEST)?,
            None => 0,
        };
        let handle = client.get_workflow_handle::<PilotWorkflow>(id);
        let stream = async_stream::stream! {
            loop {
                let Ok(snapshot)=handle.query(PilotWorkflow::snapshot,(),Default::default()).await else {break};
                for value in snapshot.events.iter().skip(cursor){
                    cursor+=1;
                    yield Ok::<_,Infallible>(Event::default().id(cursor.to_string()).data(value.to_string()));
                }
                if matches!(snapshot.phase.as_str(),"blocked"|"completed"|"cancelled"){break}
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
        };
        Ok::<_, StatusCode>(Sse::new(stream))
    });
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    axum::serve(listener, Router::new().route("/events", events)).await?;
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    ensure!(
        args.len() >= 2,
        "worker DB [FAULT] | start ID [SCENARIO] | status ID | decide ID approve|cancel SUBJECT | result ID | replay ID | serve ID PORT"
    );
    let command = args[0].as_str();
    let id = &args[1];
    #[cfg(debug_assertions)]
    if matches!(command, "smoke-worker" | "smoke") {
        return product_smoke::run(command, id).await;
    }
    #[cfg(unix)]
    if matches!(
        command,
        "trial-start"
            | "trial-worker"
            | "creation-start"
            | "creation-worker"
            | "graph-worker"
            | "graph-start"
            | "product-worker"
            | "product-start"
            | "agent-worker"
            | "agent-start"
    ) {
        return product_workflow::run(command, id, args.get(2)).await;
    }
    let client = client().await?;
    if command == "worker" {
        let runtime = Runtime::from_current_tokio(Default::default())?;
        let provider = FakeProvider::open(id.into(), args.get(2).cloned())?;
        let options = WorkerOptions::new(QUEUE)
            .register_workflow::<PilotWorkflow>()?
            .register_activities(provider)
            .build();
        let mut worker = Worker::new(&runtime, client, options)?;
        worker.run().await?;
        return Ok(());
    }
    ensure!(
        !id.is_empty()
            && id.len() <= 64
            && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'),
        "invalid run ID"
    );
    let handle = client.get_workflow_handle::<PilotWorkflow>(id.clone());
    match command {
        "start" => {
            let scenario = args.get(2).map(String::as_str).unwrap_or("ok");
            ensure!(
                matches!(scenario, "ok" | "missing" | "timeout" | "budget"),
                "unsupported scenario"
            );
            let mut profile = PROFILE.to_owned();
            if scenario == "budget" {
                let mut input: serde_json::Value = serde_json::from_str(PROFILE)?;
                input["run_usd_micros"] = serde_json::json!(500_000);
                profile = input.to_string();
            }
            validate(&profile).map_err(anyhow::Error::msg)?;
            client
                .start_workflow(
                    PilotWorkflow::run,
                    (profile, scenario.to_owned()),
                    WorkflowStartOptions::new(QUEUE, id.clone())
                        .id_reuse_policy(WorkflowIdReusePolicy::RejectDuplicate)
                        .build(),
                )
                .await?;
            println!("{id}");
        }
        "status" => {
            let run = handle
                .query(PilotWorkflow::snapshot, (), Default::default())
                .await?;
            println!("{}", serde_json::to_string(&run)?);
        }
        "decide" if args.len() == 4 => {
            let choice = match args[2].as_str() {
                "approve" => Choice::Approve,
                "cancel" => Choice::Cancel,
                _ => bail!("unknown decision"),
            };
            let pilot = validate(PROFILE).map_err(anyhow::Error::msg)?;
            let cmd = Decision {
                tenant: pilot.tenant,
                actor: pilot.owners.reviewer,
                subject: args[3].clone(),
                choice,
            };
            let decision = handle
                .execute_update(PilotWorkflow::decide, cmd, Default::default())
                .await?;
            println!("{decision}");
        }
        "result" => {
            let run = handle.get_result(Default::default()).await?;
            println!("{}", serde_json::to_string(&run)?);
        }
        "replay" => {
            let options = WorkflowReplayerOptions::new()
                .namespace("default")
                .task_queue(QUEUE)
                .register_workflow::<PilotWorkflow>()?
                .build();
            let replayer = WorkflowReplayer::new(options)?;
            replayer
                .replay_workflow(handle.fetch_history(Default::default()))
                .await?;
            println!("compatible");
        }
        "serve" if args.len() == 3 => serve(client, id.clone(), args[2].parse()?).await?,
        _ => bail!("invalid command or arguments"),
    }
    Ok(())
}
