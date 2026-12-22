use super::*;
use axum::body::Bytes;
use factorium_domain::catalog::hash;
use hmac::{Hmac, Mac};
use sha2::Sha256;

pub(super) async fn list(
    State(app): State<App>,
    h: HeaderMap,
    Path(repo): Path<i64>,
) -> Api<impl IntoResponse> {
    let mut a = access(&app, &h, PROJECT, repos::READERS).await?;
    let (g, i) = repos::connector(&app)?;
    let (name, base, _) = repos::bound(&mut a.tx, &app, repo).await?;
    let r = g.verify_repo(repo, json!({"issues":"read"})).await?;
    if r.name != name || r.base != base {
        return Err(Error::Conflict);
    }
    let rows:Vec<Value>=sqlx::query_scalar("SELECT DISTINCT ON(number) snapshot||jsonb_build_object('revision',revision) FROM github_issues WHERE realm=$1 AND installation=$2 AND repository=$3 ORDER BY number DESC,revision DESC LIMIT 1000")
 .bind(&g.realm).bind(i.id).bind(repo).fetch_all(&mut *a.tx).await?;
    let mut output = Vec::new();
    for mut row in rows {
        if row["state"] != "removed" {
            row["url"] = json!(format!(
                "https://github.com/{name}/issues/{}",
                row["number"]
            ));
            output.push(row);
        }
    }
    Ok(([("cache-control", "no-store")], Json(output)))
}

pub(super) async fn sync(
    State(app): State<App>,
    h: HeaderMap,
    Path(repo): Path<i64>,
) -> Api<Json<Value>> {
    csrf(&h)?;
    let mut a = access(&app, &h, PROJECT, &["admin", "operator"]).await?;
    let (g, i) = repos::connector(&app)?;
    let (name, base, _) = repos::bound(&mut a.tx, &app, repo).await?;
    let r = g.verify_repo(repo, json!({"issues":"read"})).await?;
    if r.name != name || r.base != base {
        return Err(Error::Conflict);
    }
    let mut changed = 0;
    for page in 1..=11 {
        let path = format!(
            "/repos/{name}/issues?state=all&sort=created&direction=asc&per_page=100&page={page}"
        );
        let batch = response(g.request(&path, &r.token)).await?;
        let batch = batch.as_array().ok_or(Error::Upstream)?;
        if page > 10 && !batch.is_empty() {
            return Err(Error::Conflict);
        }
        for row in batch {
            if row.get("pull_request").is_none() {
                let item = normalize(row, &name)?;
                changed += save(&mut a.tx, g, i, repo, &item).await?;
            }
        }
        if batch.len() < 100 {
            break;
        }
    }
    let result = json!({"repository":repo,"changed":changed});
    a.audit("github.issues_synced", result.clone()).await?;
    a.tx.commit().await?;
    Ok(Json(result))
}
pub(super) fn normalize(row: &Value, name: &str) -> Api<Value> {
    let title = row["title"]
        .as_str()
        .filter(|t| t.len() <= 2048)
        .ok_or(Error::Upstream)?;
    let date = row["updated_at"].as_str().ok_or(Error::Upstream)?;
    if row.get("pull_request").is_some()
        || row["repository_url"] != format!("https://api.github.com/repos/{name}")
        || !matches!(row["state"].as_str(), Some("open" | "closed"))
        || date.len() != 20
        || !date.ends_with('Z')
        || ["number", "id"]
            .iter()
            .any(|k| row[*k].as_i64().is_none_or(|n| n < 1))
    {
        return Err(Error::Upstream);
    }
    Ok(
        json!({"id":row["id"],"number":row["number"],"title":title,"state":row["state"],"updated_at":date}),
    )
}

async fn save(
    tx: &mut Tx,
    g: &Connector,
    i: &repos::Installation,
    repo: i64,
    next: &Value,
) -> Api<u64> {
    let number = next["number"].as_i64().ok_or(Error::Invalid)?;
    let old:Option<(i64,Value)>=sqlx::query_as("SELECT revision,snapshot FROM github_issues WHERE realm=$1 AND installation=$2 AND repository=$3 AND number=$4 ORDER BY revision DESC LIMIT 1")
 .bind(&g.realm).bind(i.id).bind(repo).bind(number).fetch_optional(&mut **tx).await?;
    let revision = if let Some((rev, prior)) = old {
        if prior["id"] != next["id"] {
            return Err(Error::Conflict);
        }
        if prior == *next
            || prior["state"] == "removed"
            || prior["updated_at"].as_str() > next["updated_at"].as_str()
        {
            return Ok(0);
        }
        rev + 1
    } else {
        1
    };
    sqlx::query("INSERT INTO github_issues(tenant,project,realm,installation,repository,number,revision,snapshot) VALUES($1,$2,$3,$4,$5,$6,$7,$8)")
 .bind(TENANT).bind(PROJECT).bind(&g.realm).bind(i.id).bind(repo).bind(number).bind(revision).bind(next).execute(&mut **tx).await?;
    Ok(1)
}

fn header<'a>(h: &'a HeaderMap, key: &str) -> Api<&'a str> {
    h.get(key)
        .and_then(|v| v.to_str().ok())
        .filter(|v| !v.is_empty() && v.len() < 160)
        .ok_or(Error::Forbidden)
}

pub(super) async fn webhook(State(app): State<App>, h: HeaderMap, raw: Bytes) -> Api<Json<Value>> {
    let (g, i) = repos::connector(&app)?;
    let secret = g.hook.as_ref().ok_or(Error::Forbidden)?;
    let signature = header(&h, "x-hub-signature-256")?
        .strip_prefix("sha256=")
        .filter(|s| s.len() == 64 && s.is_ascii())
        .ok_or(Error::Forbidden)?;
    let mut tag = [0; 32];
    for (idx, b) in tag.iter_mut().enumerate() {
        *b = u8::from_str_radix(&signature[idx * 2..idx * 2 + 2], 16)
            .map_err(|_| Error::Forbidden)?;
    }
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).map_err(|_| Error::Internal)?;
    mac.update(&raw);
    mac.verify_slice(&tag).map_err(|_| Error::Forbidden)?;
    if header(&h, "x-github-event")? == "ping" {
        return Ok(Json(json!({"ok":true})));
    }
    if header(&h, "x-github-event")? != "issues" {
        return Err(Error::Invalid);
    }
    let key = header(&h, "x-github-delivery")?;
    let v: Value = serde_json::from_slice(&raw).map_err(|_| Error::Invalid)?;
    if v["installation"]["id"] != i.id {
        return Err(Error::Forbidden);
    }
    let repo = v["repository"]["id"].as_i64().ok_or(Error::Invalid)?;
    let issue = &v["issue"];
    let number = issue["number"]
        .as_i64()
        .filter(|n| *n > 0)
        .ok_or(Error::Invalid)?;
    let mut tx = runs::scoped(&app.db).await?;
    let (name, base, _) = repos::bound(&mut tx, &app, repo).await?;
    let digest = hash(&raw);
    let inserted=sqlx::query("INSERT INTO github_deliveries(tenant,project,realm,installation,repository,delivery,digest) VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT DO NOTHING")
 .bind(TENANT).bind(PROJECT).bind(&g.realm).bind(i.id).bind(repo).bind(key).bind(&digest).execute(&mut *tx).await?;
    if inserted.rows_affected() == 0 {
        let same:bool=sqlx::query_scalar("SELECT digest=$4 FROM github_deliveries WHERE realm=$1 AND installation=$2 AND delivery=$3").bind(&g.realm).bind(i.id).bind(key).bind(&digest).fetch_one(&mut *tx).await?;
        return if same {
            Ok(Json(json!({"duplicate":true})))
        } else {
            Err(Error::Conflict)
        };
    }
    let r = g.verify_repo(repo, json!({"issues":"read"})).await?;
    if r.name != name || r.base != base {
        return Err(Error::Conflict);
    }
    let item = if matches!(v["action"].as_str(), Some("deleted" | "transferred")) {
        let mut item = normalize(issue, &name)?;
        item["state"] = json!("removed");
        item["title"] = json!("");
        item
    } else {
        let fresh =
            response(g.request(&format!("/repos/{name}/issues/{number}"), &r.token)).await?;
        if fresh["number"] != number || fresh["id"] != issue["id"] {
            return Err(Error::Conflict);
        }
        normalize(&fresh, &name)?
    };
    let changed = save(&mut tx, g, i, repo, &item).await?;
    let result = json!({"repository":repo,"number":number,"changed":changed,"delivery":key});
    sqlx::query("INSERT INTO audit(tenant,project,actor,action,detail) VALUES($1,$2,'github','github.issue_received',$3)").bind(TENANT).bind(PROJECT).bind(&result).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(Json(result))
}
