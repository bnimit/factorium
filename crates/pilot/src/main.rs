mod github;
mod pilot;
use anyhow::{Context, Result, ensure};
use axum::{Router, extract::DefaultBodyLimit, routing::post};
use factorium_domain::catalog::hash;
use factorium_pilot::provider::{Provider, Tariff};
use github::Github;
use jsonwebtoken::{DecodingKey, EncodingKey};
use serde::{Deserialize, Serialize};
use sqlx::{
    PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use std::{
    env, fs,
    path::PathBuf,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}
fn segment(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with('.')
        && s.len() <= 100
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    tenant: String,
    project: String,
    owner: String,
    on_call: String,
    region: String,
    issuer: String,
    audience: String,
    operator: String,
    reviewer: String,
    admin: String,
    app_id: u64,
    installation: u64,
    repository: u64,
    name: String,
    issue: u64,
    share_body: bool,
    cap_micros: i64,
    tariffs: Vec<Tariff>,
}
impl Policy {
    fn validate(&self) -> Result<()> {
        let (owner, repo) = self.name.split_once('/').context("repository")?;
        ensure!(segment(owner) && segment(repo) && self.issuer.starts_with("https://"));
        ensure!(
            [
                &self.tenant,
                &self.project,
                &self.owner,
                &self.on_call,
                &self.region,
                &self.audience,
                &self.operator,
                &self.reviewer,
                &self.admin
            ]
            .iter()
            .all(|s| !s.trim().is_empty() && s.len() <= 256)
        );
        ensure!(
            self.operator != self.reviewer
                && self.admin != self.operator
                && self.admin != self.reviewer
        );
        ensure!(
            [self.app_id, self.installation, self.repository, self.issue]
                .into_iter()
                .all(|v| v > 0)
        );
        ensure!(
            (1..=1_000_000_000).contains(&self.cap_micros) && (1..=2).contains(&self.tariffs.len())
        );
        for (i, t) in self.tariffs.iter().enumerate() {
            ensure!(
                t.maximum()? <= self.cap_micros
                    && !self.tariffs[..i]
                        .iter()
                        .any(|other| other.provider == t.provider)
            );
        }
        Ok(())
    }
}
struct App {
    db: PgPool,
    policy: Policy,
    pin: String,
    identity: DecodingKey,
    github: Github,
    providers: Vec<Provider>,
}
async fn migrate(db: PgPool, p: &Policy, pin: &str) -> Result<()> {
    let mut tx = db.begin().await?;
    sqlx::raw_sql(include_str!("../schema.sql"))
        .execute(&mut *tx)
        .await?;
    let changed = sqlx::query(
        "INSERT INTO pilot_control(tenant,project,policy) VALUES($1,$2,$3)
 ON CONFLICT(singleton) DO UPDATE SET policy=$3,generation=pilot_control.generation+1
 WHERE pilot_control.tenant=$1 AND pilot_control.project=$2 AND pilot_control.policy<>$3",
    )
    .bind(&p.tenant)
    .bind(&p.project)
    .bind(pin)
    .execute(&mut *tx)
    .await?;
    if changed.rows_affected() == 1 {
        sqlx::query(
            "INSERT INTO pilot_audit(actor,event,subject) VALUES(current_user,'policy',$1)",
        )
        .bind(pin)
        .execute(&mut *tx)
        .await?;
    } else {
        ensure!(
            sqlx::query_scalar::<_, String>("SELECT policy FROM pilot_control")
                .fetch_one(&mut *tx)
                .await?
                == pin
        )
    }
    tx.commit().await?;
    Ok(())
}
async fn start() -> Result<()> {
    let dir = PathBuf::from(env::var("PILOT_DIR")?);
    let is_migration = match env::args().nth(1).as_deref() {
        Some("serve") => false,
        Some("migrate") => true,
        _ => anyhow::bail!("invalid mode"),
    };
    let policy: Policy = serde_json::from_slice(&fs::read(dir.join("policy.json"))?)?;
    policy.validate()?;
    let public = fs::read(dir.join("identity.pub"))?;
    let identity = DecodingKey::from_rsa_pem(&public)?;
    let pin = hash([serde_json::to_vec(&policy)?, public].concat());
    let test = env::var("PILOT_TEST_PORT")?.parse::<u16>()?;
    ensure!(cfg!(debug_assertions) && test > 0);
    let opts = PgConnectOptions::new()
        .socket(&dir)
        .database("postgres")
        .username(if is_migration {
            "postgres"
        } else {
            "pilot_api"
        });
    let db = PgPoolOptions::new()
        .max_connections(8)
        .connect_with(opts)
        .await?;
    if is_migration {
        return migrate(db, &policy, &pin).await;
    }
    let github = Github {
        origin: format!("http://127.0.0.1:{test}"),
        key: EncodingKey::from_rsa_pem(&fs::read(dir.join("github.pem"))?)?,
    };
    let mut providers = Vec::new();
    for tariff in &policy.tariffs {
        #[cfg(debug_assertions)]
        providers.push(Provider::loopback(tariff.clone(), test)?);
        #[cfg(not(debug_assertions))]
        providers.push(Provider::new(tariff.clone(), "")?);
    }
    let app = Arc::new(App {
        db,
        policy,
        pin,
        identity,
        github,
        providers,
    });
    let router = Router::new()
        .route("/pilot", post(pilot::handle))
        .layer(DefaultBodyLimit::max(2048))
        .with_state(app);
    let listener =
        tokio::net::TcpListener::bind(("127.0.0.1", env::var("PILOT_PORT")?.parse::<u16>()?))
            .await?;
    axum::serve(listener, router).await?;
    Ok(())
}
#[tokio::main]
async fn main() {
    if let Err(_error) = start().await {
        #[cfg(debug_assertions)]
        eprintln!("{_error}");
        eprintln!("Pilot unavailable. Check mode, policy, keys and database.");
        std::process::exit(1)
    }
}
