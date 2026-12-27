//! Product drafts share the encrypted discovery revision log, never local sessions.
use super::*;
#[path = "products/admission.rs"]
pub(super) mod admission;
#[path = "products/agents.rs"]
pub(crate) mod agents;
#[path = "products/architecture.rs"]
pub(super) mod architecture;
#[path = "products/authoring.rs"]
mod authoring;
#[path = "products/build.rs"]
pub(in crate::pilot) mod build;
#[path = "products/candidate.rs"]
mod candidate;
#[path = "products/contract.rs"]
mod contract;
#[path = "products/creation.rs"]
mod creation;
#[path = "products/creator.rs"]
mod creator;
#[path = "products/creator_preview.rs"]
mod creator_preview;
#[path = "products/definition.rs"]
pub(in crate::pilot) mod definition;
#[path = "products/delivery.rs"]
pub(crate) mod delivery;
#[path = "products/experiment.rs"]
pub(crate) mod experiment;
#[path = "products/export.rs"]
mod export;
#[path = "products/memory.rs"]
mod memory;
#[path = "products/previews.rs"]
mod previews;
#[path = "products/prompts.rs"]
mod prompts;
#[path = "products/research.rs"]
mod research;
#[path = "products/routing.rs"]
pub(crate) mod routing;
#[path = "products/tasks.rs"]
mod tasks;
#[path = "products/tools.rs"]
pub(crate) mod tools;
#[path = "products/trial_preview.rs"]
mod trial_preview;
#[path = "products/trial_versions.rs"]
mod trial_versions;
#[path = "products/trials.rs"]
pub(in crate::pilot) mod trials;
#[path = "products/verdicts.rs"]
mod verdicts;
#[path = "products/verification.rs"]
mod verification;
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
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub creator: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub trials: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trial_gate: Option<routing::ProductGate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub design_evaluator: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub work_model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub creation: Option<factorium_domain::creation::TrialV1>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agents: Option<agents::Policy>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub generation: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub preview: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delivery: Option<delivery::Destination>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub build_broker: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evaluator: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engineering_lead: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trial_build_cap_micros: Option<i64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<String>,
}
impl Policy {
    pub fn validate(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.sources.len() <= 8 && self.sources.iter().all(|s| research::endpoint(s).is_some())
        );
        anyhow::ensure!(
            self.trial_gate
                .as_ref()
                .is_none_or(|g| self.trials && g.valid())
        );
        anyhow::ensure!(self.trial_build_cap_micros.is_none_or(|v| v == 0));
        Ok(())
    }
}

pub fn routes() -> Router<Arc<App>> {
    Router::new()
        .merge(agents::routes())
        .merge(creation::routes())
        .merge(trials::routes())
        .merge(contract::routes())
        .merge(authoring::routes())
        .route(
            "/v1/products/{id}/creator-preview",
            axum::routing::post(creator_preview::command),
        )
        .route(
            "/v1/products/creator-render",
            axum::routing::post(creator_preview::render),
        )
        .route("/v1/products/{id}/iteration", get(tasks::iteration::view))
        .route(
            "/v1/products/{id}/source-render",
            axum::routing::post(tasks::iteration::render),
        )
        .route(
            "/v1/products/{id}/source-worker",
            axum::routing::post(tasks::parallel::worker),
        )
        .route(
            "/v1/products/{id}/source-integration",
            axum::routing::post(tasks::parallel::resolve),
        )
        .route(
            "/v1/products/{id}/source-checks",
            axum::routing::post(tasks::parallel::evaluate),
        )
        .route("/v1/products", get(index).post(create))
        .route(
            "/v1/products/engineering-review",
            get(admission::queue).post(decision),
        )
        .route("/v1/products/{id}", get(read))
        .route(
            "/v1/products/{id}/changes",
            get(tasks::view).post(tasks::apply),
        )
        .route(
            "/v1/products/{id}/build",
            get(build::status).post(build::request),
        )
        .route(
            "/v1/products/build-broker",
            axum::routing::post(build::broker),
        )
        .route(
            "/v1/products/evaluation",
            axum::routing::post(verdicts::evaluate),
        )
        .route(
            "/v1/products/{id}/preview",
            get(previews::view).post(previews::command),
        )
        .route(
            "/v1/products/preview-worker",
            axum::routing::post(previews::worker),
        )
        .route(
            "/v1/products/{id}/creator-export",
            get(export::creator_info).post(export::creator_download),
        )
        .route(
            "/v1/products/{id}/export",
            get(export::inspect).post(export::download),
        )
        .route(
            "/v1/products/{id}/delivery",
            get(delivery::status).post(delivery::request),
        )
        .route(
            "/v1/products/{id}/release-review",
            get(delivery::inspect).post(delivery::decide),
        )
        .route(
            "/v1/products/{id}/forge",
            axum::routing::post(delivery::worker),
        )
        .route("/v1/products/{id}/commands", axum::routing::post(command))
        .route("/v1/products/{id}/events", get(events))
}
enum Access {
    Owner,
    Lead,
    Builder,
    Evaluator,
    Maintainer,
    Courier,
    DesignLead,
    DesignEvaluator,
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
        Self::start(app, h, false).await
    }
    async fn start(app: &'a App, h: &HeaderMap, engineering: bool) -> Api<Self> {
        Self::authenticate(
            app,
            h,
            if engineering {
                Access::Lead
            } else {
                Access::Owner
            },
        )
        .await
    }
    async fn authenticate(app: &'a App, h: &HeaderMap, access: Access) -> Api<Self> {
        if !app.policy.products.as_ref().is_some_and(|p| p.workspace) {
            return Err(S::NOT_FOUND);
        }
        let actor = app.assertion(h)?;
        let broker = matches!(
            access,
            Access::Builder
                | Access::Evaluator
                | Access::Maintainer
                | Access::Courier
                | Access::DesignLead
                | Access::DesignEvaluator
        );
        let expected = if matches!(access, Access::Maintainer | Access::Courier) {
            let target = app
                .policy
                .products
                .as_ref()
                .and_then(|p| p.delivery.as_ref())
                .ok_or(S::FORBIDDEN)?;
            if matches!(access, Access::Maintainer) {
                &target.maintainer
            } else {
                &target.broker
            }
        } else if matches!(access, Access::DesignEvaluator | Access::DesignLead) {
            let p = app.policy.products.as_ref().ok_or(S::FORBIDDEN)?;
            if matches!(access, Access::DesignLead) {
                p.engineering_lead.as_ref()
            } else {
                p.design_evaluator.as_ref()
            }
            .ok_or(S::FORBIDDEN)?
        } else if matches!(access, Access::Evaluator) {
            app.policy
                .products
                .as_ref()
                .and_then(|p| p.evaluator.as_ref())
                .ok_or(S::FORBIDDEN)?
        } else if broker {
            app.policy
                .products
                .as_ref()
                .and_then(|p| p.build_broker.as_ref())
                .ok_or(S::FORBIDDEN)?
        } else if matches!(access, Access::Lead) {
            app.policy
                .products
                .as_ref()
                .and_then(|p| p.engineering_lead.as_ref())
                .ok_or(S::FORBIDDEN)?
        } else {
            &app.policy.operator
        };
        if &actor.sub != expected || h.get("sec-fetch-site").is_some_and(|v| v != "same-origin") {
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
            .bind(if broker {
                &app.policy.operator
            } else {
                &actor.sub
            })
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
        let mut d = self.book(json!({"id":id,"op":"read"})).await?;
        if d["creator"].is_object() {
            creator::refresh(self, &mut d).await?;
        }
        Ok(d)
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
    let out = json!({"trials":app.policy.products.as_ref().is_some_and(|p|p.trials),"creator":creator::enabled(&app),"sessions":cfg!(debug_assertions) && app.policy.discovery.as_ref().is_some_and(|d|d.sessions),"items":items,"build_review":app.policy.products.as_ref().is_some_and(|p|p.engineering_lead.is_some()&&p.trial_build_cap_micros==Some(0)),"generation":s.generation,"sources":app.policy.products.as_ref().unwrap().sources,"simulation":cfg!(debug_assertions),"valid_for":s.until.saturating_sub(now()),"engineering":app.policy.engineering.is_some(),"project":app.policy.project});
    s.finish(out).await
}
async fn read(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path(id): Path<String>,
) -> Api<Json<Value>> {
    let mut s = Session::begin(&app, &h).await?;
    let mut d = s.snapshot(&id).await?;
    if d["creator"].is_object() {
        check(creator::enabled(&app))?;
        d["creator"]
            .as_object_mut()
            .ok_or(BAD)?
            .remove("predecessor");
        d["creator"]["simulation"] = json!(creator::simulated(&app));
        d["creator"]["local_builder"] = json!(
            app.policy
                .products
                .as_ref()
                .is_some_and(|p| p.generation && p.build_broker.is_some())
        );
        d["creator"]["local_evaluator"] = json!(
            app.policy
                .products
                .as_ref()
                .is_some_and(|p| p.evaluator.is_some())
        );
        d["creator"]["design_review"] = json!(
            app.policy
                .products
                .as_ref()
                .is_some_and(|p| p.design_evaluator.is_some())
        );
        if creator::simulated(&app) {
            if let Some(pin) = app
                .policy
                .products
                .as_ref()
                .and_then(|p| p.work_model.as_ref())
            {
                d["creator"]["work_provider"] = json!(
                    app.policy
                        .tariffs
                        .iter()
                        .find(|t| t.model == *pin)
                        .map(|t| &t.provider)
                );
            }
            let runs:Value=sqlx::query_scalar("SELECT coalesce(jsonb_object_agg(agent,run),'{}'::jsonb) FROM (
                SELECT DISTINCT ON(snapshot->'grant'->>'agent') snapshot->'grant'->>'agent' AS agent,run FROM agent_runs
                WHERE product=$1 AND revision=$2 AND snapshot->'grant'->>'scope'='creator.v1'
                AND snapshot->>'state' IN ('review','ready','running','complete','accepted')
                ORDER BY snapshot->'grant'->>'agent',sent DESC NULLS FIRST,expires DESC,run DESC) AS recent")
                .bind(&id).bind(d["revision"].as_i64().ok_or(BAD)?).fetch_one(&mut *s.tx).await.map_err(offline)?;
            d["creator"]["runs"] = runs;
        }
        return s.finish(d).await;
    }
    if d["expired"] != true {
        if d["definition"].is_object() {
            d["fit"] = factorium_domain::profiles::fit(&d["definition"]);
        }
        if d["design"].is_object()
            && admission::supported(&d)
            && d["architecture"]["profile"]["planning_only"].is_null()
        {
            d["qa"] = admission::preview(&d);
        }
        d["activity"] = s
            .book(json!({"op":"activity","id":id,"revision":d["revision"]}))
            .await?;
    }
    if cfg!(debug_assertions)
        && d["admission"]["state"] == "granted"
        && d["admission"]["checks"]["graph"].is_object()
        && app
            .policy
            .products
            .as_ref()
            .and_then(|p| p.agents.as_ref())
            .is_some_and(|a| !a.live)
    {
        d["source_trial"] = json!(true);
    }
    admission::redact(&mut d);
    if tools::enabled(&app).is_ok() {
        d["module_lab"] = json!(true);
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
    apply(&app, h, None, raw, false).await
}
async fn command(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path(id): Path<String>,
    raw: Bytes,
) -> Api<Json<Value>> {
    apply(&app, h, Some(&id), raw, false).await
}
fn check(b: bool) -> Api<()> {
    b.then_some(()).ok_or(S::CONFLICT)
}
const BAD: S = S::UNPROCESSABLE_ENTITY;
async fn decision(State(app): State<Arc<App>>, h: HeaderMap, raw: Bytes) -> Api<Json<Value>> {
    apply(&app, h, None, raw, true).await
}
async fn apply(
    app: &App,
    h: HeaderMap,
    target: Option<&str>,
    raw: Bytes,
    engineering: bool,
) -> Api<Json<Value>> {
    let mut s = Session::start(app, &h, engineering).await?;
    let actor = if engineering {
        app.policy
            .products
            .as_ref()
            .and_then(|p| p.engineering_lead.as_ref())
            .ok_or(S::FORBIDDEN)?
    } else {
        &app.policy.operator
    };
    if h.get("content-type")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        != Some("application/json")
    {
        return Err(S::UNSUPPORTED_MEDIA_TYPE);
    }
    let a: Value = serde_json::from_slice(&raw).map_err(|_| S::BAD_REQUEST)?;
    let target = if engineering {
        Some(field(&a, "id")?)
    } else {
        target
    };
    let key = field(&a, "command_id")?;
    let op = field(&a, "action")?;
    let version = a["expected_revision"].as_i64().ok_or(BAD)?;
    if !uuid(key)
        || (engineering != matches!(op, "grant" | "decline"))
        || !matches!(
            (target, op),
            (None, "create" | "start_product")
                | (
                    Some(_),
                    "creator"
                        | "define"
                        | "apply_change"
                        | "design"
                        | "accept_design"
                        | "grant"
                        | "decline"
                        | "select_profile"
                        | "approve_definition"
                        | "edit"
                        | "clarify"
                        | "answer"
                        | "review_intent"
                        | "prepare_scope"
                        | "share_scope"
                        | "record"
                        | "collect"
                        | "withdraw_sources"
                        | "research_plan"
                )
        )
    {
        return Err(BAD);
    }
    if matches!(op, "creator" | "start_product") {
        if !creator::enabled(app) {
            return Err(S::NOT_FOUND);
        }
        creator::validate(&raw, op)?;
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
        if op != "creator" || a["payload"]["op"] != "delete" {
            s.snapshot(&id).await?;
        }
        return s.finish(json!({"id":id,"revision":n})).await;
    }
    let current = if let Some(id) = target {
        let d = s.snapshot(id).await?;
        check(
            d["revision"] == version
                && d["expired"] != true
                && d["creator"].is_object() == (op == "creator"),
        )?;
        d
    } else {
        check(version == 0)?;
        Value::Null
    };
    let doc = match op {
        "start_product" => creator::start(&mut s, &a).await?,
        "creator" => creator::edit(&mut s, current, &a).await?,
        "design" | "accept_design" | "grant" | "decline" => {
            admission::change(&mut s, current, &a, actor).await?
        }
        "select_profile" => architecture::select(&mut s, current, &a).await?,
        "apply_change" => previews::fork(&mut s, current, &a).await?,
        "define" | "approve_definition" => definition::change(&mut s, current, &a).await?,
        "record" | "collect" | "withdraw_sources" | "research_plan" => {
            let mut d = current;
            check(d["confirmed"] == true && version < 100)?;
            let mut page = None;
            if op == "collect" {
                let url = field(&a, "url")?;
                check(
                    app.policy
                        .products
                        .as_ref()
                        .unwrap()
                        .sources
                        .iter()
                        .any(|s| s == url),
                )?;
                research::rights(&a)?;
                check(
                    a["classification"] == "reported"
                        && d["cards"].as_array().is_none_or(|v| v.len() < 9),
                )?;
                let generation = s.generation;
                research::reserve(&mut s, key).await?;
                s.tx.commit().await.map_err(offline)?;
                page = Some(research::retrieve(url).await?);
                s = Session::begin(app, &h).await?;
                d = s.snapshot(target.ok_or(BAD)?).await?;
                check(
                    generation == s.generation && d["revision"] == version && d["expired"] != true,
                )?;
            }
            research::update(&mut d, &a, page, &app.policy.operator)?;
            book::replace_research(app, &mut s.tx, d, op).await?
        }
        "clarify" | "answer" | "review_intent" | "prepare_scope" | "share_scope" => {
            let mut input = a.clone();
            input["id"] = json!(target);
            input["op"] = json!(if op == "share_scope" { "share" } else { op });
            input["revision"] = json!(version);
            s.book(input).await?
        }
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
    sqlx::query("INSERT INTO product_commands(tenant,project,owner,command_id,fingerprint,product,revision,action) VALUES($1,$2,$3,$4::uuid,$5,$6,$7,$8)").bind(&app.policy.tenant).bind(&app.policy.project).bind(actor).bind(key).bind(&fingerprint).bind(field(&doc,"id")?).bind(doc["revision"].as_i64().ok_or(BAD)?).bind(op).execute(&mut *s.tx).await.map_err(offline)?;
    audit(&mut s.tx, actor, &format!("product.{op}"), &fingerprint).await?;
    s.finish(receipt).await
}
