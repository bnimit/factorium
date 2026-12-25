// The simulation never handles live credentials or forwards its session.
async fn products(axum::extract::RawQuery(query): axum::extract::RawQuery) -> impl IntoResponse {
    let mut response = pilot_link("FACTORIUM_PRODUCTS_ORIGIN", "/products");
    if query.as_deref() == Some("create")
        && let Some(location) = response.headers_mut().get_mut("location")
        && let Ok(url) = location.to_str()
        && let Ok(dest) = format!("{url}?create").parse()
    {
        *location = dest;
    }
    response
}
async fn pilot_settings() -> impl IntoResponse {
    pilot_link("FACTORIUM_PILOT_ORIGIN", "/settings")
}
async fn engineering() -> impl IntoResponse {
    pilot_link("FACTORIUM_ENGINEERING_ORIGIN", "/")
}
fn pilot_link(key: &str, path: &str) -> axum::response::Response {
    let url = env::var(key)
        .ok()
        .and_then(|v| reqwest::Url::parse(&v).ok());
    if let Some(mut u) = url.filter(|u| {
        u.host_str().is_some()
            && u.username().is_empty()
            && u.password().is_none()
            && u.path() == "/"
            && u.query().is_none()
            && u.fragment().is_none()
            && (u.scheme() == "https"
                || (cfg!(debug_assertions)
                    && u.scheme() == "http"
                    && u.host_str() == Some("127.0.0.1")))
    }) {
        u.set_path(path);
        return axum::response::Redirect::temporary(u.as_str()).into_response();
    }
    if path == "/products" {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            "Product workspace requires a configured pilot origin.",
        )
            .into_response();
    }
    if path == "/" {
        return (StatusCode::SERVICE_UNAVAILABLE,"Engineering requires an approved gateway or the disposable --demo --factory --engineering launcher.").into_response();
    }
    (StatusCode::SERVICE_UNAVAILABLE,"AI settings require the pilot service. Set FACTORIUM_PILOT_ORIGIN to its HTTPS origin or run the local demo with the debug pilot installed.").into_response()
}
mod accounts;
mod archive;
mod auth;
mod cases;
mod control;
mod documents;
mod factory;
mod github;
mod ideas;
mod improvements;
mod intake;
mod lessons;
mod policy;
mod registry;
mod runs;
mod skills;
mod trials;
use auth::{access, csrf};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{
    PgPool, Postgres, Transaction,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use std::env;

type Tx = Transaction<'static, Postgres>;
type Api<T> = Result<T, Error>;
enum Error {
    NotFound,
    Unauthorized,
    Forbidden,
    Invalid,
    Conflict,
    Throttled,
    Upstream,
    Internal,
}
impl From<sqlx::Error> for Error {
    fn from(err: sqlx::Error) -> Self {
        eprintln!(
            "database operation failed, SQLSTATE {:?}",
            err.as_database_error().and_then(|e| e.code())
        );
        Self::Internal
    }
}
impl IntoResponse for Error {
    fn into_response(self) -> axum::response::Response {
        let status = match self {
            Error::NotFound => StatusCode::NOT_FOUND,
            Error::Unauthorized => StatusCode::UNAUTHORIZED,
            Error::Forbidden => StatusCode::FORBIDDEN,
            Error::Invalid => StatusCode::UNPROCESSABLE_ENTITY,
            Error::Throttled => StatusCode::TOO_MANY_REQUESTS,
            Error::Conflict => StatusCode::CONFLICT,
            Error::Upstream => StatusCode::BAD_GATEWAY,
            Error::Internal => StatusCode::INTERNAL_SERVER_ERROR,
        };
        (status, Json(json!({"error":status.canonical_reason()}))).into_response()
    }
}
#[derive(Clone)]
struct App {
    db: PgPool,
    github: Option<github::Connector>,
    issuer: String,
    webhook: String,
}

async fn project(
    State(app): State<App>,
    Path(project): Path<String>,
    headers: HeaderMap,
) -> Api<Json<Value>> {
    let mut a = access(&app, &headers, &project, &[]).await?;
    let (version, open): (i64, bool) = sqlx::query_as("SELECT version,open FROM projects")
        .fetch_one(&mut *a.tx)
        .await?;
    Ok(Json(
        json!({"version":version,"open":open,"actor":a.actor,"role":a.role,"simulation":true}),
    ))
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    expected: i64,
    key: String,
    reason: String,
    open: bool,
}

async fn change(
    State(app): State<App>,
    Path(project): Path<String>,
    headers: HeaderMap,
    Json(body): Json<Change>,
) -> Api<Json<Value>> {
    csrf(&headers)?;
    let mut a = access(&app, &headers, &project, &["operator", "admin"]).await?;
    if body.reason.trim().is_empty() || body.reason.len() > 512 {
        return Err(Error::Invalid);
    }
    let request = json!({"change":body});
    if let Some(result) = a.previous(&body.key, &request).await? {
        return Ok(Json(result));
    }
    let version: i64 = sqlx::query_scalar(
        "UPDATE projects SET open=$1,version=version+1 WHERE version=$2 RETURNING version",
    )
    .bind(body.open)
    .bind(body.expected)
    .fetch_optional(&mut *a.tx)
    .await?
    .ok_or(Error::Conflict)?;
    // A review displayed before a stop cannot authorize a later reopening.
    sqlx::query("UPDATE runs SET version=version+1 WHERE snapshot->>'phase'='waiting'")
        .execute(&mut *a.tx)
        .await?;
    let result = json!({"version":version,"open":body.open});
    a.audit(
        "admission.changed",
        json!({"change":body,"version":version}),
    )
    .await?;
    a.emit("admission.changed", result.clone()).await?;
    a.finish(&body.key, request, result).await
}

fn secret(name: &str) -> anyhow::Result<String> {
    let value = env::var(name)?;
    anyhow::ensure!(value.len() >= 32, "missing or short local key");
    Ok(value)
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mode = env::args().nth(1).unwrap_or_default();
    let role = match mode.as_str() {
        "serve" => "factorium_app",
        "migrate" => "postgres",
        "forward" | "forward-loop" => "factorium_forwarder",
        "emergency-stop" => "factorium_stop",
        _ => anyhow::bail!("usage: factorium migrate|serve|forward|forward-loop|emergency-stop"),
    };
    let socket = env::var("FACTORIUM_SOCKET")?;
    anyhow::ensure!(
        std::path::Path::new(&socket).is_absolute(),
        "local socket required"
    );
    let opts = PgConnectOptions::new()
        .socket(socket)
        .port(5432)
        .username(role)
        .database("postgres");
    let db = PgPoolOptions::new().connect_with(opts.clone()).await?;
    if mode == "emergency-stop" {
        sqlx::query("SELECT stop_project()").execute(&db).await?;
        return Ok(());
    }
    if mode.starts_with("forward") {
        return archive::run(db, opts, mode == "forward-loop").await;
    }
    if mode == "migrate" {
        sqlx::migrate!("../../migrations").run(&db).await?;
        sqlx::raw_sql(include_str!("../../../config/local-seed.sql"))
            .execute(&db)
            .await?;
        registry::seed(&db).await?;
        archive::init(&db, opts).await?;
        return Ok(());
    }
    let app = App {
        db,
        github: github::Connector::load()?,
        webhook: secret("FACTORIUM_WEBHOOK_KEY")?,
        issuer: secret("FACTORIUM_ISSUER_KEY")?,
    };
    let cleanup = app.db.clone();
    tokio::spawn(async move {
        loop {
            if sqlx::query("SELECT purge_expired_discoveries()")
                .execute(&cleanup)
                .await
                .is_err()
            {
                eprintln!("Discovery expiry cleanup failed");
            }
            tokio::time::sleep(std::time::Duration::from_secs(3600)).await;
        }
    });
    if ideas::enabled() {
        tokio::spawn(ideas::relay(app.db.clone()));
    }
    tokio::spawn(runs::relay(app.db.clone()));
    let router = Router::new()
        .route("/products", get(products))
        .route("/engineering", get(engineering))
        .route("/settings", get(pilot_settings))
        .route(
            "/",
            get(|| async {
                axum::response::Html(include_str!("../../../apps/console/index.html"))
            }),
        )
        .route(
            "/dist/index.js",
            get(|| async { asset("apps/console/dist/index.js", "text/javascript") }),
        )
        .route(
            "/dist/index.css",
            get(|| async { asset("apps/console/dist/index.css", "text/css") }),
        )
        .merge(github::routes())
        .merge(factory::routes())
        .merge(ideas::routes())
        .route(
            "/v1/projects/{project}/runs/{id}/investigation",
            post(cases::handle),
        )
        .route(
            "/v1/projects/{project}/runs/{id}/documents",
            get(documents::read).post(documents::apply),
        )
        .route(
            "/v1/projects/{project}/runs/{id}/improvement",
            get(improvements::read).post(improvements::apply),
        )
        .route("/v1/accounts/me", get(accounts::me))
        .route("/v1/accounts/signup", post(accounts::signup))
        .route("/v1/accounts/login", post(accounts::login))
        .route("/v1/accounts/logout", post(accounts::logout))
        .route("/v1/accounts/forgot", post(accounts::forgot))
        .route("/v1/accounts/reset", post(accounts::reset))
        .route("/v1/accounts/password", post(accounts::password))
        .route(
            "/v1/accounts/members",
            get(accounts::members).post(accounts::manage),
        )
        .route("/v1/session", post(auth::login))
        .route("/v1/projects/{project}", get(project).post(change))
        .route("/v1/projects/{project}/webhook", post(intake::ingest))
        .route("/v1/projects/{project}/work-items", get(intake::current))
        .route(
            "/v1/projects/{project}/policy",
            get(policy::list).post(policy::change),
        )
        .route(
            "/v1/projects/{project}/lessons",
            get(lessons::search).post(lessons::change),
        )
        .route(
            "/v1/projects/{project}/skills",
            get(skills::list).post(skills::change),
        )
        .route(
            "/v1/projects/{project}/runs/{id}/experiment",
            get(trials::read).post(trials::apply),
        )
        .route("/v1/projects/{project}/runs", post(runs::start))
        .route("/v1/projects/{project}/runs/{id}", get(runs::snapshot))
        .route("/v1/projects/{project}/runs/{id}/events", get(runs::events))
        .route(
            "/v1/projects/{project}/runs/{id}/commands",
            post(control::command),
        )
        .route(
            "/v1/projects/{project}/gates/{id}/decisions",
            post(control::decision),
        )
        .route(
            "/v1/projects/{project}/commands/{key}",
            get(control::status),
        )
        .route(
            "/v1/projects/{project}/agents/{id}/versions",
            get(registry::list).post(registry::edit),
        )
        .layer(axum::extract::DefaultBodyLimit::max(65536))
        .with_state(app);
    let port: u16 = env::var("FACTORIUM_PORT")?.parse()?;
    axum::serve(
        tokio::net::TcpListener::bind(("127.0.0.1", port)).await?,
        router,
    )
    .await?;
    Ok(())
}

fn asset(path: &str, mime: &'static str) -> axum::response::Response {
    match std::fs::read(path) {
        Ok(data) => (
            [("content-type", mime), ("cache-control", "no-store")],
            data,
        )
            .into_response(),
        Err(_) => (
            StatusCode::SERVICE_UNAVAILABLE,
            "Build the console from the project root",
        )
            .into_response(),
    }
}
