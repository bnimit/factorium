//! Fixed-price, fixture-only adapter. No arbitrary command or network capability.
use anyhow::{Context, Result, ensure};
use factorium_domain::catalog;
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection, postgres::PgConnectOptions};

pub async fn connection() -> Result<PgConnection> {
    let opts = PgConnectOptions::new()
        .socket(std::env::var("FACTORIUM_SOCKET")?)
        .port(5432)
        .username("factorium_broker")
        .database("postgres");
    Ok(PgConnection::connect_with(&opts).await?)
}

pub struct Permit {
    db: PgConnection,
    run: String,
    op: String,
    role: String,
    binding: Value,
}
impl Permit {
    pub async fn reserve(run: &str, role: &str, tool: &str, op: &str) -> Result<Self> {
        let mut db = connection().await?;
        let binding: Value = sqlx::query_scalar("SELECT reserve_call($1,$2,$3,$4)")
            .bind(run)
            .bind(op)
            .bind(role)
            .bind(tool)
            .fetch_one(&mut db)
            .await?;
        if let Some(reason) = binding["error"].as_str() {
            anyhow::bail!("fixture broker denied: {reason}")
        }
        ensure!(
            catalog::hash(binding["compiled"].as_str().context("missing prompt")?)
                == binding["digest"],
            "changed instruction"
        );
        Ok(Self {
            db,
            run: run.into(),
            op: op.into(),
            role: role.into(),
            binding,
        })
    }
    pub async fn settle(mut self, result: &Value) -> Result<()> {
        let proof = if self.role == "automation" {
            catalog::hash(result["patch"].as_str().context("no tested patch")?)
        } else {
            catalog::hash(
                json!([
                    self.run,
                    self.op,
                    self.binding["digest"],
                    self.binding["profile"],
                    result
                ])
                .to_string(),
            )
        };
        let ok: bool = sqlx::query_scalar("SELECT settle_call($1,$2,$3,$4)")
            .bind(&self.run)
            .bind(&self.op)
            .bind(300000i64)
            .bind(proof)
            .fetch_one(&mut self.db)
            .await?;
        ensure!(ok, "receipt conflict");
        Ok(())
    }
    pub fn report(&self, source: &str) -> Result<Value> {
        let response = catalog::report(&self.role, source)?;
        ensure!(
            response.to_string().len() <= 256 * 1024,
            "oversize response"
        );
        catalog::validate(&self.role, &response, &[source])?;
        Ok(response)
    }
}
