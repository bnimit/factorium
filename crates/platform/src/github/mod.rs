//! GitHub credentials stay inside the loopback control plane.
use super::*;
use intake::{PROJECT, TENANT};
use reqwest::{Client, RequestBuilder};
use std::time::Duration;
mod drafts;
mod identity;
mod issues;
mod repos;

pub fn routes() -> Router<App> {
    Router::new()
        .route(
            "/v1/github/repositories/{repo}/drafts",
            get(drafts::list).post(drafts::propose),
        )
        .route(
            "/v1/github/repositories/{repo}/drafts/{id}",
            post(drafts::decide),
        )
        .route(
            "/v1/github/repositories/{repo}/issues",
            get(issues::list).post(issues::sync),
        )
        .route(
            "/v1/github/webhook",
            post(issues::webhook).layer(axum::extract::DefaultBodyLimit::max(512 * 1024)),
        )
        .route(
            "/v1/github/repositories",
            get(repos::list).post(repos::change),
        )
        .route("/v1/github", get(identity::status))
        .route("/v1/github/start", post(identity::start))
        .route("/v1/github/callback", get(identity::callback))
        .route("/v1/github/unlink", post(identity::unlink))
}

#[derive(Clone)]
pub struct Connector {
    installation: Option<repos::Installation>,
    http: Client,
    drafts: Option<drafts::Policy>,
    hook: Option<String>,
    web: String,
    api: String,
    realm: String,
    client_id: String,
    secret: String,
    callback: String,
}

impl Connector {
    pub fn load() -> anyhow::Result<Option<Self>> {
        let mode = env::var("FACTORIUM_GH_MODE").unwrap_or_default();
        let (web, api, client_id, secret) = match mode.as_str() {
            "" | "off" => return Ok(None),
            "test" => {
                let port: u16 = env::var("FACTORIUM_GH_TEST_PORT")?.parse()?;
                let base = format!("http://127.0.0.1:{port}");
                (base.clone(), base, "fixture".into(), "fixture-only".into())
            }
            "github" => (
                "https://github.com".into(),
                "https://api.github.com".into(),
                env::var("FACTORIUM_GH_CLIENT_ID")?,
                env::var("FACTORIUM_GH_CLIENT_SECRET")?,
            ),
            _ => anyhow::bail!("invalid GitHub mode"),
        };
        anyhow::ensure!(
            !client_id.is_empty() && !secret.is_empty(),
            "empty GitHub OAuth settings"
        );
        let port: u16 = env::var("FACTORIUM_PORT")?.parse()?;
        let http = Client::builder()
            .user_agent("Factorium/0.1")
            .timeout(Duration::from_secs(10))
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .build()?;
        Ok(Some(Self {
            drafts: drafts::Policy::load()?,
            hook: if mode == "test" {
                Some("fixture webhook secret for loopback only".to_string())
            } else {
                env::var("FACTORIUM_GH_WEBHOOK_SECRET")
                    .ok()
                    .filter(|s| s.len() >= 32)
            },
            installation: repos::Installation::load(&mode)?,
            http,
            realm: format!("{web}/{client_id}"),
            web,
            api,
            client_id,
            secret,
            callback: format!("http://127.0.0.1:{port}/v1/github/callback"),
        }))
    }
    fn request(&self, path: &str, token: &str) -> RequestBuilder {
        self.api_request(reqwest::Method::GET, path, token)
    }
    fn api_request(&self, method: reqwest::Method, path: &str, token: &str) -> RequestBuilder {
        self.http
            .request(method, format!("{}{path}", self.api))
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2026-03-10")
            .bearer_auth(token)
    }
}

async fn response(req: RequestBuilder) -> Api<Value> {
    let mut r = req.send().await.map_err(|_| Error::Upstream)?;
    if !r.status().is_success() {
        return Err(Error::Upstream);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = r.chunk().await.map_err(|_| Error::Upstream)? {
        if bytes.len() + chunk.len() > 4 * 1024 * 1024 {
            return Err(Error::Upstream);
        }
        bytes.extend_from_slice(&chunk)
    }
    serde_json::from_slice(&bytes).map_err(|_| Error::Upstream)
}

pub(crate) async fn intake_source(
    app: &App,
    tx: &mut Tx,
    repo: i64,
    name: &str,
    number: i64,
    revision: i64,
) -> Api<Value> {
    let (g, i) = repos::connector(app)?;
    let (bound, base, version) = repos::bound(tx, app, repo).await?;
    if bound != name {
        return Err(Error::Conflict);
    }
    let current = g.verify_repo(repo, json!({"issues":"read"})).await?;
    if current.name != name || current.base != base {
        return Err(Error::Conflict);
    }
    let (rev,item):(i64,Value)=sqlx::query_as("SELECT revision,snapshot FROM github_issues WHERE realm=$1 AND installation=$2 AND repository=$3 AND number=$4 ORDER BY revision DESC LIMIT 1")
 .bind(&g.realm).bind(i.id).bind(repo).bind(number).fetch_optional(&mut **tx).await?.ok_or(Error::Conflict)?;
    if rev != revision || item["state"] != "open" {
        return Err(Error::Conflict);
    }
    Ok(
        json!({"repo":repo,"number":number,"revision":rev,"binding":version,"realm":g.realm,"installation":i.id,"title":item["title"],"id":item["id"]}),
    )
}
