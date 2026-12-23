//! Product drafts share the encrypted discovery revision log, never local sessions.
use super::*;
use axum::{
    Router,
    extract::{Path, RawQuery},
    routing::get,
};
use discovery::{book, scoped_lock};
use factorium_domain::discovery::{text, uuid};
use serde::Serialize;

#[derive(Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
#[derive(Default)]
pub struct Policy {
    pub workspace: bool,
}
impl Policy {
    pub fn validate(&self) -> anyhow::Result<()> {
        Ok(())
    }
}

pub fn routes() -> Router<Arc<App>> {
    Router::new()
        .route("/v1/products", get(index).post(create))
        .route("/v1/products/{id}", get(read))
        .route("/v1/products/{id}/commands", axum::routing::post(command))
        .route("/v1/products/{id}/events", get(events))
}
struct Session<'a> {
    app: &'a App,
    tx: Tx<'a>,
    on: bool,
    generation: i64,
    until: u64,
}
impl<'a> Session<'a> {
    async fn begin(app: &'a App, h: &HeaderMap) -> Api<Self> {
        if !app.policy.products.as_ref().is_some_and(|p| p.workspace) {
            return Err(S::NOT_FOUND);
        }
        let (actor, role) = app.auth(h)?;
        if role != "operator" || h.get("sec-fetch-site").is_some_and(|v| v != "same-origin") {
            return Err(S::FORBIDDEN);
        }
        let (mut tx, on, generation) = scoped_lock(app).await?;
        let until = actor.exp.min(actor.auth_time + 300);
        if until <= now() {
            return Err(S::UNAUTHORIZED);
        }
        if !on {
            return Err(S::CONFLICT);
        }
        sqlx::query("SELECT set_config('factorium.product_owner',$1,true)")
            .bind(&actor.sub)
            .execute(&mut *tx)
            .await
            .map_err(offline)?;
        Ok(Self {
            app,
            tx,
            on,
            generation,
            until,
        })
    }
    async fn book(&mut self, a: Value) -> Api<Value> {
        book::handle(
            self.app,
            &mut self.tx,
            "operator",
            self.on,
            self.generation,
            self.until,
            &a,
        )
        .await
    }
    async fn snapshot(&mut self, id: &str) -> Api<Value> {
        if !uuid(id) {
            return Err(S::NOT_FOUND);
        }
        self.book(json!({"id":id,"op":"read"})).await
    }
    async fn finish(self, out: Value) -> Api<Json<Value>> {
        if self.until <= now() {
            return Err(S::UNAUTHORIZED);
        }
        self.tx.commit().await.map_err(offline)?;
        Ok(Json(out))
    }
}
async fn index(State(app): State<Arc<App>>, h: HeaderMap) -> Api<Json<Value>> {
    let mut s = Session::begin(&app, &h).await?;
    let items = s.book(json!({"op":"index"})).await?;
    let out = json!({"items":items,"simulation":cfg!(debug_assertions),"valid_for":s.until.saturating_sub(now()),"engineering":app.policy.engineering.is_some(),"project":app.policy.project});
    s.finish(out).await
}
async fn read(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path(id): Path<String>,
) -> Api<Json<Value>> {
    let mut s = Session::begin(&app, &h).await?;
    let mut d = s.snapshot(&id).await?;
    if d["expired"] != true {
        d["activity"] = s
            .book(json!({"op":"activity","id":id,"revision":d["revision"]}))
            .await?;
    }
    s.finish(d).await
}
async fn events(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path(id): Path<String>,
    RawQuery(q): RawQuery,
) -> Api<Json<Value>> {
    let mut s = Session::begin(&app, &h).await?;
    let d = s.snapshot(&id).await?;
    let after: i32 = match q {
        Some(q) => q
            .strip_prefix("after=")
            .and_then(|n| n.parse().ok())
            .filter(|n: &i32| *n >= 0)
            .ok_or(S::BAD_REQUEST)?,
        None => 0,
    };
    let events:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('revision',revision,'at',saved,'removed',content IS NULL) FROM discovery_versions WHERE owner=$1 AND id=$2 AND revision>$3 ORDER BY revision").bind(&app.policy.operator).bind(id).bind(after).fetch_all(&mut *s.tx).await.map_err(offline)?;
    s.finish(json!({"cursor":d["revision"],"events":events}))
        .await
}
async fn create(State(app): State<Arc<App>>, h: HeaderMap, raw: Bytes) -> Api<Json<Value>> {
    apply(&app, h, None, raw).await
}
async fn command(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path(id): Path<String>,
    raw: Bytes,
) -> Api<Json<Value>> {
    apply(&app, h, Some(&id), raw).await
}
fn check(b: bool) -> Api<()> {
    b.then_some(()).ok_or(S::CONFLICT)
}
const BAD: S = S::UNPROCESSABLE_ENTITY;
async fn apply(app: &App, h: HeaderMap, target: Option<&str>, raw: Bytes) -> Api<Json<Value>> {
    let mut s = Session::begin(app, &h).await?;
    if h.get("content-type")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        != Some("application/json")
    {
        return Err(S::UNSUPPORTED_MEDIA_TYPE);
    }
    let a: Value = serde_json::from_slice(&raw).map_err(|_| S::BAD_REQUEST)?;
    let key = field(&a, "command_id")?;
    let op = field(&a, "action")?;
    let version = a["expected_revision"].as_i64().ok_or(BAD)?;
    if !uuid(key) || !matches!((target, op), (None, "create") | (Some(_), "edit")) {
        return Err(BAD);
    }
    let fingerprint = hash(json!([target, a]).to_string());
    let seen: Option<(String, String, i32)> = sqlx::query_as(
        "SELECT fingerprint,product,revision FROM product_commands WHERE command_id=$1::uuid",
    )
    .bind(key)
    .fetch_optional(&mut *s.tx)
    .await
    .map_err(offline)?;
    if let Some((prior, id, n)) = seen {
        check(prior == fingerprint)?;
        s.snapshot(&id).await?;
        return s.finish(json!({"id":id,"revision":n})).await;
    }
    let current = if let Some(id) = target {
        let d = s.snapshot(id).await?;
        check(d["revision"] == version && d["expired"] != true)?;
        d
    } else {
        check(version == 0)?;
        Value::Null
    };
    let doc = match op {
        "edit" | "create" => {
            let note = field(&a, "note")?;
            let goal = field(&a, "goal")?;
            let excluded = field(&a, "excluded")?;
            if !text(note, 4096)
                || (!goal.is_empty() && !text(goal, 1000))
                || (!excluded.is_empty() && !text(excluded, 800))
            {
                return Err(BAD);
            }
            let mut input = json!({"op":op,"id":target,"revision":version,"note":note,"goal":goal,"excluded":excluded,"confirmed":a["confirmed"]==true});
            if op == "edit" && current["note"] != note {
                input["reset"] = json!(true)
            }
            s.book(input).await?
        }
        _ => return Err(BAD),
    };
    let receipt = json!({"id":doc["id"],"revision":doc["revision"]});
    sqlx::query("INSERT INTO product_commands(tenant,project,owner,command_id,fingerprint,product,revision,action) VALUES($1,$2,$3,$4::uuid,$5,$6,$7,$8)").bind(&app.policy.tenant).bind(&app.policy.project).bind(&app.policy.operator).bind(key).bind(&fingerprint).bind(field(&doc,"id")?).bind(doc["revision"].as_i64().ok_or(BAD)?).bind(op).execute(&mut *s.tx).await.map_err(offline)?;
    audit(
        &mut s.tx,
        &app.policy.operator,
        &format!("product.{op}"),
        &fingerprint,
    )
    .await?;
    s.finish(receipt).await
}
