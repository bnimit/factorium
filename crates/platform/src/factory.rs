//! Project intake within one existing, authorized workspace.
use super::*;
use factorium_domain::catalog::{self, hash};
use intake::{PROJECT, TENANT};

pub fn routes() -> Router<App> {
    Router::new().route("/v1/factory", get(index).post(create))
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Source {
    repo: i64,
    number: i64,
    revision: i64,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Intake {
    key: String,
    onboarding: std::collections::BTreeMap<String, String>,
    synthetic: bool,
    repository: String,
    title: String,
    problem: String,
    criteria: String,
    constraints: String,
    notes: String,
    profile: String,
    cap: i64,
    source: Option<Source>,
}
fn repository(input: &str) -> Api<String> {
    let raw = input.trim();
    let raw = raw.strip_prefix("https://github.com/").unwrap_or(raw);
    let raw = raw.strip_suffix('/').unwrap_or(raw);
    let name = raw.strip_suffix(".git").unwrap_or(raw);
    let (owner, repo) = name.split_once('/').ok_or(Error::Invalid)?;
    if owner.len() > 39
        || [owner, repo].iter().any(|s| {
            s.is_empty()
                || s.len() > 100
                || matches!(*s, "." | "..")
                || !s
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        })
    {
        return Err(Error::Invalid);
    }
    Ok(name.to_string())
}
fn checklist() -> Value {
    serde_json::from_str(include_str!("../../../config/onboarding.json"))
        .expect("onboarding contract")
}

fn ready(brief: &Value) -> Api<()> {
    let contract = checklist();
    let fields: Vec<_> = contract
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|g| g["fields"].as_array().unwrap())
        .collect();
    let items = &brief["onboarding"];
    if brief["synthetic"] != true
        || items.as_object().is_none_or(|m| m.len() != fields.len())
        || fields.iter().any(|f| {
            items[f["id"].as_str().unwrap()]
                .as_str()
                .is_none_or(|v| v.trim().is_empty() || v.contains('\0') || v.len() > 1200)
        })
    {
        return Err(Error::Invalid);
    }
    let text = brief.to_string();
    if [
        "-----BEGIN",
        "github_pat_",
        "ghp_",
        "sk-ant-",
        "sk-proj-",
        "AKIA",
    ]
    .iter()
    .any(|v| text.contains(v))
    {
        return Err(Error::Invalid);
    }
    Ok(())
}

const MEMBERS: &[&str] = &["operator", "approver", "editor", "admin"];
async fn index(State(app): State<App>, h: HeaderMap) -> Api<impl IntoResponse> {
    let mut a = access(&app, &h, PROJECT, MEMBERS).await?;
    let (open, generation): (bool, i64) = sqlx::query_as("SELECT open,version FROM projects")
        .fetch_one(&mut *a.tx)
        .await?;
    let policy = policy::active(&mut a.tx).await?;
    let rows:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('id',f.issue,'digest',digest,'brief',snapshot,'created',created,'author',author)
 FROM factory_projects f JOIN revisions USING(tenant,project,issue,revision) ORDER BY created DESC LIMIT 100").fetch_all(&mut *a.tx).await?;
    Ok((
        [("cache-control", "no-store")],
        Json(
            json!({"open":open,"generation":generation,"role":a.role,"actor":a.actor,"cap":policy["cap"],"projects":rows}),
        ),
    ))
}
async fn create(
    State(app): State<App>,
    h: HeaderMap,
    Json(mut body): Json<Intake>,
) -> Api<Json<Value>> {
    csrf(&h)?;
    let mut a = access(&app, &h, PROJECT, &["operator"]).await?;
    if a.tenant != TENANT {
        return Err(Error::Forbidden);
    }
    body.repository = repository(&body.repository)?;
    for (s, max, required) in [
        (&body.title, 140, true),
        (&body.problem, 4096, true),
        (&body.criteria, 4096, true),
        (&body.constraints, 2048, false),
        (&body.notes, 16384, false),
    ] {
        if (required && s.trim().is_empty()) || s.len() > max || s.contains('\0') {
            return Err(Error::Invalid);
        }
    }
    let key = std::mem::take(&mut body.key);
    let request = json!({"factory":hash(json!(body).to_string())});
    if let Some(v) = a.previous(&key, &request).await? {
        return Ok(Json(v));
    }
    let mut brief = json!(body);
    brief.as_object_mut().unwrap().remove("key");
    if let Some(s) = &body.source {
        brief["source"] = github::intake_source(
            &app,
            &mut a.tx,
            s.repo,
            &body.repository,
            s.number,
            s.revision,
        )
        .await?;
    }
    let open: bool = sqlx::query_scalar("SELECT open FROM projects FOR SHARE")
        .fetch_one(&mut *a.tx)
        .await?;
    let policy = policy::active(&mut a.tx).await?;
    if !open {
        return Err(Error::Conflict);
    }
    if body.cap > policy["cap"].as_i64().ok_or(Error::Internal)? {
        return Err(Error::Invalid);
    }
    catalog::plan(
        &catalog::GRAPH,
        &body.profile,
        "isolated_fixture",
        json!({"cap":body.cap}),
    )
    .map_err(|_| Error::Invalid)?;
    ready(&brief)?;
    let digest = hash(brief.to_string());
    let id:String=sqlx::query_scalar("INSERT INTO revisions VALUES($1,$2,'brief-'||gen_random_uuid()::text,1,$3,$4) RETURNING issue")
 .bind(TENANT).bind(PROJECT).bind(&digest).bind(brief).fetch_one(&mut *a.tx).await?;
    sqlx::query("INSERT INTO factory_projects(tenant,project,issue,author) VALUES($1,$2,$3,$4)")
        .bind(TENANT)
        .bind(PROJECT)
        .bind(&id)
        .bind(&a.actor)
        .execute(&mut *a.tx)
        .await?;
    let reply = json!({"id":id,"digest":digest});
    a.audit("factory.intake", reply.clone()).await?;
    a.finish(&key, request, reply).await
}
