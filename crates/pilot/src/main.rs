#[path = "provider/comparison.rs"]
mod comparison;
mod engineering;
mod github;
mod pilot;
mod runtime;
mod settings;
mod web;
use anyhow::{Context, Result, ensure};
use axum::{
    Router,
    extract::DefaultBodyLimit,
    routing::{get, post},
};
use factorium_domain::catalog::hash;
use factorium_pilot::provider::{Provider, Tariff, catalog::Catalog};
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    comparison: Option<comparison::Policy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    discovery: Option<DiscoveryPolicy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    products: Option<pilot::products::Policy>,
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
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    allow_agent_tests: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    studio_operator: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    engineering: Option<engineering::Scope>,
    cap_micros: i64,
    tariffs: Vec<Tariff>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    model_classes: std::collections::BTreeMap<String, settings::Class>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct DiscoveryPolicy {
    cap_micros: i64,
    live: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    sessions: bool,
}
impl Policy {
    fn validate(&self) -> Result<()> {
        if let Some(c) = &self.comparison {
            c.validate(self)?;
        }
        if let Some(p) = &self.products {
            ensure!(self.discovery.is_some());
            p.validate()?;
            if let Some(id) = &p.work_model {
                ensure!(
                    cfg!(debug_assertions)
                        && p.creator
                        && p.agents
                            .as_ref()
                            .is_some_and(|a| !a.live && a.models.contains_key(id))
                );
            }
            if let Some(qa) = &p.design_evaluator {
                ensure!(
                    cfg!(debug_assertions)
                        && p.creator
                        && p.workspace
                        && segment(qa)
                        && p.engineering_lead.is_some()
                        && p.trial_build_cap_micros == Some(0)
                        && ![
                            Some(&self.operator),
                            Some(&self.admin),
                            Some(&self.reviewer),
                            self.studio_operator.as_ref(),
                            p.engineering_lead.as_ref(),
                            p.build_broker.as_ref(),
                            p.evaluator.as_ref(),
                            p.agents.as_ref().map(|a| &a.worker),
                            p.agents
                                .as_ref()
                                .and_then(|a| a.lab.as_ref())
                                .map(|l| &l.worker),
                            p.agents
                                .as_ref()
                                .and_then(|a| a.lab.as_ref())
                                .map(|l| &l.verifier),
                            p.delivery.as_ref().map(|d| &d.maintainer),
                            p.delivery.as_ref().map(|d| &d.broker)
                        ]
                        .contains(&Some(qa))
                );
            }
            if let Some(c) = &p.creation {
                ensure!(
                    cfg!(debug_assertions)
                        && p.agents
                            .as_ref()
                            .is_some_and(|a| !a.live && c.valid(a.evaluation))
                        && p.workspace
                        && self
                            .discovery
                            .as_ref()
                            .is_some_and(|d| !d.sessions && !d.live)
                );
                DecodingKey::from_rsa_pem(c.review_key.as_bytes())?;
            }
            if let Some(a) = &p.agents {
                ensure!(
                    a.models
                        .keys()
                        .all(|id| self.tariffs.iter().any(|t| t.model == *id))
                );
                if let Some(l) = &a.lab {
                    ensure!(cfg!(debug_assertions) && !a.live && l.worker != l.verifier);
                    for id in [&l.worker, &l.verifier] {
                        ensure!(
                            segment(id)
                                && ![
                                    Some(&a.worker),
                                    Some(&self.operator),
                                    Some(&self.admin),
                                    Some(&self.reviewer),
                                    self.studio_operator.as_ref(),
                                    p.engineering_lead.as_ref(),
                                    p.build_broker.as_ref(),
                                    p.evaluator.as_ref(),
                                    p.delivery.as_ref().map(|d| &d.maintainer),
                                    p.delivery.as_ref().map(|d| &d.broker)
                                ]
                                .contains(&Some(id))
                        );
                    }
                }
                ensure!(p.workspace && segment(&a.worker) && a.live != cfg!(debug_assertions));
                ensure!(
                    [a.run, a.day, a.evaluation]
                        .into_iter()
                        .all(|v| (1..=self.cap_micros).contains(&v))
                );
                ensure!(
                    ![
                        Some(&self.operator),
                        Some(&self.admin),
                        Some(&self.reviewer),
                        self.studio_operator.as_ref(),
                        p.engineering_lead.as_ref(),
                        p.build_broker.as_ref(),
                        p.evaluator.as_ref(),
                        p.delivery.as_ref().map(|d| &d.maintainer),
                        p.delivery.as_ref().map(|d| &d.broker)
                    ]
                    .contains(&Some(&a.worker))
                );
            }
            ensure!(!p.preview || p.evaluator.is_some());
            if let Some(d) = &p.delivery {
                ensure!(
                    p.preview
                        && segment(&d.account)
                        && d.owner_id > 0
                        && d.app_id > 0
                        && d.installation > 0
                        && d.broker != d.maintainer
                        && !(cfg!(debug_assertions) && d.live)
                );
                for actor in [&d.maintainer, &d.broker] {
                    ensure!(
                        !actor.trim().is_empty()
                            && actor.len() <= 256
                            && ![&self.operator, &self.admin, &self.reviewer].contains(&actor)
                            && ![
                                p.evaluator.as_ref(),
                                p.build_broker.as_ref(),
                                p.engineering_lead.as_ref(),
                                self.studio_operator.as_ref()
                            ]
                            .contains(&Some(actor))
                    );
                }
            }
            if let Some(qa) = &p.evaluator {
                ensure!(
                    p.generation
                        && !qa.trim().is_empty()
                        && qa.len() <= 256
                        && ![&self.operator, &self.admin, &self.reviewer].contains(&qa)
                        && Some(qa) != p.build_broker.as_ref()
                        && Some(qa) != p.engineering_lead.as_ref()
                        && Some(qa) != self.studio_operator.as_ref()
                );
            }
            if p.generation {
                let broker = p.build_broker.as_ref().context("build broker identity")?;
                ensure!(
                    p.workspace
                        && p.trial_build_cap_micros == Some(0)
                        && p.engineering_lead.is_some()
                        && !broker.trim().is_empty()
                        && broker.len() <= 256
                        && ![&self.operator, &self.admin, &self.reviewer].contains(&broker)
                        && Some(broker) != p.engineering_lead.as_ref()
                );
            }
            if let Some(lead) = &p.engineering_lead {
                ensure!(
                    !lead.trim().is_empty()
                        && lead.len() <= 256
                        && ![&self.operator, &self.admin, &self.reviewer].contains(&lead)
                );
            }
        }
        if let Some(d) = &self.discovery {
            ensure!((1..=self.cap_micros).contains(&d.cap_micros));
            ensure!(!cfg!(debug_assertions) || !d.live);
            ensure!(cfg!(debug_assertions) || !d.sessions);
        }
        if let Some(scope) = &self.engineering {
            ensure!(self.app_id > 0);
            scope.validate()?;
        }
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
            ((self.allow_agent_tests || self.discovery.is_some()) && self.app_id == 0)
                || [self.app_id, self.installation, self.repository, self.issue]
                    .into_iter()
                    .all(|v| v > 0)
        );
        ensure!(
            (1..=1_000_000_000).contains(&self.cap_micros)
                && (1..=32).contains(&self.tariffs.len())
        );
        ensure!(
            self.model_classes
                .keys()
                .all(|k| self.tariffs.iter().any(|t| t.model == *k))
        );
        Catalog::direct(&self.tenant, &self.project, &self.tariffs)?;
        for t in &self.tariffs {
            ensure!(t.maximum()? <= self.cap_micros);
        }
        Ok(())
    }
}
struct App {
    db: PgPool,
    policy: Policy,
    catalog: Catalog,
    pin: String,
    identity: DecodingKey,
    github: Option<Github>,
    runtime: runtime::Runtime,
    vault: settings::Vault,
    enrollment: Option<pilot::connections::Enrollment>,
    reads: tokio::sync::Semaphore,
    discovery_work: tokio::sync::Notify,
}
async fn migrate(
    db: PgPool,
    p: &Policy,
    pin: &str,
    dir: &std::path::Path,
    restore: bool,
) -> Result<()> {
    let mut tx = db.begin().await?;
    sqlx::raw_sql(include_str!("../schema.sql"))
        .execute(&mut *tx)
        .await?;
    if restore {
        ensure!(
            sqlx::query_scalar::<_, bool>(
                "SELECT policy=$1 AND direct_catalog IS NOT NULL FROM pilot_control FOR UPDATE"
            )
            .bind(pin)
            .fetch_one(&mut *tx)
            .await?
        );
        ensure!(
            !sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM pilot_jobs WHERE state IN ('sending','uncertain'))"
            )
            .fetch_one(&mut *tx)
            .await?,
            "unresolved charges"
        );
    }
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
    pilot::connections::revoke_departed(&mut tx, p, restore).await?;
    settings::migrate_direct(&mut tx, p, dir, restore).await?;
    tx.commit().await?;
    Ok(())
}
async fn start() -> Result<()> {
    // A separate command has no access to pilot sessions, keys or routes.
    if let Some(command) = env::args().nth(1)
        && matches!(
            command.as_str(),
            "module-rehearsal"
                | "module-evaluate"
                | "trial-readiness"
                | "trial-review"
                | "trial-dispatch"
        )
    {
        return pilot::products::experiment::run(&command).await;
    }
    ensure!(
        env::var_os("PILOT_EVALUATION").is_none(),
        "unsupported evaluation mode"
    );
    #[cfg(debug_assertions)]
    if env::args().nth(1).as_deref() == Some("starter-probe") {
        let worker = env::current_exe()?.with_file_name("factorium-experiment");
        let port = env::var("FACTORIUM_TEMPORAL_PORT")?.parse::<u16>()?;
        let result = std::process::Command::new(worker)
            .env_clear()
            .env("FACTORIUM_TEMPORAL_PORT", port.to_string())
            .args(["smoke", &format!("probe-{}", std::process::id())])
            .status()?;
        ensure!(result.success());
        return Ok(());
    }
    let dir = PathBuf::from(env::var("PILOT_DIR")?);
    let is_migration = match env::args().nth(1).as_deref() {
        Some("serve") => false,
        Some("migrate" | "restore-direct") => true,
        _ => anyhow::bail!("invalid mode"),
    };
    let raw = fs::read(dir.join("policy.json"))?;
    let policy: Policy = serde_json::from_slice(&raw)?;
    policy.validate()?;
    let public = fs::read(dir.join("identity.pub"))?;
    let identity = DecodingKey::from_rsa_pem(&public)?;
    if let Some(c) = policy.products.as_ref().and_then(|p| p.creation.as_ref()) {
        ensure!(
            c.review_key.split_whitespace().collect::<String>()
                != std::str::from_utf8(&public)?
                    .split_whitespace()
                    .collect::<String>()
        );
    }
    let approval = hash([raw, public.clone()].concat());
    let pin = hash([serde_json::to_vec(&policy)?, public].concat());
    let runtime = runtime::Runtime::open(&dir, is_migration, &approval)?;
    let opts = runtime.postgres(&dir, is_migration)?;
    let db = PgPoolOptions::new()
        .max_connections(8)
        .connect_with(opts)
        .await?;
    if is_migration {
        return migrate(
            db,
            &policy,
            &pin,
            &dir,
            env::args().nth(1).as_deref() == Some("restore-direct"),
        )
        .await;
    }
    let github = if policy.app_id == 0 {
        None
    } else {
        Some(Github {
            origin: runtime.github(),
            key: EncodingKey::from_rsa_pem(&fs::read(dir.join("github.pem"))?)?,
        })
    };
    let vault = settings::Vault::load(&dir, &policy)?;
    let bind = runtime.bind()?;
    let app = Arc::new(App {
        db,
        enrollment: pilot::connections::Enrollment::load(&dir, &policy)?,
        catalog: Catalog::direct(&policy.tenant, &policy.project, &policy.tariffs)?,
        policy,
        pin,
        identity,
        github,
        runtime,
        vault,
        reads: tokio::sync::Semaphore::new(6),
        discovery_work: tokio::sync::Notify::new(),
    });
    tokio::spawn(pilot::discovery::worker(app.clone()));
    let router = Router::new()
        .route("/v1/discoveries", post(pilot::discovery::handle))
        .merge(web::routes())
        .merge(pilot::connections::routes())
        .route("/healthz", get(|| async { "ok" }))
        .route("/readyz", get(runtime::ready))
        .route("/pilot", post(pilot::handle))
        .layer(DefaultBodyLimit::max(16384))
        .merge(pilot::products::routes().layer(DefaultBodyLimit::max(65536)))
        .with_state(app);
    let listener = tokio::net::TcpListener::bind(bind).await?;
    axum::serve(listener, web::secure(router))
        .with_graceful_shutdown(shutdown())
        .await?;
    Ok(())
}
async fn shutdown() {
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("signal handler");
        tokio::select! {_ = term.recv()=>{}, _=tokio::signal::ctrl_c()=>{}}
    }
    #[cfg(not(unix))]
    let _ = tokio::signal::ctrl_c().await;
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
