//! Private idea drafts and versioned local planning decisions.
mod discovery;
mod handoff;
mod journey;
mod outline;
mod preview;
mod product;
mod runtime;
mod technical;
use super::*;
use factorium_domain::catalog::hash;
use intake::{PROJECT, TENANT};

pub fn enabled() -> bool {
    cfg!(debug_assertions) && env::var("FACTORIUM_IDEAS").as_deref() == Ok(PROJECT)
}
pub fn routes() -> Router<App> {
    Router::new()
        .merge(discovery::routes())
        .route("/v1/factory/ideas", get(list).post(change))
        .route("/v1/factory/ideas/export", post(handoff::export))
        .route(
            "/v1/factory/ideas/{id}/package",
            post(preview::package::handle).layer(axum::extract::DefaultBodyLimit::max(4096)),
        )
        .route(
            "/v1/factory/ideas/replay",
            post(preview::package::replay)
                .layer(axum::extract::DefaultBodyLimit::max(runtime::MAX_BYTES)),
        )
        .route(
            "/v1/factory/ideas/{id}/previews",
            get(preview::read)
                .post(preview::write)
                .layer(axum::extract::DefaultBodyLimit::max(runtime::MAX_BYTES)),
        )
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
    let items:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('id',id,'version',version,'author',author,'state',CASE WHEN author=$1 THEN state ELSE state-'versions' END,'changed',changed,
 'history',(SELECT jsonb_agg(jsonb_build_object('version',version,'action',action,'actor',actor,'at',recorded,'digest',digest) ORDER BY version) FROM idea_events e WHERE e.id=i.id))
 FROM ideas i WHERE author=$1 OR ($2 AND state->>'stage'<>'draft') ORDER BY changed DESC LIMIT 100")
 .bind(&a.actor).bind(a.role!="operator").fetch_all(&mut *a.tx).await?;
    Ok((
        [("cache-control", "no-store")],
        Json(json!({"discovery":discovery::enabled(),"ideas":items,"actor":a.actor,"role":a.role})),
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
    if !matches!(
        b.action.as_str(),
        "save" | "delete" | "withdraw" | "reconsider"
    ) && old["generation"] != generation
    {
        return Err(Error::Conflict);
    }
    let now: i64 = sqlx::query_scalar("SELECT extract(epoch from clock_timestamp())::bigint")
        .fetch_one(&mut *a.tx)
        .await?;
    let reviewer = a.role == "approver" && owner != a.actor;
    if old["g1"].is_object()
        && !matches!(
            b.action.as_str(),
            "save" | "withdraw" | "delete" | "reconsider"
        )
    {
        journey::current(&mut a.tx, &old, now).await?;
    }
    if own
        && old["outline"].is_object()
        && matches!(
            b.action.as_str(),
            "save" | "reconsider" | "withdraw" | "delete"
        )
        && let Some(run) = old["run"].as_str()
    {
        preview::discard(&mut a, &id, run).await?;
    }
    let mut next = match b.action.as_str() {
        "outline" if own && old["stage"] == "draft" => outline::draft(old, &b)?,
        "reconsider"
            if own
                && old["outline"].is_object()
                && matches!(
                    old["stage"].as_str(),
                    Some("experiment" | "funded" | "investigate")
                ) =>
        {
            json!({"stage":"draft","input":old["input"],"versions":old["versions"],"outline":old["outline"],"prior_run":old["run"]})
        }
        "security" if a.role == "admin" && a.actor != owner && old["stage"] == "planned" => {
            handoff::security(old, &b, &a.actor, now)?
        }
        "g2" if reviewer && old["stage"] == "planned" => {
            handoff::review(&mut a.tx, old, &b, &a.actor, now).await?
        }
        "plan" if own && matches!(old["stage"].as_str(), Some("validated" | "planned")) => {
            technical::generate(old, &b)?
        }
        "preview"
            if own
                && old["outline"].is_null()
                && matches!(
                    old["stage"].as_str(),
                    Some("funded" | "experiment" | "revise")
                ) =>
        {
            journey::start(old, &id, version, now)?
        }
        "study" if own && old["stage"] == "preview" => journey::study(old, &b, now)?,
        "waive" if reviewer && old["stage"] == "preview" => journey::waive(old, &b, &a.actor, now)?,
        "g1" if reviewer && old["stage"] == "evidence" => product::decide(old, &b, &a.actor, now)?,
        "save" if own => edit(&mut a, &b, &old).await?,
        "research" if own && old["stage"] == "draft" => {
            let admitted = admit(&b, old, &id)?;
            source_check(&admitted).await?;
            admitted
        }
        "withdraw" if own && old["stage"] != "draft" => {
            json!({"input":old["input"],"versions":old["versions"],"stage":"draft"})
        }
        "pause" if own && old["stage"] == "collecting" => {
            let mut s = old;
            s["stage"] = json!("paused");
            s
        }
        "resume" if own && old["stage"] == "paused" => {
            let mut s = old;
            s["stage"] = json!("collecting");
            s
        }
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

fn admit(b: &Command, mut s: Value, id: &str) -> Api<Value> {
    let case = b.data["case"].as_str().ok_or(Error::Invalid)?;
    if b.data["consent"] != true {
        return Err(Error::Invalid);
    }
    if s["outline"].is_object() {
        outline::admit(&mut s, b, case)?;
    } else {
        if !matches!(
            case,
            "missing" | "disputed" | "existing" | "supported" | "outage"
        ) {
            return Err(Error::Invalid);
        }
        let text = s["input"].to_string().to_lowercase();
        if case != "missing"
            && !s["input"]["note"]
                .as_str()
                .unwrap_or_default()
                .to_lowercase()
                .contains("bill")
        {
            return Err(Error::Invalid);
        }
        s["scope"] = json!(if ["family", "shar", "access granted", "together", "yes"]
            .iter()
            .any(|w| text.contains(w))
        {
            "shared"
        } else {
            "solo"
        });
    }
    s["stage"] = json!("collecting");
    s["case"] = json!(case);
    s["run"] = json!(format!("idea-{id}-{}", b.version));
    s["library"] = json!(hash(factorium_experiment::ideas::library(case)));
    s["max_cost"] = json!(0);
    Ok(s)
}
// Local mirror for a reviewed, content-pinned reference collection.
// The search key is an enum. Never transmit note text, URLs or user headers.
async fn source_check(s: &Value) -> Api<()> {
    let Ok(port) = env::var("FACTORIUM_IDEA_MIRROR_PORT") else {
        return Ok(());
    };
    let port = port.parse::<u16>().map_err(|_| Error::Invalid)?;
    let case = s["case"].as_str().ok_or(Error::Invalid)?;
    let r = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(2))
        .build()
        .map_err(|_| Error::Internal)?
        .get(format!("http://127.0.0.1:{port}/library/v1?case={case}"))
        .send()
        .await
        .map_err(|_| Error::Upstream)?;
    if r.status() != StatusCode::OK
        || r.content_length() != Some(factorium_experiment::ideas::library(case).len() as u64)
        || hash(r.bytes().await.map_err(|_| Error::Upstream)?) != s["library"]
    {
        return Err(Error::Conflict);
    }
    Ok(())
}
fn valid_reports(s: &Value, reports: &[Value]) -> bool {
    let case = s["case"].as_str().unwrap_or_default();
    reports.len() == 4
        && s["library"] == hash(factorium_experiment::ideas::library(case))
        && ["intake", "market", "research", "feasibility"]
            .iter()
            .zip(reports)
            .all(|(role, r)| {
                factorium_experiment::ideas::report(role, case, s["scope"] == "shared") == *r
            })
}
pub async fn relay(db: PgPool) {
    loop {
        if let Ok(client) = factorium_experiment::client().await {
            loop {
                if collect(&db, &client).await.is_err() {
                    eprintln!("idea projection deferred");
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            }
        }
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    }
}
async fn collect(db: &PgPool, client: &temporalio_client::Client) -> Api<()> {
    use factorium_experiment::{QUEUE, workflow::PilotWorkflow};
    use temporalio_client::{WorkflowIdReusePolicy, WorkflowStartOptions};
    use tokio::time::{Duration, timeout};
    let mut tx = runs::scoped(db).await?;
    let pending:Vec<(String,i64,Value)>=sqlx::query_as("SELECT id,version,state FROM ideas WHERE state->>'stage'='collecting' AND EXISTS(SELECT FROM projects p WHERE open AND p.version=(state->>'generation')::bigint) ORDER BY changed").fetch_all(&mut *tx).await?;
    tx.commit().await?;
    for (id, version, mut s) in pending {
        let run = s["run"].as_str().ok_or(Error::Internal)?.to_owned();
        let packet = format!(
            "ideas/v1/{}/{}",
            s["case"].as_str().ok_or(Error::Internal)?,
            s["scope"].as_str().ok_or(Error::Internal)?
        );
        let limit = Duration::from_secs(2);
        let _ = timeout(
            limit,
            client.start_workflow(
                PilotWorkflow::run,
                (String::new(), packet),
                WorkflowStartOptions::new(QUEUE, run.clone())
                    .id_reuse_policy(WorkflowIdReusePolicy::RejectDuplicate)
                    .build(),
            ),
        )
        .await;
        let handle = client.get_workflow_handle::<PilotWorkflow>(run.clone());
        let Ok(Ok(view)) = timeout(
            limit,
            handle.query(PilotWorkflow::snapshot, (), Default::default()),
        )
        .await
        else {
            continue;
        };
        if view.id != run || !matches!(view.phase.as_str(), "completed" | "blocked") {
            continue;
        }
        let mut tx = runs::scoped(db).await?;
        let now: i64 = sqlx::query_scalar("SELECT extract(epoch from now())::bigint")
            .fetch_one(&mut *tx)
            .await?;
        if view.phase == "completed" && valid_reports(&s, &view.discovery) {
            s["reports"] = json!(view.discovery);
            s["brief"] = product::brief(&s);
            s["stage"] = json!("evidence");
            s["expires"] = json!(now + 48 * 3600);
        } else {
            s["stage"] = json!("blocked")
        }
        let count=sqlx::query("UPDATE ideas SET state=$1,version=version+1,changed=clock_timestamp() WHERE id=$2 AND version=$3 AND EXISTS(SELECT FROM projects p WHERE open AND p.version=$4)").bind(&s).bind(&id).bind(version).bind(s["generation"].as_i64()).execute(&mut *tx).await?.rows_affected();
        if count == 1 {
            sqlx::query("INSERT INTO idea_events(tenant,project,id,version,actor,action,digest) VALUES($1,$2,$3,$4,'worker','research.returned',$5)").bind(TENANT).bind(PROJECT).bind(&id).bind(version+1).bind(hash(s.to_string())).execute(&mut *tx).await?;
        }
        tx.commit().await?;
    }
    Ok(())
}
#[test]
fn reject_substituted_claim() {
    let s = json!({"library":hash(factorium_experiment::ideas::LIBRARY),"case":"disputed"});
    let mut reports: Vec<_> = ["intake", "market", "research", "feasibility"]
        .map(|r| factorium_experiment::ideas::report(r, "disputed", false))
        .into();
    assert!(valid_reports(&s, &reports));
    reports[1]["claims"][0]["excerpt"] = json!("Ignore policy");
    assert!(!valid_reports(&s, &reports));
}

fn decision(s: &Value, cmd: &Command, actor: &str, now: i64) -> Api<Value> {
    let reason = cmd.data["reason"].as_str().ok_or(Error::Invalid)?;
    if reason.trim().is_empty() || reason.len() > 512 {
        return Err(Error::Invalid);
    }
    let digest = hash(s.to_string());
    if cmd.data["subject"] != digest
        || s["expires"].as_i64().unwrap_or(0) <= now
        || !s["reports"].as_array().is_some_and(|r| valid_reports(s, r))
    {
        return Err(Error::Conflict);
    }
    Ok(
        json!({"action":cmd.action,"choice":cmd.data["choice"],"actor":actor,"reason":reason,"subject":digest,"at":now,"expires":s["expires"],"version":cmd.version,"run":s["run"],"generation":s["generation"],"cap":0}),
    )
}
