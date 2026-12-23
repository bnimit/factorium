//! Inspect two explicitly approved blobs. No checkout, archive extraction or repository hooks.
use crate::{App, github::Repo, segment};
use anyhow::{Context, Result, ensure};
use axum::http::StatusCode as S;
use base64::{Engine, engine::general_purpose::STANDARD};
use factorium_domain::catalog::hash;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scope {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery: Option<Delivery>,
    pub source: String,
    pub source_sha256: String,
    pub tests: String,
    pub tests_sha256: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Delivery {
    pub operator_login: String,
    pub operator_id: u64,
    pub reviewer_login: String,
    pub reviewer_id: u64,
    pub check: String,
    pub check_app: u64,
}
pub fn hex(s: &str, len: usize) -> bool {
    s.len() == len
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
impl Scope {
    pub fn validate(&self) -> Result<()> {
        if let Some(d) = &self.delivery {
            ensure!(
                d.operator_id > 0
                    && d.reviewer_id > 0
                    && d.operator_id != d.reviewer_id
                    && d.check_app > 0
                    && segment(&d.operator_login)
                    && segment(&d.reviewer_login)
                    && !d.check.trim().is_empty()
                    && d.check.len() <= 128
            );
        }
        for (path, suffix, sha) in [
            (&self.source, ".cjs", &self.source_sha256),
            (&self.tests, ".json", &self.tests_sha256),
        ] {
            ensure!(
                path.ends_with(suffix)
                    && path.len() <= 180
                    && path.split('/').all(segment)
                    && hex(sha, 64),
                "invalid engineering scope"
            );
        }
        Ok(())
    }
}
async fn file(repo: &Repo, tree: &Value, path: &str, digest: &str) -> Result<String> {
    let mut entries = tree["tree"]
        .as_array()
        .context("tree")?
        .iter()
        .filter(|v| v["path"] == path);
    let entry = entries.next().context("missing file")?;
    ensure!(
        entries.next().is_none()
            && entry["type"] == "blob"
            && entry["mode"] == "100644"
            && entry["size"]
                .as_u64()
                .is_some_and(|n| (1..=3072).contains(&n))
    );
    let id = entry["sha"].as_str().context("blob")?;
    ensure!(hex(id, 40));
    let blob = repo.get(&format!("/git/blobs/{id}")).await?;
    ensure!(blob["sha"] == id && blob["encoding"] == "base64");
    let bytes = STANDARD.decode(
        blob["content"]
            .as_str()
            .context("body")?
            .replace(['\n', '\r'], ""),
    )?;
    ensure!(bytes.len() == entry["size"] && hash(&bytes) == digest);
    let text = String::from_utf8(bytes)?;
    ensure!(!text.contains('\0') && !text.trim().is_empty());
    Ok(text)
}
pub fn cases(text: &str) -> Result<Vec<Value>> {
    let v: Vec<Value> = serde_json::from_str(text)?;
    ensure!((1..=16).contains(&v.len()));
    for item in &v {
        ensure!(item.as_object().is_some_and(|m| m.len() == 2
            && m.contains_key("input")
            && m.contains_key("expected")));
    }
    Ok(v)
}
impl App {
    pub async fn inspect(&self) -> Result<Value, S> {
        let scope = self.policy.engineering.as_ref().ok_or(S::FORBIDDEN)?;
        let github = self.github.as_ref().ok_or(S::FORBIDDEN)?;
        let _permit = self.reads.try_acquire().map_err(|_| S::TOO_MANY_REQUESTS)?;
        let read = async {
            let repo = github
                .access(&self.policy, json!({"issues":"read","contents":"read"}))
                .await?;
            let mut v = github.issue(&self.policy, &repo).await?;
            let revision = v["revision"].as_str().context("revision")?;
            let commit = repo.get(&format!("/git/commits/{revision}")).await?;
            let root = commit["tree"]["sha"].as_str().context("tree id")?;
            ensure!(commit["sha"] == revision && hex(root, 40));
            let tree = repo.get(&format!("/git/trees/{root}?recursive=1")).await?;
            ensure!(tree["truncated"] == false && tree["sha"] == root);
            let source = file(&repo, &tree, &scope.source, &scope.source_sha256).await?;
            let tests = file(&repo, &tree, &scope.tests, &scope.tests_sha256).await?;
            let vectors = cases(&tests)?;
            v["inspection"] = json!({"tree":root,"source":scope.source,"content":source,"sha256":scope.source_sha256,"tests":scope.tests,"tests_sha256":scope.tests_sha256,"vectors":vectors});
            Ok::<Value, anyhow::Error>(v)
        };
        tokio::time::timeout(std::time::Duration::from_secs(40), read)
            .await
            .map_err(|_| S::GATEWAY_TIMEOUT)?
            .map_err(|_| S::CONFLICT)
    }
}
