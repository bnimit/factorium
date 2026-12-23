use crate::{Policy, now};
use anyhow::{Context, Result, ensure};
use factorium_pilot::provider::{bounded, client};
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use serde_json::{Value, json};

pub struct Github {
    pub origin: String,
    pub key: EncodingKey,
}
pub struct Repo {
    pub http: reqwest::Client,
    pub base: String,
    pub token: String,
    pub branch: String,
}
impl Repo {
    pub fn request(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        self.http
            .request(method, format!("{}{path}", self.base))
            .bearer_auth(&self.token)
            .header("X-GitHub-Api-Version", "2026-03-10")
    }
    pub async fn get(&self, path: &str) -> Result<Value> {
        bounded(self.request(reqwest::Method::GET, path), 524288).await
    }
}
impl Github {
    pub async fn access(&self, p: &Policy, wanted: Value) -> Result<Repo> {
        let t = now();
        let jwt = encode(
            &Header::new(Algorithm::RS256),
            &json!({"iat":t-60,"exp":t+480,"iss":p.app_id.to_string()}),
            &self.key,
        )?;
        let http = client()?;
        let version = "2026-03-10";
        let grant = bounded(
            http.post(format!(
                "{}/app/installations/{}/access_tokens",
                self.origin, p.installation
            ))
            .header("X-GitHub-Api-Version", version)
            .bearer_auth(jwt)
            .json(&json!({"repository_ids":[p.repository],"permissions":wanted})),
            131072,
        )
        .await?;
        let permissions = &grant["permissions"];
        ensure!(
            wanted
                .as_object()
                .context("scope")?
                .iter()
                .all(|(k, v)| permissions[k] == *v)
                && permissions
                    .as_object()
                    .context("permissions")?
                    .iter()
                    .all(|(k, v)| (k == "metadata" && v == "read") || wanted.get(k) == Some(v))
        );
        let token = grant["token"].as_str().context("missing token")?;
        let get = |path: &str| {
            bounded(
                http.get(format!("{}{path}", self.origin))
                    .bearer_auth(token)
                    .header("X-GitHub-Api-Version", version),
                524288,
            )
        };
        let scope = get("/installation/repositories?per_page=2").await?;
        let repo = &scope["repositories"][0];
        ensure!(
            scope["total_count"] == 1
                && repo["id"] == p.repository
                && repo["full_name"] == p.name
                && repo["archived"] == false
                && repo["disabled"] == false
        );
        let branch = repo["default_branch"].as_str().context("default branch")?;
        ensure!(crate::segment(branch));
        Ok(Repo {
            http,
            base: format!("{}/repos/{}", self.origin, p.name),
            token: token.into(),
            branch: branch.into(),
        })
    }
    pub async fn snapshot(&self, p: &Policy) -> Result<Value> {
        let repo = self
            .access(p, json!({"contents":"read","issues":"read"}))
            .await?;
        self.issue(p, &repo).await
    }
    pub async fn issue(&self, p: &Policy, repo: &Repo) -> Result<Value> {
        let branch = &repo.branch;
        let base = format!("/repos/{}", p.name);
        let commit = repo.get(&format!("/commits/{branch}")).await?;
        let sha = commit["sha"].as_str().context("revision")?;
        ensure!(sha.len() == 40 && sha.bytes().all(|b| b.is_ascii_hexdigit()));
        let issue = repo.get(&format!("/issues/{}", p.issue)).await?;
        ensure!(
            issue["repository_url"] == format!("https://api.github.com{base}")
                && issue["number"] == p.issue
                && issue["id"].is_u64()
                && issue["state"] == "open"
                && issue.get("pull_request").is_none()
                && issue["updated_at"].is_string()
        );
        let mut evidence = issue["title"].as_str().context("title")?.to_owned();
        if p.share_body && !issue["body"].is_null() {
            evidence.push_str("\n\n");
            evidence.push_str(issue["body"].as_str().context("body")?)
        }
        Ok(
            json!({"repository":p.name,"repository_id":p.repository,"issue":p.issue,"issue_id":issue["id"],"updated":issue["updated_at"],"revision":sha,"branch":branch,"evidence":evidence}),
        )
    }
}
