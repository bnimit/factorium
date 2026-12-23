pub mod broker;
mod context;
pub mod discovery;
mod factory;
pub mod ideas;
pub mod provider;
mod runner;
pub use runner::{evaluator, test_skill, verify};
pub mod state;
pub mod workflow;

use anyhow::Result;
use std::env;
use temporalio_client::{Client, ClientOptions, Connection, ConnectionOptions};

pub const QUEUE: &str = "factorium-ac3-v1";

pub async fn client() -> Result<Client> {
    let port: u16 = env::var("FACTORIUM_TEMPORAL_PORT")
        .unwrap_or_else(|_| "7233".into())
        .parse()?;
    let endpoint: url::Url = format!("http://127.0.0.1:{port}").parse()?;
    let connection = Connection::connect(ConnectionOptions::new(endpoint).build()).await?;
    Ok(Client::new(
        connection,
        ClientOptions::new("default").build(),
    )?)
}
