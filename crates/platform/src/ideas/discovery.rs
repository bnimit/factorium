use super::*;
use factorium_domain::discovery::{Draft, uuid};
pub(super) fn enabled() -> bool {
    super::enabled() && env::var("FACTORIUM_DISCOVERY").as_deref() == Ok(PROJECT)
}
pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/v1/discoveries", get(list).post(create))
        .route("/v1/discoveries/{id}", get(read))
        .route("/v1/discoveries/{id}/commands", post(command))
        .layer(axum::extract::DefaultBodyLimit::max(32768))
}
async fn owner(app: &App, h: &HeaderMap) -> Api<auth::Access> {
    if !enabled() {
        return Err(Error::NotFound);
    }
    let mut a = member(app, h).await?;
    if a.role != "operator" {
        return Err(Error::Forbidden);
    }
    sqlx::query("SELECT set_config('factorium.discovery_owner',$1,true)")
        .bind(&a.actor)
        .execute(&mut *a.tx)
        .await?;
    sqlx::query_scalar::<_, i64>("SELECT version FROM projects WHERE open FOR SHARE")
        .fetch_optional(&mut *a.tx)
        .await?
        .ok_or(Error::Conflict)?;
    Ok(a)
}
async fn list(State(app): State<App>, h: HeaderMap) -> Api<impl IntoResponse> {
    let mut a = owner(&app, &h).await?;
    let items:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('id',id,'source',source,'version',version,'expires',expires,'title',left(data->>'note',80)) FROM discovery_drafts JOIN discovery_revisions USING(tenant,project,author,id,version) WHERE expires>now() ORDER BY expires DESC")
 .fetch_all(&mut *a.tx).await?;
    Ok((
        [("cache-control", "no-store")],
        Json(json!({"items":items})),
    ))
}
async fn read(
    State(app): State<App>,
    h: HeaderMap,
    Path(id): Path<String>,
) -> Api<impl IntoResponse> {
    let mut a = owner(&app, &h).await?;
    let item:Value=sqlx::query_scalar("SELECT jsonb_build_object('id',id,'source',source,'expires',expires,'version',version,'data',data,'digest',digest,
 'history',(SELECT jsonb_agg(jsonb_build_object('version',version,'saved',saved,'data',data) ORDER BY version DESC) FROM discovery_revisions WHERE id=$1))
 FROM discovery_drafts JOIN discovery_revisions USING(tenant,project,author,id,version) WHERE id=$1 AND expires>now()")
 .bind(id).fetch_optional(&mut *a.tx).await?.ok_or(Error::NotFound)?;
    Ok(([("cache-control", "no-store")], Json(item)))
}
async fn create(State(app): State<App>, h: HeaderMap, Json(raw): Json<Value>) -> Api<Json<Value>> {
    write(app, h, None, raw).await
}
async fn command(
    State(app): State<App>,
    h: HeaderMap,
    Path(id): Path<String>,
    Json(raw): Json<Value>,
) -> Api<Json<Value>> {
    write(app, h, Some(id), raw).await
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    key: String,
    version: i64,
    action: String,
    data: Option<Draft>,
    source: Option<Source>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    id: String,
    version: i64,
}
async fn write(app: App, h: HeaderMap, id: Option<String>, raw: Value) -> Api<Json<Value>> {
    csrf(&h)?;
    let mut a = owner(&app, &h).await?;
    let req = json!({"discovery":hash(json!([id,raw]).to_string())});
    let b: Change = serde_json::from_value(raw).map_err(|_| Error::Invalid)?;
    let delete = b.action == "delete";
    if !uuid(&b.key)
        || !(0..=100).contains(&b.version)
        || id.is_none() != (b.version == 0)
        || (id.is_some() && b.source.is_some())
        || (!delete && b.action != "save")
        || delete != b.data.is_none()
        || delete && id.is_none()
        || b.data.as_ref().is_some_and(|d| !d.valid())
    {
        return Err(Error::Invalid);
    }
    if let Some(r) = a.previous(&b.key, &req).await? {
        return Ok(Json(r));
    }
    let version = b.version + 1;
    let id = if let Some(id) = id {
        let sql = if delete {
            "DELETE FROM discovery_drafts WHERE id=$1 AND version=$2 AND expires>now()"
        } else {
            "UPDATE discovery_drafts SET version=version+1,expires=now()+interval '30 days' WHERE id=$1 AND version=$2 AND version<100 AND expires>now()"
        };
        if sqlx::query(sql)
            .bind(&id)
            .bind(b.version)
            .execute(&mut *a.tx)
            .await?
            .rows_affected()
            != 1
        {
            return Err(Error::Conflict);
        }
        id
    } else {
        if let Some(src) = &b.source {
            sqlx::query_scalar::<_, String>(
                "SELECT id FROM ideas WHERE author=$1 AND id=$2 AND version=$3 FOR SHARE",
            )
            .bind(&a.actor)
            .bind(&src.id)
            .bind(src.version)
            .fetch_optional(&mut *a.tx)
            .await?
            .ok_or(Error::Conflict)?;
        }
        sqlx::query("DELETE FROM discovery_drafts WHERE expires<=now()")
            .execute(&mut *a.tx)
            .await?;
        sqlx::query_scalar("INSERT INTO discovery_drafts(tenant,project,author,id,version,source) VALUES($1,$2,$3,gen_random_uuid()::text,1,$4) ON CONFLICT DO NOTHING RETURNING id")
 .bind(TENANT).bind(PROJECT).bind(&a.actor).bind(b.source.map(|s|s.id)).fetch_optional(&mut *a.tx).await?.ok_or(Error::Conflict)?
    };
    let digest = hash(json!(b.data).to_string());
    if let Some(data) = b.data {
        sqlx::query("INSERT INTO discovery_revisions(tenant,project,author,id,version,data,digest) VALUES($1,$2,$3,$4,$5,$6,$7)")
 .bind(TENANT).bind(PROJECT).bind(&a.actor).bind(&id).bind(version).bind(json!(data)).bind(&digest).execute(&mut *a.tx).await?;
    }
    let receipt =
        json!({"id":id,"version":version,"digest":digest,"mode":"manual","deleted":delete});
    a.audit(&format!("discovery.{}", b.action), receipt.clone())
        .await?;
    a.finish(&b.key, req, receipt).await
}
