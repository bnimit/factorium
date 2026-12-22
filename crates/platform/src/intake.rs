use super::*;
use auth::{Access, scope};
use axum::body::Bytes;
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

pub const TENANT: &str = "fixture_tenant";
pub const PROJECT: &str = "visualizer-import-pilot";

fn signature(app: &App, h: &HeaderMap, project: &str, body: &Bytes) -> Api<String> {
    let field = |key: &str| {
        h.get(key)
            .and_then(|v| v.to_str().ok())
            .ok_or(Error::Unauthorized)
    };
    let installation = field("x-installation")?;
    if installation != "fixture" || project != PROJECT {
        return Err(Error::Forbidden);
    }
    let delivery = field("x-delivery")?;
    if delivery.is_empty() || delivery.len() > 128 {
        return Err(Error::Invalid);
    }
    let ts = field("x-timestamp")?;
    let now = std::time::UNIX_EPOCH
        .elapsed()
        .map_err(|_| Error::Internal)?
        .as_secs();
    if now.abs_diff(ts.parse().map_err(|_| Error::Unauthorized)?) > 300 {
        return Err(Error::Unauthorized);
    }
    let sig = field("x-signature")?;
    if sig.len() != 64 {
        return Err(Error::Unauthorized);
    }
    let mut tag = [0; 32];
    for (i, b) in tag.iter_mut().enumerate() {
        *b = u8::from_str_radix(&sig[2 * i..2 * i + 2], 16).map_err(|_| Error::Unauthorized)?;
    }
    let mut mac =
        Hmac::<Sha256>::new_from_slice(app.webhook.as_bytes()).map_err(|_| Error::Internal)?;
    mac.update(format!("{project}\n{installation}\n{delivery}\n{ts}\n").as_bytes());
    mac.update(body);
    mac.verify_slice(&tag).map_err(|_| Error::Unauthorized)?;
    Ok(delivery.to_owned())
}

pub async fn ingest(
    State(app): State<App>,
    Path(project): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Api<Json<Value>> {
    let delivery = signature(&app, &headers, &project, &body)?;
    let snapshot: Value = serde_json::from_slice(&body).map_err(|_| Error::Invalid)?;
    let issue: factorium_domain::Issue =
        serde_json::from_value(snapshot.clone()).map_err(|_| Error::Invalid)?;
    if issue.id != "synthetic-import-001" || issue.revision == 0 || issue.criterion != "AC3" {
        return Err(Error::Invalid);
    }
    let rev = i64::from(issue.revision);
    let digest = format!("{:x}", Sha256::digest(snapshot.to_string()));
    let mut tx = app.db.begin().await?;
    scope(&mut tx, TENANT, PROJECT).await?;
    // A single project lock orders deliveries and admission changes in this small pilot.
    let open: bool = sqlx::query_scalar("SELECT open FROM projects FOR UPDATE")
        .fetch_one(&mut *tx)
        .await?;
    let prior: Option<i64> = sqlx::query_scalar(
        "SELECT revision FROM deliveries WHERE installation='fixture' AND delivery=$1",
    )
    .bind(&delivery)
    .fetch_optional(&mut *tx)
    .await?;
    let existing: Option<String> =
        sqlx::query_scalar("SELECT digest FROM revisions WHERE issue=$1 AND revision=$2")
            .bind(&issue.id)
            .bind(rev)
            .fetch_optional(&mut *tx)
            .await?;
    if prior.is_some_and(|r| r != rev) || existing.as_ref().is_some_and(|d| *d != digest) {
        return Err(Error::Conflict);
    }
    let result = json!({"id":issue.id,"revision":rev,"digest":digest});
    if prior.is_some() {
        return Ok(Json(result));
    }
    if !open {
        return Err(Error::Conflict);
    }
    let mut a = Access {
        tx,
        tenant: TENANT.into(),
        project,
        actor: "installation:fixture".into(),
        role: "intake".into(),
    };
    if existing.is_none() {
        sqlx::query("INSERT INTO revisions VALUES($1,$2,$3,$4,$5,$6)")
            .bind(TENANT)
            .bind(PROJECT)
            .bind(&issue.id)
            .bind(rev)
            .bind(&digest)
            .bind(snapshot)
            .execute(&mut *a.tx)
            .await?;
        sqlx::query(
            "INSERT INTO work_items VALUES($1,$2,$3,$4) ON CONFLICT(tenant,project,issue)
            DO UPDATE SET revision=excluded.revision WHERE work_items.revision<excluded.revision",
        )
        .bind(TENANT)
        .bind(PROJECT)
        .bind(&issue.id)
        .bind(rev)
        .execute(&mut *a.tx)
        .await?;
        a.audit(
            "issue.received",
            json!({"delivery":delivery,"source":result}),
        )
        .await?;
        a.emit("issue.received", result.clone()).await?;
    }
    sqlx::query("INSERT INTO deliveries VALUES($1,$2,'fixture',$3,$4,$5)")
        .bind(TENANT)
        .bind(PROJECT)
        .bind(delivery)
        .bind(issue.id)
        .bind(rev)
        .execute(&mut *a.tx)
        .await?;
    a.tx.commit().await?;
    Ok(Json(result))
}

pub async fn current(
    State(app): State<App>,
    Path(project): Path<String>,
    headers: HeaderMap,
) -> Api<Json<Value>> {
    let mut a = access(&app, &headers, &project, &[]).await?;
    let row:Option<(Value,String)>=sqlx::query_as("SELECT snapshot,digest FROM work_items JOIN revisions USING(tenant,project,issue,revision)")
        .fetch_optional(&mut *a.tx).await?;
    Ok(Json(
        row.map(|(issue, digest)| json!({"issue":issue,"digest":digest}))
            .unwrap_or(json!({})),
    ))
}
