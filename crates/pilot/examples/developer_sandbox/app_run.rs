//! Local discovery. Only the host chooses the recipient, claim and budget.
use super::*;
use factorium_domain::{
    app_run::{self as policy, Autonomy, Choice, Draft, Event, Next, Outcome, Run, Ticket, Work},
    catalog::hash,
};
use factorium_pilot::provider::app_run::{self as discovery, Artifact, Fit};
use factorium_pilot::provider::sandbox::SandboxReply;

#[path = "adaptive.rs"]
mod adaptive;
#[path = "app_checks.rs"]
mod app_checks;
#[path = "app_delivery.rs"]
mod app_delivery;
#[path = "app_recovery.rs"]
mod recovery;
#[path = "reply_rules.rs"]
mod reply_rules;
use discovery::ReplyIssue;
use recovery::Rejection;
#[path = "app_versions.rs"]
mod app_versions;
#[path = "engineering.rs"]
mod engineering;
use engineering::Engineering;
const SCHEMA: &str = "app_run.v1";
const ROLES: [&str; 10] = [
    "intake",
    "market",
    "research",
    "feasibility",
    "product",
    "design",
    "frontend",
    "backend",
    "automation",
    "review",
];
const FIXTURE: &str = "Offline garden example. Fixed fictional replies and simulated charges. Stops before engineering.";
const DIRECT: &str = "Sends your fictional idea, prior role outputs, answers and approved edits to Anthropic. No tools, browsing or code execution. Stops before engineering. Sent calls may be billed.";
const MAX_CALLS: usize = 13;
const TTL: u64 = 300;
const CALL_SECONDS: u64 = 30;
const RUN_SECONDS: u64 = 600;
const KEEP: usize = 30;

fn operation_id(id: &str) -> bool {
    (1..=80).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(super) enum Scope {
    Discovery,
    Proposal,
    Build,
    Verify,
    Full,
}
impl Scope {
    fn calls(self) -> usize {
        if self == Self::Discovery {
            5
        } else if self == Self::Proposal {
            6
        } else {
            ROLES.len()
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Control {
    Plan {
        operation: String,
        note: String,
        scope: Scope,
        limit: i64,
        #[serde(default)]
        autonomy: Autonomy,
        #[serde(default)]
        options: adaptive::Options,
        #[serde(default)]
        correction: bool,
    },
    Preview {
        operation: String,
        note: String,
        scope: Scope,
        limit: i64,
        #[serde(default)]
        autonomy: Autonomy,
        #[serde(default)]
        repairs: u8,
        #[serde(default)]
        correction: bool,
    },
    Requote {
        operation: String,
        run: String,
        revision: u64,
        scope: Scope,
        #[serde(default)]
        repairs: u8,
        #[serde(default)]
        correction: bool,
    },
    BuildProposal {
        #[serde(default)]
        source_only: bool,
        operation: String,
        run: String,
        revision: u64,
    },
    CancelQuote {
        operation: String,
        quote: String,
    },
    Recover {
        operation: String,
        run: String,
        revision: u64,
        #[serde(default)]
        correction: bool,
    },
    RecheckDesign {
        operation: String,
        run: String,
        revision: u64,
    },
    InspectRejection {
        operation: String,
        run: String,
        revision: u64,
        turn: usize,
    },
    Start {
        operation: String,
        run: String,
        revision: u64,
        quote: String,
    },
    Resume {
        operation: String,
        run: String,
        revision: u64,
        quote: String,
    },
    Decide {
        operation: String,
        run: String,
        revision: u64,
        decision: String,
        choice: Choice,
    },
    Revise {
        operation: String,
        run: String,
        revision: u64,
        decision: String,
        feedback: Option<String>,
        #[serde(default)]
        design_only: bool,
        answers: Option<Vec<String>>,
    },
    Narrow {
        operation: String,
        run: String,
        revision: u64,
    },
    Pause {
        operation: String,
        run: String,
        revision: u64,
    },
    Stop {
        operation: String,
        run: String,
        revision: u64,
    },
    Switch {
        operation: String,
        run: String,
        revision: u64,
        autonomy: Autonomy,
    },
    Delete {
        operation: String,
        run: String,
        revision: u64,
    },
    Open {
        operation: String,
        run: String,
        revision: u64,
    },
    ClosePreview {
        operation: String,
        run: String,
        revision: u64,
    },
    Accept {
        operation: String,
        run: String,
        revision: u64,
        decision: String,
    },
    ObserveVersion {
        operation: String,
        run: String,
        revision: u64,
        note: String,
        consent: bool,
        limit: i64,
    },
    Change {
        operation: String,
        run: String,
        revision: u64,
        note: String,
        limit: i64,
        #[serde(default)]
        autonomy: Autonomy,
        #[serde(default)]
        repairs: u8,
        #[serde(default)]
        correction: bool,
    },
    Rollback {
        operation: String,
        run: String,
        revision: u64,
    },
    Reconnect {
        operation: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Phase {
    Running,
    AwaitingInput,
    AwaitingApproval,
    Paused,
    Stopped,
    Failed,
    Ready,
    Accepted,
    Report,
    Blocked,
}
impl Phase {
    fn active(self) -> bool {
        matches!(
            self,
            Self::Running | Self::AwaitingInput | Self::AwaitingApproval
        )
    }
    fn closed(self) -> bool {
        matches!(
            self,
            Self::Report
                | Self::Stopped
                | Self::Failed
                | Self::Blocked
                | Self::Ready
                | Self::Accepted
        )
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pending {
    effect: String,
    hold: String,
    role: String,
    request: String,
    sent: bool,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    #[serde(default)]
    audit: reply_rules::Audit,
    effect: String,
    role: String,
    request: String,
    time: u64,
    micros: Option<i64>,
    output: Option<String>,
    late: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rejection: Option<Rejection>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Checkpoint {
    schema: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    route: Option<adaptive::Route>,
    model: String,
    prompt_version: String,
    id: String,
    project: String,
    note: String,
    policy: Run,
    revision: u64,
    started: u64,
    deadline: u64,
    expires: u64,
    updated: u64,
    phase: Phase,
    reason: String,
    limit: i64,
    scope: Scope,
    repairs: u8,
    #[serde(default)]
    correction: bool,
    #[serde(default)]
    corrected: bool,
    maximum: i64,
    spent: i64,
    binding: String,
    first_request: Option<(usize, String)>,
    ticket: Option<Ticket>,
    pending: Option<Pending>,
    receipts: Vec<Receipt>,
    #[serde(rename = "summaries")]
    artifacts: Vec<Artifact>,
    #[serde(default)]
    engineering: Option<Engineering>,
    #[serde(default)]
    checks: app_checks::Checks,
    #[serde(default)]
    feedback: Vec<String>,
    #[serde(default)]
    previous_answer: Option<String>,
    #[serde(default)]
    direct: bool,
    decisions: Vec<policy::Record>,
    operations: Vec<String>,
}
impl Checkpoint {
    fn fresh(note: String, limit: i64, autonomy: Autonomy) -> Self {
        let id = nonce();
        Self {
            schema: SCHEMA.into(),
            route: None,
            model: CLAUDE.into(),
            prompt_version: discovery::version(),
            project: nonce(),
            policy: Run::new(
                ring::digest::digest(&ring::digest::SHA256, id.as_bytes())
                    .as_ref()
                    .try_into()
                    .unwrap(),
                Draft { autonomy },
            ),
            id,
            note,
            revision: 0,
            started: 0,
            deadline: 0,
            expires: 0,
            updated: 0,
            phase: Phase::Paused,
            reason: "draft".into(),
            limit,
            scope: Scope::Discovery,
            repairs: 0,
            correction: false,
            corrected: false,
            maximum: 0,
            spent: 0,
            binding: String::new(),
            first_request: None,
            ticket: None,
            pending: None,
            receipts: vec![],
            artifacts: vec![],
            engineering: None,
            checks: Default::default(),
            feedback: vec![],
            previous_answer: None,
            direct: false,
            decisions: vec![],
            operations: vec![],
        }
    }
    fn command(&mut self, operation: String) -> Result<()> {
        ensure!(
            operation_id(&operation)
                && self.operations.len() < 128
                && !self.operations.contains(&operation),
            "duplicate operation"
        );
        self.operations.push(operation);
        Ok(())
    }
    fn apply(&mut self, event: Event) -> Result<()> {
        let transition = policy::decide(&self.policy, event)?;
        self.policy = transition.run;
        self.decisions.extend(transition.records);
        if let Some(t) = transition.effect {
            self.ticket = Some(t);
        }
        Ok(())
    }
    fn phase(&mut self, phase: Phase, reason: &str) {
        self.phase = phase;
        self.reason = reason.into();
    }
    fn next(&mut self) {
        if self
            .route
            .as_ref()
            .is_some_and(|r| r.state.done.contains_key("insights"))
        {
            self.phase(Phase::Report, "observation_complete");
            return;
        }
        if self.specialist().is_some() && self.engineering.is_some() {
            self.phase(Phase::Running, "scheduled");
            return;
        }
        match self.policy.next() {
            Next::Blocked(policy::Block::Conflict) => self.phase(Phase::Blocked, "conflict"),
            Next::Blocked(policy::Block::Unsupported) => self.phase(Phase::Blocked, "unsupported"),
            Next::Failed => self.phase(Phase::Blocked, "design_conflict"),
            _ if self.scope == Scope::Discovery && self.artifacts.len() == self.scope.calls() => {
                self.phase(Phase::Paused, "segment_complete")
            }
            Next::Decision(d) if d.gate == policy::Gate::Clarification => {
                self.phase(Phase::AwaitingInput, "clarification")
            }
            Next::Decision(_) => self.phase(Phase::AwaitingApproval, "decision_required"),
            Next::Ready(_) if self.route.is_some() && app_delivery::prepare(self).is_err() => {
                self.phase(Phase::Blocked, "missing_delivery_evidence")
            }
            Next::Ready(_) => self.phase(Phase::Ready, "verified"),
            Next::Accepted => self.phase(Phase::Accepted, "accepted"),
            Next::Stopped => self.phase(Phase::Stopped, "declined"),

            Next::Work(t)
                if matches!(self.scope, Scope::Build | Scope::Verify)
                    && t.work == Work::Contract =>
            {
                if self.freeze(t).is_ok() {
                    self.next()
                } else {
                    self.phase(Phase::Failed, "contract_conflict")
                }
            }
            _ if matches!(self.scope, Scope::Build | Scope::Verify)
                && self.artifacts.len() == 6 =>
            {
                self.phase(Phase::Running, "scheduled")
            }
            _ if self.artifacts.len() >= 6 => self.phase(
                Phase::Blocked,
                if self.direct {
                    "proposal_complete"
                } else {
                    "rehearsal_complete"
                },
            ),
            _ => self.phase(Phase::Running, "scheduled"),
        }
    }
    fn decision(&self) -> Option<(String, policy::Decision)> {
        if let Next::Decision(d) | Next::Ready(d) = self.policy.next() {
            Some((
                hash(serde_json::to_vec(&(&self.id, self.revision, &d)).ok()?),
                d,
            ))
        } else {
            None
        }
    }
    fn calls(&self) -> usize {
        self.receipts.len() + usize::from(self.pending.as_ref().is_some_and(|p| p.sent))
    }
    fn answer(&self, values: &[String]) -> Result<String> {
        discovery::brief(&self.artifacts)
            .context("brief")?
            .answers(values)
    }
    fn can_switch(&self) -> bool {
        self.phase == Phase::Paused
            && self.pending.is_none()
            && self.ticket.is_none()
            && self.checks.repair.is_none()
            && self.route.as_ref().is_none_or(|r| r.parent.is_none())
            && self.index() <= 6
    }
    // A completed proposal has passed its design gate, but has no authority
    // to build. Only the unchanged policy subject can enter contract creation.
    fn proposal_ticket(&self) -> Option<Ticket> {
        if self.scope != Scope::Proposal
            || self.phase != Phase::Blocked
            || self.reason
                != if self.direct {
                    "proposal_complete"
                } else {
                    "rehearsal_complete"
                }
            || self.pending.is_some()
            || self.ticket.is_some()
            || self.engineering.is_some()
            || self.artifacts.len() != discovery::ROLES.len()
            || self.policy.artifact(Work::Design) != Some(engineering::digest(&self.artifacts))
        {
            return None;
        }
        match self.policy.next() {
            Next::Work(t) if t.work == Work::Contract => Some(t),
            _ => None,
        }
    }
    fn edit_subject(&self) -> Option<String> {
        if self.phase == Phase::AwaitingApproval
            && self.checks.repair.is_none()
            && self.route.as_ref().is_none_or(|r| r.parent.is_none())
            && self.index() <= 6
        {
            return self.decision().map(|d| d.0);
        }
        if self.phase == Phase::Blocked
            && matches!(
                self.reason.as_str(),
                "proposal_complete" | "rehearsal_complete"
            )
        {
            return Some(hash(
                serde_json::to_vec(&(&self.id, self.revision, self.policy.artifact(Work::Design)))
                    .ok()?,
            ));
        }
        None
    }
    fn view(&self) -> Value {
        let decision = self.decision().filter(|_| {
            matches!(
                self.phase,
                Phase::AwaitingApproval | Phase::AwaitingInput | Phase::Ready
            )
        });
        let role = self.pending.as_ref().map(|p| p.role.as_str()).or_else(|| {
            (self.phase == Phase::Running)
                .then(|| {
                    if self.progress() == 10 {
                        Some("host_verdict")
                    } else if self.index() == 8 && self.policy.artifact(Work::Integration).is_none()
                    {
                        Some("integration")
                    } else if self.index() == 8 && self.policy.artifact(Work::LocalChecks).is_none()
                    {
                        Some("local_checks")
                    } else {
                        ROLES.get(self.dispatch_index()).copied()
                    }
                })
                .flatten()
        });
        let next = match self.phase {
            _ if self.pending.is_some() => "await_settlement",
            Phase::Running => "observe",
            Phase::AwaitingInput | Phase::AwaitingApproval => "decide",
            Phase::Paused => "requote",
            _ if self.receipts.last().is_some_and(|r| r.micros.is_none()) => "check_hold",
            _ => "inspect",
        };
        let prior: serde_json::Map<String, Value> = ROLES
            .iter()
            .zip(&self.artifacts)
            .filter(|(_, v)| {
                !matches!(v, Artifact::Legacy(_))
                    && !matches!(v,Artifact::Design(d) if d.fit!=Fit::Supported)
            })
            .map(|(name, v)| ((*name).to_string(), json!(v)))
            .collect();
        json!({"schema":self.schema,
            "edit_subject":self.edit_subject(),"alternative":discovery::alternative(&self.artifacts),
            "checks":self.checks,"engineering":self.engineering.as_ref().map(Engineering::view),"note":self.note, "feedback":self.feedback, "prior":prior,
            "brief":prior.get("product"), "sketch":prior.get("design"),
            "answer":self.policy.answer().or(self.previous_answer.as_deref()).and_then(|a|serde_json::from_str::<Value>(a).ok()),
            "decisions":self.decisions.iter().map(|r|json!({"gate":r.decision.gate,"by":r.by,"reason":r.reason})).collect::<Vec<_>>(),"run":self.id,"project":self.project,"revision":self.revision,
            "autonomy":self.policy.autonomy(),"state":self.phase,"reason":self.reason,
            "decision":decision.as_ref().map(|d|&d.0),"gate":decision.map(|d|d.1.gate),
            "scope":self.scope,"started":self.started,"deadline":self.deadline,"expires":self.expires,
            "calls":self.calls(),"limit":self.limit,"maximum":self.maximum,"spent":self.spent,"repairs":self.repairs,
            "role":role,"next_action":next,
            "in_flight":self.pending.is_some(),"model":self.model})
    }
}

struct Quote {
    id: String,
    run: Checkpoint,
    created: u64,
    resume: bool,
    operation: String,
    body: Option<Value>,
}
#[derive(Default)]
pub(super) struct Engine {
    pub(super) adaptive: bool,
    port: Option<u16>,
    direct: bool,
    current: Option<Checkpoint>,
    quote: Option<Quote>,
    grant: Option<String>,
    issued: std::collections::HashSet<String>,
    lease: Option<(String, u64)>,
    cursor: u64,
    epoch: Option<(u64, Instant)>,
    #[cfg(test)]
    pub(super) offset: u64,
}
impl Engine {
    fn now(&self) -> u64 {
        let floor = self
            .epoch
            .map_or(0, |(start, at)| start + at.elapsed().as_secs());
        let now = history::now().max(floor);
        #[cfg(test)]
        let now = now + self.offset;
        now
    }
    pub(super) fn enabled(&self) -> bool {
        self.direct || self.fixture()
    }
    pub(super) fn fixture(&self) -> bool {
        self.port.is_some()
    }
    fn origin(&self) -> &'static str {
        if self.direct {
            "anthropic"
        } else {
            "loopback_fixture"
        }
    }
    fn terms(&self, c: &Checkpoint) -> &'static str {
        if let Some(r) = &c.route {
            if r.plan.nodes.contains_key("insights") {
                return if self.direct {
                    "Send only fictional observations and the accepted version reference to Anthropic for a private follow-up report. No monitoring or changes."
                } else {
                    "Simulate a private follow-up on supplied observations. No monitoring or changes."
                };
            }
            if c.scope == Scope::Build {
                return if self.direct {
                    "Send the approved fictional brief, examples, choices, contract and specialist instructions to Anthropic. Generate unencrypted local source. Stops before tests or preview. No publishing."
                } else {
                    "Fictional specialist replies and simulated spend. Generate local files only. No verification, preview or publishing."
                };
            }
            if self.direct && c.scope == Scope::Verify {
                return "Anthropic receives fictional project details, specialist preferences, contract choices and measured evidence for build, review and delivery. A funded repair repeats integration, checks and reviews. Docker and Chrome test template-generated code. Files and records persist unencrypted after history deletion. No publishing.";
            }
        }
        self.disclosure(c.scope)
    }
    fn disclosure(&self, scope: Scope) -> &'static str {
        if scope == Scope::Verify {
            return if self.direct {
                "Anthropic receives your fictional idea, answers, edits, prior role outputs, contract, engineering choices and measured evidence for QA and review. Repair, if funded, repeats checks and both assessments. Local Docker and Chrome run template-generated code. Unencrypted files and records persist after history deletion. No publishing."
            } else {
                "Loopback replies and simulated spend. Real local Docker, Chrome and PostgreSQL tests with fictional records. Local project files and records persist unencrypted. No publishing."
            };
        }
        if scope == Scope::Build {
            return if self.direct {
                "Anthropic receives your fictional idea, prior outputs, answers and edits. Frontend and backend receive the approved collection contract. The affordability check includes two verification calls that stay unused. Local templates generate unencrypted project files, including the brief, examples and answers. They persist after history deletion. No preview or publishing."
            } else {
                "Offline garden example. Fictional replies and simulated charges. Two verification calls stay unused. Generates unencrypted project files that persist after history deletion. No preview or publishing."
            };
        }
        if self.direct { DIRECT } else { FIXTURE }
    }
    pub(super) fn busy(&self) -> bool {
        self.current
            .as_ref()
            .is_some_and(|c| c.phase.active() || c.pending.is_some())
    }
    pub(super) fn invalidate(&mut self) {
        self.quote = None;
    }
    pub(super) fn status(&mut self) -> Value {
        self.cursor += 1;
        let mut view = self
            .current
            .as_ref()
            .map(Checkpoint::view)
            .unwrap_or_else(|| json!({"state":"idle","origin":"loopback_fixture"}));
        view["cursor"] = json!(self.cursor);
        view["call_ceiling"] = json!(tariff(CLAUDE).and_then(|rate| rate.maximum()).ok());
        if let Some(c) = &self.current {
            let now = if c.phase.closed() {
                c.updated
            } else {
                self.now()
            };
            if c.proposal_ticket().is_some() {
                let (calls, capacity) = if let Some(r) = &c.route {
                    let mut next = c.clone();
                    if next.enable_route(Scope::Verify, r.options.clone()).is_ok() {
                        (
                            next.obligations() + usize::from(r.options.repair) * 4,
                            MAX_CALLS,
                        )
                    } else {
                        (MAX_CALLS + 1, 0)
                    }
                } else {
                    (
                        Scope::Verify.calls() - c.progress(),
                        MAX_CALLS.saturating_sub(c.calls()),
                    )
                };
                view["proposal_build"] = json!({"calls":calls,"capacity":capacity});
                view["next_action"] = json!(if capacity >= calls {
                    "build_proposal"
                } else {
                    "call_limit"
                });
            }
            if c.phase == Phase::Running && c.route.is_some() {
                view["role"] = json!(c.task())
            }
            view["route"] = json!(c.route);
            if let Some(route) = &c.route {
                view["route"]
                    .as_object_mut()
                    .expect("serialized route")
                    .remove("facts");
                view["route"]["options"]["prompts"] = json!(
                    route
                        .options
                        .prompts
                        .iter()
                        .map(|(id, v)| (id, hash(v)))
                        .collect::<std::collections::BTreeMap<_, _>>()
                );
                view["route"]["admission"] = json!({"gate":"G0","data_class":"fictional local","direct":c.direct,"version":route.version});
            }
            if c.route.is_some() && matches!(c.phase, Phase::Ready | Phase::Accepted) {
                view["delivery"] = json!(app_delivery::prepare(c).ok());
            }
            view["can_switch"] = json!(c.can_switch());
            view["elapsed"] = json!(now.saturating_sub(c.started));
            view["seconds_left"] = json!(c.deadline.saturating_sub(now));
            let local = self.adaptive && c.rechecked_design(now).is_ok();
            view["recoverable"] = json!(!local && c.recoverable());
            view["can_recheck"] = json!(local);
            view["corrections_left"] = json!(if c.phase.closed() {
                0
            } else {
                c.corrections_left()
            });
            view["turns"] = json!(c.receipts.iter().map(|r| json!({
                "role": r.role,"time":r.time,"micros":r.micros,"valid":r.output.is_some() && !r.late,
                "adjustments":r.audit.adjustments,"strategy":r.audit.strategy,"repaired":r.audit.repaired,
                "issue":r.rejection.as_ref().map(|v|&v.issue),"inspectable":r.audit.original.is_some() || r.rejection.as_ref().is_some_and(|v|v.raw.is_some())
            })).collect::<Vec<_>>());
            view["local_client"] = json!(
                c.pending
                    .as_ref()
                    .is_some_and(|p| p.role == "backend" && p.sent)
                    && c.client_input().is_some()
            );
            view["repairs_left"] = json!(if c.phase.closed()
                || c.checks.repair.is_some()
                || c.policy.artifact(Work::HostVerdict).is_some()
            {
                0
            } else {
                c.repairs
            });
            let cap = match c.scope {
                Scope::Build => 8,
                _ => c.scope.calls() + 3 * usize::from(c.repairs),
            };
            let remaining = (cap + c.corrections_left()).saturating_sub(
                c.progress()
                    + if c.checks.repair.is_some() || c.policy.artifact(Work::HostVerdict).is_some()
                    {
                        3 * usize::from(c.repairs)
                    } else {
                        0
                    },
            );
            let remaining = if c.route.is_some() {
                c.obligations() + c.corrections_left()
            } else {
                remaining
            };
            view["calls_left"] = json!(if c.phase.closed() {
                0
            } else {
                remaining
                    .saturating_sub(usize::from(c.pending.is_some()))
                    .min(MAX_CALLS.saturating_sub(c.stage_calls()))
            });
        }
        view["adaptive_enabled"] = json!(self.adaptive);
        view["lease"] = json!(self.lease);
        view["origin"] = json!(self.origin());
        view
    }
}

fn aad(id: &str) -> String {
    format!("{SCHEMA}/{id}")
}
fn read(ledger: &Ledger, id: &str) -> Result<Checkpoint> {
    let raw = ledger.data.app_runs.get(id).context("unknown run")?;
    let c: Checkpoint = serde_json::from_value(ledger.history.decrypt(&aad(id), raw)?)?;
    ensure!(
        c.schema
            == if c.route.is_some() {
                adaptive::VERSION
            } else {
                SCHEMA
            }
            && c.id == id
            && c.stage_calls() <= MAX_CALLS
            && c.calls() <= 26
            && c.route
                .as_ref()
                .is_none_or(|r| r.base <= c.calls() && r.base <= MAX_CALLS)
            && c.artifacts.len() <= ROLES.len()
    );
    Ok(c)
}

impl Session {
    // Ciphertext and its associated hold or receipt always share the balance rename.
    fn checkpoint(&mut self, mut c: Checkpoint, mut next: ledger::Balance) -> Result<()> {
        c.revision += 1;
        c.updated = self.apps.now();
        let bytes = self.ledger.history.encrypt(&aad(&c.id), &json!(c))?;
        if next.app_runs.len() >= KEEP && !next.app_runs.contains_key(&c.id) {
            let mut entries = next
                .app_runs
                .keys()
                .map(|id| read(&self.ledger, id))
                .collect::<Result<Vec<_>>>()?;
            entries.sort_by_key(|r| r.started);
            next.app_runs.remove(&entries.first().context("empty")?.id);
        }
        next.app_head = Some(c.id.clone());
        next.app_runs.insert(c.id.clone(), bytes);
        self.ledger.save(next)?;
        if !c.phase.active() {
            self.apps.grant = None;
        }
        self.apps.current = Some(c);
        Ok(())
    }
    fn save_app(&mut self, c: Checkpoint) -> Result<()> {
        self.checkpoint(c, self.ledger.data.clone())
    }

    #[cfg(debug_assertions)]
    pub(super) fn enable_app_fixture(&mut self, port: u16) -> Result<()> {
        self.apps.port = Some(port);
        self.restore_apps(false)
    }
    pub(super) fn restore_apps(&mut self, direct: bool) -> Result<()> {
        self.apps.direct = direct;
        self.apps.epoch = Some((history::now(), Instant::now()));
        ensure!(self.ledger.data.app_runs.len() <= KEEP);
        // Reserve a new range for ephemeral read cursors without writing on every poll.
        let mut balance = self.ledger.data.clone();
        let epoch = balance
            .app_epoch
            .unwrap_or_default()
            .checked_add(1)
            .context("cursor overflow")?;
        ensure!(epoch < 1 << 21);
        balance.app_epoch = Some(epoch);
        self.ledger.save(balance)?;
        self.apps.cursor = u64::from(epoch) << 32;
        if let Some(head) = self.ledger.data.app_head.as_deref() {
            let mut c = read(&self.ledger, head)?;
            let mut balance = self.ledger.data.clone();
            if let Some(p) = c.pending.take() {
                if let Some(r) = &mut c.route {
                    r.state.record(
                        &p.role,
                        if p.sent { "uncertain" } else { "cancelled" },
                        &p.effect,
                        self.apps.now(),
                        0,
                    );
                }
                if p.sent {
                    c.receipts
                        .push(receipt(p, None, None, true, self.apps.now()));
                    if !c.phase.closed() {
                        c.phase(Phase::Failed, "unconfirmed_dispatch");
                    }
                } else {
                    balance = self.ledger.app_receipt(&p.effect, &p.hold, None)?;
                    if c.phase.active() {
                        c.phase(Phase::Paused, "interrupted_before_send");
                    }
                }
            } else if c.phase.active() {
                c.phase(Phase::Paused, "restart");
            }
            let now = self.apps.now();
            if !c.phase.closed() && (now < c.updated || now >= c.deadline) {
                c.phase(Phase::Stopped, "deadline");
            }
            if c.artifacts.iter().any(|v| matches!(v, Artifact::Legacy(_)))
                || c.route.as_ref().is_some_and(|r| !r.current())
                || c.prompt_version != discovery::version()
                || c.engineering.as_ref().is_some_and(|e| !e.current())
            {
                c.phase(Phase::Blocked, "legacy_history");
            }
            // Older checkpoints kept only the billing category. A confirmed effect
            // can establish eligibility, never the missing text or exact cause.
            if c.phase == Phase::Failed
                && c.reason == "invalid_reply"
                && let Some(r) = c.receipts.last_mut()
                && r.rejection.is_none()
                && self.ledger.confirmed_format_failure(&r.effect)
            {
                r.rejection = Some(Rejection {
                    raw: None,
                    retryable: true,
                    issue: ReplyIssue::new(
                        "reply",
                        "Earlier format failure. Return all required fields and concise plain text.",
                    ),
                });
            }
            self.checkpoint(c, balance)?;
        }
        self.expire_app()?;
        if self.apps.current.is_none() && self.apps.fixture() {
            self.connect_fixture()?;
        }
        Ok(())
    }
    fn connect_fixture(&mut self) -> Result<()> {
        #[cfg(debug_assertions)]
        {
            ensure!(self.apps.fixture() && !self.apps.direct);
            let rate = tariff(CLAUDE)?;
            let provider = Provider::loopback(rate.clone(), self.apps.port.context("no fixture")?)?;
            self.connection = Some((Arc::new(provider), rate));
            self.generation = nonce();
            self.apps.invalidate();
            self.pending = None;
            self.workflow.invalidate_preview();
            Ok(())
        }
        #[cfg(not(debug_assertions))]
        anyhow::bail!("no fixture")
    }

    pub(super) fn resolve_maximum(&mut self) -> Result<()> {
        // Unresolved calls exclude new runs, so only the head can own this hold.
        if let Some(mut c) = self.apps.current.clone()
            && let Some(r) = c.receipts.last_mut().filter(|r| r.micros.is_none())
        {
            let next = self.ledger.app_maximum(&r.effect)?;
            r.micros = Some(self.ledger.data.held);
            c.spent += self.ledger.data.held;
            c.reason = "maximum_counted".into();
            return self.checkpoint(c, next);
        }
        // Includes a deleted or expired checkpoint. Its hold still exists.
        self.ledger.count_maximum()
    }
    pub(super) fn app_history(&self) -> Result<Value> {
        let mut history = Vec::new();
        for id in self.ledger.data.app_runs.keys() {
            let c = read(&self.ledger, id)?;
            let rejected:Vec<_>=c.receipts.iter().enumerate().filter_map(|(turn,r)|{
                let v=r.rejection.as_ref()?;
                Some(json!({"turn":turn,"role":r.role,"issue":v.issue,"inspectable":v.raw.is_some()}))
            }).collect();
            history.push(json!({"rejected":rejected,"run":id,"revision":c.revision,"project":c.project,"state":c.phase,"started":c.started,"spent":c.spent,"source":c.source().ok(),"reason":c.reason}));
        }
        Ok(json!(history))
    }

    pub(super) fn expire_app(&mut self) -> Result<()> {
        if !self.apps.enabled() && self.ledger.data.app_runs.is_empty() {
            return Ok(());
        }
        let now = self.apps.now();
        if self
            .apps
            .quote
            .as_ref()
            .is_some_and(|q| now >= q.created + TTL)
        {
            self.apps.invalidate();
        }
        if let Some(mut c) = self.apps.current.clone()
            && !c.phase.closed()
            && (now >= c.deadline || now < c.updated)
        {
            c.phase(Phase::Stopped, "deadline");
            self.save_app(c)?;
            self.apps.invalidate();
        }
        if self.report_error || self.ledger.billing_blocked() {
            self.revoke_app("billing_conflict")?;
        }
        let mut next = self.ledger.data.clone();
        for id in self.ledger.data.app_runs.keys() {
            let c = read(&self.ledger, id)?;
            let until = c
                .expires
                .min(c.started + self.ledger.history.days.min(7) * 86400);
            if now >= until && c.pending.is_none() {
                next.app_runs.remove(id);
                if next.app_head.as_ref() == Some(id) {
                    next.app_head = None;
                }
            }
        }
        if next.app_runs.len() != self.ledger.data.app_runs.len() {
            self.ledger.save(next)?;
            if self
                .apps
                .current
                .as_ref()
                .is_some_and(|c| !self.ledger.data.app_runs.contains_key(&c.id))
            {
                self.apps.current = None;
                self.apps.invalidate();
            }
        }
        Ok(())
    }
    pub(super) fn revoke_app(&mut self, reason: &str) -> Result<()> {
        self.apps.invalidate();
        self.apps.grant = None;
        if let Some(mut c) = self.apps.current.clone()
            && c.phase.active()
        {
            c.phase(Phase::Paused, reason);
            self.save_app(c)?;
        }
        Ok(())
    }
}

fn request(c: &Checkpoint) -> Result<Option<Value>> {
    let mut body = base_request(c)?;
    if let Some(v) = &mut body {
        c.prepare_reply(v)?;
    }
    Ok(body)
}
fn base_request(c: &Checkpoint) -> Result<Option<Value>> {
    let mut body = original_request(c)?;
    if let Some(v) = &mut body {
        c.attach_plan(v)?;
        if let Some(r) = &c.route {
            let input: Value =
                serde_json::from_str(v["messages"][0]["content"].as_str().context("input")?)?;
            if let Some(extra) = input["role"]
                .as_str()
                .and_then(|id| r.options.prompts.get(id))
            {
                v["system"] = json!(format!(
                    "{}\nOwner preference (within these constraints): {extra}",
                    v["system"].as_str().context("system")?
                ));
                ensure!(v.to_string().len() <= 8192);
            }
        }
    }
    Ok(body)
}
fn original_request(c: &Checkpoint) -> Result<Option<Value>> {
    if let Some(id) = c.specialist() {
        return Ok(Some(c.specialist_request(&id)?));
    }
    if let Some(e) = &c.engineering {
        if c.index() >= 8 {
            if c.scope == Scope::Verify
                && c.progress() < 10
                && c.policy.artifact(Work::LocalChecks).is_some()
            {
                return Ok(Some(c.assessment_body()?));
            }
            return Ok(None);
        }
        let mut body = e.body(ROLES[c.dispatch_index()])?;
        if let Some(finding) = &c.checks.repair {
            let mut input: Value =
                serde_json::from_str(body["messages"][0]["content"].as_str().context("body")?)?;
            input["repair"] = finding.clone();
            body["messages"][0]["content"] = json!(input.to_string());
            body["system"] = json!(format!(
                "{} Correct only the named location in repair.previous to repair.expected. Preserve every other property.",
                body["system"].as_str().context("prompt")?
            ));
            ensure!(body.to_string().len() <= 8192);
        }
        return Ok(Some(body));
    }
    // A requirements approval cannot change the design input. Disclose it now.
    if c.artifacts.len() >= 6
        || c.decision()
            .is_some_and(|(_, d)| d.gate != policy::Gate::Requirements)
    {
        return Ok(None);
    }
    let body = discovery::request(
        CLAUDE,
        &c.note,
        &c.artifacts,
        c.policy.answer().or(c.previous_answer.as_deref()),
        &c.feedback,
    )?;
    Ok(Some(body))
}

impl Session {
    fn endpoint(&self) -> Result<String> {
        if self.apps.direct {
            return Ok(Adapter::Anthropic.direct_endpoint().into());
        }
        Ok(format!(
            "http://127.0.0.1:{}/v1/messages",
            self.apps.port.context("unavailable")?
        ))
    }
    fn bound(&self, c: &Checkpoint) -> Result<String> {
        let (_, rate) = self.connection.as_ref().context("connect")?;
        ensure!(rate.model == CLAUDE && rate.provider == "anthropic");
        ensure!(
            c.direct == self.apps.direct
                && c.route
                    .as_ref()
                    .is_none_or(|r| self.apps.adaptive && r.current())
        );
        ensure!(c.model == rate.model && c.prompt_version == discovery::version());
        Ok(hash(serde_json::to_vec(&json!({
            "response_policy":reply_rules::version(),"endpoint":self.endpoint()?,"generation":self.generation,"model":rate,"prompt":c.prompt_version,
            "disclosure":self.apps.terms(c),"roles":ROLES,"assessment":app_checks::version(),"parent":c.checks.parent,"engineering":engineering::version(),"profile":c.schema,"plan":c.route.as_ref().map(|r|(&r.authorized,r.base,&r.parent)),"idea":c.note,"project":c.project,
            "run":c.id,"policy":c.policy.autonomy(),"scope":c.scope,"limit":c.limit,"repairs":c.repairs,
            "first_request":c.first_request,"correction":c.correction,"retention_days":self.ledger.history.days.min(7),
            "checkout_limit":self.ledger.data.limit,"maximum":c.maximum,"calls":MAX_CALLS,"time":RUN_SECONDS,"per_call":c.call_seconds()
        }))?))
    }
    fn coverage(&self, c: &Checkpoint) -> Result<(i64, i64)> {
        let (_, rate) = self.connection.as_ref().context("connect")?;
        ensure!(
            rate.model == CLAUDE && self.ledger.data.held == 0 && !self.ledger.billing_blocked()
        );
        ensure!(!self.report_error && !self.workflow.busy() && self.ledger.history.days > 0);
        ensure!(
            c.repairs <= 1 && (c.repairs == 0 || matches!(c.scope, Scope::Full | Scope::Verify))
        );
        if c.route.is_some() {
            let available = (c.limit - c.spent)
                .min(self.ledger.data.limit.min(1000000) - self.ledger.data.spent)
                .max(0);
            return c.route_cost(rate.maximum()?, available, self.apps.now());
        }
        let remaining = c
            .scope
            .calls()
            .checked_sub(c.progress())
            .context("segment finished")?
            + c.corrections_left()
            + if c.checks.repair.is_none() && c.policy.artifact(Work::HostVerdict).is_none() {
                3 * usize::from(c.repairs)
            } else {
                0
            };
        // A restored, completed sketch can still need a human decision.
        let review_only = (c.scope == Scope::Proposal && c.artifacts.len() == 6)
            || (c.scope == Scope::Verify && c.progress() == 10);
        ensure!(remaining > 0 || review_only);
        ensure!(
            recovery::admission(remaining, c.calls(), RUN_SECONDS, rate.maximum()?, i64::MAX)["allowed"]
                == true
        );
        if c.started != 0 {
            ensure!(
                c.deadline.saturating_sub(self.apps.now()) >= CALL_SECONDS * remaining as u64,
                "time shortfall"
            );
        }
        let needed = rate.maximum()? * remaining as i64;
        let available = (c.limit - c.spent)
            .min(self.ledger.data.limit.min(1_000_000) - self.ledger.data.spent)
            .max(0);
        Ok((needed, (needed - available).max(0)))
    }
    fn current_app(&self, id: &str, revision: u64) -> Result<Checkpoint> {
        let c = self.apps.current.as_ref().context("no run")?;
        ensure!(c.id == id && c.revision == revision, "stale");
        Ok(c.clone())
    }
    fn offer(
        &mut self,
        mut c: Checkpoint,
        scope: Scope,
        repairs: u8,
        resume: bool,
        operation: String,
    ) -> Result<Value> {
        ensure!(!self.apps.busy() && self.ledger.history.replay_lock.try_lock().is_ok());
        ensure!(operation_id(&operation) && !c.operations.contains(&operation));
        ensure!(self.apps.issued.len() < 4096 && self.apps.issued.insert(operation.clone()));
        self.apps.invalidate();
        self.pending = None;
        self.workflow.invalidate_preview();
        ensure!(!self.apps.direct || scope != Scope::Full);
        if !resume {
            c.direct = self.apps.direct;
        }
        if let Some(e) = &c.engineering {
            ensure!(scope == c.scope && e.current());
        }
        if resume && c.scope == Scope::Verify {
            ensure!(scope == Scope::Verify && repairs == c.repairs);
        }
        if let Some(r) = &c.route
            && c.scope != scope
            && resume
        {
            c.enable_route(scope, r.options.clone())?;
        }
        let proposal = c.proposal_ticket();
        let from_proposal = proposal.is_some();
        c.scope = scope;
        if let Some(ticket) = proposal {
            ensure!(resume && matches!(scope, Scope::Build | Scope::Verify) && repairs == 0);
            c.correction = false;
            c.corrected = false;
            // Freeze only the quote's copy. This discloses the exact first
            // request without changing the saved run or spending a call.
            c.freeze(ticket)?;
        }
        let recover = c.recoverable();
        // An initial thirteen-call quote leaves no spare room for recovery.
        // Offer a smaller allowance explicitly, never change an active grant.
        let released_repair = recover
            && c.route.is_none()
            && repairs == 1
            && c.checks.repair.is_none()
            && c.calls() + scope.calls().saturating_sub(c.progress()) + c.corrections_left() + 3
                > MAX_CALLS;
        let repairs = if released_repair {
            0
        } else if from_proposal && c.route.as_ref().is_some_and(|r| r.options.repair) {
            1
        } else {
            repairs
        };
        c.repairs = repairs;
        if (scope == Scope::Verify && c.progress() == 10)
            || (scope == Scope::Proposal && c.artifacts.len() == 6)
        {
            c.correction = false;
        }
        if recover || from_proposal {
            let now = self.apps.now();
            ensure!(now >= c.updated && now < c.expires);
            let retention = c
                .expires
                .min(c.started + self.ledger.history.days.min(7) * 86400);
            c.deadline = (now + RUN_SECONDS).min(retention);
        }
        let (maximum, shortfall) = self.coverage(&c)?;
        let created = self.apps.now();
        let body = request(&c)?;
        let id = nonce();
        let rate = tariff(CLAUDE)?.maximum()?;
        let budget_calls = maximum / rate;
        let dispatch_calls = budget_calls
            - if c.route.is_none() && scope == Scope::Build {
                2
            } else {
                0
            };
        let mut v = json!({"origin":self.apps.origin(),"endpoint":self.endpoint()?,"body":body,
            "provider":self.apps.origin(),"model":c.model,"prompt_version":c.prompt_version,
            "retention_days":self.ledger.history.days.min(7),"stop_available":true,
            "disclosure":self.apps.terms(&c),"scope":scope,"repairs":repairs,"maximum":maximum,"shortfall":shortfall,
            "autonomy":c.policy.autonomy(),"note":c.note,"run":c.id,"revision":c.revision,
            "from_proposal":from_proposal,"recover":recover,"released_repair":released_repair,"correction":c.correction,"calls":budget_calls,"dispatch_calls":dispatch_calls,"dispatch_maximum":dispatch_calls*rate,"limit":c.limit,"seconds":if resume{c.deadline.saturating_sub(created)}else{RUN_SECONDS},
            "expires":if resume{(created+TTL).min(c.deadline)}else{created+TTL},"real_cost":if self.apps.direct {maximum}else{0}});
        if let Some(r) = &c.route {
            v["plan"] = json!(r.plan);
            v["call_seconds"] = json!(c.call_seconds());
            v["required_seconds"] = json!(c.call_seconds() * budget_calls as u64 + c.probes());
        }
        if shortfall == 0 {
            c.first_request = body.as_ref().map(|b| (c.calls(), hash(b.to_string())));
            c.maximum = maximum;
            c.binding = self.bound(&c)?;
            v["id"] = json!(id);
            self.apps.quote = Some(Quote {
                id,
                run: c,
                created,
                resume,
                body,
                operation,
            });
        }
        Ok(v)
    }
    fn start_app(
        &mut self,
        operation: String,
        run: String,
        revision: u64,
        id: String,
        resume: bool,
    ) -> Result<()> {
        ensure!(!self.apps.busy() && self.ledger.history.replay_lock.try_lock().is_ok());
        let q = self.apps.quote.take().context("missing quote")?;
        let now = self.apps.now();
        let mut c = q.run;
        ensure!(
            q.resume == resume
                && q.id == id
                && c.id == run
                && c.revision == revision
                && now >= q.created
                && now < q.created + TTL
        );
        ensure!(
            self.bound(&c)? == c.binding
                && request(&c)? == q.body
                && self.coverage(&c)? == (c.maximum, 0)
        );
        if resume {
            let old = self.current_app(&run, revision)?;
            ensure!(c.deadline > now && now >= old.updated);
            if let Some(ticket) = old.proposal_ticket() {
                ensure!(
                    (c.scope == Scope::Verify || c.scope == Scope::Build && old.route.is_some())
                        && c.repairs
                            == u8::from(old.route.as_ref().is_some_and(|r| r.options.repair))
                        && !c.correction
                );
                let mut expected = old;
                if let Some(r) = &expected.route {
                    expected.enable_route(c.scope, r.options.clone())?;
                }
                expected.freeze(ticket)?;
                ensure!(request(&expected)? == q.body);
            } else {
                ensure!(old.phase == Phase::Paused || old.recoverable());
            }
        } else {
            ensure!(
                self.apps
                    .current
                    .as_ref()
                    .is_none_or(|old| old.phase.closed())
            );
            c.started = now;
            c.deadline = now + RUN_SECONDS;
            c.expires = now + self.ledger.history.days.min(7) * 86400;
        }
        if let Some(parent) = &c.checks.parent {
            self.ensure_parent(parent)?;
        }
        c.command(q.operation)?;
        c.command(operation)?;
        c.next();
        self.save_app(c)?;
        self.apps.grant = Some(id);
        Ok(())
    }

    fn app_command(&mut self, control: Control) -> Result<Value> {
        self.sync_billing();
        self.expire_app()?;
        ensure!(self.apps.enabled() && !self.workflow.busy());
        self.personal.poll();
        if matches!(
            &control,
            Control::Open { .. }
                | Control::ClosePreview { .. }
                | Control::Accept { .. }
                | Control::Rollback { .. }
                | Control::ObserveVersion { .. }
                | Control::Change { .. }
        ) {
            return self.version_command(control);
        }
        ensure!(!self.personal.busy());
        use Control::*;
        match control {
            Plan {
                operation,
                note,
                scope,
                limit,
                autonomy,
                options,
                correction,
            } => {
                ensure!(self.apps.adaptive && matches!(scope, Scope::Proposal | Scope::Discovery));
                use factorium_domain::adaptive::Risk;
                ensure!(
                    options.data_class == Some(Risk::Local)
                        || (!self.apps.direct && options.data_class.is_none()),
                    "confirm fictional local scope"
                );
                // Migration requires an accepted parent selected through Change.
                ensure!(
                    !options.migration
                        && !(options.repair && (options.performance || options.copy)),
                    "missing measurements"
                );
                ensure!(
                    text(&note, 1500)
                        && (1..=1000000).contains(&limit)
                        && self.apps.current.as_ref().is_none_or(|c| c.phase.closed())
                );
                ensure!(
                    options.prompts.len() <= 20 && options.prompts.values().all(|p| text(p, 480))
                );
                let mut c = Checkpoint::fresh(note, limit, autonomy);
                c.correction = correction;
                c.enable_route(scope, options)?;
                return self.offer(c, scope, 0, false, operation);
            }
            Preview {
                operation,
                note,
                scope,
                limit,
                autonomy,
                repairs,
                correction,
            } => {
                ensure!(!self.apps.adaptive);
                ensure!(text(&note, 1500) && (1..=1_000_000).contains(&limit));
                ensure!(self.apps.current.as_ref().is_none_or(|c| c.phase.closed()));
                let mut c = Checkpoint::fresh(note, limit, autonomy);
                c.correction = correction;
                return self.offer(c, scope, repairs, false, operation);
            }
            Requote {
                operation,
                run,
                revision,
                scope,
                repairs,
                correction,
            } => {
                let mut c = self.current_app(&run, revision)?;
                ensure!(c.phase == Phase::Paused && c.pending.is_none());
                c.correction = correction;
                c.corrected = false;
                return self.offer(c, scope, repairs, true, operation);
            }
            BuildProposal {
                source_only,
                operation,
                run,
                revision,
            } => {
                let c = self.current_app(&run, revision)?;
                ensure!(c.proposal_ticket().is_some());
                let scope = if source_only {
                    ensure!(c.route.as_ref().is_some_and(|r| !r.options.repair
                        && !r.options.copy
                        && !r.options.migration
                        && !r.options.performance));
                    Scope::Build
                } else {
                    Scope::Verify
                };
                return self.offer(c, scope, 0, true, operation);
            }
            CancelQuote { operation, quote } => {
                ensure!(
                    operation_id(&operation)
                        && self.apps.quote.as_ref().is_some_and(|q| q.id == quote)
                );
                self.apps.invalidate();
            }
            RecheckDesign {
                operation,
                run,
                revision,
            } => {
                ensure!(
                    self.apps.adaptive
                        && self.ledger.data.held == 0
                        && !self.ledger.billing_blocked()
                        && !self.report_error
                        && self.apps.grant.is_none()
                );
                let old = self.current_app(&run, revision)?;
                ensure!(
                    self.apps.direct == old.direct
                        && self.apps.now() < old.started + self.ledger.history.days.min(7) * 86400
                );
                let mut c = old.rechecked_design(self.apps.now())?;
                c.command(operation)?;
                self.apps.invalidate();
                self.save_app(c)?;
            }
            InspectRejection {
                operation,
                run,
                revision,
                turn,
            } => {
                ensure!(operation_id(&operation));
                let c = read(&self.ledger, &run)?;
                ensure!(c.revision == revision);
                let raw = c
                    .receipts
                    .get(turn)
                    .and_then(|r| {
                        r.rejection
                            .as_ref()
                            .and_then(|v| v.raw.as_ref())
                            .or(r.audit.original.as_ref())
                    })
                    .context("no retained reply")?;
                return Ok(json!({"reply":raw}));
            }
            Recover {
                operation,
                run,
                revision,
                correction,
            } => {
                let mut c = self.current_app(&run, revision)?;
                ensure!(self.recovery_status().is_some_and(|v| v["allowed"] == true));
                c.correction = correction;
                c.corrected = false;
                let (scope, repairs) = (c.scope, c.repairs);
                return self.offer(c, scope, repairs, true, operation);
            }
            Start {
                operation,
                run,
                revision,
                quote,
            } => self.start_app(operation, run, revision, quote, false)?,
            Resume {
                operation,
                run,
                revision,
                quote,
            } => self.start_app(operation, run, revision, quote, true)?,
            Decide {
                operation,
                run,
                revision,
                decision,
                choice,
            } => {
                let mut c = self.current_app(&run, revision)?;
                ensure!(matches!(
                    c.phase,
                    Phase::AwaitingApproval | Phase::AwaitingInput
                ));
                let (id, d) = c.decision().context("decision required")?;
                ensure!(decision == id);
                c.command(operation)?;
                let choice = match choice {
                    Choice::Answer(encoded) => {
                        Choice::Answer(c.answer(&serde_json::from_str::<Vec<String>>(&encoded)?)?)
                    }
                    other => other,
                };
                ensure!(d.gate != policy::Gate::Acceptance);
                c.apply(Event::Respond(d, choice))?;
                c.next();
                self.save_app(c)?;
            }
            Revise {
                operation,
                run,
                revision,
                decision,
                feedback,
                design_only,
                answers,
            } => {
                let mut c = self.current_app(&run, revision)?;
                ensure!(c.pending.is_none() && self.apps.now() < c.deadline);
                ensure!(c.edit_subject().context("decision")? == decision);
                c.command(operation)?;
                match (feedback, answers) {
                    (Some(note), None) if design_only => {
                        ensure!(text(&note, 320) && c.feedback.len() < 3);
                        c.apply(Event::Revise(policy::Edit::Design))?;
                        c.artifacts.truncate(5);
                        c.feedback.push(format!(
                            "Sketch only. Keep scope and acceptance examples unchanged. {note}"
                        ));
                    }
                    (None, Some(a)) if !design_only => {
                        let subject = c.policy.answer_subject().context("no answer")?;
                        c.apply(Event::AmendAnswer(subject, c.answer(&a)?))?;
                        c.artifacts.truncate(5);
                    }
                    (Some(note), None) => {
                        ensure!(text(&note, 320) && c.feedback.len() < 3);
                        if let Some(a) = c.policy.answer() {
                            c.previous_answer = Some(a.to_string());
                        }
                        c.feedback.push(note);
                        c.apply(Event::Revise(policy::Edit::Requirements))?;
                        c.artifacts.truncate(4);
                    }
                    _ => anyhow::bail!("one change required"),
                }
                c.engineering = None;
                c.revise_route(self.apps.now())?;
                c.phase(Phase::Paused, "revision_needs_quote");
                self.apps.invalidate();
                self.save_app(c)?;
            }
            Narrow {
                operation,
                run,
                revision,
            } => {
                let mut c = self.current_app(&run, revision)?;
                ensure!(
                    c.phase == Phase::Blocked
                        && matches!(c.reason.as_str(), "unsupported" | "conflict")
                        && self.apps.now() < c.deadline
                        && c.feedback.len() < 3
                );
                c.command(operation)?;
                let f = discovery::alternative(&c.artifacts).context("no alternative")?;
                c.previous_answer = None;
                c.feedback.push(format!("Creator chose the narrower scope instead of incompatible requirements. {}. Omitted capabilities: {}",f.alternative,f.loss));
                c.apply(Event::Revise(policy::Edit::Requirements))?;
                c.artifacts.clear();
                c.revise_route(self.apps.now())?;
                c.phase(Phase::Paused, "alternative_needs_quote");
                self.save_app(c)?;
            }
            Pause {
                operation,
                run,
                revision,
            } => {
                let mut c = self.current_app(&run, revision)?;
                ensure!(c.phase.active());
                c.command(operation)?;
                if c.pending.as_ref().is_some_and(|p| p.sent) {
                    c.reason = "pausing".into();
                } else {
                    c.phase(Phase::Paused, "creator");
                }
                self.save_app(c)?;
            }
            Stop {
                operation,
                run,
                revision,
            } => {
                let mut c = self.apps.current.clone().context("no run")?;
                ensure!(run == c.id && revision <= c.revision && !c.phase.closed());
                // Stop must work even if the bounded command log is full.
                ensure!(operation_id(&operation) && !c.operations.contains(&operation));
                c.phase(Phase::Stopped, "creator");
                self.apps.invalidate();
                self.save_app(c)?;
            }
            Switch {
                operation,
                run,
                revision,
                autonomy,
            } => {
                let mut c = self.current_app(&run, revision)?;
                ensure!(c.can_switch());
                c.command(operation)?;
                c.apply(Event::Pause)?;
                c.apply(Event::Switch(autonomy))?;
                c.apply(Event::Resume)?;
                if c.policy.artifact(Work::Design).is_none() {
                    c.artifacts.truncate(5);
                }
                if c.policy.artifact(Work::Contract).is_none() {
                    c.engineering = None;
                    c.revise_route(self.apps.now())?;
                }
                c.reason = "policy_changed".into();
                self.apps.invalidate();
                self.save_app(c)?;
            }
            Delete {
                operation,
                run,
                revision,
            } => {
                let c = read(&self.ledger, &run)?;
                ensure!(c.revision == revision && !c.phase.active() && c.pending.is_none());
                ensure!(operation_id(&operation) && !c.operations.contains(&operation));
                let mut next = self.ledger.data.clone();
                next.app_runs.remove(&run);
                if next.app_head.as_ref() == Some(&run) {
                    next.app_head = None;
                }
                self.ledger.save(next)?;
                if self.apps.current.as_ref().is_some_and(|cur| cur.id == run) {
                    self.apps.current = None;
                    self.apps.invalidate();
                }
            }
            Open { .. }
            | ClosePreview { .. }
            | Accept { .. }
            | Rollback { .. }
            | ObserveVersion { .. }
            | Change { .. } => {
                unreachable!()
            }
            Reconnect { operation } => {
                ensure!(operation_id(&operation) && !self.apps.busy());
                ensure!(self.apps.issued.len() < 4096 && self.apps.issued.insert(operation));
                self.connect_fixture()?;
            }
        }
        Ok(self.apps.status())
    }
}

struct Dispatch {
    seconds: u64,
    run: String,
    effect: String,
    hold: String,
    body: Value,
    provider: Arc<Provider>,
}
fn receipt(
    p: Pending,
    micros: Option<i64>,
    output: Option<String>,
    late: bool,
    time: u64,
) -> Receipt {
    Receipt {
        audit: Default::default(),
        effect: p.effect,
        role: p.role,
        request: p.request,
        micros,
        output,
        late,
        rejection: None,
        time,
    }
}

impl Session {
    fn check_grant(&mut self, grant: &str) -> Result<Checkpoint> {
        self.sync_billing();
        self.expire_app()?;
        let c = self.apps.current.as_ref().context("no run")?;
        ensure!(self.apps.grant.as_deref() == Some(grant) && c.phase == Phase::Running);
        ensure!(
            !self.ledger.billing_blocked() && !self.report_error && self.bound(c)? == c.binding
        );
        ensure!(self.apps.now() < c.deadline && !self.workflow.busy() && !self.personal.busy());
        Ok(c.clone())
    }
    // Persist an unsent reservation. A crash at this boundary can be refunded.
    fn reserve_app(&mut self, grant: &str) -> Result<Dispatch> {
        let mut c = self.check_grant(grant)?;
        let (needed, shortfall) = self.coverage(&c)?;
        ensure!(shortfall == 0 && needed <= c.maximum && c.pending.is_none());
        c.build_gate(self.apps.now())?;
        let index = c.dispatch_index();
        let extra = c.specialist();
        if extra.is_none() {
            let work = match index {
                0..=4 => Work::Discovery,
                5 => Work::Design,
                8 if c.scope == Scope::Verify => Work::Automation,
                9 if c.scope == Scope::Verify => Work::Review,
                6 | 7 if matches!(c.scope, Scope::Build | Scope::Verify) => {
                    c.fork()?;
                    let work = if index == 6 {
                        Work::Frontend
                    } else {
                        Work::Backend
                    };
                    c.ticket = Some(c.branch_ticket(work)?);
                    work
                }
                _ => anyhow::bail!("outside rehearsal"),
            };
            if c.ticket.is_none() {
                let Next::Work(ticket) = c.policy.next() else {
                    anyhow::bail!("decision required")
                };
                ensure!(ticket.work == work);
                c.apply(Event::Claim(ticket, policy::Authority::Personal))?;
            }
            ensure!(c.ticket.as_ref().is_some_and(|t| t.work == work));
        }
        let body = request(&c)?.context("no request")?;
        if let Some((index, digest)) = &c.first_request
            && c.calls() == *index
        {
            ensure!(hash(body.to_string()) == *digest, "first request changed");
        }
        let (provider, rate) = self.connection.as_ref().context("no connection")?;
        let role = extra.as_deref().unwrap_or_else(|| ROLES[index]);
        let effect = hash(serde_json::to_vec(&(
            grant,
            &c.id,
            c.calls(),
            &c.ticket,
            &body,
        ))?);
        if let Some(r) = &mut c.route {
            ensure!(r.next().as_deref() == Some(role));
            r.state
                .claim(&r.plan, role, &effect, self.apps.now())
                .map_err(|_| anyhow::anyhow!("stale task"))?;
        }
        let next =
            self.ledger
                .prepare_hold(rate.maximum()?, role, &rate.model, Some(effect.clone()))?;
        let hold = next.hold_id.clone();
        c.pending = Some(Pending {
            effect: effect.clone(),
            hold: hold.clone(),
            role: role.into(),
            request: hash(serde_json::to_vec(&body)?),
            sent: false,
        });
        let job = Dispatch {
            seconds: c.call_seconds(),
            run: c.id.clone(),
            effect,
            hold,
            body,
            provider: provider.clone(),
        };
        self.checkpoint(c, next)?;
        Ok(job)
    }
    // This second durable boundary is conservative. Loss from here until
    // settlement is an uncertain charge, even if transport never returned.
    fn mark_sent(&mut self, grant: &str, job: &Dispatch) -> Result<()> {
        let mut c = self.check_grant(grant)?;
        ensure!(
            c.deadline.saturating_sub(self.apps.now()) >= job.seconds
                && c.call_seconds() == job.seconds
        );
        let p = c.pending.as_mut().context("no hold")?;
        ensure!(
            !p.sent
                && p.effect == job.effect
                && p.hold == job.hold
                && self.ledger.data.hold_id == p.hold
                && p.request == hash(serde_json::to_vec(&job.body)?)
        );
        p.sent = true;
        self.save_app(c)
    }
    fn settle_app(&mut self, job: &Dispatch, reply: Option<SandboxReply>) -> Result<()> {
        self.sync_billing();
        self.expire_app()?;
        let mut c = self.apps.current.clone().context("missing run")?;
        let p = c.pending.take().context("already settled")?;
        ensure!(
            job.run == c.id
                && p.effect == job.effect
                && p.hold == job.hold
                && p.sent == reply.is_some()
        );
        let Some(mut reply) = reply else {
            if let Some(r) = &mut c.route {
                r.state
                    .record(&p.role, "cancelled", &p.effect, self.apps.now(), 0);
            }
            let next = self.ledger.app_receipt(&p.effect, &p.hold, None)?;
            if c.phase.active() {
                c.phase(Phase::Paused, "before_send");
            }
            return self.checkpoint(c, next);
        };
        if reply
            .request_id
            .as_deref()
            .is_none_or(|id| !self.ledger.new_receipt(id).unwrap_or(false))
        {
            reply.usage = None;
            reply.problem = Some("unconfirmed_receipt");
        }
        let late = !c.phase.active()
            || self.apps.grant.is_none()
            || self.ledger.billing_blocked()
            || self.report_error;
        let micros = reply.usage.as_ref().map(|m| m.micros);
        let mut advanced = c.clone();
        let mut rejection = None;
        let mut summary = None;
        let mut branch = None;
        let mut special = None;
        let mut audit = reply_rules::Audit::default();
        if !late && micros.is_some() && reply.problem.is_none() {
            let raw = reply.answer.as_deref().unwrap_or_default();
            let base = base_request(&c).ok().flatten();
            let mut candidate = None;
            let validation = c
                .candidate_reply(&p.role, raw, &mut audit)
                .and_then(|draft| {
                    let encoded = draft.to_string();
                    candidate = Some(draft);
                    let payload = encoded.as_str();
                    if let Some(id) = c.specialist() {
                        advanced
                            .specialist_reply(&id, payload)
                            .map(|block| special = Some((block, hash(payload))))
                    } else if c.engineering.is_none() {
                        discovery::decode(&c.note, &c.artifacts, payload)
                            .map(|value| summary = Some(value))
                    } else {
                        (if c.index() == 8 {
                            advanced.assess(&p.role, payload)
                        } else {
                            advanced.finish_branch(&p.role, payload)
                        })
                        .map(|value| branch = Some(value))
                    }
                });
            if let Err(error) = validation {
                let encoded = candidate.as_ref().map(Value::to_string);
                let issue = recovery::diagnose(
                    base.as_ref().unwrap_or(&job.body),
                    encoded.as_deref().unwrap_or(raw),
                    &error,
                );
                reply.problem = Some("app_format");
                rejection = Some(c.reject_reply(
                    &p.role,
                    reply.answer.take(),
                    issue,
                    candidate.as_ref(),
                    base.as_ref(),
                    &mut audit,
                ));
            }
        } else if !late && micros.is_some() && reply.problem == Some("truncated") {
            let issue = c
                .receipts
                .last()
                .filter(|r| r.role == p.role)
                .and_then(|r| r.rejection.as_ref())
                .map(|r| {
                    ReplyIssue::new(
                        r.issue.field.clone(),
                        "Response truncated. Return a shorter, complete replacement.",
                    )
                })
                .unwrap_or_else(|| {
                    ReplyIssue::new(
                        "reply",
                        "Response truncated. Return shorter, complete JSON.",
                    )
                });
            rejection =
                Some(c.reject_reply(&p.role, reply.answer.take(), issue, None, None, &mut audit));
        }
        let mut next = self.ledger.app_receipt(&p.effect, &p.hold, Some(&reply))?;
        if let Some(rejected) = &rejection {
            next.annotate_rejection(&p.effect, rejected.issue.to_string())?;
        }
        c.spent += micros.unwrap_or(0);
        let mut output = None;
        if rejection.as_ref().is_some_and(|r| r.retryable)
            && c.corrections_left() > 0
            && c.phase == Phase::Running
            && c.reason != "pausing"
        {
            c.corrected = true;
            c.phase(Phase::Running, "correcting_reply");
        } else if late || reply.problem.is_some() || micros.is_none() {
            // A late or uncertain turn can never become a claimable retry.
            if !c.phase.closed() {
                c.phase(
                    Phase::Failed,
                    if late {
                        "late_result"
                    } else if micros.is_none() {
                        "unconfirmed_dispatch"
                    } else {
                        "invalid_reply"
                    },
                );
            }
        } else if let Some((_, digest)) = &special {
            c.route = advanced.route;
            output = Some(digest.clone());
        } else if let Some(digest) = branch {
            c.checks = advanced.checks;
            c.engineering = advanced.engineering;
            c.policy = advanced.policy;
            c.ticket = None;
            output = Some(digest);
            let pause = c.reason == "pausing";
            c.next();
            if pause && c.phase.active() {
                c.phase(Phase::Paused, "creator");
            }
        } else if let Some(mut summary) = summary {
            if let Artifact::Product(brief) = &mut summary
                && let Some(previous) = &c.previous_answer
            {
                // One clarification round. Retain answered choices and surface new conflicts.
                let answers: Value = serde_json::from_str(previous)?;
                brief
                    .questions
                    .retain(|q| answers.get(q.topic.key()).is_none());
                if !brief.questions.is_empty() && brief.fit == Fit::Supported {
                    brief.fit = Fit::Conflict;
                    let q = &brief.questions[0];
                    brief.fallback.push(discovery::Alternative {
                        constraint: q.question.clone(),
                        alternative: q.recommendation.clone(),
                        loss: q.consequence.clone(),
                    });
                }
            }
            output = Some(hash(serde_json::to_vec(&summary)?));
            c.artifacts.push(summary);
            let n = c.artifacts.len();
            if n == 5 || n == 6 {
                let digest =
                    ring::digest::digest(&ring::digest::SHA256, &serde_json::to_vec(&c.artifacts)?)
                        .as_ref()
                        .try_into()?;
                let outcome = if n == 5 {
                    Outcome::Brief {
                        digest,
                        issue: discovery::brief(&c.artifacts)
                            .context("brief")?
                            .issue(&c.artifacts)?,
                    }
                } else {
                    match c.artifacts.last() {
                        Some(Artifact::Design(d)) if d.fit == Fit::Unsupported => {
                            Outcome::DesignBlocked(policy::Block::Unsupported)
                        }
                        Some(Artifact::Design(d)) if d.fit == Fit::Conflict => {
                            Outcome::DesignBlocked(policy::Block::Conflict)
                        }
                        _ => Outcome::Artifact(digest),
                    }
                };
                let ticket = c.ticket.take().context("no ticket")?;
                c.apply(Event::Complete(ticket, outcome))?;
            }
            let pause = c.reason == "pausing";
            c.next();
            if pause && c.phase.active() {
                c.phase(Phase::Paused, "creator");
            }
        }
        if let Some(r) = &mut c.route {
            r.state.record(
                &p.role,
                if late {
                    "cancelled"
                } else if output.is_some() {
                    "complete"
                } else {
                    "invalid"
                },
                output.as_deref().unwrap_or(&p.effect),
                self.apps.now(),
                micros.unwrap_or(0),
            );
        }
        if let Some((block, _)) = special {
            if block {
                c.phase(Phase::Blocked, "specialist_blocked")
            } else if c.reason == "pausing" {
                c.phase(Phase::Paused, "creator")
            } else {
                c.next();
            }
        }
        let mut turn = receipt(p, micros, output, late, self.apps.now());
        turn.rejection = rejection;
        turn.audit = audit;
        c.receipts.push(turn);
        self.checkpoint(c, next)
    }
}

async fn preflight() -> Result<()> {
    personal::verify_inputs(checks::ROOT.as_ref())?;
    #[cfg(not(test))]
    personal::preflight().await?;
    Ok(())
}
async fn drive(app: Arc<App>, grant: String) -> Result<()> {
    let mut client = None;
    loop {
        preflight().await?;
        if engineering::integrate(&app, &grant, &mut client).await?
            || app_checks::advance(&app, &grant).await?
        {
            if !app.session.lock().await.apps.running() {
                return Ok(());
            }
            continue;
        }
        let job = app.session.lock().await.reserve_app(&grant)?;
        tokio::task::yield_now().await;
        let mut preparation = None;
        let reply = {
            let mut s = app.session.lock().await;
            if s.mark_sent(&grant, &job).is_err() {
                s.settle_app(&job, None)?;
                return Ok(());
            }
            // Generate the client in memory during backend transport. Joining
            // re-renders against the complete contract and compares both copies.
            if let Some(input) = s.apps.current.as_ref().and_then(Checkpoint::client_input) {
                preparation = Some(tokio::task::spawn_blocking(move || {
                    personal::prepare_client(input)
                }));
            }
            // As in the module driver, start transport under the same stop fence.
            // Release the session lock before awaiting any network progress.
            let future = tokio::time::timeout(
                Duration::from_secs(job.seconds),
                job.provider.sandbox_turn(job.body.clone()),
            );
            tokio::pin!(future);
            let first =
                std::future::poll_fn(|cx| std::task::Poll::Ready(future.as_mut().poll(cx))).await;
            drop(s);
            match first {
                std::task::Poll::Ready(result) => result,
                std::task::Poll::Pending => future.await,
            }
        }
        .unwrap_or_else(|_| SandboxReply {
            problem: Some("app_timeout"),
            ..Default::default()
        });
        let mut s = app.session.lock().await;
        s.settle_app(&job, Some(reply))?;
        if s.apps.grant.as_ref() != Some(&grant) || !s.apps.running() {
            return Ok(());
        }
        drop(s);
        if let Some(task) = preparation {
            client = Some(task.await??);
        }
    }
}
impl Engine {
    fn running(&self) -> bool {
        self.current
            .as_ref()
            .is_some_and(|c| c.phase == Phase::Running)
    }
}
pub(super) async fn control(app: Arc<App>, control: Control) -> Result<Value> {
    ensure!(app.worker == LOCAL);
    if matches!(
        control,
        Control::Preview { .. }
            | Control::Plan { .. }
            | Control::ObserveVersion { .. }
            | Control::Change { .. }
            | Control::BuildProposal { .. }
            | Control::Recover { .. }
            | Control::Requote { .. }
            | Control::Start { .. }
            | Control::Resume { .. }
    ) {
        ensure!(app.session.lock().await.apps.enabled());
        preflight().await?;
    }
    let mut s = app.session.lock().await;
    let schedule = matches!(
        control,
        Control::Start { .. } | Control::Resume { .. } | Control::Decide { .. }
    );
    let value = s.app_command(control)?;
    if schedule
        && s.apps.running()
        && let Some(grant) = s.apps.grant.clone()
    {
        let owner = app.clone();
        tokio::spawn(async move {
            if let Err(_problem) = drive(owner.clone(), grant.clone()).await {
                #[cfg(test)]
                eprintln!("app run test stopped: {_problem}");
                let mut s = owner.session.lock().await;
                if s.apps.grant.as_ref() == Some(&grant) {
                    let _ = s.revoke_app("preflight_or_storage");
                }
            }
        });
    }
    Ok(value)
}

#[cfg(debug_assertions)]
fn fixture_input(input: &Value) -> Value {
    if input["context"].is_object() {
        return factorium_pilot::provider::specialists::fixture(input);
    }
    let fields = input["contract"]["fields"].as_array();
    let role = input["role"].as_str().unwrap_or("");
    if let Some(repair) = input.get("repair") {
        let mut corrected = repair["previous"].clone();
        corrected[repair["location"].as_str().unwrap()] = repair["expected"].clone();
        return corrected;
    }
    match role {
        "automation" | "review" => {
            json!({"candidate":input["candidate"],"examples":input["examples"].as_array().unwrap().iter().map(|x|json!({"id":x["id"],"check":"records"})).collect::<Vec<_>>(),"location":"pass","expected":"none"})
        }
        "frontend" => {
            json!({"binding":input["binding"],"headline":"f1","filter":"f2","total":fields.and_then(|fs|fs.iter().find(|f|f["kind"]=="number")).map_or(json!("none"),|f|f["id"].clone())})
        }
        "backend" => {
            json!({"binding":input["binding"],"index":"f2","rules":fields.into_iter().flatten().map(|f|json!({"id":f["id"],"kind":f["kind"]})).collect::<Vec<_>>()})
        }
        "design"
            if input["idea"]
                .as_str()
                .is_some_and(|s| s.starts_with("Current app ")) =>
        {
            let mut value = fixture_artifact(role);
            value["layout"] = json!("grid");
            value
        }
        _ => fixture_artifact(role),
    }
}

#[cfg(debug_assertions)]
fn fixture_artifact(role: &str) -> Value {
    match role {
        "intake" => json!({"goal":"Log visits to a garden","facts":[]}),
        "market" => {
            json!({"substitute":"A notebook","tradeoff":"Harder to filter by plant","hypothesis":"A short entry form could save time."})
        }
        "research" => {
            json!({"hypothesis":"Gardeners want to see what changed.","test":"Ask a gardener to find the last visit."})
        }
        "feasibility" => {
            json!({"fit":"supported","constraint":"One local collection","alternative":"Keep a paper journal","loss":"No searchable history"})
        }
        "product" => {
            json!({"title":"Garden diary","scope":"Record observations and revisit your recent entries.","fit":"supported","fallback":[],"assumptions":["This garden has one caretaker."],"examples":[{"id":"AC1","action":"Log today's visit","expected":"The observation appears in recent visits."}],"questions":[]})
        }
        "design" => {
            json!({"fit":"supported","fallback":[],"title":"Garden diary","layout":"list","accent":"green","fields":[{"kind":"text","label":"Plant","sample":"Basil"},{"kind":"text","label":"Observation","sample":"First new leaves"}],"action":"Add visit","empty":"No visits yet. Add your first observation.","populated":"Recent visits","loading":"Finding visits…","error":"Visits could not load. Try again.","reason":"A short form above recent visits keeps observations easy to compare.","acceptance":["AC1"]})
        }
        _ => Value::Null,
    }
}

#[cfg(debug_assertions)]
fn fixture_response(artifact: Value) -> ([(&'static str, String); 1], Json<Value>) {
    let id = nonce();
    (
        [("request-id", format!("req_{id}"))],
        Json(json!({
            "type":"message","role":"assistant","model":CLAUDE,"id":format!("msg_{id}"),"stop_reason":"end_turn",
            "usage":{"input_tokens":100,"output_tokens":200},
            "content":[{"type":"text","text":artifact.to_string()}]
        })),
    )
}
#[cfg(debug_assertions)]
pub(super) async fn launch(session: &mut Session) -> Result<()> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    session.enable_app_fixture(listener.local_addr()?.port())?;
    let routes = Router::new().route(
        "/v1/messages",
        post(|Json(body): Json<Value>| async move {
            let input: Value =
                serde_json::from_str(body["messages"][0]["content"].as_str().unwrap_or(""))
                    .unwrap_or_default();
            fixture_response(fixture_input(&input))
        }),
    );
    tokio::spawn(async move {
        let _ = axum::serve(listener, routes).await;
    });
    Ok(())
}

#[cfg(all(test, debug_assertions))]
#[path = "app_run_tests.rs"]
mod tests;
