use crate::state::{Patch, Receipt};
use anyhow::{Result, ensure};
use rusqlite::Connection;
use std::path::PathBuf;
use std::sync::Arc;
use temporalio_macros::activities;
use temporalio_sdk::activities::{ActivityContext, ActivityError};

static JOBS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

pub struct FakeProvider {
    pub path: PathBuf,
    pub crash: Option<String>,
}

impl FakeProvider {
    pub fn open(path: PathBuf, crash: Option<String>) -> Result<Self> {
        Connection::open(&path)?.execute_batch(
            "CREATE TABLE IF NOT EXISTS effects (
            run TEXT NOT NULL, operation TEXT NOT NULL, payload TEXT NOT NULL,
            PRIMARY KEY (run,operation));",
        )?;
        Ok(Self { path, crash })
    }
    // Hard process exits model loss before commit and loss of the reply after commit.
    fn boundary(&self, where_: &str, operation: &str) {
        if self.crash.as_deref() == Some(&format!("{where_}-{operation}")) {
            std::process::exit(70);
        }
    }
    fn persist(&self, run: &str, operation: &str, payload: &str) -> Result<()> {
        let db = Connection::open(&self.path)?;
        self.boundary("before", operation);
        db.execute(
            "INSERT INTO effects VALUES (?1,?2,?3) ON CONFLICT(run,operation) DO NOTHING",
            [run, operation, payload],
        )?;
        self.boundary("after", operation);
        let previous: String = db.query_row(
            "SELECT payload FROM effects WHERE run=?1 AND operation=?2",
            [run, operation],
            |row| row.get(0),
        )?;
        ensure!(
            previous == payload,
            "fixture effect key reused with a different payload"
        );
        Ok(())
    }
}

#[activities]
impl FakeProvider {
    #[activity]
    pub async fn idea_research(
        self: Arc<Self>,
        _ctx: ActivityContext,
        input: (String, String, bool),
    ) -> Result<serde_json::Value, ActivityError> {
        Ok(crate::ideas::report(&input.0, &input.1, input.2))
    }
    #[activity]
    pub async fn factory_report(
        self: Arc<Self>,
        _ctx: ActivityContext,
        input: (String, String, String),
    ) -> Result<serde_json::Value, ActivityError> {
        let (run, role, digest) = input;
        let tool = match role.as_str() {
            "intake" => "issue.read",
            "feasibility" => "repo.read",
            "backend" | "frontend" => "sandbox.patch",
            "automation" => "sandbox.test",
            _ => "evidence.read",
        };
        let permit = crate::broker::Permit::reserve(&run, &role, tool, &role).await?;
        Ok(permit.deliver(&digest).await?)
    }

    #[activity]
    pub async fn discover(
        self: Arc<Self>,
        _ctx: ActivityContext,
        input: crate::discovery::Input,
    ) -> Result<serde_json::Value, ActivityError> {
        Ok(crate::discovery::produce(input).await?)
    }

    #[activity]
    pub async fn report(
        self: Arc<Self>,
        _ctx: ActivityContext,
        input: (String, String),
    ) -> Result<serde_json::Value, ActivityError> {
        let (run, role) = input;
        let permit = crate::broker::Permit::reserve(&run, &role, "evidence.read", &role).await?;
        let mut report = permit.report("issue:1")?;
        report["role"] = serde_json::json!(role);
        permit.settle(&report).await?;
        Ok(report)
    }

    #[activity]
    pub async fn patch(
        self: Arc<Self>,
        _ctx: ActivityContext,
        input: (String, String, String),
    ) -> Result<Patch, ActivityError> {
        let (run, role, scenario) = input;
        if role == "backend" && scenario == "timeout" {
            // Longer than the total schedule-to-close deadline. No effect on timeout.
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            return Err(anyhow::anyhow!("fixture timed out").into());
        }
        let _slot = JOBS.acquire().await.map_err(anyhow::Error::from)?;
        let managed = if run.starts_with("managed-") {
            Some(crate::broker::Permit::reserve(&run, &role, "sandbox.patch", &role).await?)
        } else {
            None
        };
        let (path, check) = match role.as_str() {
            "backend" => ("fixture/import.rs", "retry persists one layer"),
            "frontend" => ("fixture/retry.tsx", "retry control restores keyboard focus"),
            _ => return Err(anyhow::anyhow!("unsupported assignment").into()),
        };
        let patch = Patch {
            source: None,
            file: path.into(),
            check: (!(scenario == "missing" && role == "frontend")).then(|| check.into()),
            role,
        };
        let mut patch = if let Some(permit) = &managed {
            let output = permit.report("issue:1")?;
            let mut payload = output["payload"].clone();
            payload["role"] = serde_json::json!(patch.role);
            serde_json::from_value(payload).map_err(anyhow::Error::from)?
        } else {
            patch
        };
        if scenario.starts_with("candidate/") {
            let label = run.clone();
            let role = patch.role.clone();
            patch.source = Some(
                tokio::task::spawn_blocking(move || crate::runner::build(&label, &role)).await??,
            );
        }
        if let Some(permit) = managed {
            permit.settle(&serde_json::json!(patch)).await?;
        }
        let stored = patch.clone();
        tokio::task::spawn_blocking(move || {
            self.persist(&run, &stored.role, &serde_json::to_string(&stored)?)
        })
        .await??;
        Ok(patch)
    }

    #[activity]
    pub async fn verify(
        self: Arc<Self>,
        _ctx: ActivityContext,
        input: (String, Vec<Patch>),
    ) -> Result<serde_json::Value, ActivityError> {
        let _slot = JOBS.acquire().await.map_err(anyhow::Error::from)?;
        let (run, patches) = input;
        let permit =
            crate::broker::Permit::reserve(&run, "automation", "sandbox.test", "verify").await?;
        let manifest =
            tokio::task::spawn_blocking(move || crate::runner::verify(&run, &patches)).await??;
        permit.settle(&manifest).await?;
        Ok(manifest)
    }

    #[activity]
    pub async fn record(
        self: Arc<Self>,
        _ctx: ActivityContext,
        input: (String, String),
    ) -> Result<Receipt, ActivityError> {
        let (run, subject) = input;
        // Managed workflow IDs require a database authorization at the
        // effect boundary even if the worker was started via the F02 CLI.
        if run.starts_with("managed-") {
            claim_receipt(&run, &subject).await?;
        }
        let receipt = Receipt {
            id: format!("fixture-{run}"),
            subject,
        };
        let stored = receipt.clone();
        tokio::task::spawn_blocking(move || {
            self.persist(&run, "receipt", &serde_json::to_string(&stored)?)
        })
        .await??;
        Ok(receipt)
    }
}

async fn claim_receipt(run: &str, subject: &str) -> Result<()> {
    use sqlx::{Connection as _, PgConnection, postgres::PgConnectOptions};
    let opts = PgConnectOptions::new()
        .socket(std::env::var("FACTORIUM_SOCKET")?)
        .port(5432)
        .username("factorium_recorder")
        .database("postgres");
    let mut db = PgConnection::connect_with(&opts).await?;
    let allowed: bool = sqlx::query_scalar("SELECT claim_receipt($1,$2)")
        .bind(run)
        .bind(subject)
        .fetch_one(&mut db)
        .await?;
    ensure!(allowed, "no current fixture grant");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restart_reconciles_exact_effect_and_rejects_a_changed_payload() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("effects.db");
        let db = FakeProvider::open(file.clone(), None).unwrap();
        db.persist("a", "receipt", "version1").unwrap();
        drop(db);
        let db = FakeProvider::open(file.clone(), None).unwrap();
        db.persist("a", "receipt", "version1").unwrap();
        assert!(db.persist("a", "receipt", "version2").is_err());
        let saved: String = Connection::open(file)
            .unwrap()
            .query_row("SELECT payload FROM effects", [], |row| row.get(0))
            .unwrap();
        assert_eq!(saved, "version1");
    }
}
