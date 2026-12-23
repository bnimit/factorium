//! Private idea drafts and versioned local planning decisions.
use super::*;
use factorium_domain::catalog::hash;
use intake::{PROJECT, TENANT};

pub fn enabled() -> bool {
    cfg!(debug_assertions) && env::var("FACTORIUM_IDEAS").as_deref() == Ok(PROJECT)
}
pub fn routes() -> Router<App> {
    Router::new().route("/v1/factory/ideas", get(list).post(change))
}
async fn member(app: &App, h: &HeaderMap) -> Api<auth::Access> {
    if !enabled() {
        return Err(Error::NotFound);
    }
    let a = access(app, h, PROJECT, &["operator", "approver", "admin"]).await?;
    if a.tenant != TENANT {
        return Err(Error::Forbidden);
    }
    Ok(a)
}
async fn list(State(app): State<App>, h: HeaderMap) -> Api<impl IntoResponse> {
    let mut a = member(&app, &h).await?;
    let items:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('id',id,'version',version,'author',author,'state',state,'changed',changed,
 'history',(SELECT jsonb_agg(jsonb_build_object('version',version,'action',action,'actor',actor,'at',recorded,'digest',digest) ORDER BY version) FROM idea_events e WHERE e.id=i.id))
 FROM ideas i WHERE author=$1 OR ($2 AND state->>'stage'<>'draft') ORDER BY changed DESC LIMIT 100")
 .bind(&a.actor).bind(a.role!="operator").fetch_all(&mut *a.tx).await?;
    Ok((
        [("cache-control", "no-store")],
        Json(json!({"ideas":items,"actor":a.actor,"role":a.role})),
    ))
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Command {
    key: String,
    action: String,
    id: Option<String>,
    version: i64,
    #[serde(default)]
    data: Value,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Note {
    note: String,
    kind: String,
    summary: String,
    #[serde(default)]
    answers: std::collections::BTreeMap<String, String>,
    linked: Option<String>,
}
fn safe(s: &str, limit: usize) -> bool {
    s.len() <= limit
        && !s.contains('\0')
        && ![
            "-----BEGIN",
            "github_pat_",
            "ghp_",
            "sk-ant-",
            "sk-proj-",
            "AKIA",
        ]
        .iter()
        .any(|v| s.contains(v))
}
async fn edit(a: &mut auth::Access, b: &Command, old: &Value) -> Api<Value> {
    let n: Note = serde_json::from_value(b.data.clone()).map_err(|_| Error::Invalid)?;
    if n.note.trim().is_empty()
        || !safe(&n.note, 4096)
        || !safe(&n.summary, 500)
        || !matches!(n.kind.as_str(), "new" | "change" | "unsure")
        || n.answers.iter().any(|(k, v)| {
            !matches!(
                k.as_str(),
                "audience"
                    | "pain"
                    | "workaround"
                    | "access"
                    | "constraints"
                    | "success"
                    | "business"
            ) || !safe(v, 500)
        })
    {
        return Err(Error::Invalid);
    }
    if let Some(link) = &n.linked
        && (Some(link) == b.id.as_ref()
            || !sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT FROM ideas WHERE author=$1 AND id=$2)",
            )
            .bind(&a.actor)
            .bind(link)
            .fetch_one(&mut *a.tx)
            .await?)
    {
        return Err(Error::Invalid);
    }
    let mut versions = old["versions"].as_array().cloned().unwrap_or_default();
    if versions.len() >= 50 {
        return Err(Error::Conflict);
    }
    versions.push(json!(n));
    Ok(json!({"stage":"draft","versions":versions,"input":n}))
}
async fn record(
    a: &mut auth::Access,
    id: &str,
    version: i64,
    action: &str,
    state: &Value,
) -> Api<Value> {
    let digest = hash(state.to_string());
    sqlx::query("INSERT INTO idea_events(tenant,project,id,version,actor,action,digest) VALUES($1,$2,$3,$4,$5,$6,$7)").bind(TENANT).bind(PROJECT).bind(id).bind(version).bind(&a.actor).bind(action).bind(&digest).execute(&mut *a.tx).await?;
    let receipt = json!({"id":id,"version":version,"digest":digest});
    a.audit(&format!("factory.idea.{action}"), receipt.clone())
        .await?;
    Ok(receipt)
}
async fn change(State(app): State<App>, h: HeaderMap, Json(b): Json<Command>) -> Api<Json<Value>> {
    csrf(&h)?;
    let mut a = member(&app, &h).await?;
    if b.version < 0 || b.id.is_none() != (b.version == 0) || !safe(&b.data.to_string(), 16000) {
        return Err(Error::Invalid);
    }
    let req = json!({"idea":hash(json!(b).to_string())});
    if let Some(v) = a.previous(&b.key, &req).await? {
        return Ok(Json(v));
    }
    let generation: i64 = sqlx::query_scalar("SELECT version FROM projects WHERE open FOR SHARE")
        .fetch_optional(&mut *a.tx)
        .await?
        .ok_or(Error::Conflict)?;
    let (id, owner, old) = if let Some(id) = &b.id {
        let (author, s): (String, Value) =
            sqlx::query_as("SELECT author,state FROM ideas WHERE id=$1 AND version=$2 FOR UPDATE")
                .bind(id)
                .bind(b.version)
                .fetch_optional(&mut *a.tx)
                .await?
                .ok_or(Error::Conflict)?;
        (id.clone(), author, s)
    } else {
        if b.action != "save" {
            return Err(Error::Invalid);
        }
        let id: String = sqlx::query_scalar("SELECT gen_random_uuid()::text")
            .fetch_one(&mut *a.tx)
            .await?;
        (id, a.actor.clone(), Value::Null)
    };
    let own = a.role == "operator" && owner == a.actor;
    let version = b.version + 1;
    let mut next = match b.action.as_str() {
        "save" if own => edit(&mut a, &b, &old).await?,
        "delete" if own => {
            sqlx::query("DELETE FROM ideas WHERE id=$1")
                .bind(&id)
                .execute(&mut *a.tx)
                .await?;
            let r = json!({"id":id,"deleted":true});
            a.audit("factory.idea.delete", r.clone()).await?;
            return a.finish(&b.key, req, r).await;
        }
        _ => return Err(Error::Forbidden),
    };
    next["generation"] = json!(generation);
    if b.version == 0 {
        sqlx::query(
            "INSERT INTO ideas(tenant,project,id,version,state,author) VALUES($1,$2,$3,1,$4,$5)",
        )
        .bind(TENANT)
        .bind(PROJECT)
        .bind(&id)
        .bind(&next)
        .bind(&owner)
        .execute(&mut *a.tx)
        .await?;
    } else {
        sqlx::query("UPDATE ideas SET state=$1,version=$2,changed=clock_timestamp() WHERE id=$3")
            .bind(&next)
            .bind(version)
            .bind(&id)
            .execute(&mut *a.tx)
            .await?;
    }
    let receipt = record(&mut a, &id, version, &b.action, &next).await?;
    a.finish(&b.key, req, receipt).await
}
