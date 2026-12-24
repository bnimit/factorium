//! One explicit decision per external effect. The isolated pilot never holds a forge key.
use super::*;
use axum::extract::State;
use previews::Current;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Destination {
    pub account: String,
    pub owner_id: u64,
    pub app_id: u64,
    pub installation: u64,
    pub maintainer: String,
    pub broker: String,
    pub live: bool,
}
fn scope(app: &App) -> Api<&Destination> {
    app.policy
        .products
        .as_ref()
        .and_then(|p| p.delivery.as_ref())
        .ok_or(S::NOT_FOUND)
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Target {
    account: String,
    name: String,
    visibility: String,
    kind: String,
    repository: Option<u64>,
    base: Option<String>,
    revision: Option<String>,
    branch: Option<String>,
    head: Option<String>,
}
fn name(s: &str) -> bool {
    crate::segment(s)
        && !s.starts_with('-')
        && !s.ends_with('.')
        && !s.contains("..")
        && !s.ends_with(".git")
        && !s.ends_with(".lock")
        && s != "HEAD"
}
fn sha(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
impl Target {
    fn valid(&self, policy: &Destination) -> bool {
        if self.account != policy.account || !name(&self.name) || self.visibility != "private" {
            return false;
        }
        let repo = self.repository.is_some_and(|x| x > 0);
        let branch = self.branch.as_deref().is_some_and(name);
        let pair = self.base.as_deref().is_some_and(name)
            && self.revision.as_deref().is_some_and(sha)
            && self.branch != self.base;
        match self.kind.as_str() {
            "create" => {
                self.repository.is_none()
                    && self.branch.is_none()
                    && self.base.is_none()
                    && self.revision.is_none()
                    && self.head.is_none()
            }
            "initial" => {
                repo && branch
                    && self.base.is_none()
                    && self.revision.is_none()
                    && self.head.is_none()
            }
            "branch" => repo && branch && pair && self.head.is_none(),
            "draft" => {
                repo && branch
                    && pair
                    && self.head.as_deref().is_some_and(sha)
                    && self.head != self.revision
            }
            _ => false,
        }
    }
}

async fn load(s: &mut Session<'_>, id: &str) -> Api<(Current, export::Package)> {
    let policy = scope(s.app)?;
    let c = Current::handoff(s, id).await?;
    check(!policy.live || c.review.log.batch.is_none())?;
    let package = export::package(&c)?;
    check(c.review.log.workspace["export"] == package.info["digest"])?;
    Ok((c, package))
}
fn matching<'a>(c: &'a Current, p: &export::Package, a: &Value) -> Api<&'a Value> {
    let item = &c.review.log.workspace["delivery"];
    check(
        item["subject"].is_string()
            && a["subject"] == item["subject"]
            && item["package"] == p.info["digest"]
            && item["revision"] == c.doc["revision"],
    )?;
    Ok(item)
}

pub(super) async fn status(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path(id): Path<String>,
) -> Api<Json<Value>> {
    let mut s = Session::begin(&app, &h).await?;
    let (c, _) = load(&mut s, &id).await?;
    let w = &c.review.log.workspace;
    s.finish(json!({"current":w["delivery"],"history":w["deliveries"]}))
        .await
}
pub(super) async fn request(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path(id): Path<String>,
    Json(a): Json<Value>,
) -> Api<Json<Value>> {
    let mut s = Session::begin(&app, &h).await?;
    let (mut c, p) = load(&mut s, &id).await?;
    let policy = scope(&app)?;
    let target: Target = serde_json::from_value(a["target"].clone()).map_err(|_| BAD)?;
    if !target.valid(policy) {
        return Err(BAD);
    }
    check(a["action"] == "request" && a["digest"] == p.info["digest"] && a["consent"] == true)?;
    let mut item = json!({"id":id,"revision":c.doc["revision"],"action":target,"tree":c.manifest["tree"],"package":p.info["digest"],
     "app_id":policy.app_id,"installation":policy.installation,"owner_id":policy.owner_id,"live":policy.live,"request":a["command_id"]});
    if let Some(pin) = p.info.get("acceptance") {
        item["acceptance"] = pin.clone();
        item["accepted_at"] = c.manifest["accepted_at"].clone();
    }
    let subject = hash(json!([app.pin, s.generation, item]).to_string());
    if previews::reserve(&mut s, &id, &c.doc, &a, "delivery").await? {
        let w = &mut c.review.log.workspace;
        let previous = w["delivery"].clone();
        check(
            previous.is_null()
                || matches!(
                    previous["state"].as_str(),
                    Some("complete" | "declined" | "blocked")
                )
                || (matches!(previous["state"].as_str(), Some("pending" | "granted"))
                    && previous["until"].as_u64().is_some_and(|t| t <= now())),
        )?;
        if previous.is_object() {
            if w["deliveries"].is_null() {
                w["deliveries"] = json!([])
            }
            let history = w["deliveries"].as_array_mut().ok_or(BAD)?;
            check(history.len() < 32)?;
            history.push(previous);
        }
        item["subject"] = json!(subject);
        item["state"] = json!("pending");
        item["until"] =
            json!((now() + 600).min(c.doc["admission"]["subject"]["until"].as_u64().ok_or(BAD)?));
        w["delivery"] = item;
        c.event("owner", "request delivery")?;
        c.review.save(&mut s).await?;
        audit(
            &mut s.tx,
            &app.policy.operator,
            "delivery.request",
            &subject,
        )
        .await?;
    }
    s.finish(json!({"subject":subject})).await
}
pub(super) async fn inspect(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path(id): Path<String>,
) -> Api<Json<Value>> {
    let mut s = Session::authenticate(&app, &h, Access::Maintainer).await?;
    let (c, p) = load(&mut s, &id).await?;
    let item = &c.review.log.workspace["delivery"];
    check(item["state"] == "pending" && item["until"].as_u64().is_some_and(|v| v > now()))?;
    s.finish(json!({"intent":item,"manifest":p.info,"archive":p.archive}))
        .await
}
pub(super) async fn decide(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path(id): Path<String>,
    Json(a): Json<Value>,
) -> Api<Json<Value>> {
    let mut s = Session::authenticate(&app, &h, Access::Maintainer).await?;
    let (mut c, p) = load(&mut s, &id).await?;
    let action = field(&a, "action")?;
    check(matches!(action, "grant" | "decline") && a["consent"] == true)?;
    if previews::reserve(&mut s, &id, &c.doc, &a, "maintainer").await? {
        let item = matching(&c, &p, &a)?;
        check(item["state"] == "pending" && item["until"].as_u64().is_some_and(|v| v > now()))?;
        let subject = field(item, "subject")?.to_string();
        c.review.log.workspace["delivery"]["state"] = json!(if action == "grant" {
            "granted"
        } else {
            "declined"
        });
        c.event("maintainer", action)?;
        c.review.save(&mut s).await?;
        audit(
            &mut s.tx,
            &scope(&app)?.maintainer,
            &format!("delivery.{action}"),
            &subject,
        )
        .await?;
    }
    s.finish(json!({"command_id":a["command_id"]})).await
}

fn validate_receipt(item: &Value, receipt: &Value) -> Api<()> {
    let dest = &item["action"];
    // All required fields are compared below. Reject arbitrary extra receipt data.
    let count = match dest["kind"].as_str() {
        Some("create") => 5,
        Some("initial" | "branch") => 8,
        Some("draft") => 10,
        _ => return Err(BAD),
    };
    check(receipt.as_object().is_some_and(|m| m.len() == count))?;
    check(
        receipt["repository"].as_u64().is_some_and(|v| v > 0)
            && (dest["kind"] == "create" || dest["repository"] == receipt["repository"])
            && receipt["kind"] == dest["kind"]
            && receipt["visibility"] == dest["visibility"]
            && receipt["account"] == dest["account"]
            && receipt["name"] == dest["name"],
    )?;
    if dest["kind"] != "create" {
        check(
            receipt["package"] == item["package"]
                && receipt["branch"] == dest["branch"]
                && sha(field(receipt, "head")?),
        )?;
        if dest["kind"] == "draft" {
            check(
                receipt["head"] == dest["head"]
                    && receipt["draft"] == true
                    && receipt["number"].as_u64().is_some_and(|n| n > 0),
            )?;
        }
    }
    Ok(())
}

pub(super) async fn worker(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path(id): Path<String>,
    Json(a): Json<Value>,
) -> Api<Json<Value>> {
    let mut s = Session::authenticate(&app, &h, Access::Courier).await?;
    let (mut c, p) = load(&mut s, &id).await?;
    let item = matching(&c, &p, &a)?;
    let state = field(item, "state")?;
    let subject = field(item, "subject")?.to_owned();
    let action = field(&a, "action")?;
    let fresh = item["until"].as_u64().is_some_and(|v| v > now());
    if action == "inspect" {
        check((fresh && state == "granted") || matches!(state, "sending" | "uncertain"))?;
        return s.finish(json!({"intent":item,"archive":p.archive})).await;
    }
    let next = match action {
        "block" if state == "granted" => "blocked",
        "dispatch" if state == "granted" && fresh => "sending",
        "uncertain" if state == "sending" || state == "uncertain" => "uncertain",
        "confirm" if matches!(state, "sending" | "uncertain") => {
            validate_receipt(item, &a["receipt"])?;
            c.review.log.workspace["delivery"]["receipt"] = a["receipt"].clone();
            "complete"
        }
        _ => return Err(S::CONFLICT),
    };
    c.review.log.workspace["delivery"]["state"] = json!(next);
    c.event("delivery service", next)?;
    c.review.save(&mut s).await?;
    audit(
        &mut s.tx,
        &scope(&app)?.broker,
        &format!("delivery.{next}"),
        &subject,
    )
    .await?;
    s.finish(json!({"state":next})).await
}
