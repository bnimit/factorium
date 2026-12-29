//! Pure decisions for a personal full-stack build. The host authenticates commands,
//! prices each claim and validates artifacts. Only a claim can emit work.
use crate::discovery::text;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use std::collections::BTreeMap;

pub type Digest = [u8; 32];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", try_from = "String")]
pub enum Autonomy {
    #[default]
    Collaborative,
    FullyAutonomous,
    Supervised,
}

impl TryFrom<String> for Autonomy {
    type Error = &'static str;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        match value.as_str() {
            "collaborative" => Ok(Self::Collaborative),
            "fully_autonomous" => Ok(Self::FullyAutonomous),
            "supervised" => Ok(Self::Supervised),
            _ => Err("unknown autonomy level"),
        }
    }
}

/// Only new drafts may omit this field. Restored runs require an explicit mode.
#[derive(Debug, Default, Serialize)]
pub struct Draft {
    pub autonomy: Autonomy,
}

// Derived struct readers also accept positional arrays. Require a named choice.
impl<'de> Deserialize<'de> for Draft {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::{Error, MapAccess, Visitor};
        struct Fields;
        impl<'de> Visitor<'de> for Fields {
            type Value = Draft;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a draft object with optional autonomy")
            }
            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Draft, M::Error> {
                let mut autonomy = None;
                while let Some(key) = map.next_key::<String>()? {
                    if key != "autonomy" {
                        return Err(M::Error::unknown_field(&key, &["autonomy"]));
                    }
                    if autonomy.is_some() {
                        return Err(M::Error::duplicate_field("autonomy"));
                    }
                    autonomy = Some(map.next_value::<Autonomy>()?);
                }
                Ok(Draft {
                    autonomy: autonomy.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_map(Fields)
    }
}

/// One discovery or local-check effect may contain several ordered host steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Work {
    Discovery,
    Design,
    Contract,
    Frontend,
    Backend,
    Integration,
    LocalChecks,
    Automation,
    Review,
    HostVerdict,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    Frontend,
    Backend,
}

impl Owner {
    fn work(self) -> Work {
        match self {
            Self::Frontend => Work::Frontend,
            Self::Backend => Work::Backend,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Issue {
    Clear,
    Reversible {
        recommendation: String,
        reason: String,
    },
    Conflict,
    Unsupported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    Conflict,
    Unsupported,
}

#[derive(Clone, Debug)]
pub enum Outcome {
    DesignBlocked(Block),
    Brief { digest: Digest, issue: Issue },
    Artifact(Digest),
    Passed(Digest),
    Defect { owner: Owner, finding: Digest },
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Gate {
    Clarification,
    Requirements,
    Sketch,
    Proposal,
    Architecture,
    Repair,
    Release,
    Acceptance,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    Answer(String),
    Approve,
    Reject,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
    Creator,
    Policy,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decision {
    pub run: Digest,
    pub revision: u64,
    pub autonomy: Autonomy,
    pub gate: Gate,
    pub subject: Digest,
}

/// Keep these in private history, including after the corresponding work is invalidated.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Record {
    pub decision: Decision,
    pub by: By,
    pub choice: Choice,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ticket {
    pub run: Digest,
    pub revision: u64,
    pub autonomy: Autonomy,
    pub work: Work,
    pub subject: Digest,
    pub candidate: Option<Digest>,
    pub finding: Option<Digest>,
}

/// Trusted per-claim host verdict. Never deserialize this from a client or agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Authority {
    Missing,
    OtherProfile,
    Personal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    Requirements,
    Design,
    Architecture,
}

#[derive(Clone, Debug)]
pub enum Event {
    Claim(Ticket, Authority),
    Complete(Ticket, Outcome),
    Respond(Decision, Choice),
    AmendAnswer(Decision, String),
    Revise(Edit),
    Pause,
    Switch(Autonomy),
    Resume,
    Stop,
    Accept(Decision),
    /// Host confirms the cancelled ticket is settled. Its output is discarded.
    Retire(Ticket),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Next {
    Work(Ticket),
    Waiting,
    Decision(Decision),
    Blocked(Block),
    Paused,
    Stopped,
    Failed,
    Ready(Decision),
    Accepted,
}

#[derive(Clone, Debug)]
pub struct Transition {
    pub run: Run,
    pub records: Vec<Record>,
    pub effect: Option<Ticket>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
enum Terminal {
    Stopped,
    Failed,
    Accepted,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct RepairContext {
    work: Work,
    finding: Digest,
    candidate: Digest,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Run {
    id: Digest,
    revision: u64,
    autonomy: Autonomy,
    paused: bool,
    terminal: Option<Terminal>,
    issue: Issue,
    repair: Option<RepairContext>,
    draining: Vec<Ticket>,
    artifacts: BTreeMap<Work, Digest>,
    active: BTreeMap<Work, Ticket>,
    decisions: BTreeMap<Gate, Record>,
}

impl Run {
    pub fn new(id: Digest, draft: Draft) -> Self {
        Self {
            id,
            revision: 0,
            autonomy: draft.autonomy,
            paused: false,
            terminal: None,
            issue: Issue::Clear,
            repair: None,
            draining: Vec::new(),
            artifacts: BTreeMap::new(),
            active: BTreeMap::new(),
            decisions: BTreeMap::new(),
        }
    }

    pub fn autonomy(&self) -> Autonomy {
        self.autonomy
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn artifact(&self, work: Work) -> Option<Digest> {
        self.artifacts.get(&work).copied()
    }
    pub fn answer(&self) -> Option<&str> {
        match &self.decisions.get(&Gate::Clarification)?.choice {
            Choice::Answer(answer) => Some(answer),
            _ => None,
        }
    }

    /// A new subject for an edit, distinct from the original answer request.
    pub fn answer_subject(&self) -> Option<Decision> {
        self.answer().map(|_| self.decision(Gate::Clarification))
    }

    fn work(&self, work: Work) -> Next {
        if self.active.contains_key(&work) {
            return Next::Waiting;
        }
        Next::Work(Ticket {
            run: self.id,
            revision: self.revision,
            autonomy: self.autonomy,
            work,
            subject: self.subject(),
            candidate: self
                .artifact(Work::Integration)
                .or_else(|| self.repair.map(|r| r.candidate)),
            finding: self.repair.filter(|r| r.work == work).map(|r| r.finding),
        })
    }

    fn subject(&self) -> Digest {
        // BTreeMap fixes ordering. Bind the inputs even on divergent copies
        // of the same revision, including a failed candidate during repair.
        let bytes = serde_json::to_vec(&(
            "app_run.v1",
            &self.artifacts,
            &self.issue,
            self.answer(),
            self.repair,
        ))
        .expect("closed domain values serialize");
        Sha256::digest(bytes).into()
    }

    fn decision(&self, gate: Gate) -> Decision {
        Decision {
            run: self.id,
            revision: self.revision,
            autonomy: self.autonomy,
            gate,
            subject: self.subject(),
        }
    }

    fn gate(&self, gate: Gate) -> Next {
        Next::Decision(self.decision(gate))
    }

    fn settled(&self) -> bool {
        self.active.is_empty() && self.draining.is_empty()
    }

    /// Derive the first unmet prerequisite. Both branches can be claimed before
    /// either finishes. Integration requires both artifacts on this contract.
    pub fn next(&self) -> Next {
        use Work::*;
        if let Some(end) = self.terminal {
            return match end {
                Terminal::Stopped => Next::Stopped,
                Terminal::Failed => Next::Failed,
                Terminal::Accepted => Next::Accepted,
            };
        }
        if self.paused {
            return Next::Paused;
        }
        if !self.draining.is_empty() {
            return Next::Waiting;
        }
        let missing = |w| !self.artifacts.contains_key(&w);
        let pending = |g| !self.decisions.contains_key(&g);
        if missing(Discovery) {
            return self.work(Discovery);
        }
        match self.issue {
            Issue::Conflict => return Next::Blocked(Block::Conflict),
            Issue::Unsupported => return Next::Blocked(Block::Unsupported),
            Issue::Reversible { .. } if pending(Gate::Clarification) => {
                return self.gate(Gate::Clarification);
            }
            _ => {}
        }
        if pending(Gate::Requirements) {
            return self.gate(Gate::Requirements);
        }
        if missing(Design) {
            return self.work(Design);
        }
        let design_gate = if self.autonomy == Autonomy::Collaborative {
            Gate::Proposal
        } else {
            Gate::Sketch
        };
        if pending(design_gate) {
            return self.gate(design_gate);
        }
        if missing(Contract) {
            return self.work(Contract);
        }
        if pending(Gate::Architecture) {
            return self.gate(Gate::Architecture);
        }
        if self.repair.is_some() && pending(Gate::Repair) {
            return self.gate(Gate::Repair);
        }
        for w in [Frontend, Backend] {
            if missing(w) && !self.active.contains_key(&w) {
                return self.work(w);
            }
        }
        if !self.active.is_empty() {
            return Next::Waiting;
        }
        for w in [Integration, LocalChecks, Automation, Review, HostVerdict] {
            if missing(w) {
                return self.work(w);
            }
        }
        if pending(Gate::Release) {
            return self.gate(Gate::Release);
        }
        Next::Ready(self.decision(Gate::Acceptance))
    }

    fn record(&mut self, record: Record, log: &mut Vec<Record>) {
        self.decisions.insert(record.decision.gate, record.clone());
        log.push(record);
    }

    /// Only the product checkpoints vary. A policy cannot generate a host
    /// result, paid claim, narrower scope or creator acceptance.
    fn apply_policy(&mut self, log: &mut Vec<Record>) {
        use Autonomy::*;
        use Gate::*;
        while let Next::Decision(decision) = self.next() {
            let (choice, reason) = match (self.autonomy, decision.gate) {
                (Supervised, _) | (Collaborative, Clarification | Proposal) => break,
                (FullyAutonomous, Clarification) => {
                    let Issue::Reversible {
                        recommendation,
                        reason,
                    } = &self.issue
                    else {
                        break;
                    };
                    (Choice::Answer(recommendation.clone()), reason.clone())
                }
                (Collaborative, Requirements) => (
                    Choice::Approve,
                    "Review scope together with the sketch".into(),
                ),
                (Collaborative, Architecture | Repair | Release)
                | (FullyAutonomous, Requirements | Sketch | Architecture | Repair | Release) => (
                    Choice::Approve,
                    "Delegated by the selected product policy".into(),
                ),
                (_, Sketch | Proposal | Acceptance) => break,
            };
            self.record(
                Record {
                    decision,
                    by: By::Policy,
                    choice,
                    reason,
                },
                log,
            );
        }
    }

    fn invalidate(&mut self, edit: Edit) {
        use Work::*;
        self.draining
            .extend(std::mem::take(&mut self.active).into_values());
        self.repair = None;
        self.artifacts.retain(|work, _| match edit {
            Edit::Requirements => false,
            Edit::Design => *work == Discovery,
            Edit::Architecture => matches!(work, Discovery | Design),
        });
        self.decisions.retain(|gate, _| match edit {
            Edit::Requirements => false,
            Edit::Design => matches!(gate, Gate::Clarification | Gate::Requirements),
            Edit::Architecture => matches!(
                gate,
                Gate::Clarification | Gate::Requirements | Gate::Sketch | Gate::Proposal
            ),
        });
        if edit == Edit::Requirements {
            self.issue = Issue::Clear;
        }
    }

    fn complete(&mut self, ticket: Ticket, outcome: Outcome) -> Result<()> {
        use Work::*;
        let work = ticket.work;
        ensure!(
            self.active.remove(&work).as_ref() == Some(&ticket),
            "stale result"
        );
        match (work, outcome) {
            (_, Outcome::Failed) => {
                self.active.clear();
                self.terminal = Some(Terminal::Failed);
            }
            (Discovery, Outcome::Brief { digest, issue }) => {
                if let Issue::Reversible {
                    recommendation,
                    reason,
                } = &issue
                {
                    ensure!(
                        text(recommendation, 500) && text(reason, 500),
                        "invalid recommendation"
                    );
                }
                self.issue = issue;
                self.artifacts.insert(work, digest);
            }
            (Design, Outcome::DesignBlocked(reason)) => {
                self.issue = match reason {
                    Block::Conflict => Issue::Conflict,
                    Block::Unsupported => Issue::Unsupported,
                };
            }
            (Design | Contract | Frontend | Backend | Integration, Outcome::Artifact(digest)) => {
                self.artifacts.insert(work, digest);
                if work == Integration {
                    self.repair = None;
                }
            }
            (LocalChecks | Automation | Review | HostVerdict, Outcome::Passed(evidence)) => {
                self.artifacts.insert(work, evidence);
            }
            (
                LocalChecks | Automation | Review | HostVerdict,
                Outcome::Defect { owner, finding },
            ) => {
                self.repair = Some(RepairContext {
                    work: owner.work(),
                    finding,
                    candidate: ticket.candidate.context("missing failed candidate")?,
                });
                self.decisions.remove(&Gate::Repair);
                self.artifacts.retain(|w, _| {
                    matches!(w, Discovery | Design | Contract | Frontend | Backend)
                        && *w != owner.work()
                });
            }
            _ => bail!("outcome does not match claimed work"),
        }
        Ok(())
    }
}

/// A failed transition never modifies the input. Apply only the returned state.
/// Persist its decision records before dispatching the optional effect.
pub fn decide(state: &Run, event: Event) -> Result<Transition> {
    ensure!(state.terminal.is_none(), "run closed");
    let mut run = state.clone();
    let mut records = vec![];
    let mut effect = None;
    match event {
        Event::Claim(ticket, authority) => {
            ensure!(
                authority == Authority::Personal,
                "personal authority required"
            );
            ensure!(
                state.next() == Next::Work(ticket.clone()),
                "stale or unexpected claim"
            );
            run.active.insert(ticket.work, ticket.clone());
            effect = Some(ticket);
        }
        Event::Complete(ticket, outcome) => run.complete(ticket, outcome)?,
        Event::Respond(decision, choice) => {
            ensure!(
                state.next() == Next::Decision(decision.clone()),
                "stale decision"
            );
            match (&choice, decision.gate) {
                (Choice::Reject, _) => run.terminal = Some(Terminal::Stopped),
                (Choice::Answer(a), Gate::Clarification) if text(a, 500) => {}
                (Choice::Approve, Gate::Clarification) => bail!("answer required"),
                (Choice::Approve, _) => {}
                _ => bail!("invalid choice"),
            }
            run.record(
                Record {
                    decision,
                    by: By::Creator,
                    choice,
                    reason: "Explicit creator decision".into(),
                },
                &mut records,
            );
        }
        Event::AmendAnswer(decision, answer) => {
            ensure!(
                !state.paused && state.answer_subject().as_ref() == Some(&decision),
                "stale answer edit"
            );
            ensure!(
                text(&answer, 500) && state.answer() != Some(answer.as_str()),
                "expected a changed answer"
            );
            run.invalidate(Edit::Design);
            run.decisions.remove(&Gate::Requirements);
            run.record(
                Record {
                    decision,
                    by: By::Creator,
                    choice: Choice::Answer(answer),
                    reason: "Creator revised the earlier choice".into(),
                },
                &mut records,
            );
        }
        Event::Revise(edit) => {
            ensure!(!state.paused, "resume before editing");
            match edit {
                Edit::Requirements => {}
                Edit::Design => ensure!(state.artifact(Work::Design).is_some(), "no design"),
                Edit::Architecture => {
                    ensure!(state.artifact(Work::Contract).is_some(), "no contract")
                }
            }
            run.invalidate(edit);
        }
        Event::Pause => {
            ensure!(!state.paused);
            run.paused = true;
        }
        Event::Switch(mode) => {
            ensure!(
                state.paused && state.settled() && state.autonomy != mode,
                "pause at a safe boundary before switching"
            );
            if state
                .decisions
                .get(&Gate::Clarification)
                .is_some_and(|r| r.by == By::Policy)
            {
                // The new answer can change every output derived from discovery.
                run.invalidate(Edit::Design);
            }
            run.autonomy = mode;
            run.decisions
                .retain(|gate, r| *gate == Gate::Clarification && r.by == By::Creator);
        }
        Event::Resume => {
            ensure!(state.paused && state.settled(), "not safely paused");
            run.paused = false;
        }
        Event::Stop => {
            run.active.clear();
            run.terminal = Some(Terminal::Stopped);
        }
        Event::Retire(ticket) => {
            let index = run
                .draining
                .iter()
                .position(|pending| pending == &ticket)
                .context("no matching cancellation")?;
            run.draining.swap_remove(index);
        }
        Event::Accept(decision) => {
            ensure!(
                state.next() == Next::Ready(decision.clone()),
                "verified candidate required"
            );
            run.record(
                Record {
                    decision,
                    by: By::Creator,
                    choice: Choice::Approve,
                    reason: "Creator accepted the verified version".into(),
                },
                &mut records,
            );
            run.terminal = Some(Terminal::Accepted);
        }
    }
    run.revision = run
        .revision
        .checked_add(1)
        .ok_or_else(|| anyhow::anyhow!("revision exhausted"))?;
    run.apply_policy(&mut records);
    Ok(Transition {
        run,
        records,
        effect,
    })
}
