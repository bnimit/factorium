//! Project intake within one existing, authorized workspace.
use super::*;
use factorium_domain::catalog::{self, hash};
use intake::{PROJECT, TENANT};

pub fn routes() -> Router<App> {
    Router::new()
        .route("/v1/factory", get(index).post(create))
        .route("/v1/factory/demo", get(demo).post(session))
        .route("/v1/factory/runs", post(launch))
        .route("/v1/factory/decision", post(decide))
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
    if brief["criteria"]
        .as_str()
        .is_none_or(|v| v.lines().filter(|c| !c.trim().is_empty()).count() > 32)
        || brief["synthetic"] != true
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
    let runs:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('id',id,'brief',issue,'phase',snapshot->>'phase','gate',snapshot->>'gate','changed',changed,'settled',(SELECT coalesce(sum(billed),0) FROM calls c WHERE c.id=r.id)) FROM runs r WHERE id LIKE 'factory-%' ORDER BY changed DESC LIMIT 100").fetch_all(&mut *a.tx).await?;
    let audit:Vec<Value>=sqlx::query_scalar("SELECT entry FROM audit_queue WHERE entry->>'action' LIKE 'factory.%' OR entry->>'run' LIKE 'factory-%' ORDER BY id DESC LIMIT 100").fetch_all(&mut *a.tx).await?;
    Ok((
        [("cache-control", "no-store")],
        Json(
            json!({"open":open,"generation":generation,"role":a.role,"actor":a.actor,"cap":policy["cap"],"ideas":ideas::enabled(),"products":std::env::var_os("FACTORIUM_PRODUCTS_ORIGIN").is_some(),"engineering":std::env::var_os("FACTORIUM_ENGINEERING_ORIGIN").is_some(),"projects":rows,"runs":runs,"audit":audit}),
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
    a.audit("factory.intake", json!({"issue":id,"digest":digest}))
        .await?;
    a.finish(&key, request, reply).await
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Launch {
    key: String,
    brief: String,
    digest: String,
    generation: i64,
}
async fn launch(State(app): State<App>, h: HeaderMap, Json(b): Json<Launch>) -> Api<Json<Value>> {
    csrf(&h)?;
    let mut a = access(&app, &h, PROJECT, &["operator"]).await?;
    let request = json!({"launch":b});
    if let Some(v) = a.previous(&b.key, &request).await? {
        return Ok(Json(v));
    }
    let brief:Value=sqlx::query_scalar("SELECT snapshot FROM factory_projects JOIN revisions USING(tenant,project,issue,revision) WHERE issue=$1 AND digest=$2").bind(&b.brief).bind(&b.digest).fetch_optional(&mut *a.tx).await?.ok_or(Error::Conflict)?;
    ready(&brief)?;
    let src = &brief["source"];
    if !src.is_null() {
        let checked = github::intake_source(
            &app,
            &mut a.tx,
            src["repo"].as_i64().ok_or(Error::Invalid)?,
            brief["repository"].as_str().ok_or(Error::Invalid)?,
            src["number"].as_i64().ok_or(Error::Invalid)?,
            src["revision"].as_i64().ok_or(Error::Invalid)?,
        )
        .await?;
        if &checked != src {
            return Err(Error::Conflict);
        }
    }
    let generation: Option<i64> =
        sqlx::query_scalar("SELECT version FROM projects WHERE open FOR UPDATE")
            .fetch_optional(&mut *a.tx)
            .await?;
    if a.tenant != TENANT || generation != Some(b.generation) || hash(brief.to_string()) != b.digest
    {
        return Err(Error::Conflict);
    }
    let policy = policy::active(&mut a.tx).await?;
    let cap = brief["cap"].as_i64().ok_or(Error::Invalid)?;
    if cap > policy["cap"].as_i64().ok_or(Error::Internal)? {
        return Err(Error::Conflict);
    }
    let pins: Value = sqlx::query_scalar("SELECT jsonb_object_agg(role,active) FROM agent_heads")
        .fetch_one(&mut *a.tx)
        .await?;
    let inputs = json!({"factory":b.digest,"cap":cap,"roles":pins,"policy":policy["digest"],"generation":generation});
    let plan = catalog::plan(
        &catalog::GRAPH,
        brief["profile"].as_str().ok_or(Error::Invalid)?,
        "isolated_fixture",
        inputs,
    )
    .map_err(|_| Error::Invalid)?;
    let id:String=sqlx::query_scalar("INSERT INTO runs(tenant,project,id,issue,revision,owner,pins,policy,cap,plan) VALUES($1,$2,'factory-'||gen_random_uuid()::text,$3,1,$4,$5,$6,$7,$8) ON CONFLICT DO NOTHING RETURNING id")
 .bind(TENANT).bind(PROJECT).bind(&b.brief).bind(&a.actor).bind(&pins).bind(&policy).bind(cap).bind(&plan).fetch_optional(&mut *a.tx).await?.ok_or(Error::Conflict)?;
    let result = json!({"id":id,"brief":b.brief,"plan":plan["digest"]});
    a.audit(
        "factory.launched",
        json!({"run":id,"issue":b.brief,"digest":plan["digest"]}),
    )
    .await?;
    a.emit("run.requested", result.clone()).await?;
    a.finish(&b.key, request, result).await
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Review {
    key: String,
    run: String,
    subject: String,
    expected: i64,
    action: String,
    reason: String,
}
async fn decide(State(app): State<App>, h: HeaderMap, Json(b): Json<Review>) -> Api<Json<Value>> {
    csrf(&h)?;
    let cancel = b.action == "cancel";
    if !matches!(b.action.as_str(), "approve" | "reject" | "cancel")
        || b.reason.trim().is_empty()
        || b.reason.len() > 512
    {
        return Err(Error::Invalid);
    }
    let mut a = access(
        &app,
        &h,
        PROJECT,
        if cancel {
            &["admin", "operator"]
        } else {
            &["approver"]
        },
    )
    .await?;
    let request = json!({"review":hash(json!(b).to_string())});
    if let Some(v) = a.previous(&b.key, &request).await? {
        return Ok(Json(v));
    }
    let (open, generation): (bool, i64) =
        sqlx::query_as("SELECT open,version FROM projects FOR SHARE")
            .fetch_one(&mut *a.tx)
            .await?;
    let row:Value=sqlx::query_scalar("SELECT jsonb_build_object('gate',snapshot->'gate','generation',plan#>'{inputs,generation}','owner',owner,'author',author,'valid',expires>clock_timestamp() AND observed>now()-interval '30 seconds','packet',snapshot->'packet','reports',snapshot->'reports')
 FROM runs r JOIN factory_projects USING(tenant,project,issue) WHERE id=$1 AND version=$2 AND snapshot->>'phase'='waiting' AND snapshot->>'subject'=$3 FOR UPDATE OF r")
 .bind(&b.run).bind(b.expected).bind(&b.subject).fetch_optional(&mut *a.tx).await?.ok_or(Error::Conflict)?;
    if !cancel && (row["owner"] == a.actor || row["author"] == a.actor) {
        return Err(Error::Forbidden);
    }
    let gate = row["gate"].as_str().ok_or(Error::Conflict)?;
    if b.action == "approve" {
        if row["packet"]["gate"] != gate
            || row["packet"]["reports"] != row["reports"]
            || hash(json!([b.run, row["packet"]]).to_string()) != b.subject
            || !open
            || row["valid"] != true
            || row["generation"] != generation
        {
            return Err(Error::Conflict);
        }
        let reports = row["reports"].as_array().ok_or(Error::Conflict)?;
        let proofs: Vec<(String, String)> =
            sqlx::query_as("SELECT role,proof FROM calls WHERE id=$1 AND billed IS NOT NULL")
                .bind(&b.run)
                .fetch_all(&mut *a.tx)
                .await?;
        if reports.len()
            != match gate {
                "G1" => 5,
                "G2" => 8,
                "G3" => 19,
                _ => return Err(Error::Conflict),
            }
            || proofs.len() != reports.len()
            || !reports.iter().all(|r| {
                proofs
                    .iter()
                    .any(|(role, proof)| r["role"] == *role && hash(r.to_string()) == *proof)
            })
        {
            return Err(Error::Conflict);
        }
    }
    sqlx::query_scalar::<_,String>("INSERT INTO factory_reviews(tenant,project,id,subject,gate,actor,generation,action,reason) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9) ON CONFLICT DO NOTHING RETURNING id")
 .bind(TENANT).bind(PROJECT).bind(&b.run).bind(&b.subject).bind(gate).bind(&a.actor).bind(generation).bind(&b.action).bind(&b.reason).fetch_optional(&mut *a.tx).await?.ok_or(Error::Conflict)?;
    let reply = json!({"run":b.run,"subject":b.subject,"gate":gate,"action":b.action});
    a.audit(
        "factory.review",
        json!({"run":b.run,"subject":b.subject,"gate":gate,"outcome":b.action}),
    )
    .await?;
    a.finish(&b.key, request, reply).await
}

fn disposable(app: &App) -> bool {
    cfg!(debug_assertions)
        && app.github.is_none()
        && std::env::var("FACTORIUM_FACTORY_DEMO").as_deref() == Ok("ephemeral")
}
async fn demo(State(app): State<App>) -> Json<Value> {
    Json(json!({"enabled":disposable(&app)}))
}
async fn session(
    State(app): State<App>,
    h: HeaderMap,
    Json(body): Json<Value>,
) -> Api<axum::response::Response> {
    csrf(&h)?;
    let actor = body["actor"].as_str().ok_or(Error::Invalid)?;
    if !disposable(&app) || !matches!(actor, "operator" | "maintainer") {
        return Err(Error::Forbidden);
    }
    let mut tx = app.db.begin().await?;
    let nonce: String = sqlx::query_scalar("SELECT gen_random_uuid()::text")
        .fetch_one(&mut *tx)
        .await?;
    auth::issue(tx, actor, &nonce).await
}
