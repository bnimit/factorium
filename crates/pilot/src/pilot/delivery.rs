//! One review subject per write. A sending record can only be reconciled by reading GitHub.
use super::*;
use crate::{
    engineering::{Delivery, hex},
    github::Repo,
};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use factorium_pilot::provider::bounded;
use reqwest::Method;

fn text<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str().context("missing field")
}
async fn post(r: &Repo, path: &str, body: Value) -> Result<Value> {
    bounded(r.request(Method::POST, path).json(&body), 524288).await
}
async fn reviewers(r: &Repo, d: &Delivery) -> Result<()> {
    for (login, id) in [
        (&d.operator_login, d.operator_id),
        (&d.reviewer_login, d.reviewer_id),
    ] {
        let p = r.get(&format!("/collaborators/{login}/permission")).await?;
        ensure!(
            p["user"]["id"] == id
                && matches!(
                    p["permission"].as_str(),
                    Some("write" | "maintain" | "admin")
                )
        );
    }
    Ok(())
}
async fn refs(r: &Repo, p: &Value) -> Result<()> {
    let base = text(p, "base")?;
    ensure!(r.branch == base && r.get(&format!("/commits/{base}")).await?["sha"] == p["revision"]);
    if p["kind"] == "draft" {
        let branch = text(p, "branch")?;
        ensure!(r.get(&format!("/git/ref/heads/{branch}")).await?["object"]["sha"] == p["head"]);
    }
    Ok(())
}
async fn check(r: &Repo, d: &Delivery, head: &str) -> Result<u64> {
    ensure!(hex(head, 40));
    let v = r
        .get(&format!(
            "/commits/{head}/check-runs?filter=latest&per_page=100"
        ))
        .await?;
    let rows = v["check_runs"].as_array().context("checks")?;
    ensure!(
        v["total_count"] == rows.len()
            && rows.iter().all(|c| c["head_sha"] == head
                && c["status"] == "completed"
                && c["conclusion"] == "success")
    );
    let mut hit = rows
        .iter()
        .filter(|c| c["name"] == d.check && c["app"]["id"] == d.check_app);
    let id = hit.next().context("missing check")?["id"]
        .as_u64()
        .context("id")?;
    ensure!(hit.next().is_none());
    Ok(id)
}
async fn branch_receipt(r: &Repo, p: &Value) -> Result<Value> {
    let branch = text(p, "branch")?;
    let revision = text(p, "revision")?;
    let reference = r.get(&format!("/git/ref/heads/{branch}")).await?;
    let head = text(&reference["object"], "sha")?;
    ensure!(hex(head, 40) && reference["ref"] == format!("refs/heads/{branch}"));
    let commit = r.get(&format!("/commits/{head}")).await?;
    ensure!(
        commit["sha"] == head
            && commit["parents"]
                .as_array()
                .is_some_and(|a| a.len() == 1 && a[0]["sha"] == revision)
            && commit["commit"]["message"] == p["message"]
    );
    let files = commit["files"].as_array().context("files")?;
    ensure!(
        files.len() == 1 && files[0]["filename"] == p["path"] && files[0]["status"] == "modified"
    );
    let sha = text(&files[0], "sha")?;
    ensure!(hex(sha, 40));
    let blob = r.get(&format!("/git/blobs/{sha}")).await?;
    ensure!(
        blob["sha"] == sha
            && blob["encoding"] == "base64"
            && hash(STANDARD.decode(text(&blob, "content")?.replace(['\n', '\r'], ""))?)
                == p["candidate"]
    );
    Ok(json!({"branch":branch,"head":head}))
}
async fn pulls(r: &Repo, p: &Value) -> Result<Value> {
    let owner = text(p, "repository")?.split_once('/').context("owner")?.0;
    let branch = text(p, "branch")?;
    let base = text(p, "base")?;
    r.get(&format!(
        "/pulls?state=all&head={owner}:{branch}&base={base}&per_page=2"
    ))
    .await
}
fn draft_receipt(v: &Value, p: &Value) -> Result<Value> {
    let number = v["number"].as_u64().context("pr number")?;
    ensure!(
        number > 0
            && v["draft"] == true
            && v["state"] == "open"
            && v["title"] == p["title"]
            && v["body"] == p["body"]
            && v["head"]["sha"] == p["head"]
            && v["base"]["sha"] == p["revision"]
            && v["head"]["ref"] == p["branch"]
            && v["base"]["ref"] == p["base"]
            && v["head"]["repo"]["id"] == p["repository_id"]
            && v["base"]["repo"]["id"] == p["repository_id"]
    );
    Ok(
        json!({"number":number,"head":p["head"],"url":format!("https://github.com/{}/pull/{number}",text(p,"repository")?)}),
    )
}
async fn proposal(app: &App, d: &Delivery, j: &Value, kind: &str) -> Result<Value> {
    let src = app
        .inspect()
        .await
        .map_err(|_| anyhow::anyhow!("stale source"))?;
    for key in [
        "inspection",
        "branch",
        "revision",
        "repository",
        "repository_id",
        "issue",
        "issue_id",
        "updated",
    ] {
        ensure!(src[key] == j[key])
    }
    let evidence: Value = serde_json::from_str(text(j, "evidence")?)?;
    ensure!(
        evidence["untrusted_issue"] == src["evidence"]
            && evidence["untrusted_module"] == src["inspection"]["content"]
    );
    let code = text(&j["result"]["answer"], "replacement")?;
    let proof = &j["verification"];
    let n = src["inspection"]["vectors"]
        .as_array()
        .context("vectors")?
        .len();
    ensure!(
        proof["status"] == "passed"
            && proof["candidate"] == hash(code)
            && proof["source"] == src["inspection"]["sha256"]
            && proof["tests"] == src["inspection"]["tests_sha256"]
            && proof["results"] == json!(vec![true; n])
            && proof["baseline"]
                .as_array()
                .is_some_and(|a| a.len() == n && a.contains(&json!(false)))
    );
    let digest = text(j, "digest")?;
    ensure!(hex(digest, 64));
    let branch = format!("factorium-{}", &digest[..24]);
    let api = app.github.as_ref().context("installation")?;
    let mut p = json!({"kind":kind,"job":digest,"generation":j["generation"],"policy":app.pin,"base":src["branch"],"revision":src["revision"],"repository":src["repository"],"repository_id":src["repository_id"],"issue":src["issue"],"branch":branch,"tree":src["inspection"]["tree"],"candidate":hash(code),"path":src["inspection"]["source"],"verification":proof,"message":format!("Factorium candidate {digest}"),"cost":j["result"]["micros"]});
    ensure!(p["branch"] != p["base"]);
    let r = api
        .access(
            &app.policy,
            json!({"contents":"read","checks":"read","pull_requests":"read"}),
        )
        .await?;
    reviewers(&r, d).await?;
    if kind == "draft" {
        let head = j["delivery"]
            .as_array()
            .context("delivery")?
            .iter()
            .find(|v| v["kind"] == "branch" && v["state"] == "confirmed")
            .context("missing branch")?["receipt"]["head"]
            .as_str()
            .context("head")?;
        ensure!(branch_receipt(&r, &p).await?["head"] == head);
        p["head"] = json!(head);
        p["check"] = json!(check(&r, d, head).await?);
        p["title"] = json!(format!("Proposed fix for issue #{}", app.policy.issue));
        p["body"] = json!(format!(
            "Refs #{}\n\nReviewed candidate {digest}\nVerified {n} approved examples. Further review required.",
            app.policy.issue
        ));
        ensure!(pulls(&r, &p).await? == json!([]));
    }
    refs(&r, &p).await?;
    Ok(p)
}
async fn dispatch(app: &App, d: &Delivery, j: &Value, p: &Value, read_only: bool) -> Result<Value> {
    let api = app.github.as_ref().context("installation")?;
    let draft = p["kind"] == "draft";
    let perms = if read_only {
        json!({"contents":"read","pull_requests":"read"})
    } else if draft {
        json!({"contents":"read","checks":"read","pull_requests":"write"})
    } else {
        json!({"contents":"write"})
    };
    let r = api.access(&app.policy, perms).await?;
    if read_only {
        if !draft {
            return branch_receipt(&r, p).await;
        }
        let found = pulls(&r, p).await?;
        ensure!(found.as_array().context("list")?.len() == 1);
        return draft_receipt(&found[0], p);
    }
    reviewers(&r, d).await?;
    refs(&r, p).await?;
    if draft {
        ensure!(
            pulls(&r, p).await? == json!([]) && check(&r, d, text(p, "head")?).await? == p["check"]
        );
        refs(&r, p).await?;
        let v=post(&r,"/pulls",json!({"base":p["base"],"head":p["branch"],"title":p["title"],"body":p["body"],"draft":true})).await?;
        return draft_receipt(&v, p);
    }
    let tree=post(&r,"/git/trees",json!({"base_tree":p["tree"],"tree":[{"path":p["path"],"mode":"100644","type":"blob","content":j["result"]["answer"]["replacement"]}]})).await?;
    let id = text(&tree, "sha")?;
    ensure!(hex(id, 40));
    let commit = post(
        &r,
        "/git/commits",
        json!({"message":p["message"],"tree":id,"parents":[p["revision"]]}),
    )
    .await?;
    let head = text(&commit, "sha")?;
    ensure!(hex(head, 40));
    refs(&r, p).await?;
    post(
        &r,
        "/git/refs",
        json!({"ref":format!("refs/heads/{}",text(p,"branch")?),"sha":head}),
    )
    .await?;
    let receipt = branch_receipt(&r, p).await?;
    ensure!(receipt["head"] == head);
    Ok(receipt)
}

pub(super) async fn handle(app: &App, actor: &Claims, role: &str, cmd: Command) -> Api<Value> {
    let d = app
        .policy
        .engineering
        .as_ref()
        .and_then(|v| v.delivery.as_ref())
        .ok_or(S::FORBIDDEN)?;
    let who = &actor.sub;
    let (id, subject, kind, decision) = match &cmd {
        Command::Propose { digest, kind }
            if role == "operator" && matches!(kind.as_str(), "branch" | "draft") =>
        {
            (digest, None, Some(kind.as_str()), None)
        }
        Command::Decide {
            digest,
            subject,
            approve,
            reason,
        } if role == "reviewer" && !reason.trim().is_empty() && reason.len() <= 512 => {
            (digest, Some(subject), None, Some((*approve, reason)))
        }
        Command::Reconcile { digest, subject } if matches!(role, "operator" | "reviewer") => {
            (digest, Some(subject), None, None)
        }
        _ => return Err(S::FORBIDDEN),
    };
    let (mut tx, on, generation) = app.lock().await?;
    let j = job(&mut tx, id).await?;
    if !on
        || j["policy"] != app.pin
        || j["generation"] != generation
        || j["verification"]["status"] != "passed"
        || j["state"] != "complete"
    {
        return Err(S::CONFLICT);
    }
    let existing = |s: &String| {
        j["delivery"]
            .as_array()
            .and_then(|v| v.iter().find(|r| r["subject"] == *s))
            .ok_or(S::NOT_FOUND)
    };
    let _permit = app.reads.try_acquire().map_err(|_| S::TOO_MANY_REQUESTS)?;
    let mut reconcile = false;
    let kind = if let Some(s) = subject {
        let r = existing(s)?;
        if r["state"] == "confirmed" || r["state"] == "rejected" {
            return Ok(j);
        }
        if let Some((ok, reason)) = decision {
            if r["state"] != "review" || r["expired"] == true || r["requester"] == *who {
                return Err(S::CONFLICT);
            }
            if !ok {
                sqlx::query("UPDATE pilot_delivery SET state='rejected',reason=$2,reviewer=$3 WHERE subject=$1").bind(s).bind(reason).bind(who).execute(&mut *tx).await.map_err(offline)?;
                audit(&mut tx, who, "delivery.rejected", s).await?;
                let row = job(&mut tx, id).await?;
                tx.commit().await.map_err(offline)?;
                return Ok(row);
            }
        } else {
            if r["state"] != "sending" {
                return Err(S::CONFLICT);
            }
            reconcile = true;
        }
        field(r, "kind")?
    } else {
        kind.ok_or(S::BAD_REQUEST)?
    };
    drop(tx);
    let mut p = if reconcile {
        existing(subject.unwrap())?["proposal"].clone()
    } else {
        tokio::time::timeout(
            std::time::Duration::from_secs(60),
            proposal(app, d, &j, kind),
        )
        .await
        .map_err(|_| S::GATEWAY_TIMEOUT)?
        .map_err(|_| S::CONFLICT)?
    };
    // An expired or explicitly rejected proposal requires a fresh subject.
    if let Some(s) = subject {
        if let Some(previous) = existing(s)?["proposal"].get("previous") {
            p["previous"] = previous.clone()
        }
    } else if let Some(prior) = j["delivery"]
        .as_array()
        .and_then(|rows| rows.iter().find(|v| v["kind"] == kind))
    {
        if prior["state"] == "sending" || prior["state"] == "confirmed" {
            return Err(S::CONFLICT);
        }
        if prior["state"] == "rejected" || prior["expired"] == true {
            p["previous"] = prior["subject"].clone()
        } else if let Some(previous) = prior["proposal"].get("previous") {
            p["previous"] = previous.clone()
        }
    }
    let pin = hash(p.to_string());
    if subject.is_some_and(|s| s != &pin) {
        return Err(S::CONFLICT);
    }
    let (mut tx, enabled, current) = app.lock().await?;
    if !enabled
        || generation != current
        || actor.exp <= now()
        || now().saturating_sub(actor.auth_time) > 300
    {
        return Err(S::CONFLICT);
    }
    if subject.is_none() {
        let row=sqlx::query("INSERT INTO pilot_delivery(subject,job,kind,proposal,requester) VALUES($1,$2,$3,$4,$5) ON CONFLICT DO NOTHING").bind(&pin).bind(id).bind(kind).bind(&p).bind(who).execute(&mut *tx).await.map_err(offline)?;
        if row.rows_affected() == 1 {
            audit(&mut tx, who, "delivery.request", &pin).await?
        }
        let result = job(&mut tx, id).await?;
        tx.commit().await.map_err(offline)?;
        return Ok(result);
    }
    if let Some((_, reason)) = decision {
        let row=sqlx::query("UPDATE pilot_delivery SET state='sending',reviewer=$2,reason=$3 WHERE subject=$1 AND state='review' AND expires>clock_timestamp() AND requester<>$2 AND proposal=$4").bind(&pin).bind(who).bind(reason).bind(&p).execute(&mut *tx).await.map_err(|_|S::CONFLICT)?;
        if row.rows_affected() != 1 {
            return Err(S::CONFLICT);
        }
        audit(&mut tx, who, "delivery.sending", &pin).await?;
    }
    tx.commit().await.map_err(offline)?;
    let receipt = tokio::time::timeout(
        std::time::Duration::from_secs(75),
        dispatch(app, d, &j, &p, reconcile),
    )
    .await;
    let mut tx = app.db.begin().await.map_err(offline)?;
    if let Ok(Ok(receipt)) = receipt {
        let r=sqlx::query("UPDATE pilot_delivery SET state='confirmed',receipt=$2 WHERE subject=$1 AND state='sending'").bind(&pin).bind(receipt).execute(&mut *tx).await.map_err(offline)?;
        if r.rows_affected() == 1 {
            audit(&mut tx, who, "delivery.confirmed", &pin).await?
        }
    } else {
        audit(&mut tx, who, "delivery.uncertain", &pin).await?;
    }
    let row = job(&mut tx, id).await?;
    tx.commit().await.map_err(offline)?;
    Ok(row)
}
