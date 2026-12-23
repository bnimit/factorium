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
        let mut tx = db.begin().await?;
        let mut binding: Value = sqlx::query_scalar("SELECT reserve_call($1,$2,$3,$4)")
            .bind(run)
            .bind(op)
            .bind(role)
            .bind(tool)
            .fetch_one(&mut *tx)
            .await?;
        if let Some(reason) = binding["error"].as_str() {
            anyhow::bail!("fixture broker denied: {reason}")
        }
        ensure!(
            catalog::hash(binding["compiled"].as_str().context("missing prompt")?)
                == binding["digest"],
            "changed instruction"
        );
        let mut data: Value = sqlx::query_scalar("SELECT context_sources($1,$2)")
            .bind(run)
            .bind(op)
            .fetch_one(&mut *tx)
            .await?;
        if role == "automation" {
            let skill: Value = sqlx::query_scalar("SELECT skill_binding($1,$2)")
                .bind(run)
                .bind(op)
                .fetch_one(&mut *tx)
                .await?;
            if !skill["pin"].is_null() {
                crate::runner::authorize_skill(&skill)?;
                data["skill"] = skill["pin"].clone();
            }
        }
        let graph = catalog::GRAPH["steps"].as_array().unwrap();
        let after = &graph
            .iter()
            .find(|s| s["agent"] == role)
            .context("unplanned role")?["after"];
        let refs = data["refs"].as_object_mut().context("missing sources")?;
        let dependencies = match role {
            "design" => json!(["product"]),
            "backend" | "frontend" => json!(["qa"]),
            "intake" => json!([]),
            _ => after.clone(),
        };
        refs.retain(|id, _| dependencies.as_array().unwrap().contains(&json!(id)));
        ensure!(
            refs.len() == dependencies.as_array().unwrap().len(),
            "unsettled prerequisite"
        );
        let manifest = if run.starts_with("factory-") {
            let (manifest, output) = crate::factory::compile(role, &binding, &data)?;
            binding["factory"] = output;
            manifest
        } else {
            crate::context::assemble(role, &binding, &data)?
        };
        let saved: bool = sqlx::query_scalar("SELECT pin_context($1,$2,$3)")
            .bind(run)
            .bind(op)
            .bind(&manifest)
            .fetch_one(&mut *tx)
            .await?;
        ensure!(saved, "context conflict");
        tx.commit().await?;
        Ok(Self {
            db,
            run: run.into(),
            op: op.into(),
            role: role.into(),
            binding,
        })
    }
    pub async fn deliver(mut self, digest: &str) -> Result<Value> {
        let output = self.binding["factory"].take();
        ensure!(
            self.run.starts_with("factory-")
                && output["role"] == self.role
                && output["source"] == digest
                && output["summary"].is_string()
                && output["payload"].is_object(),
            "invalid planning output"
        );
        let ok: bool = sqlx::query_scalar("SELECT settle_call($1,$2,500000,$3)")
            .bind(&self.run)
            .bind(&self.op)
            .bind(catalog::hash(output.to_string()))
            .fetch_one(&mut self.db)
            .await?;
        ensure!(ok, "conflicting delivery");
        Ok(output)
    }
    pub async fn settle(mut self, result: &Value) -> Result<()> {
        match self.role.as_str() {
            "backend" | "frontend" => {
                let patch: crate::state::Patch = serde_json::from_value(result.clone())?;
                ensure!(patch.verified_for(&self.role), "wrong artifact");
            }
            "automation" => ensure!(
                result["tests"] == crate::evaluator()
                    && result["verifier"] == "automation"
                    && result["verdict"] == "pass"
                    && result["criterion"] == "AC3",
                "untrusted verifier"
            ),
            _ => ensure!(
                result["contract"] == catalog::role(&self.role)?["output"]
                    && result["evidence_refs"]
                        .as_array()
                        .is_some_and(|v| !v.is_empty()),
                "missing evidence"
            ),
        }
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
