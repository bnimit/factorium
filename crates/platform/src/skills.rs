use super::*;
use factorium_domain::catalog::PRACTICES;
use factorium_experiment::test_skill;

pub async fn list(State(app): State<App>, Path(p): Path<String>, h: HeaderMap) -> Api<Json<Value>> {
    let mut a = access(&app, &h, &p, &[]).await?;
    let rows:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('certificate',certificate,'state',state,'author',author,'reviewer',reviewer) FROM skills ORDER BY revision").fetch_all(&mut *a.tx).await?;
    Ok(Json(
        json!({"definition":PRACTICES["skills"]["examples"][0],"versions":rows}),
    ))
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    key: String,
    action: String,
    revision: i32,
    digest: Option<String>,
    reason: String,
}

pub async fn change(
    State(app): State<App>,
    Path(p): Path<String>,
    h: HeaderMap,
    Json(b): Json<Change>,
) -> Api<Json<Value>> {
    csrf(&h)?;
    let roles: &[&str] = match b.action.as_str() {
        "test" => &["editor"],
        "activate" | "revoke" => &["approver"],
        _ => return Err(Error::Invalid),
    };
    let mut a = access(&app, &h, &p, roles).await?;
    if !(1..=2).contains(&b.revision) || b.reason.trim().is_empty() || b.reason.len() > 256 {
        return Err(Error::Invalid);
    }
    let req = json!({"skill":b});
    if let Some(v) = a.previous(&b.key, &req).await? {
        return Ok(Json(v));
    }

    let result = if b.action == "test" {
        // Serialize only fixture tests, leaving stop and revocation available.
        sqlx::query("SELECT pg_advisory_xact_lock(15,1)")
            .execute(&mut *a.tx)
            .await?;
        let revision = b.revision;
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM skills WHERE revision=$1)")
                .bind(revision)
                .fetch_one(&mut *a.tx)
                .await?;
        if exists {
            return Err(Error::Conflict);
        }
        let cert = tokio::task::spawn_blocking(move || test_skill(revision))
            .await
            .map_err(|_| Error::Internal)?
            .map_err(|_| Error::Conflict)?;
        let r=sqlx::query("INSERT INTO skills(tenant,project,revision,author,certificate) VALUES($1,$2,$3,$4,$5) ON CONFLICT DO NOTHING")
 .bind(&a.tenant).bind(&p).bind(revision).bind(&a.actor).bind(&cert).execute(&mut *a.tx).await?;
        if r.rows_affected() != 1 {
            return Err(Error::Conflict);
        }
        cert
    } else {
        sqlx::query("SELECT 1 FROM projects FOR UPDATE")
            .execute(&mut *a.tx)
            .await?;
        if b.action == "activate" {
            sqlx::query("UPDATE skills SET state='approved' WHERE state='active'")
                .execute(&mut *a.tx)
                .await?;
        }
        let state = if b.action == "activate" {
            "active"
        } else {
            "revoked"
        };
        let n=sqlx::query("UPDATE skills SET state=$1,reviewer=$2 WHERE revision=$3 AND certificate->>'digest'=$4 AND author<>$2 AND state<>'revoked'")
 .bind(state).bind(&a.actor).bind(b.revision).bind(&b.digest).execute(&mut *a.tx).await?;
        if n.rows_affected() != 1 {
            return Err(Error::Conflict);
        }
        json!({"state":state,"revision":b.revision,"digest":b.digest})
    };
    a.audit("skill.changed", json!({"command":b,"result":result}))
        .await?;
    a.finish(&b.key, req, result).await
}
