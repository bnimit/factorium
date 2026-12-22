use crate::{Policy, now};
use anyhow::{Context, Result, ensure};
use factorium_pilot::provider::{bounded, client};
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use serde_json::{Value, json};

pub struct Github {
    pub origin: String,
    pub key: EncodingKey,
}
impl Github {
    pub async fn snapshot(&self, p: &Policy) -> Result<Value> {
        let t = now();
        let jwt = encode(
            &Header::new(Algorithm::RS256),
            &json!({"iat":t-60,"exp":t+480,"iss":p.app_id.to_string()}),
            &self.key,
        )?;
        let http = client()?;
        let version = "2026-03-10";
        let grant=bounded(http.post(format!("{}/app/installations/{}/access_tokens",self.origin,p.installation))
 .header("X-GitHub-Api-Version",version).bearer_auth(jwt).json(&json!({"repository_ids":[p.repository],"permissions":{"contents":"read","issues":"read"}})),131072).await?;
        let permissions = &grant["permissions"];
        ensure!(
            permissions["issues"] == "read"
                && permissions["contents"] == "read"
                && permissions
                    .as_object()
                    .context("permissions")?
                    .iter()
                    .all(
                        |(k, v)| matches!(k.as_str(), "issues" | "contents" | "metadata")
                            && v == "read"
                    )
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
        let base = format!("/repos/{}", p.name);
        let commit = get(&format!("{base}/commits/{branch}")).await?;
        let sha = commit["sha"].as_str().context("revision")?;
        ensure!(sha.len() == 40 && sha.bytes().all(|b| b.is_ascii_hexdigit()));
        let issue = get(&format!("{base}/issues/{}", p.issue)).await?;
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
