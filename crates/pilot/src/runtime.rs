use crate::{App, PgConnectOptions, Provider, Tariff};
use anyhow::Result;
use axum::{extract::State, http::StatusCode};
use std::{env, path::Path, sync::Arc};

pub async fn ready(State(app): State<Arc<App>>) -> StatusCode {
    const CHECK: &str =
        "SELECT EXISTS(SELECT 1 FROM pilot_control WHERE policy=$1 AND direct_catalog=$2)
      AND to_regclass('pilot_jobs') IS NOT NULL AND to_regclass('pilot_audit') IS NOT NULL
      AND to_regclass('pilot_discovery') IS NOT NULL
      AND has_column_privilege('pilot_jobs','kind','INSERT')
      AND has_column_privilege('pilot_audit','actor','INSERT')
      AND has_column_privilege('pilot_audit','event','INSERT')
      AND has_column_privilege('pilot_audit','subject','INSERT')";
    match sqlx::query_scalar::<_, bool>(CHECK)
        .bind(&app.pin)
        .bind(sqlx::types::Json(&app.catalog))
        .fetch_one(&app.db)
        .await
    {
        Ok(true) => StatusCode::OK,
        _ => StatusCode::SERVICE_UNAVAILABLE,
    }
}

pub struct Runtime {
    #[cfg(debug_assertions)]
    port: u16,
}

#[cfg(debug_assertions)]
impl Runtime {
    pub fn open(_: &Path, _: bool, _: &str) -> Result<Self> {
        let port = env::var("PILOT_TEST_PORT")?.parse()?;
        anyhow::ensure!(port > 0);
        Ok(Self { port })
    }
    pub fn postgres(&self, dir: &Path, migration: bool) -> Result<PgConnectOptions> {
        Ok(PgConnectOptions::new()
            .socket(dir)
            .database("postgres")
            .username(if migration { "postgres" } else { "pilot_api" }))
    }
    pub fn github(&self) -> String {
        self.fixture_origin()
    }
    pub fn router_origin(&self) -> String {
        self.fixture_origin()
    }
    pub fn fixture_origin(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }
    pub fn provider(&self, key: &str, tariff: Tariff) -> Result<Provider> {
        Provider::loopback_with_key(tariff, self.port, key)
    }
    pub fn bind(&self) -> Result<(&'static str, u16)> {
        Ok(("127.0.0.1", env::var("PILOT_PORT")?.parse()?))
    }
}

#[cfg(not(debug_assertions))]
impl Runtime {
    pub fn open(dir: &Path, migration: bool, approval: &str) -> Result<Self> {
        anyhow::ensure!(
            env::var_os("PILOT_TEST_PORT").is_none()
                && env::var("PILOT_MODE")? == if migration { "migrate" } else { "serve" }
        );
        anyhow::ensure!(std::fs::read_to_string(dir.join("approval.sha256"))?.trim() == approval);
        Ok(Self {})
    }
    pub fn postgres(&self, dir: &Path, migration: bool) -> Result<PgConnectOptions> {
        let host = env::var("PILOT_DB_HOST")?;
        anyhow::ensure!(
            host.contains('.')
                && host
                    .split('.')
                    .all(|s| !s.is_empty()
                        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
        );
        let password = std::fs::read_to_string(dir.join("db.password"))?;
        anyhow::ensure!(!password.trim().is_empty());
        Ok(PgConnectOptions::new()
            .host(&host)
            .port(5432)
            .database("factorium")
            .username(if migration {
                "pilot_owner"
            } else {
                "pilot_api"
            })
            .password(password.trim_end())
            .ssl_mode(sqlx::postgres::PgSslMode::VerifyFull)
            .ssl_root_cert(dir.join("db.crt")))
    }
    pub fn router_origin(&self) -> String {
        "https://openrouter.ai".into()
    }
    pub fn github(&self) -> String {
        "https://api.github.com".into()
    }
    pub fn provider(&self, key: &str, tariff: Tariff) -> Result<Provider> {
        Provider::new(tariff, key)
    }
    pub fn bind(&self) -> Result<(&'static str, u16)> {
        Ok(("0.0.0.0", 8080))
    }
}
