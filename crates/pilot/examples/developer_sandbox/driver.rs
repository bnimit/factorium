//! Server-owned grants. A quote is volatile. A claim is durable before any network I/O.
use super::*;
use factorium_domain::{
    agent_workflow::{Artifacts, Role},
    catalog::hash,
};
use factorium_pilot::provider::sandbox::{SandboxReply, WorkflowTurn, workflow_templates};

const WORKER: &[u8] = include_bytes!("../../../../tools/sandbox_worker.py");
const PREVIEW: Duration = Duration::from_secs(300);
const RETENTION: Duration = Duration::from_secs(900);
const CALL: Duration = Duration::from_secs(30);
const CLEANUP: Duration = Duration::from_secs(10);

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Control {
    Preview {
        note: String,
        base: Option<String>,
        limit: i64,
        seconds: u64,
        repairs: u8,
    },
    Start {
        id: String,
    },
    Snapshot,
    Cancel {
        run: String,
    },
    Clear {
        run: String,
    },
}

struct Grant {
    id: String,
    run: String,
    binding: String,
    created: Instant,
    duration: Duration,
    calls: usize,
    maximum: i64,
    first: String,
    artifacts: Artifacts,
}

struct Active {
    worker: Option<std::process::ChildStdin>,
    grant: Grant,
    deadline: Instant,
    stopped: Option<Instant>,
    state: &'static str,
    effects: Vec<String>,
    spent: i64,
}

impl Active {
    fn stop(&mut self, now: Instant, reason: &'static str) {
        if self.stopped.is_none() {
            self.worker.take();
            self.stopped = Some(now);
            self.state = reason;
        }
    }
}

#[derive(Default)]
pub(super) struct Driver {
    preview: Option<Grant>,
    active: Option<Active>,
    #[cfg(test)]
    pub offset: Duration,
}
impl Driver {
    fn now(&self) -> Instant {
        #[cfg(test)]
        return Instant::now() + self.offset;
        #[cfg(not(test))]
        Instant::now()
    }
    pub fn busy(&self) -> bool {
        self.active.as_ref().is_some_and(|r| r.stopped.is_none())
    }
    pub fn invalidate_preview(&mut self) {
        self.preview = None;
    }
    pub fn reset(&mut self) {
        self.preview = None;
        self.active = None;
    }
    pub fn expire(&mut self) {
        let now = self.now();
        if self
            .preview
            .as_ref()
            .is_some_and(|q| now >= q.created + PREVIEW)
        {
            self.preview = None;
        }
        if let Some(r) = &mut self.active {
            if now >= r.deadline {
                r.stop(r.deadline, "expired");
            }
            if r.stopped.is_some_and(|t| now >= t + RETENTION) {
                self.active = None;
            }
        }
    }
    fn snapshot(&self, ledger: &Ledger) -> Value {
        let mut s = json!({"state":"idle","spent":ledger.data.spent,"held":ledger.data.held,
          "available":ledger.data.limit-ledger.data.spent-ledger.data.held});
        if let Some(r) = &self.active {
            s["run"] = json!(r.grant.run);
            s["state"] = json!(r.state);
            s["artifacts"] = json!(r.grant.artifacts.receipts().len());
            s["calls"] = json!(r.effects.len());
            s["run_spent"] = json!(r.spent);
            s["maximum"] = json!(r.grant.maximum);
            s["seconds_left"] = json!(if r.stopped.is_some() {
                0
            } else {
                r.deadline.saturating_duration_since(self.now()).as_secs()
            });
        }
        s
    }
}

// Probe only the built-in starter. A cloud destination is never eligible.
pub(super) fn preflight() -> Result<Option<std::process::Child>> {
    ensure!(fs::read("tools/sandbox_worker.py")? == WORKER);
    let recipe: Value = serde_json::from_str(MODULE)?;
    let mut cmd = Process::new("python3");
    cmd.env_clear();
    for k in ["PATH", "HOME"] {
        if let Some(v) = env::var_os(k) {
            cmd.env(k, v);
        }
    }
    let mut child = cmd
        .args(["-I", "-B", "tools/sandbox_worker.py", LOCAL, "--managed"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let data = json!({"source":recipe["starter"],"steps":[]});
    if let Err(e) = writeln!(child.stdin.as_mut().context("probe")?, "{data}") {
        drop(child.stdin.take());
        let _ = child.wait();
        return Err(e.into());
    }
    Ok(Some(child))
}

fn binding(s: &Session, worker: &str) -> Result<Value> {
    ensure!(worker == LOCAL);
    let (_, rate) = s.connection.as_ref().context("connect first")?;
    Ok(
        json!({"worker":worker,"worker_digest":hash(WORKER),"tariff":rate,
        "endpoint":Adapter::direct(&rate.provider)?.direct_endpoint(),
        "generation":s.generation,"templates":workflow_templates()?}),
    )
}

fn quote(
    s: &mut Session,
    worker: &str,
    note: String,
    base: Option<String>,
    limit: i64,
    seconds: u64,
    repairs: u8,
) -> Result<Value> {
    ensure!(!s.workflow.busy() && s.ledger.data.held == 0);
    ensure!((1..=1_000_000).contains(&limit) && repairs <= 3 && seconds <= 600);
    let scope = binding(s, worker)?;
    let (_, rate) = s.connection.as_ref().context("connect first")?;
    let maximum = rate.maximum()?;
    let budget = limit.min(s.ledger.data.limit - s.ledger.data.spent);
    // Intake plus complete rounds. Each round reserves three calls and six local checks.
    let rounds = (1..=u64::from(repairs) + 1)
        .rev()
        .find(|n| (1 + 3 * (*n as i64)) * maximum <= budget && 72 + 132 * n <= seconds)
        .context("no complete round fits")?;
    let calls = (1 + 3 * rounds) as usize;
    let total = maximum.checked_mul(calls as i64).context("maximum")?;
    let run = nonce();
    let artifacts = Artifacts::new(run.clone(), note.clone(), base.clone())?;
    let first = rate.workflow_body(&artifacts, Role::Intake)?;
    let preview = json!({"run":run,"note":note,"base":base,"scope":scope,"first":first.body(),
        "maximum":total,"calls":calls,"repairs":rounds-1,"seconds":seconds,"expires_in":PREVIEW.as_secs(),
        "inputs":["brief","source","check results","QA and review findings"],
        "automatic_local_execution":true,"retention_seconds":RETENTION.as_secs(),
        "stop":"Cancel prevents new work. Sent requests may still be billed."});
    let id = hash(serde_json::to_vec(&preview)?);
    s.workflow.preview = Some(Grant {
        id: id.clone(),
        run,
        binding: hash(serde_json::to_vec(&scope)?),
        created: s.workflow.now(),
        duration: Duration::from_secs(seconds),
        calls,
        maximum: total,
        first: hash(serde_json::to_vec(first.body())?),
        artifacts,
    });
    s.pending = None;
    let mut out = preview;
    out["id"] = json!(id);
    Ok(out)
}

fn start(s: &mut Session, worker: &str, id: &str) -> Result<String> {
    s.workflow.expire();
    ensure!(!s.workflow.busy() && s.ledger.data.held == 0);
    ensure!(s.workflow.preview.as_ref().is_some_and(|q| q.id == id));
    let q = s.workflow.preview.take().context("expired")?;
    ensure!(q.binding == hash(serde_json::to_vec(&binding(s, worker)?)?));
    ensure!(q.maximum <= s.ledger.data.limit - s.ledger.data.spent);
    let run = q.run.clone();
    s.pending = None;
    s.workflow.active = Some(Active {
        worker: None,
        deadline: s.workflow.now() + q.duration,
        grant: q,
        stopped: None,
        state: "ready",
        effects: vec![],
        spent: 0,
    });
    Ok(run)
}

struct Claim {
    run: String,
    hold: String,
    effect: String,
    turn: WorkflowTurn,
    provider: Arc<Provider>,
}
fn claim(s: &mut Session, worker: &str, run: &str, role: Role) -> Result<Claim> {
    s.workflow.expire();
    let bound = hash(serde_json::to_vec(&binding(s, worker)?)?);
    let now = s.workflow.now();
    let r = s.workflow.active.as_mut().context("missing run")?;
    ensure!(r.grant.run == run && r.state == "ready" && r.grant.binding == bound);
    let (provider, rate) = s.connection.as_ref().context("connection")?;
    let next = r.effects.len();
    let expected = if next == 0 {
        Role::Intake
    } else {
        [Role::Frontend, Role::Automation, Role::Review][(next - 1) % 3]
    };
    ensure!(expected == role && next < r.grant.calls);
    let turn = rate.workflow_body(&r.grant.artifacts, role)?;
    let body = hash(serde_json::to_vec(turn.body())?);
    ensure!(next != 0 || body == r.grant.first);
    let round = next.div_ceil(3);
    let effect = hash(serde_json::to_vec(&(
        run,
        round,
        role,
        turn.input_digest(),
        body,
    ))?);
    ensure!(!r.effects.contains(&effect));
    let max = rate.maximum()?;
    let (required, seconds) = match role {
        Role::Intake => (4, 162),
        Role::Frontend => (3, 132),
        Role::Automation => (2, 60),
        Role::Review => (1, 30),
    };
    let remaining = (r.grant.maximum - r.spent).min(s.ledger.data.limit - s.ledger.data.spent);
    ensure!(max.checked_mul(required).is_some_and(|n| n <= remaining));
    ensure!(now + Duration::from_secs(seconds) + CLEANUP <= r.deadline);
    let hold = s
        .ledger
        .hold_workflow(max, role, &rate.model, effect.clone())?;
    r.effects.push(effect.clone());
    r.state = "reserved";
    Ok(Claim {
        run: run.into(),
        hold,
        effect,
        turn,
        provider: Arc::clone(provider),
    })
}

fn matches_claim(r: &Active, c: &Claim) -> bool {
    r.grant.run == c.run && r.effects.last() == Some(&c.effect)
}

fn finish(s: &mut Session, c: Claim, mut reply: SandboxReply) -> Result<()> {
    s.workflow.expire();
    let now = s.workflow.now();
    let valid = s
        .workflow
        .active
        .as_ref()
        .is_some_and(|r| matches_claim(r, &c) && r.state == "sending");
    let mut captured = None;
    if valid {
        let mut artifacts = s
            .workflow
            .active
            .as_ref()
            .context("run")?
            .grant
            .artifacts
            .clone();
        if c.turn.capture(&mut artifacts, &reply).is_ok() {
            captured = Some(artifacts);
        } else if reply.problem.is_none() {
            reply.problem = Some("workflow_output");
        }
    }
    let settled = s.ledger.finish_workflow(&c.hold, Some(&reply));
    let Some(r) = s
        .workflow
        .active
        .as_mut()
        .filter(|r| r.grant.run == c.run && r.effects.last() == Some(&c.effect))
    else {
        return settled.map(|_| ());
    };
    if !matches!(settled, Ok(true)) {
        r.stop(now, "accounting");
        return settled.map(|_| ());
    }
    if let Some(m) = reply.usage {
        r.spent += m.micros;
    }
    if r.stopped.is_none() {
        if let Some(artifacts) = captured {
            r.grant.artifacts = artifacts;
            r.state = "ready";
        } else {
            r.stop(
                now,
                if s.ledger.data.held > 0 {
                    "unconfirmed"
                } else {
                    "invalid_reply"
                },
            );
        }
    }
    Ok(())
}

async fn send(app: &App, c: Claim) -> Result<()> {
    // A stop may win after persistence but before the transport is polled.
    tokio::task::yield_now().await;
    let reply = {
        let mut s = app.session.lock().await;
        s.workflow.expire();
        let now = s.workflow.now();
        let current = binding(&s, &app.worker).ok().map(|b| hash(b.to_string()));
        let permitted = s
            .workflow
            .active
            .as_mut()
            .filter(|r| matches_claim(r, &c))
            .is_some_and(|r| {
                if r.state != "reserved"
                    || current.as_ref() != Some(&r.grant.binding)
                    || now + CALL + CLEANUP > r.deadline
                {
                    r.stop(now, "revoked");
                    return false;
                }
                r.state = "sending";
                true
            });
        if !permitted || s.ledger.data.hold_id != c.hold {
            s.ledger.finish_workflow(&c.hold, None)?;
            return Ok(());
        }
        // Poll once under the dispatch fence, then release the lock before waiting for I/O.
        let future = tokio::time::timeout(CALL, c.provider.sandbox_turn(c.turn.body().clone()));
        tokio::pin!(future);
        let initial =
            std::future::poll_fn(|cx| std::task::Poll::Ready(future.as_mut().poll(cx))).await;
        drop(s);
        match initial {
            std::task::Poll::Ready(v) => v,
            std::task::Poll::Pending => future.await,
        }
        .unwrap_or_else(|_| SandboxReply {
            problem: Some("timeout"),
            ..Default::default()
        })
    };
    let mut s = app.session.lock().await;
    finish(&mut s, c, reply)
}

fn sweep(app: &Arc<App>, after: Duration) {
    let weak = Arc::downgrade(app);
    tokio::spawn(async move {
        tokio::time::sleep(after).await;
        if let Some(app) = weak.upgrade() {
            app.session.lock().await.workflow.expire();
        }
    });
}

pub(super) async fn control(
    app: Arc<App>,
    cmd: Control,
    probe: fn() -> Result<Option<std::process::Child>>,
) -> Result<Value> {
    let mut s = app.session.lock().await;
    s.workflow.expire();
    match cmd {
        Control::Preview {
            note,
            base,
            limit,
            seconds,
            repairs,
        } => {
            ensure!(!s.workflow.busy() && s.ledger.data.held == 0);
            s.workflow.invalidate_preview();
            let q = quote(&mut s, &app.worker, note, base, limit, seconds, repairs)?;
            sweep(&app, PREVIEW);
            return Ok(q);
        }
        Control::Start { id } => {
            let run = start(&mut s, &app.worker, &id)?;
            let duration = s.workflow.active.as_ref().context("run")?.grant.duration;
            sweep(&app, duration);
            sweep(&app, duration + RETENTION);
            // The session owns the only write end. Stop, clear and disconnect
            // close it immediately, including when the command is still waiting.
            let ready = match probe() {
                Ok(Some(mut child)) => {
                    let active = s.workflow.active.as_mut().context("run")?;
                    active.state = "checking_worker";
                    active.worker = child.stdin.take();
                    drop(s);
                    let ok = matches!(tokio::task::spawn_blocking(move||child.wait()).await,Ok(Ok(status)) if status.success());
                    s = app.session.lock().await;
                    s.workflow.expire();
                    let r = s
                        .workflow
                        .active
                        .as_mut()
                        .filter(|r| r.grant.run == run && r.stopped.is_none())
                        .context("stopped")?;
                    r.worker = None;
                    r.state = "ready";
                    ok
                }
                Ok(None) => cfg!(test),
                Err(_) => false,
            };
            let c = match if ready {
                claim(&mut s, &app.worker, &run, Role::Intake)
            } else {
                Err(anyhow::anyhow!("worker unavailable"))
            } {
                Ok(c) => c,
                Err(e) => {
                    let now = s.workflow.now();
                    if let Some(r) = &mut s.workflow.active {
                        r.stop(now, "claim_failed");
                    }
                    sweep(&app, RETENTION);
                    return Err(e);
                }
            };
            drop(s);
            send(&app, c).await?;
            sweep(&app, RETENTION);
            s = app.session.lock().await;
        }
        Control::Cancel { run } => {
            if s.workflow.preview.as_ref().is_some_and(|q| q.run == run) {
                s.workflow.invalidate_preview();
            } else {
                let now = s.workflow.now();
                let active = s
                    .workflow
                    .active
                    .as_mut()
                    .filter(|r| r.grant.run == run)
                    .context("run")?;
                active.stop(now, "cancelled");
                sweep(&app, RETENTION);
            }
        }
        Control::Clear { run } => {
            ensure!(
                s.workflow
                    .active
                    .as_ref()
                    .is_some_and(|r| r.grant.run == run)
                    || s.workflow.preview.as_ref().is_some_and(|q| q.run == run)
            );
            s.workflow.reset();
        }
        Control::Snapshot => {}
    }
    Ok(s.workflow.snapshot(&s.ledger))
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::*;
    #[tokio::test]
    async fn workflow_fence_and_limits() {
        let mut session = Session::new(Ledger::open(&env::temp_dir().join(nonce())).unwrap());
        let rate = tariff(CLAUDE).unwrap();
        let provider = Provider::loopback(rate.clone(), 1).unwrap();
        session.connection = Some((Arc::new(provider), rate));
        let offer = |s: &mut Session, seconds, repairs| {
            quote(
                s,
                LOCAL,
                "Count taps".into(),
                None,
                1_000_000,
                seconds,
                repairs,
            )
        };
        assert!(offer(&mut session, 203, 3).is_err());
        assert!(offer(&mut session, 601, 3).is_err());
        assert!(offer(&mut session, 600, 4).is_err());
        assert_eq!(offer(&mut session, 204, 3).unwrap()["calls"], 4);
        assert_eq!(offer(&mut session, 600, 1).unwrap()["calls"], 7);
        let q = offer(&mut session, 600, 3).unwrap();
        let id = q["id"].as_str().unwrap();
        assert!(start(&mut session, "ssh://runner@cloud.example", id).is_err());
        assert!(start(&mut session, LOCAL, id).is_err());
        let q = offer(&mut session, 600, 3).unwrap();
        let run = start(&mut session, LOCAL, q["id"].as_str().unwrap()).unwrap();
        assert!(claim(&mut session, LOCAL, &run, Role::Review).is_err());
        let c = claim(&mut session, LOCAL, &run, Role::Intake).unwrap();
        assert!(claim(&mut session, LOCAL, &run, Role::Intake).is_err());
        let app = Arc::new(App {
            origin: String::new(),
            token: nonce(),
            worker: LOCAL.into(),
            session: Mutex::new(session),
        });
        control(app.clone(), Control::Cancel { run }, || Ok(None))
            .await
            .unwrap();
        send(&app, c).await.unwrap();
        let s = app.session.lock().await;
        assert_eq!(s.ledger.data.spent, 0);
        assert_eq!(s.ledger.data.held, 0);
        assert_eq!(s.status()["balance"]["history"][0]["resolution"], "unsent");
    }
}
