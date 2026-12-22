use super::*;
use axum::extract::Query;
use factorium_domain::catalog::{hash, role};

#[derive(Deserialize)]
pub struct Search {
    q: String,
}

pub async fn search(
    State(app): State<App>,
    Path(p): Path<String>,
    h: HeaderMap,
    Query(s): Query<Search>,
) -> Api<impl IntoResponse> {
    let mut a = access(&app, &h, &p, &[]).await?;
    if s.q.trim().is_empty() || s.q.len() > 100 {
        return Err(Error::Invalid);
    }
    let rows:Vec<Value>=sqlx::query_scalar("SELECT body || jsonb_build_object('id',id,'expires',expires,'owner',author,'reviewer',reviewer)
 FROM lessons WHERE state='active' AND expires>clock_timestamp() AND strpos(lower(body->>'text'),lower($1))>0
 ORDER BY created DESC,id LIMIT 20").bind(s.q.trim()).fetch_all(&mut *a.tx).await?;
    Ok(([("cache-control", "no-store")], Json(rows)))
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    key: String,
    action: String,
    id: Option<String>,
    text: Option<String>,
    source: Option<String>,
    counterexample: Option<String>,
    test: Option<String>,
    role: Option<String>,
    days: Option<i32>,
}

pub async fn change(
    State(app): State<App>,
    Path(p): Path<String>,
    h: HeaderMap,
    Json(b): Json<Change>,
) -> Api<Json<Value>> {
    csrf(&h)?;
    let roles: &[&str] = match b.action.as_str() {
        "propose" => &["editor"],
        "activate" | "revoke" | "purge" => &["approver", "admin"],
        _ => return Err(Error::Invalid),
    };
    let mut a = access(&app, &h, &p, roles).await?;
    let req = json!({"lesson":hash(json!(b).to_string())});
    if let Some(v) = a.previous(&b.key, &req).await? {
        return Ok(Json(v));
    }
    sqlx::query("SELECT 1 FROM projects FOR UPDATE")
        .execute(&mut *a.tx)
        .await?;
    let id: String = if b.action == "propose" {
        let days = b.days.ok_or(Error::Invalid)?;
        let agent = b.role.as_deref().ok_or(Error::Invalid)?;
        if role(agent).is_err()
            || !(1..=90).contains(&days)
            || b.test.as_deref() != Some("AC3")
            || b.source.as_deref() != Some("issue:1")
            || [&b.text, &b.counterexample].iter().any(|v| {
                v.as_ref()
                    .is_none_or(|s| s.trim().is_empty() || s.len() > 512)
            })
        {
            return Err(Error::Invalid);
        }
        let body = json!({"text":b.text,"counterexample":b.counterexample,"test":b.test,"role":agent,"source":b.source});
        sqlx::query_scalar("INSERT INTO lessons(tenant,project,author,body,expires)
 SELECT tenant,project,$1,$2,now()+make_interval(days=>$3) FROM revisions WHERE revision=1 AND issue='synthetic-import-001' RETURNING id")
 .bind(&a.actor).bind(body).bind(days).fetch_optional(&mut *a.tx).await?.ok_or(Error::Conflict)?
    } else {
        let id = b.id.ok_or(Error::Invalid)?;
        let n=sqlx::query("UPDATE lessons SET state=CASE $1 WHEN 'activate' THEN 'active' WHEN 'purge' THEN 'purged' ELSE 'revoked' END,
 reviewer=CASE WHEN $1='activate' THEN $2 ELSE reviewer END, body=CASE WHEN $1='purge' THEN NULL ELSE body END
 WHERE id=$3 AND (($1='activate' AND state='proposed' AND author<>$2 AND expires>now())
 OR ($1='revoke' AND state IN ('active','proposed')) OR ($1='purge' AND state<>'purged' AND (state='revoked' OR expires<=now())))").bind(&b.action).bind(&a.actor).bind(&id).execute(&mut *a.tx).await?;
        if n.rows_affected() != 1 {
            return Err(Error::Conflict);
        }
        id
    };
    let result = json!({"id":id,"action":b.action});
    a.audit("lesson.changed", result.clone()).await?;
    a.finish(&b.key, req, result).await
}
