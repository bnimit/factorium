//! Standalone localhost developer console. No pilot, session or release grants.
mod app_run;
pub mod checks;
mod display;
mod driver;
mod history;
mod ledger;
mod personal;
mod recovery;
mod revisions;
mod workspace;
use recovery::Attempt;
#[cfg(test)]
mod tests;

use anyhow::{Context, Result, ensure};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode},
    response::{Html, IntoResponse},
    routing::{get, post},
};
use factorium_domain::{
    agent::TurnRequestV1, agent_workflow::MAX_SOURCE, catalog::role, discovery::text,
};
use factorium_pilot::provider::{Provider, Tariff, catalog::Adapter};
use ledger::Ledger;
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    env, fs,
    io::Write,
    path::PathBuf,
    process::{Command as Process, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;
use zeroize::Zeroizing;

const LOCAL: &str = "unix:///var/run/docker.sock";
const OPENAI: &str = "gpt-5.4-mini-2026-03-17";
const CLAUDE: &str = "claude-sonnet-4-6";
const MODULE: &str = include_str!("../../../../config/module-prompt.json");

fn nonce() -> String {
    let mut bytes = [0; 32];
    SystemRandom::new().fill(&mut bytes).expect("system random");
    factorium_domain::catalog::hash(bytes)
}

fn tariff(model: &str) -> Result<Tariff> {
    let (provider, input, output) = match model {
        OPENAI => ("openai", 750_000, 4_500_000),
        CLAUDE => ("anthropic", 3_000_000, 15_000_000),
        _ => anyhow::bail!("unsupported model"),
    };
    Ok(Tariff {
        provider: provider.into(),
        model: model.into(),
        input_micros_per_million: input,
        output_micros_per_million: output,
    })
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Command {
    Workspace {
        op: String,
        rev: String,
        args: Value,
    },
    AppRun {
        control: app_run::Control,
    },
    PersonalPreview {
        note: String,
    },
    PersonalApprove {
        id: String,
    },
    PersonalOpen {
        id: String,
    },
    PersonalStop {
        id: String,
    },
    PreviewBuild {
        note: String,
        source: String,
        options: revisions::Options,
    },
    Revisions {
        query: revisions::Action,
    },
    History {
        query: history::Action,
    },
    Workflow {
        control: driver::Control,
    },
    Status,
    Connect {
        model: String,
        key: String,
        limit: i64,
    },
    Disconnect,
    Preview {
        role: String,
        note: String,
        source: String,
    },
    Cancel {
        id: String,
    },
    Approve {
        id: String,
    },
    Inspect {
        id: String,
    },
    Recheck {
        id: String,
        answer: String,
    },
    Discard {
        id: String,
    },
    Reconcile {
        id: String,
        record: ledger::Record,
    },
    RecordUsage {
        hold_id: String,
        model: String,
        input: u64,
        output: u64,
    },
    CountMaximum {
        hold_id: String,
    },
    Run {
        worker: String,
        #[serde(default)]
        cloud_consent: bool,
        source: String,
        steps: Vec<u8>,
    },
}

struct Quote {
    plan: Option<revisions::Plan>,
    id: String,
    body: Value,
    created: Instant,
    maximum: i64,
    role: String,
}
struct Session {
    workspace: Option<workspace::Workspace>,
    ledger: Ledger,
    apps: app_run::Engine,
    personal: personal::State,
    connection: Option<(Arc<Provider>, Tariff)>,
    generation: String,
    workflow: driver::Driver,
    pending: Option<Quote>,
    last: Option<Attempt>,
    review_source: Option<String>,
    report_error: bool,
}
impl Session {
    fn new(ledger: Ledger) -> Self {
        Self {
            workspace: None,
            apps: app_run::Engine::default(),
            personal: personal::State::default(),
            ledger,
            connection: None,
            generation: nonce(),
            workflow: driver::Driver::default(),
            pending: None,
            last: None,
            review_source: None,
            report_error: false,
        }
    }
    fn sync_billing(&mut self) {
        self.report_error = self.ledger.poll_billing().is_err();
        if self.ledger.billing_blocked() {
            self.pending = None;
            self.workflow.invalidate_preview();
            self.apps.invalidate();
        }
    }
    fn status(&self) -> Value {
        let balance = &self.ledger.data;
        let legacy = if !balance.current_format && balance.held > 0 {
            [CLAUDE, OPENAI]
                .into_iter()
                .filter_map(|m| tariff(m).ok())
                .find(|t| t.maximum().ok() == Some(balance.held))
        } else {
            None
        };
        let mut public_balance = json!(balance);
        public_balance.as_object_mut().unwrap().remove("billing");
        public_balance.as_object_mut().unwrap().remove("app_runs");
        public_balance
            .as_object_mut()
            .unwrap()
            .remove("app_versions");
        public_balance.as_object_mut().unwrap().remove("app_head");
        public_balance.as_object_mut().unwrap().remove("app_epoch");
        json!({
            "billing":self.ledger.billing_view(),
            "report_error":self.report_error,
            "model": self.connection.as_ref().map(|(_,t)|&t.model),
            "balance": public_balance,
            "legacy_tariff":legacy,
            "last":self.last.as_ref().map(|a|&a.meta)
        })
    }
    fn quote(&mut self, agent: String, note: String, source: String) -> Result<Value> {
        let (_, t) = self.connection.as_ref().context("connect first")?;
        ensure!(text(&note, 1500) && (source.is_empty() || text(&source, MAX_SOURCE)));
        let recipe: Value = serde_json::from_str(MODULE)?;
        let mut goal = note;
        let (directive, module) = match agent.as_str() {
            "intake" if source.is_empty() => (
                "Clarify this fictional idea. In summary, state the main need and uncertainty. In next ask one relevant question. Do not assume a generic workflow.",
                None,
            ),
            "frontend" => {
                let spec = recipe["instruction"].as_str().context("interface")?;
                let change = if source.is_empty() {
                    String::new()
                } else {
                    goal.clone()
                };
                let base = if source.is_empty() {
                    recipe["starter"].clone()
                } else {
                    json!(source)
                };
                (
                    spec,
                    Some(json!({"schema":"module.v1","source":base,"change":change})),
                )
            }
            "review" if !source.is_empty() => {
                goal = json!({"brief":goal,"source":source}).to_string();
                (
                    "Check this untrusted module against the brief. In summary describe the most important gap. In next give a specific test with expected results. Keep each field under 350 characters. Do not claim to have run it.",
                    None,
                )
            }
            _ => anyhow::bail!("invalid role or missing source"),
        };
        let prompt = role(&agent)?["system_prompt"].as_str().context("role")?;
        let body = t.sandbox_body(&TurnRequestV1 {
            agent: agent.clone(),
            instruction: format!(
                "{prompt} {directive} Use plain JSON only, no Markdown. Keep next within 1024 UTF-8 bytes."
            ),
            goal,
            excluded: "No external actions, credentials or personal data".into(),
            previous: None,
            module,
        })?;
        let maximum = t.maximum()?;
        ensure!(
            !self.ledger.billing_blocked()
                && self.ledger.data.held == 0
                && maximum <= self.ledger.data.limit - self.ledger.data.spent
        );
        let id = nonce();
        let preview = json!({"id":id,"role":agent,"body":body,"maximum":maximum,
            "endpoint":Adapter::direct(&t.provider)?.direct_endpoint(),"tariff":t});
        self.pending = Some(Quote {
            plan: None,
            id,
            body,
            maximum,
            role: agent,
            created: Instant::now(),
        });
        Ok(preview)
    }
    fn claim(&mut self, id: &str) -> Result<Quote> {
        self.sync_billing();
        ensure!(
            self.connection.is_some()
                && self
                    .pending
                    .as_ref()
                    .is_some_and(|q| q.id == id && q.created.elapsed() < Duration::from_secs(300))
        );
        let quote = self.pending.take().context("missing request")?;
        if let Some(plan) = &quote.plan {
            plan.current(&self.ledger.history)?;
        }
        self.ledger.hold(
            quote.maximum,
            &quote.role,
            quote.body["model"].as_str().context("model")?,
        )?;
        Ok(quote)
    }
    async fn act(&mut self, command: Command) -> Result<Value> {
        match command {
            Command::PersonalPreview { note } => return self.personal_preview(note).await,
            Command::PersonalApprove { id } => return self.personal_approve(&id).await,
            Command::PersonalOpen { id } => return self.personal.open(&self.ledger, &id),
            Command::PersonalStop { id } => return self.personal.stop(&id),
            Command::Status => {
                let mut status = self.status();
                status["review_source"] = json!(self.review_source);
                return Ok(status);
            }
            Command::Connect { model, key, limit } => {
                let key = Zeroizing::new(key);
                let t = tariff(&model)?;
                ensure!(
                    key.len() >= 15
                        && key.len() <= 512
                        && key.bytes().all(|b| b.is_ascii_graphic())
                        && key.starts_with("sk-")
                        && (t.provider == "anthropic") == key.starts_with("sk-ant-")
                );
                let provider = Provider::for_sandbox(t.clone(), &key)?;
                // Reconnecting with the existing limit never mutates a pending hold.
                if self.ledger.data.limit != limit {
                    self.ledger.limit(limit)?;
                }
                self.last = None;
                self.generation = nonce();
                self.connection = Some((Arc::new(provider), t));
                self.pending = None;
            }
            Command::Disconnect => {
                self.personal.stop_current();
                self.workflow.reset("disconnected");
                self.generation = nonce();
                self.pending = None;
                self.last = None;
                self.connection = None;
            }
            Command::Revisions { query } => return self.revisions(query).await,
            Command::PreviewBuild {
                note,
                source,
                options,
            } => return self.build_quote(note, source, Some(options)),
            Command::Preview { role, note, source } if role == "frontend" => {
                return self.build_quote(note, source, None);
            }
            Command::Preview { role, note, source } => return self.quote(role, note, source),
            Command::Cancel { id } => {
                if self.pending.as_ref().is_some_and(|q| q.id == id) {
                    self.pending = None;
                }
            }
            Command::Approve { id } => {
                ensure!(self.pending.as_ref().is_none_or(|q| q.role != "product"));
                let mut quote = self.claim(&id)?;
                let plan = quote.plan.take();
                self.last = None;
                let (provider, _) = self.connection.as_ref().context("missing provider")?;
                let reply = provider.sandbox_turn(quote.body.clone()).await;
                let (attempt, mut payload) = Attempt::finish(quote, reply, &mut self.ledger);
                self.last = Some(attempt);
                if let Some(plan) = plan
                    && payload["result"]["next"].is_string()
                {
                    self.review_source = None;
                    plan.record(&self.ledger.history, &mut payload).await;
                }
                return Ok(payload);
            }
            Command::Inspect { id } => {
                let answer = self.last.as_ref().context("expired")?.inspect(&id)?;
                return Ok(json!({"answer":answer}));
            }
            Command::Recheck { id, answer } => {
                return self.last.as_ref().context("expired")?.recheck(&id, &answer);
            }
            Command::Discard { id } => {
                ensure!(self.last.as_ref().is_some_and(|a| a.current(&id)));
                self.last = None;
            }
            Command::Reconcile { id, record } => {
                self.ledger.reconcile(&id, record)?;
                self.pending = None;
                self.sync_billing();
            }
            Command::RecordUsage {
                hold_id,
                model,
                input,
                output,
            } => {
                self.ledger
                    .record_usage(&hold_id, &tariff(&model)?, input, output)?;
            }
            Command::CountMaximum { hold_id } => {
                ensure!(self.ledger.data.hold_id == hold_id);
                self.resolve_maximum()?;
            }
            Command::Workspace { .. }
            | Command::AppRun { .. }
            | Command::History { .. }
            | Command::Run { .. }
            | Command::Workflow { .. } => {
                anyhow::bail!("dispatch only")
            }
        }
        Ok(self.status())
    }
}

fn worker_allowed(host: &str) -> bool {
    let Some((user, domain)) = host.strip_prefix("ssh://").and_then(|s| s.split_once('@')) else {
        return false;
    };
    !user.is_empty()
        && user.len() <= 64
        && !user.starts_with('-')
        && user
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
        && domain.len() <= 191
        && domain
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && domain
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
}
fn run(worker: &str, source: &str, steps: &[u8]) -> Result<Value> {
    ensure!(text(source, MAX_SOURCE) && steps.len() <= 32 && steps.iter().all(|i| *i < 8));
    let mut cmd = Process::new("python3");
    cmd.env_clear();
    #[cfg(test)]
    cmd.current_dir(checks::ROOT);
    for k in ["PATH", "HOME", "SSH_AUTH_SOCK"] {
        if let Some(v) = env::var_os(k) {
            cmd.env(k, v);
        }
    }
    let mut child = cmd
        .args(["-I", "-B", "tools/sandbox_worker.py", worker])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let data = serde_json::to_vec(&json!({"source":source,"steps":steps}))?;
    let written = child.stdin.take().context("worker")?.write_all(&data);
    let result = child.wait_with_output()?;
    written?;
    ensure!(result.status.success() && result.stdout.len() <= 8192);
    Ok(serde_json::from_slice(&result.stdout)?)
}

struct App {
    origin: String,
    token: String,
    worker: String,
    session: Mutex<Session>,
}
type Api = Result<Json<Value>, (StatusCode, &'static str)>;
async fn api(State(app): State<Arc<App>>, headers: HeaderMap, Json(command): Json<Command>) -> Api {
    if headers.get("origin").and_then(|s| s.to_str().ok()) != Some(&app.origin)
        || headers.get("x-sandbox-token").and_then(|s| s.to_str().ok()) != Some(&app.token)
    {
        return Err((
            StatusCode::FORBIDDEN,
            "Open the private link printed by the launcher.",
        ));
    }
    // Finish accounting and worker cleanup even if the tab closes.
    tokio::spawn(dispatch(app, command)).await.map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Check the ledger before continuing.",
        )
    })?
}

async fn dispatch(app: Arc<App>, command: Command) -> Api {
    // Only the isolated compatibility tests still create historical modules
    // and one-call projects. Never promote a legacy quote into a build grant.
    if !cfg!(test)
        && matches!(
            &command,
            Command::PersonalPreview { .. }
                | Command::PersonalApprove { .. }
                | Command::Workflow {
                    control: driver::Control::Preview { .. } | driver::Control::Start { .. }
                }
        )
    {
        return Err((
            StatusCode::CONFLICT,
            "Creation has moved. Start a fresh draft in Build an app and review a new quote.",
        ));
    }
    if let Command::Workspace { op, rev, args } = command {
        return workspace::control(app,op,rev,args).await.map(Json).map_err(|_|(StatusCode::CONFLICT,"Check scope, approval, connection and remaining budget. Refresh stale decisions."));
    }
    if matches!(
        command,
        Command::AppRun { .. } | Command::History { .. } | Command::Workflow { .. }
    ) && let Some(w) = &app.session.lock().await.workspace
        && !w.allows(&command)
    {
        return Err((
            StatusCode::CONFLICT,
            "Action unavailable for this workspace.",
        ));
    }
    if let Command::AppRun { control } = command {
        if app.worker != LOCAL {
            return Err((
                StatusCode::FORBIDDEN,
                "Use a local sandbox to build an app.",
            ));
        }
        return app_run::control(app, control).await.map(Json).map_err(|_| {
            (StatusCode::CONFLICT,
             "App action unavailable. Refresh the run, check billing, local dependencies and the current approval.")
        });
    }
    if let Command::History { query } = command {
        return history::api(&app, query).await.map(Json).map_err(|_| {
            (
                StatusCode::BAD_REQUEST,
                "History unavailable. Check the run, local permissions and active workflow.",
            )
        });
    }
    if let Command::Workflow { control } = command {
        if app.worker != LOCAL {
            return Err((StatusCode::FORBIDDEN, "Workflow unavailable."));
        }
        let problem = if matches!(&control, driver::Control::Preview { .. }) {
            "No workflow approved. Check the connection, note, limit, time and local Docker setup."
        } else {
            "Workflow unavailable. Check the current run."
        };
        return driver::control(app, control, driver::preflight)
            .await
            .map(Json)
            .map_err(|_| (StatusCode::BAD_REQUEST, problem));
    }
    // A reloading tab must wait for a paid response and its archive write.
    let mut session = if matches!(
        &command,
        Command::Status
            | Command::Revisions {
                query: revisions::Action::List
            }
    ) {
        app.session.lock().await
    } else {
        app.session.try_lock().map_err(|_| {
            (
                StatusCode::CONFLICT,
                "Another action is running. Wait and try again.",
            )
        })?
    };
    if let Some(w) = &session.workspace
        && !w.allows(&command)
    {
        return Err((
            StatusCode::CONFLICT,
            "Action unavailable for this workspace.",
        ));
    }
    if app.worker != LOCAL
        && (matches!(
            &command,
            Command::Revisions {
                query: revisions::Action::Test { .. }
            }
        ) || matches!(&command,Command::PreviewBuild{options,..} if options.automatic()))
    {
        return Err((StatusCode::FORBIDDEN, "Checks require local Docker."));
    }
    if app.worker != LOCAL
        && matches!(
            command,
            Command::PersonalPreview { .. }
                | Command::PersonalApprove { .. }
                | Command::PersonalOpen { .. }
                | Command::PersonalStop { .. }
        )
    {
        return Err((StatusCode::FORBIDDEN, "Personal apps require local Docker."));
    }
    if session.apps.enabled() {
        session.sync_billing();
    }
    session.expire_app().map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Cannot read app history.",
        )
    })?;
    if session.apps.fixture() && matches!(command, Command::Connect { .. }) {
        return Err((
            StatusCode::FORBIDDEN,
            "Local rehearsal does not accept API keys.",
        ));
    }
    if matches!(command, Command::Disconnect) {
        session.revoke_app("disconnect").map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "App checkpoint unavailable.",
            )
        })?;
    }
    session.workflow.expire();
    if !matches!(
        &command,
        Command::Status
            | Command::Disconnect
            | Command::Revisions {
                query: revisions::Action::List
            }
    ) {
        if session.workflow.busy() || session.apps.busy() {
            return Err((StatusCode::CONFLICT, "Stop the workflow first."));
        }
        session.workflow.invalidate_preview();
        session.apps.invalidate();
    }
    if let Command::Run {
        worker,
        source,
        steps,
        cloud_consent,
    } = command
    {
        if worker != app.worker || (worker != LOCAL && !cloud_consent) {
            return Err((
                StatusCode::BAD_REQUEST,
                "Check the configured worker and cloud consent.",
            ));
        }
        let data = tokio::task::spawn_blocking(move || run(&worker, &source, &steps))
            .await
            .ok()
            .and_then(Result::ok);
        return data.map(Json).ok_or((
            StatusCode::UNPROCESSABLE_ENTITY,
            "Check Docker, the pinned image and module interface. No other worker was used.",
        ));
    }
    let observing = matches!(&command, Command::Status);
    let error = match &command {
        Command::PersonalPreview { .. } => {
            "Check Anthropic, the available budget and Docker Desktop. Run ./tools/local-app prepare once before building."
        }
        Command::PersonalApprove { .. } => {
            "Build stopped. Check request history and the saved apps before trying again. An expired approval cannot be reused."
        }
        Command::PersonalOpen { .. } | Command::PersonalStop { .. } => {
            "Refresh the sandbox. Stop any running app before reopening a saved one."
        }
        Command::Connect { .. } => {
            "Check the key format and provider. Keep the existing limit while a charge is unresolved."
        }
        Command::Approve { .. } => {
            "This approval could not be claimed. Check the balance and create a fresh preview."
        }
        Command::PreviewBuild { .. } | Command::Revisions { .. } => {
            "Check revision history, local permissions and test inputs. Reload if another tab changed the selection."
        }
        Command::Preview { .. } => {
            "Check the note, source, available balance and connection. Remove secrets and shorten the request."
        }
        Command::Inspect { .. } | Command::Recheck { .. } | Command::Discard { .. } => {
            "This reply is no longer available in this session."
        }
        Command::Reconcile { .. } => {
            "Check the selected request, provider ID and timestamp. A provider record can only be used once."
        }
        Command::RecordUsage { .. } => "Check the original reservation, model and token counts.",
        _ => "Action unavailable. Refresh the page.",
    };
    let mut data = session
        .act(command)
        .await
        .map_err(|_| (StatusCode::BAD_REQUEST, error))?;
    if observing && app.worker == LOCAL {
        let session = &mut *session;
        if let Some(w) = &session.workspace {
            data["workspace"] = w.view();
            data["worker"] = json!(app.worker);
            return Ok(Json(data));
        }
        data["workflow"] = session.workflow.observe(&session.ledger);
        if session.apps.enabled() {
            data["app_run"] = session.apps.status();
            data["app_run"]["recovery"] = json!(session.recovery_status());
            data["app_run"]["versions"] = session.verified_versions().map_err(|_| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Cannot read accepted versions.",
                )
            })?;
            data["app_run"]["history"] = session.app_history().map_err(|_| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Cannot read app history.",
                )
            })?;
        }
        data["personal"] = session.personal.view(&session.ledger);
        if session.apps.enabled() {
            let p = &data["personal"];
            let preview = json!({"state":p["state"],"stage":p["stage"],"id":p["id"],"url":p["url"],"failure":p["failure"],"seconds_left":p["seconds_left"]});
            data["app_run"]["preview"] = preview;
        }
        data["personal"]["can_build"] = json!(false);
    }
    data["worker"] = json!(app.worker);
    Ok(Json(data))
}

const PAGE: &str = r#"<!doctype html><html lang="en"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Developer Sandbox · Factorium</title><link rel="stylesheet" href="/sandbox.css">
<div id="root"></div><script src="/sandbox.js" defer></script></html>"#;
const HEADERS: [(&str, &str); 4] = [
    ("cache-control", "no-store"),
    ("referrer-policy", "no-referrer"),
    ("x-content-type-options", "nosniff"),
    (
        "content-security-policy",
        "default-src 'self'; frame-ancestors 'none'; object-src 'none'; base-uri 'none'; form-action 'none'",
    ),
];

#[tokio::main]
async fn main() -> Result<()> {
    if env::args().skip(1).eq(["--compare-frames"]) {
        return display::cli();
    }
    let workspace_fixture =
        cfg!(debug_assertions) && env::args().skip(1).eq(["--workspace-fixture"]);
    let workspace =
        workspace_fixture || cfg!(debug_assertions) && env::args().skip(1).eq(["--workspace"]);
    let adaptive_fixture = cfg!(debug_assertions) && env::args().skip(1).eq(["--adaptive-fixture"]);
    let adaptive_direct = cfg!(debug_assertions) && env::args().skip(1).eq(["--adaptive"]);
    let fixture =
        adaptive_fixture || cfg!(debug_assertions) && env::args().skip(1).eq(["--app-run-fixture"]);
    let base = PathBuf::from(if workspace_fixture {
        ".factorium/workspace-fixture"
    } else if adaptive_fixture {
        ".factorium/adaptive-fixture"
    } else if fixture {
        ".factorium/app-run-fixture"
    } else {
        ".factorium/developer-sandbox"
    });
    if let [flag, args @ ..] = env::args().skip(1).collect::<Vec<_>>().as_slice()
        && flag == "--history"
    {
        return history::cli(&base, args).await;
    }
    let mut session = Session::new(Ledger::open(&base)?);
    if workspace {
        session.workspace = Some(workspace::Workspace::open(
            &session.ledger,
            workspace_fixture,
        )?);
    }
    session.apps.adaptive = adaptive_fixture || adaptive_direct;
    let direct = adaptive_direct
        || env::args().len() == 1
        || env::args().skip(1).eq(["--app-run"])
        || env::args().nth(1).as_deref() == Some("--review-file");
    if direct || (!fixture && !session.ledger.data.app_runs.is_empty()) {
        session.restore_apps(direct)?;
    }
    if revisions::Book::prune(&session.ledger.history).is_err() {
        eprintln!("Manual history unavailable. Check storage and permissions.");
    }
    let archive = session.ledger.history.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(300)).await;
            if archive.prune(false).is_err() {
                eprintln!("Cannot expire workflow history. Check local permissions.");
            }
        }
    });
    let worker = match env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [_] if workspace => LOCAL.to_owned(),
        [] => LOCAL.to_owned(),
        [flag] if flag == "--app-run" || adaptive_direct => LOCAL.to_owned(),
        #[cfg(debug_assertions)]
        [_] if fixture => {
            app_run::launch(&mut session).await?;
            eprintln!(
                "Offline app admission fixture. Simulated usage only. Do not enter API keys."
            );
            LOCAL.to_owned()
        }
        [flag, host] if flag == "--cloud" && worker_allowed(host) => host.clone(),
        [flag, path] if flag == "--review-file" => {
            let file = fs::File::open(path)?;
            ensure!(
                file.metadata()?.is_file() && path.ends_with(".mjs"),
                "Select a local .mjs file"
            );
            use std::io::Read;
            let mut source = String::new();
            file.take(MAX_SOURCE as u64 + 1)
                .read_to_string(&mut source)?;
            ensure!(
                text(&source, MAX_SOURCE),
                "Use a nonempty module up to 8192 bytes without secrets"
            );
            session.review_source = Some(source);
            LOCAL.to_owned()
        }
        _ => anyhow::bail!(
            "Expected no arguments, --review-file file.mjs or --cloud ssh://user@host"
        ),
    };
    let js = fs::read_to_string("apps/console/dist/sandbox.js")?;
    let css = fs::read_to_string("apps/console/dist/sandbox.css")?;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let host = listener.local_addr()?.to_string();
    let app = Arc::new(App {
        origin: format!("http://{host}"),
        token: nonce(),
        worker,
        session: Mutex::new(session),
    });
    app.session.lock().await.sync_billing();
    let background = app.clone();
    tokio::spawn(async move {
        let mut pruned = Instant::now();
        loop {
            tokio::time::sleep(Duration::from_secs(5)).await;
            let mut session = background.session.lock().await;
            session.sync_billing();
            session.personal.poll();
            if session.expire_app().is_err() {
                eprintln!("Could not expire app checkpoints.");
            }
            if pruned.elapsed() >= Duration::from_secs(300) {
                if revisions::Book::prune(&session.ledger.history).is_err() {
                    eprintln!("Could not expire manual history.");
                }
                pruned = Instant::now();
            }
        }
    });
    let router = sandbox_router(app.clone(), host, js, css);
    println!("Open privately on this Mac · {}#{}", app.origin, app.token);
    axum::serve(listener, router)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}

fn sandbox_router(app: Arc<App>, host: String, js: String, css: String) -> Router {
    Router::new()
        .route("/", get(|| async { Html(PAGE) }))
        .route(
            "/sandbox.js",
            get(|| async move { ([("content-type", "text/javascript")], js) }),
        )
        .route(
            "/sandbox.css",
            get(|| async move { ([("content-type", "text/css")], css) }),
        )
        .route("/api", post(api))
        .with_state(app)
        .layer(DefaultBodyLimit::max(32768))
        .layer(axum::middleware::from_fn(
            move |req: axum::extract::Request, next: axum::middleware::Next| {
                let allowed =
                    req.headers().get("host").and_then(|x| x.to_str().ok()) == Some(&host);
                async move {
                    if !allowed {
                        return StatusCode::FORBIDDEN.into_response();
                    }
                    let mut res = next.run(req).await;
                    for (k, v) in HEADERS {
                        res.headers_mut().insert(k, v.parse().unwrap());
                    }
                    res
                }
            },
        ))
}

#[cfg(test)]
mod billing_tests;
