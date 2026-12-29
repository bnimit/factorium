//! Server-owned grants. A quote is volatile. A claim is durable before any network I/O.
use super::*;
use factorium_domain::{
    agent_workflow::{
        Artifacts, CodeRejection, Event, MAX_CANDIDATE_REPLY, MAX_SOURCE, NextEffect,
        OutputProblem, Role, advance,
    },
    catalog::hash,
};
use factorium_pilot::provider::sandbox::{
    FRONTEND_OUTPUT, SandboxReply, WORKFLOW_CALL_LIMIT as CALL, WorkflowContextLimit, WorkflowTurn,
    workflow_maximum, workflow_templates_for,
};

fn default_source_limit() -> usize {
    MAX_SOURCE
}

const PREVIEW: Duration = Duration::from_secs(300);
const RETENTION: Duration = Duration::from_secs(900);
const CLEANUP: Duration = Duration::from_secs(10);

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Control {
    Preview {
        #[serde(default)]
        discovery: bool,
        #[serde(default = "default_source_limit")]
        source_limit: usize,
        note: String,
        base: Option<String>,
        limit: i64,
        seconds: u64,
        repairs: u8,
        #[serde(default)]
        correct: bool,
    },
    Start {
        id: String,
    },
    Snapshot,
    InspectRejected {
        run: String,
        sequence: usize,
    },
    Inspect {
        run: String,
        revision: usize,
    },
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
    repairs: usize,
    correction_limit: usize,
    correct: bool,
    maximum: i64,
    first: String,
    artifacts: Artifacts,
}

struct Active {
    recording: Option<history::Recording>,
    next: NextEffect,
    interrupt: Option<tokio::sync::oneshot::Sender<()>>,
    transitions: Vec<Value>,
    // Keyed by handoff sequence, never serialized by snapshot or passed to an agent.
    rejected: std::collections::BTreeMap<usize, Zeroizing<String>>,
    worker: Option<std::process::ChildStdin>,
    grant: Grant,
    deadline: Instant,
    stopped: Option<Instant>,
    state: &'static str,
    corrections: usize,
    size_retries: usize,
    correcting: Option<OutputProblem>,
    effects: Vec<String>,
    spent: i64,
}

impl Active {
    fn save(&self) -> Result<()> {
        let Some(recording) = &self.recording else {
            return Ok(());
        };
        let a = &self.grant.artifacts;
        let revisions = (1..=a.versions().count())
            .map(|i| a.inspect_version(i))
            .collect::<Result<Vec<_>>>()?;
        let mut transitions = self.transitions.clone();
        for t in &mut transitions {
            if let Some(obj) = t.as_object_mut() {
                obj.remove("inspectable");
                obj.remove("effect");
            }
        }
        recording.save(json!({"run":self.grant.run,"state":self.state,"active":self.stopped.is_none(),
            "run_spent":self.spent,"maximum":self.grant.maximum,"calls":self.effects.len(),"call_limit":self.grant.calls,
            "repair_limit":self.grant.repairs,"corrections":self.corrections,"size_retries":self.size_retries,
            "elapsed_ms":self.stopped.unwrap_or_else(Instant::now).saturating_duration_since(self.deadline-self.grant.duration).as_millis(),
            "transitions":transitions,"versions":revisions.len(),"revisions":revisions,
            "brief":a.brief(),"insights":a.insights(),"discovery":a.discovery()}))
    }
    fn checkpoint(&mut self) -> bool {
        if self.save().is_ok() {
            return true;
        }
        self.recording = None;
        self.stopped = Some(Instant::now());
        self.state = "history_error";
        self.interrupt.take();
        self.worker.take();
        false
    }
    fn apply(&mut self, now: Instant, (artifacts, next): (Artifacts, NextEffect)) {
        self.correcting = None;
        self.grant.artifacts = artifacts;
        self.state = "ready";
        self.next = next;
        match &self.next {
            NextEffect::Stop(reason) => self.stop(now, reason),
            NextEffect::Verified(_) => self.stop(now, "verified"),
            NextEffect::Send(Role::Frontend)
                if self.grant.artifacts.versions().count() > self.grant.repairs
                    || self.effects.len() + 3 > self.grant.calls =>
            {
                self.stop(now, "repair_limit")
            }
            _ => {}
        }
    }
    fn elapsed_ms(&self) -> u64 {
        Instant::now()
            .saturating_duration_since(self.deadline - self.grant.duration)
            .as_millis() as u64
    }
    fn completed(&mut self, micros: Option<i64>) {
        let now = self.elapsed_ms();
        if let Some(event) = self.transitions.last_mut() {
            event["duration_ms"] =
                json!(now.saturating_sub(event["elapsed_ms"].as_u64().unwrap_or(0)));
            event["micros"] = json!(micros);
        }
    }
    fn transition(&mut self, stage: &str, digest: &str) {
        self.transitions.push(
            json!({"sequence":self.transitions.len()+1,"stage":stage,"effect":digest,
            "elapsed_ms":self.elapsed_ms(),"revision":self.grant.artifacts.versions().count()+usize::from(stage=="frontend")}),
        );
    }

    fn stop(&mut self, now: Instant, reason: &'static str) {
        if self.stopped.is_none() {
            self.worker.take();
            self.interrupt.take();
            self.stopped = Some(now);
            self.state = reason;
            self.checkpoint();
        }
    }
}

#[derive(Default)]
pub(super) struct Driver {
    cursor: u64,
    #[cfg(test)]
    pub test_check: Option<fn(&Artifacts) -> Result<factorium_domain::agent_workflow::Checks>>,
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
    pub fn forget(&mut self, run: &str) -> Result<()> {
        if self.active.as_ref().is_some_and(|a| a.grant.run == run) {
            ensure!(!self.busy());
            self.active = None;
        }
        Ok(())
    }
    pub fn reset(&mut self, reason: &'static str) {
        let now = self.now();
        if let Some(active) = &mut self.active {
            active.stop(now, reason);
        }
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
    pub(super) fn observe(&mut self, ledger: &Ledger) -> Value {
        self.cursor += 1;
        let mut snapshot = self.snapshot(ledger);
        snapshot["cursor"] = json!(self.cursor);
        #[cfg(test)]
        {
            snapshot["fixture"] = json!(true);
        }
        snapshot
    }
    fn snapshot(&self, ledger: &Ledger) -> Value {
        let mut s = json!({"state":"idle","spent":ledger.data.spent,"held":ledger.data.held,
          "available":ledger.data.limit-ledger.data.spent-ledger.data.held});
        if let Some(r) = &self.active {
            s["run"] = json!(r.grant.run);
            s["active"] = json!(r.stopped.is_none());
            s["call_limit"] = json!(r.grant.calls);
            s["repair_limit"] = json!(r.grant.repairs);
            s["correction_limit"] = json!(r.grant.correction_limit);
            s["source_limit"] = json!(r.grant.artifacts.source_limit());
            s["size_retries"] = json!(r.size_retries);
            s["corrections"] = json!(r.corrections);
            s["versions"] = json!(r.grant.artifacts.versions().count());
            s["insights"] = json!(r.grant.artifacts.insights());
            s["discovery"] = json!(r.grant.artifacts.discovery());
            s["brief"] = json!(r.grant.artifacts.brief());
            s["note"] = json!(r.grant.artifacts.note());
            s["elapsed_ms"] = json!(
                r.stopped
                    .unwrap_or_else(|| self.now())
                    .saturating_duration_since(r.deadline - r.grant.duration)
                    .as_millis()
            );
            s["model"] = json!(r.grant.artifacts.receipts().first().map(|r| &r.model));
            s["state"] = json!(r.state);
            s["transitions"] = json!(r.transitions);
            s["checks"] = json!(r.grant.artifacts.checks_count());
            if let NextEffect::Verified(subject) = &r.next
                && r.state == "verified"
            {
                s["verified"] = json!(subject);
            }
            if matches!(r.state, "question" | "unsupported") {
                s["clarification"] = json!(r.grant.artifacts.brief().map(|b| &b.intent));
            }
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
    checks::verify_runner()?;
    let recipe: Value = serde_json::from_str(MODULE)?;
    let mut cmd = Process::new("python3");
    cmd.env_clear().current_dir(checks::ROOT);
    for k in ["PATH", "HOME"] {
        if let Some(v) = env::var_os(k) {
            cmd.env(k, v);
        }
    }
    let mut child = cmd
        .args(["-I", "-B", "tools/sandbox_worker.py", LOCAL, "--trace"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let data = json!({"source":recipe["starter"],"labels":[],"clock":0});
    if let Err(e) = writeln!(child.stdin.as_mut().context("probe")?, "{data}") {
        drop(child.stdin.take());
        let _ = child.wait();
        return Err(e.into());
    }
    Ok(Some(child))
}

fn binding(s: &Session, worker: &str, source_limit: usize) -> Result<Value> {
    ensure!(worker == LOCAL);
    let (_, rate) = s.connection.as_ref().context("connect first")?;
    Ok(
        json!({"worker":worker,"worker_digest":checks::runner_digest(),"tariff":rate,
        "endpoint":Adapter::direct(&rate.provider)?.direct_endpoint(),
        "generation":s.generation,"source_limit":source_limit,"frontend_output_tokens":FRONTEND_OUTPUT,"templates":workflow_templates_for(source_limit)?}),
    )
}

fn active_binding(s: &Session, worker: &str) -> Result<Value> {
    binding(
        s,
        worker,
        s.workflow
            .active
            .as_ref()
            .context("missing run")?
            .grant
            .artifacts
            .source_limit(),
    )
}

struct Limits {
    discovery: bool,
    source_limit: usize,
    limit: i64,
    seconds: u64,
    repairs: u8,
    correct: bool,
}
fn quote(
    s: &mut Session,
    worker: &str,
    note: String,
    base: Option<String>,
    limits: Limits,
) -> Result<Value> {
    let Limits {
        discovery,
        source_limit,
        limit,
        seconds,
        repairs,
        correct,
    } = limits;
    ensure!(!s.workflow.busy() && !s.ledger.billing_blocked() && s.ledger.data.held == 0);
    ensure!((1..=1_000_000).contains(&limit) && repairs <= 3 && seconds <= 600);
    let scope = binding(s, worker, source_limit)?;
    let (_, rate) = s.connection.as_ref().context("connect first")?;
    let maximum = rate.maximum()?;
    let frontend = workflow_maximum(rate, Role::Frontend)?;
    let round_cost = frontend + 2 * maximum;
    let budget = limit.min(s.ledger.data.limit - s.ledger.data.spent);
    let planning = if discovery { 4usize } else { 1 };
    let planning_cost = planning as i64 * maximum;
    // Intake and optional discovery plus complete rounds. Each round reserves three calls and six local checks.
    let rounds = (1..=u64::from(repairs) + 1)
        .rev()
        .find(|n| {
            planning_cost + (*n as i64) * round_cost <= budget
                && 42 + planning as u64 * CALL.as_secs() + 132 * n <= seconds
        })
        .context("no complete round fits")?;
    let normal = planning + 3 * rounds as usize;
    let normal_cost = planning_cost + rounds as i64 * round_cost;
    // A static rejection skips both assessors. A new attempt can then
    // fit even when a second fully reviewed round would not. Advertise
    // that ceiling before approval and keep the same hard grant on every send.
    let full_repairs = rounds as usize - 1;
    let requested = usize::from(repairs);
    let calls = (normal + if correct { 4 } else { 0 })
        .max(planning + 3 + requested)
        .min(13)
        .min(normal + ((budget - normal_cost) / maximum) as usize)
        .min(((seconds - 84) / CALL.as_secs()) as usize);
    let repair_limit = requested.min(calls - planning - 3);
    let correction_limit = if correct {
        4.min(calls - planning - 3)
    } else {
        0
    };
    // A correction may be a larger frontend call. Keep every dispatch
    // under both this quote and the independent checkout balance.
    let total = budget.min(normal_cost + (calls - normal) as i64 * frontend);
    let run = nonce();
    let artifacts =
        Artifacts::with_source_limit(run.clone(), note.clone(), base.clone(), source_limit)?;
    let artifacts = if discovery {
        artifacts.with_discovery()?
    } else {
        artifacts
    };
    let first = rate.workflow_body(&artifacts, Role::Intake)?;
    let preview = json!({"history_days":s.ledger.history.days,"discovery":discovery,"run":run,"note":note,"base":base,"scope":scope,"first":first.body(),
        "source_limit":source_limit,"maximum":total,"calls":calls,"repairs":repair_limit,"full_repairs":full_repairs,
        "correct":correct,"correction_limit":correction_limit,"corrections_per_turn":correction_limit.min(2),"second_correction":"QA and review may correct a different eligible format issue. Other roles must repeat the same eligible rule. Uses the same run budget.","seconds":seconds,"expires_in":PREVIEW.as_secs(),
        "inputs":["brief","source","validation diagnostics","check results","QA and review findings"],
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
        repairs: repair_limit,
        correction_limit,
        correct,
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
    s.sync_billing();
    s.workflow.expire();
    ensure!(!s.workflow.busy() && !s.ledger.billing_blocked() && s.ledger.data.held == 0);
    ensure!(s.workflow.preview.as_ref().is_some_and(|q| q.id == id));
    ensure!(
        s.ledger.history.replay_lock.try_lock().is_ok(),
        "Replay in progress"
    );
    let q = s.workflow.preview.take().context("expired")?;
    ensure!(
        q.binding
            == hash(serde_json::to_vec(&binding(
                s,
                worker,
                q.artifacts.source_limit()
            )?)?)
    );
    ensure!(q.maximum <= s.ledger.data.limit - s.ledger.data.spent);
    let run = q.run.clone();
    s.pending = None;
    let model = s
        .connection
        .as_ref()
        .context("missing connection")?
        .1
        .model
        .clone();
    s.workflow.active = Some(Active {
        recording: history::Recording::new(&s.ledger.history, model),
        next: NextEffect::Send(Role::Intake),
        interrupt: None,
        transitions: vec![],
        rejected: Default::default(),
        worker: None,
        deadline: s.workflow.now() + q.duration,
        grant: q,
        stopped: None,
        state: "ready",
        effects: vec![],
        corrections: 0,
        size_retries: 0,
        correcting: None,
        spent: 0,
    });
    ensure!(
        s.workflow
            .active
            .as_mut()
            .context("missing run")?
            .checkpoint(),
        "History unavailable"
    );
    if let Err(e) = s.ledger.history.prune(false) {
        let now = s.workflow.now();
        if let Some(r) = s.workflow.active.as_mut() {
            r.stop(now, "history_error");
        }
        return Err(e);
    }
    Ok(run)
}

struct Claim {
    run: String,
    hold: String,
    effect: String,
    turn: WorkflowTurn,
    provider: Arc<Provider>,
}
/// Include the current call and reserve the other roles needed to
/// complete verification of this revision.
fn calls_to_finish(role: Role, discovery: bool) -> usize {
    match role {
        Role::Intake => {
            if discovery {
                7
            } else {
                4
            }
        }
        Role::Market => 6,
        Role::Research => 5,
        Role::Feasibility => 4,
        Role::Frontend => 3,
        Role::Automation => 2,
        Role::Review => 1,
    }
}

fn claim(s: &mut Session, worker: &str, run: &str, role: Role) -> Result<Claim> {
    s.workflow.expire();
    let bound = hash(serde_json::to_vec(&active_binding(s, worker)?)?);
    let now = s.workflow.now();
    let r = s.workflow.active.as_mut().context("missing run")?;
    ensure!(r.grant.run == run && r.state == "ready" && r.grant.binding == bound);
    let (provider, rate) = s.connection.as_ref().context("connection")?;
    // Static rejections return to frontend without QA or review. The domain
    // transition selects the next role and input() validates its prerequisites.
    let first = r.grant.artifacts.receipts().is_empty();
    ensure!(r.effects.len() < r.grant.calls && r.next == NextEffect::Send(role));
    let turn = rate.workflow_attempt(&r.grant.artifacts, role, r.correcting.clone())?;
    let body = hash(serde_json::to_vec(turn.body())?);
    ensure!(!first || r.correcting.is_some() || body == r.grant.first);
    let round = r.grant.artifacts.versions().count() + usize::from(role == Role::Frontend);
    let effect = hash(serde_json::to_vec(&(
        run,
        round,
        role,
        turn.input_digest(),
        body,
    ))?);
    ensure!(!r.effects.contains(&effect));
    let max = workflow_maximum(rate, role)?;
    let required = calls_to_finish(role, r.grant.artifacts.discovery());
    let seconds = required as u64 * CALL.as_secs() + if required >= 3 { 42 } else { 0 };
    ensure!(r.effects.len() + required <= r.grant.calls);
    let remaining = (r.grant.maximum - r.spent).min(s.ledger.data.limit - s.ledger.data.spent);
    let reserve = rate.maximum()? * required as i64
        + if required >= 3 {
            workflow_maximum(rate, Role::Frontend)? - rate.maximum()?
        } else {
            0
        };
    if reserve > remaining {
        r.stop(now, "insufficient_budget");
        anyhow::bail!("insufficient budget for verification");
    }
    if now + Duration::from_secs(seconds) + CLEANUP > r.deadline {
        r.stop(now, "insufficient_time");
        anyhow::bail!("insufficient time for verification");
    }
    let hold = s
        .ledger
        .hold_workflow(max, role, &rate.model, effect.clone())?;
    r.effects.push(effect.clone());
    r.transition(role.id(), &effect);
    if role == Role::Frontend
        && let Some(strategy) = r.grant.artifacts.repair_strategy()
        && let Some(event) = r.transitions.last_mut()
    {
        event["repair_strategy"] = json!(strategy);
    }
    if let Some(problem) = &r.correcting {
        let transition = r.transitions.last_mut().context("claimed transition")?;
        if problem.code() == "candidate_size" {
            r.size_retries += 1;
            transition["resize"] = json!(true);
        } else {
            r.corrections += 1;
            transition["correction"] = json!(true);
            transition["correction_attempt"] = json!(if problem.final_attempt() { 2 } else { 1 });
        }
    }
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

enum Screening {
    Safe,
    Incomplete,
    Sensitive,
}

// Check each quoted string, including duplicate fields, before retaining text.
// An incomplete string can be corrected without showing or forwarding it.
fn screen(value: &str) -> Screening {
    if !text(value, MAX_CANDIDATE_REPLY) {
        return Screening::Sensitive;
    }
    // JSON escapes can conceal sensitive strings from the envelope check.
    let mut chars = value.char_indices();
    while let Some((start, c)) = chars.next() {
        if c != '"' {
            continue;
        }
        let mut closed = false;
        while let Some((end, c)) = chars.next() {
            if c == '\\' {
                chars.next();
            } else if c == '"' {
                let Ok(decoded) = serde_json::from_str::<String>(&value[start..=end]) else {
                    return Screening::Incomplete;
                };
                if !decoded.trim().is_empty() && !text(&decoded, MAX_CANDIDATE_REPLY) {
                    return Screening::Sensitive;
                }
                closed = true;
                break;
            }
        }
        if !closed {
            return Screening::Incomplete;
        }
    }
    Screening::Safe
}

fn finish(s: &mut Session, c: Claim, mut reply: SandboxReply) -> Result<()> {
    s.workflow.expire();

    let valid = s
        .workflow
        .active
        .as_ref()
        .is_some_and(|r| matches_claim(r, &c) && r.state == "sending");
    let mut captured = None;
    let mut invalid = None;
    let screening = reply.answer.as_deref().map(screen);
    if valid && reply.problem.is_none() && matches!(screening, Some(Screening::Sensitive)) {
        reply.problem = Some("unsafe_text");
    }
    if valid {
        let current = s.workflow.active.as_ref().context("run")?;
        let artifacts = current.grant.artifacts.clone();
        match c.turn.complete(artifacts, &reply) {
            Ok(step) => captured = Some(step),
            Err(err) if reply.problem.is_none() => {
                invalid = err.downcast_ref::<OutputProblem>().cloned();
                reply.problem = Some(
                    invalid
                        .as_ref()
                        .map_or("workflow_output", OutputProblem::code),
                );
            }
            Err(_) => {}
        }
    }
    let settled = s
        .ledger
        .finish_workflow(&c.hold, Some(&reply), invalid.as_ref());
    s.workflow.expire();
    let now = s.workflow.now();
    let Some(r) = s
        .workflow
        .active
        .as_mut()
        .filter(|r| r.grant.run == c.run && r.effects.last() == Some(&c.effect))
    else {
        if settled? {
            s.ledger.history.late_usage(&c.run, &reply)?;
        }
        return Ok(());
    };
    if !matches!(settled, Ok(true)) {
        r.stop(now, "accounting");
        return settled.map(|_| ());
    }
    r.completed(reply.usage.as_ref().map(|m| m.micros));
    if let Some(t) = r.transitions.last_mut() {
        t["http"] = json!(reply.http);
        t["stop"] = json!(reply.stop);
        if let Some(m) = reply.usage.as_ref() {
            t["input"] = json!(m.input);
            t["output"] = json!(m.output);
        }
    }
    if let Some(m) = reply.usage {
        r.spent += m.micros;
    }
    if let Some(problem) = reply.problem
        && let Some(event) = r.transitions.last_mut()
    {
        event["problem"] = json!(problem);
        if let Some(issue) = &invalid {
            event["category"] = json!(issue.category());
            event["guidance"] = json!(issue.guidance());
            if r.stopped.is_none()
                && s.ledger.data.held == 0
                && let Some(answer) = reply.answer.take().map(Zeroizing::new)
                && matches!(screening, Some(Screening::Safe))
            {
                event["inspectable"] = json!(true);
                r.rejected.insert(r.transitions.len(), answer);
            }
        }
    }
    if r.stopped.is_none() {
        if let Some(reason @ ("decision_changed" | "ambiguous_assessment")) = reply.problem {
            r.stop(now, reason);
        } else if let Some(artifacts) = captured {
            if artifacts.0.normalized()
                && let Some(event) = r.transitions.last_mut()
            {
                event["normalized"] = json!(true);
            }
            r.apply(now, artifacts);
        } else if let Some(problem) = invalid
            && s.ledger.data.held == 0
            && (r.grant.correct || problem.code() == "candidate_size")
        {
            let NextEffect::Send(role) = r.next else {
                r.stop(now, "invalid_reply");
                return Ok(());
            };
            let remaining = calls_to_finish(role, r.grant.artifacts.discovery());
            if problem.code() == "candidate_size" {
                if !r.grant.correct
                    || r.size_retries >= 1
                    || r.correcting.is_some()
                    || r.effects.len() + remaining > r.grant.calls
                {
                    r.stop(now, "source_limit");
                } else {
                    r.correcting = Some(problem);
                    r.state = "ready";
                }
            } else if r.corrections >= r.grant.correction_limit
                || r.effects.len() + remaining > r.grant.calls
            {
                r.stop(now, "correction_limit");
            } else {
                let next = match &r.correcting {
                    Some(prior) => problem.repeat_after(prior, role),
                    None => Some(problem),
                };
                if let Some(next) = next {
                    r.correcting = Some(next);
                    r.state = "ready";
                } else {
                    r.stop(now, "correction_limit");
                }
            }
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
        let current = active_binding(&s, &app.worker)
            .ok()
            .map(|b| hash(b.to_string()));
        s.sync_billing();
        let billing_blocked = s.ledger.billing_blocked();
        let permitted = s
            .workflow
            .active
            .as_mut()
            .filter(|r| matches_claim(r, &c))
            .is_some_and(|r| {
                if billing_blocked
                    || r.state != "reserved"
                    || current.as_ref() != Some(&r.grant.binding)
                    || now + CALL + CLEANUP > r.deadline
                {
                    r.stop(now, "revoked");
                    return false;
                }
                r.state = "sending";
                r.checkpoint()
            });
        if !permitted || s.ledger.data.hold_id != c.hold {
            s.ledger.finish_workflow(&c.hold, None, None)?;
            return Ok(());
        }
        // Poll once under the dispatch fence, then release the lock before waiting for I/O.
        let future = tokio::time::timeout(CALL, c.provider.workflow_turn(&c.turn));
        tokio::pin!(future);
        let initial =
            std::future::poll_fn(|cx| std::task::Poll::Ready(future.as_mut().poll(cx))).await;
        drop(s);
        match initial {
            std::task::Poll::Ready(v) => v,
            std::task::Poll::Pending => future.await,
        }
        .unwrap_or_else(|_| SandboxReply {
            problem: Some("workflow_timeout"),
            ..Default::default()
        })
    };
    let mut s = app.session.lock().await;
    let result = finish(&mut s, c, reply);
    if let Some(r) = s.workflow.active.as_mut() {
        r.checkpoint();
    }
    result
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
    if !matches!(cmd, Control::Snapshot) {
        ensure!(!s.apps.busy());
        s.apps.invalidate();
    }
    match cmd {
        Control::Preview {
            discovery,
            source_limit,
            note,
            base,
            limit,
            seconds,
            repairs,
            correct,
        } => {
            ensure!(!s.workflow.busy() && !s.ledger.billing_blocked() && s.ledger.data.held == 0);
            s.workflow.invalidate_preview();
            let q = quote(
                &mut s,
                &app.worker,
                note,
                base,
                Limits {
                    discovery,
                    source_limit,
                    limit,
                    seconds,
                    repairs,
                    correct,
                },
            )?;
            sweep(&app, PREVIEW);
            // Probe the built-in starter only. Never reveal a grant if the worker
            // is unavailable or another tab changed the binding during the probe.
            drop(s);
            let ready = tokio::task::spawn_blocking(move || -> Result<bool> {
                let Some(mut child) = probe()? else {
                    return Ok(cfg!(test));
                };
                let _input = child.stdin.take().context("worker input")?;
                Ok(child.wait()?.success())
            })
            .await?;
            s = app.session.lock().await;
            s.workflow.expire();
            ensure!(s.workflow.preview.as_ref().is_some_and(|g| q["id"] == g.id));
            if !matches!(ready, Ok(true)) {
                s.workflow.invalidate_preview();
                anyhow::bail!("worker unavailable")
            }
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
            if !ready {
                let now = s.workflow.now();
                if let Some(r) = &mut s.workflow.active {
                    r.stop(now, "worker_unavailable");
                }
                sweep(&app, RETENTION);
                anyhow::bail!("worker unavailable")
            }
            drop(s);
            let outcome = drive(&app, &run).await;
            sweep(&app, RETENTION);
            outcome?;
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
            s.workflow.reset("cleared");
        }
        Control::InspectRejected { run, sequence } => {
            let answer = s
                .workflow
                .active
                .as_ref()
                .filter(|r| r.grant.run == run)
                .and_then(|r| r.rejected.get(&sequence))
                .context("reply unavailable")?;
            return Ok(json!({"answer":answer.as_str()}));
        }
        Control::Inspect { run, revision } => {
            let active = s
                .workflow
                .active
                .as_ref()
                .filter(|r| r.grant.run == run)
                .context("run")?;
            return active.grant.artifacts.inspect_version(revision);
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
                Limits {
                    discovery: false,
                    source_limit: MAX_SOURCE,
                    limit: 1_000_000,
                    seconds,
                    repairs,
                    correct: false,
                },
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
    #[tokio::test]
    async fn workflow_targeted_repair_reserves_reviews_before_dispatch() -> Result<()> {
        use factorium_pilot::provider::sandbox::Meter;
        for (limit, expected) in [
            (337_920, "insufficient_budget"),
            (500_000, "insufficient_time"),
        ] {
            let rate = tariff(CLAUDE)?;
            let mut s = Session::new(Ledger::open(&env::temp_dir().join(nonce()))?);
            s.connection = Some((Arc::new(Provider::loopback(rate.clone(), 1)?), rate));
            let q = quote(
                &mut s,
                LOCAL,
                "Count taps".into(),
                None,
                Limits {
                    discovery: false,
                    source_limit: MAX_SOURCE,
                    limit,
                    seconds: 600,
                    repairs: 1,
                    correct: false,
                },
            )?;
            assert_eq!(q["repairs"], 1);
            let run = start(&mut s, LOCAL, q["id"].as_str().unwrap())?;
            for (role, output, micros, body) in [
                (
                    Role::Intake,
                    768,
                    60_672,
                    json!({"profile":"buttons","outcome":"ready","intent":"Count","assumptions":[],"exclusions":[],"examples":[{"presses":[],"buttons":["Add"]}]}),
                ),
                (
                    Role::Frontend,
                    3072,
                    95_232,
                    json!({"source":"const x=;","addressed":[]}),
                ),
            ] {
                let c = claim(&mut s, LOCAL, &run, role)?;
                s.workflow.active.as_mut().unwrap().state = "sending";
                finish(
                    &mut s,
                    c,
                    SandboxReply {
                        http: Some(200),
                        stop: Some("end_turn"),
                        usage: Some(Meter {
                            input: 16384,
                            output,
                            micros,
                        }),
                        answer: Some(body.to_string()),
                        ..Default::default()
                    },
                )?;
            }
            let r = s.workflow.active.as_mut().unwrap();
            let subject = r.grant.artifacts.candidate_subject()?;
            let issue =
                serde_json::from_value(json!({"rule":"missing_expression","line":1,"column":9}))?;
            let step = advance(r.grant.artifacts.clone(), Event::Rejected(subject, issue))?;
            r.apply(Instant::now(), step);
            assert_eq!(r.state, "ready");
            if expected == "insufficient_time" {
                s.workflow.offset = Duration::from_secs(470);
            }
            let app = Arc::new(App {
                origin: String::new(),
                token: nonce(),
                worker: LOCAL.into(),
                session: Mutex::new(s),
            });
            let result = drive(&app, &run).await;
            let s = app.session.lock().await;
            let saved = s.ledger.history.get(&run)?;
            assert_eq!(saved["state"], expected);
            result?;
            assert_eq!(saved["calls"], 2);
            assert_eq!(s.ledger.data.held, 0);
            assert_eq!(s.ledger.data.spent, 155_904);
        }
        Ok(())
    }

    #[tokio::test]
    async fn workflow_correction_dispatch_fences() {
        use factorium_pilot::provider::sandbox::Meter;
        for condition in [
            "disabled",
            "encoded",
            "unconfirmed",
            "connect_timeout",
            "response_timeout",
            "body_timeout",
            "workflow_timeout",
            "refusal",
            "timeout",
            "unsafe_text",
            "truncated",
            "cancel",
            "expired",
            "changed",
        ] {
            let rate = tariff(CLAUDE).unwrap();
            let mut s = Session::new(Ledger::open(&env::temp_dir().join(nonce())).unwrap());
            let provider = Provider::loopback(rate.clone(), 1).unwrap();
            s.connection = Some((Arc::new(provider), rate.clone()));
            let q = quote(
                &mut s,
                LOCAL,
                "Count taps".into(),
                None,
                Limits {
                    discovery: false,
                    source_limit: MAX_SOURCE,
                    limit: 1_000_000,
                    seconds: 600,
                    repairs: 3,
                    correct: condition != "disabled",
                },
            )
            .unwrap();
            let run = start(&mut s, LOCAL, q["id"].as_str().unwrap()).unwrap();
            let c = claim(&mut s, LOCAL, &run, Role::Intake).unwrap();
            s.workflow.active.as_mut().unwrap().state = "sending";
            let timed_out = condition.ends_with("_timeout");
            let reply = if timed_out {
                SandboxReply {
                    http: (condition == "body_timeout").then_some(200),
                    problem: Some(condition),
                    ..Default::default()
                }
            } else {
                SandboxReply {
                    http: Some(200),
                    stop: Some("end_turn"),
                    usage: (condition != "unconfirmed").then(|| Meter {
                        input: 100,
                        output: 50,
                        micros: 1050,
                    }),
                    answer: Some(if condition == "encoded" {
                        r#"{"intent":"sk\u002dant-test-only"}"#.to_owned()
                    } else {
                        "BROKEN ORIGINAL".into()
                    }),
                    problem: match condition {
                        "refusal" | "timeout" | "unsafe_text" | "truncated" => Some(condition),
                        _ => None,
                    },
                    ..Default::default()
                }
            };
            let result = finish(&mut s, c, reply);
            if let Some(r) = s.workflow.active.as_mut() {
                r.checkpoint();
            }
            result.unwrap();
            let snapshot = s.workflow.snapshot(&s.ledger);
            assert!(!s.status().to_string().contains("BROKEN ORIGINAL"));
            assert_eq!(
                snapshot["transitions"][0]["inspectable"] == true,
                matches!(condition, "disabled" | "cancel" | "expired" | "changed")
            );
            if condition == "encoded" {
                assert_eq!(snapshot["transitions"][0]["problem"], "unsafe_text");
            }
            match condition {
                "cancel" | "expired" | "changed" => {
                    assert_eq!(snapshot["state"], "ready");
                    let at = s.workflow.now();
                    match condition {
                        "cancel" => s.workflow.active.as_mut().unwrap().stop(at, "cancelled"),
                        "expired" => s.workflow.offset = Duration::from_secs(599),
                        _ => s.generation = nonce(),
                    }
                    assert!(claim(&mut s, LOCAL, &run, Role::Intake).is_err());
                }
                _ if timed_out || condition == "unconfirmed" => {
                    if timed_out {
                        assert_eq!(snapshot["transitions"][0]["problem"], condition);
                        assert_eq!(s.status()["balance"]["history"][0]["problem"], condition);
                    }
                    assert_eq!(snapshot["state"], "unconfirmed");
                    assert_eq!(snapshot["held"], rate.maximum().unwrap());
                }
                _ => assert_eq!(snapshot["state"], "invalid_reply"),
            }
            assert_eq!(s.workflow.snapshot(&s.ledger)["calls"], 1);
            if condition == "disabled" {
                assert_eq!(s.workflow.active.as_ref().unwrap().rejected.len(), 1);
                s.workflow.offset = RETENTION + Duration::from_secs(1);
                s.workflow.expire();
                assert!(s.workflow.active.is_none());
            }
        }
    }
}

/// Single owner of an approved run. Never hold the session across a worker or provider wait.
async fn drive(app: &App, run: &str) -> Result<()> {
    loop {
        let mut s = app.session.lock().await;
        s.workflow.expire();
        let now = s.workflow.now();
        #[cfg(test)]
        let fixture = s.workflow.test_check;
        let binding_now = active_binding(&s, &app.worker)
            .ok()
            .map(|v| hash(v.to_string()));
        let Some(r) = s
            .workflow
            .active
            .as_mut()
            .filter(|r| r.grant.run == run && r.stopped.is_none())
        else {
            return Ok(());
        };
        if binding_now.as_ref() != Some(&r.grant.binding) {
            r.stop(now, "revoked");
            return Ok(());
        }
        ensure!(r.state == "ready");
        match r.next {
            NextEffect::Send(role) => {
                let c = match claim(&mut s, &app.worker, run, role) {
                    Ok(c) => c,
                    Err(e) => {
                        if let Some(r) = &mut s.workflow.active {
                            // A reserve check may have already saved a normal stop.
                            if r.stopped.is_some() {
                                return Ok(());
                            }
                            if let Some(limit) = e.downcast_ref::<WorkflowContextLimit>() {
                                r.transition(role.id(), "");
                                if let Some(event) = r.transitions.last_mut() {
                                    event["unsent"] = json!(true);
                                    event["problem"] = json!("context_limit");
                                    event["category"] = json!("context");
                                    event["guidance"] = json!(limit.to_string());
                                }
                                r.stop(now, "context_limit");
                                return Ok(());
                            }
                            r.stop(now, "claim_failed");
                        }
                        return Err(e);
                    }
                };
                drop(s);
                send(app, c).await?;
            }
            NextEffect::Verify => {
                // Leave room for QA, independent review and worker cleanup.
                let checks_deadline = r.deadline - CALL * 2 - CLEANUP;
                if now >= checks_deadline {
                    r.stop(now, "insufficient_time");
                    return Ok(());
                }
                let copy = r.grant.artifacts.clone();
                let subject = copy.candidate_subject()?;
                let (tx, rx) = tokio::sync::oneshot::channel();
                r.interrupt = Some(tx);
                r.state = "checking";
                r.transition("worker", &subject.source_digest);
                if !r.checkpoint() {
                    return Ok(());
                }
                drop(s);
                let check = checks::check(&copy, checks_deadline, rx);
                #[cfg(test)]
                let evidence = if let Some(f) = fixture {
                    drop(check);
                    f(&copy)
                } else {
                    check.await
                };
                #[cfg(not(test))]
                let evidence = check.await;
                let mut s = app.session.lock().await;
                s.workflow.expire();
                let now = s.workflow.now();
                let Some(r) = s
                    .workflow
                    .active
                    .as_mut()
                    .filter(|r| r.grant.run == run && r.state == "checking")
                else {
                    return Ok(());
                };
                r.interrupt = None;
                r.completed(None);
                if now >= checks_deadline || r.grant.artifacts.candidate_subject()? != subject {
                    r.stop(now, "stale_checks");
                    return Ok(());
                }
                let event = match evidence {
                    Ok(report) => {
                        if let Some(t) = r.transitions.last_mut() {
                            t["failed"] = json!(report.failed);
                            t["result"] = json!(if report.failed.is_empty() {
                                "passed"
                            } else {
                                "failed"
                            });
                        }
                        Event::Checked(report)
                    }
                    Err(err) => {
                        let Some(issue) = err.downcast_ref::<CodeRejection>().copied() else {
                            if let Some(t) = r.transitions.last_mut() {
                                t["problem"] = json!("inconclusive_checks");
                            }
                            r.stop(now, "inconclusive_checks");
                            return Ok(());
                        };
                        let transition =
                            r.transitions.last_mut().context("validation transition")?;
                        transition["problem"] = json!(issue.rule);
                        transition["guidance"] = json!(issue.to_string());
                        transition["validation"] = json!(true);
                        transition["category"] = json!("code");
                        Event::Rejected(subject, issue)
                    }
                };
                let step = advance(r.grant.artifacts.clone(), event);
                match step {
                    Ok(step) => {
                        r.apply(now, step);
                        r.checkpoint();
                    }
                    Err(_) => r.stop(now, "inconclusive_checks"),
                }
            }
            NextEffect::Stop(_) | NextEffect::Verified(_) => anyhow::bail!("terminal workflow"),
        }
    }
}
