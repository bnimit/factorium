//! Volatile, version-bound handoffs for one local module. Only the host sets provenance.
use crate::{catalog::hash, discovery::text};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Intake,
    Frontend,
    Automation,
    Review,
}
impl Role {
    pub fn id(self) -> &'static str {
        match self {
            Self::Intake => "intake",
            Self::Frontend => "frontend",
            Self::Automation => "automation",
            Self::Review => "review",
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Example {
    pub actions: Vec<String>,
    pub field: String,
    pub comparison: String,
    pub expected: String,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BriefV1 {
    pub profile: String,
    pub outcome: String,
    pub intent: String,
    assumptions: Vec<String>,
    exclusions: Vec<String>,
    pub examples: Vec<Example>,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CandidateV1 {
    pub source: String,
    addressed: Vec<String>,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FindingV1 {
    criterion: String,
    severity: String,
    category: String,
    location: String,
    actions: Vec<String>,
    expected: String,
    observed: String,
    evidence: String,
    pub fix: String,
    test: String,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AssessmentV1 {
    pub verdict: String,
    resolved: Vec<String>,
    pub findings: Vec<FindingV1>,
}

#[derive(Clone, Serialize, Debug, PartialEq, Eq)]
pub struct Subject {
    run: String,
    pub revision: usize,
    pub source_digest: String,
    plan_digest: String,
}
#[derive(Clone, Serialize)]
pub struct Checks {
    pub trace_digest: String,
    pub subject: Subject,
    pub observations: Vec<String>,
    pub failed: Vec<String>,
}
#[derive(Serialize)]
pub struct RepairInputV1<'a> {
    pub parent: Subject,
    pub note: &'a str,
    pub brief: &'a BriefV1,
    pub source: &'a str,
    pub checks: &'a Checks,
    pub automation: &'a AssessmentV1,
    pub review: &'a AssessmentV1,
    pub finding_ids: Vec<String>,
    pub regressions: Vec<Example>,
}

#[derive(Clone)]
pub struct Receipt {
    pub role: Role,
    pub input_digest: String,
    pub prompt_digest: String,
    pub model: String,
    pub request_digest: String,
    pub micros: i64,
}
#[derive(Clone)]
struct Round {
    plan: Vec<Example>,
    candidate: CandidateV1,
    checks: Option<Checks>,
    automation: Option<AssessmentV1>,
    review: Option<AssessmentV1>,
}
#[derive(Clone)]
pub struct Artifacts {
    run: String,
    note: String,
    base: Option<String>,
    brief: Option<BriefV1>,
    rounds: Vec<Round>,
    receipts: Vec<Receipt>,
}

fn bounded(list: &[String], max: usize, size: usize) -> bool {
    list.len() <= max && list.iter().all(|v| text(v, size))
}
fn criterion(id: &str, count: usize) -> bool {
    (1..=count).any(|i| id == format!("AC{i}"))
}
fn check_id(id: &str, count: usize) -> bool {
    criterion(id, count) || matches!(id, "interface" | "replay")
}

fn conflicting(b: &BriefV1) -> bool {
    b.examples.iter().any(|a| {
        a.comparison == "equals"
            && b.examples.iter().any(|other| {
                if a.actions != other.actions || a.field != other.field {
                    return false;
                }
                if a.field == "actions" {
                    return serde_json::from_str::<Vec<String>>(&a.expected).ok()
                        != serde_json::from_str(&other.expected).ok();
                }
                if other.comparison == "equals" {
                    a.expected != other.expected
                } else {
                    !a.expected.contains(&other.expected)
                }
            })
    })
}

/// Only these errors can authorize correction. Never forward parser text.
#[derive(Debug, Clone, Copy)]
pub struct OutputProblem(&'static str);
impl OutputProblem {
    pub fn code(self) -> &'static str {
        self.0
    }
}
impl std::fmt::Display for OutputProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for OutputProblem {}

fn parse_output<T: serde::de::DeserializeOwned>(bytes: &str) -> Result<T> {
    serde_json::from_str(bytes).map_err(|err| {
        OutputProblem(if err.is_data() {
            "workflow_shape"
        } else {
            "workflow_json"
        })
        .into()
    })
}

fn validate_brief(b: &BriefV1) -> Result<()> {
    ensure!(
        text(&b.intent, 512) && bounded(&b.assumptions, 4, 160) && bounded(&b.exclusions, 4, 160),
        OutputProblem("brief_text")
    );
    ensure!(
        matches!(
            b.profile.as_str(),
            "buttons" | "native" | "audio" | "network" | "other" | "unknown"
        ),
        OutputProblem("brief_profile")
    );
    ensure!(
        match b.outcome.as_str() {
            "ready" => (1..=3).contains(&b.examples.len()),
            "question" | "unsupported" => b.examples.is_empty(),
            _ => false,
        },
        OutputProblem("brief_examples")
    );
    for case in &b.examples {
        ensure!(
            bounded(&case.actions, 32, 64),
            OutputProblem("brief_actions")
        );
        ensure!(text(&case.expected, 256), OutputProblem("brief_expected"));
        ensure!(
            matches!(case.comparison.as_str(), "equals" | "contains"),
            OutputProblem("brief_comparison")
        );
        if case.field == "actions" {
            let labels: Vec<String> =
                serde_json::from_str(&case.expected).map_err(|_| OutputProblem("brief_labels"))?;
            ensure!(
                case.comparison == "equals"
                    && !labels.is_empty()
                    && bounded(&labels, 8, 64)
                    && labels
                        .iter()
                        .collect::<std::collections::HashSet<_>>()
                        .len()
                        == labels.len(),
                OutputProblem("brief_labels")
            );
        } else {
            ensure!(
                matches!(case.field.as_str(), "body" | "title"),
                OutputProblem("brief_field")
            )
        }
    }
    Ok(())
}

fn validate_assessment(
    a: &AssessmentV1,
    count: usize,
    checks: &Checks,
    source: &str,
) -> Result<()> {
    ensure!(a.findings.len() <= 3, OutputProblem("assessment_findings"));
    let blocker = a.findings.iter().any(|f| f.severity == "blocker");
    ensure!(
        match a.verdict.as_str() {
            "pass" => !blocker,
            "revise" => blocker,
            "blocked" => !a.findings.is_empty(),
            _ => false,
        },
        OutputProblem("assessment_verdict")
    );
    for f in &a.findings {
        ensure!(
            check_id(&f.criterion, count)
                && matches!(f.severity.as_str(), "blocker" | "suggestion"),
            OutputProblem("assessment_criterion")
        );
        ensure!(
            matches!(f.location.as_str(), "view" | "update")
                || f.location
                    .strip_prefix("app.mjs:")
                    .and_then(|s| s.parse::<usize>().ok())
                    .is_some_and(|n| (1..=source.lines().count()).contains(&n)),
            OutputProblem("assessment_location")
        );
        ensure!(
            text(&f.category, 48) && bounded(&f.actions, 32, 64),
            OutputProblem("assessment_details")
        );
        ensure!(
            [&f.expected, &f.observed, &f.fix, &f.test]
                .iter()
                .all(|s| text(s, 256)),
            OutputProblem("assessment_details")
        );
        ensure!(
            f.evidence == "inferred"
                || (f.evidence == f.criterion
                    && (checks.failed.contains(&f.evidence) || criterion(&f.evidence, count))),
            OutputProblem("assessment_evidence")
        );
    }
    Ok(())
}

impl Artifacts {
    pub fn new(run: String, note: String, base: Option<String>) -> Result<Self> {
        ensure!(
            text(&run, 128) && text(&note, 1500) && base.as_ref().is_none_or(|s| text(s, 1024))
        );
        Ok(Self {
            run,
            note,
            base,
            brief: None,
            rounds: vec![],
            receipts: vec![],
        })
    }
    pub fn receipts(&self) -> &[Receipt] {
        &self.receipts
    }
    pub fn check_plan(&self) -> Result<(&str, &[Example])> {
        let round = self.rounds.last().context("missing candidate")?;
        ensure!(round.checks.is_none());
        Ok((&round.candidate.source, &round.plan))
    }
    pub fn candidate_subject(&self) -> Result<Subject> {
        let current = self.rounds.last().context("missing candidate")?;
        Ok(Subject {
            run: self.run.clone(),
            revision: self.rounds.len(),
            source_digest: hash(&current.candidate.source),
            plan_digest: hash(serde_json::to_vec(&(&self.brief, &current.plan))?),
        })
    }
    pub fn record_checks(&mut self, checks: Checks) -> Result<()> {
        ensure!(checks.subject == self.candidate_subject()?);
        let n = self.check_plan()?.1.len();
        ensure!(
            checks.trace_digest.len() == 64
                && checks.trace_digest.bytes().all(|b| b.is_ascii_hexdigit())
        );
        ensure!(checks.observations.len() == n && bounded(&checks.observations, 3, 1024));
        ensure!(checks.failed.len() <= n + 2 && checks.failed.iter().all(|id| check_id(id, n)));
        let current = self.rounds.last_mut().context("missing candidate")?;
        ensure!(current.checks.is_none());
        current.checks = Some(checks);
        Ok(())
    }

    pub fn repair_input(&self, subject: &Subject) -> Result<RepairInputV1<'_>> {
        ensure!(*subject == self.candidate_subject()? && self.rounds.len() < 4);
        let r = self.rounds.last().context("missing candidate")?;
        let automation = r.automation.as_ref().context("missing QA")?;
        let review = r.review.as_ref().context("missing review")?;
        let checks = r.checks.as_ref().context("missing checks")?;
        let mut finding_ids = vec![];
        for (prefix, a) in [("qa", automation), ("review", review)] {
            ensure!(a.verdict != "blocked");
            for (i, f) in a.findings.iter().enumerate() {
                if f.severity == "blocker" {
                    finding_ids.push(format!("{prefix}-{}", i + 1));
                }
            }
        }
        ensure!(
            !finding_ids.is_empty() || !checks.failed.is_empty(),
            "no repair needed"
        );
        Ok(RepairInputV1 {
            parent: subject.clone(),
            note: &self.note,
            brief: self.brief.as_ref().context("brief")?,
            source: &r.candidate.source,
            checks,
            automation,
            review,
            finding_ids,
            regressions: self.regressions()?,
        })
    }

    /// Independent assessors only receive the sealed candidate and common evidence.
    pub fn input(&self, role: Role) -> Result<Value> {
        let payload = match role {
            Role::Intake => {
                ensure!(self.brief.is_none());
                json!({"note":self.note})
            }
            Role::Frontend => {
                ensure!(self.brief.as_ref().is_some_and(|b| b.outcome == "ready"
                    && b.profile == "buttons"
                    && !conflicting(b)));
                if self.rounds.is_empty() {
                    json!({"note":self.note,"brief":self.brief,"base":self.base})
                } else {
                    serde_json::to_value(self.repair_input(&self.candidate_subject()?)?)?
                }
            }
            Role::Automation | Role::Review => {
                let r = self.rounds.last().context("missing candidate")?;
                ensure!(
                    r.checks.is_some()
                        && r.review.is_none()
                        && (role == Role::Review) == r.automation.is_some()
                );
                let mut input = json!({"note":self.note,"brief":self.brief,"candidate":r.candidate.source,"checks":r.checks});
                let base = self.brief.as_ref().context("brief")?.examples.len();
                if r.plan.len() > base {
                    input["regressions"] = json!(&r.plan[base..]);
                }
                if let Some(parent) = self.rounds.iter().rev().nth(1) {
                    input["prior_blockers"] = json!(parent.blockers(role)?);
                }
                input
            }
        };
        Ok(payload)
    }
    pub fn input_digest(&self, role: Role) -> Result<String> {
        Ok(hash(serde_json::to_vec(&(
            &self.run,
            role,
            self.input(role)?,
        ))?))
    }

    /// No deserialization path from a diagnostic record. No mutations on validation errors.
    pub fn validate_output(&mut self, receipt: Receipt, bytes: &str) -> Result<()> {
        let role = receipt.role;
        ensure!(text(bytes, 8192) && receipt.input_digest == self.input_digest(role)?);
        if let Some(first) = self.receipts.first() {
            ensure!(first.model == receipt.model);
        }
        match role {
            Role::Intake => {
                let b = parse_output(bytes)?;
                validate_brief(&b)?;
                self.brief = Some(b);
            }
            Role::Frontend => {
                let candidate: CandidateV1 = parse_output(bytes)?;
                ensure!(
                    text(&candidate.source, 1024),
                    OutputProblem("candidate_source")
                );
                let mut plan = self.brief.as_ref().context("brief")?.examples.clone();
                if self.rounds.is_empty() {
                    ensure!(
                        candidate.addressed.is_empty(),
                        OutputProblem("candidate_addressed")
                    );
                } else {
                    let packet = self.repair_input(&self.candidate_subject()?)?;
                    ensure!(
                        candidate.addressed == packet.finding_ids,
                        OutputProblem("candidate_addressed")
                    );
                    plan.extend(packet.regressions);
                }
                self.rounds.push(Round {
                    plan,
                    candidate,
                    checks: None,
                    automation: None,
                    review: None,
                });
            }
            Role::Review | Role::Automation => {
                let a = parse_output(bytes)?;
                let current = self.rounds.last_mut().context("candidate")?;
                validate_assessment(
                    &a,
                    current.plan.len(),
                    current.checks.as_ref().context("checks")?,
                    &current.candidate.source,
                )?;
                if role == Role::Automation {
                    current.automation = Some(a)
                } else {
                    current.review = Some(a)
                }
            }
        }
        self.receipts.push(receipt);
        Ok(())
    }
}

use std::collections::{BTreeMap, BTreeSet};

pub enum Event<'a> {
    Reply(Receipt, &'a str),
    Checked(Checks),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NextEffect {
    Send(Role),
    Verify,
    Verified(Subject),
    Stop(&'static str),
}

impl Round {
    fn blockers(&self, role: Role) -> Result<BTreeMap<String, &FindingV1>> {
        let (label, a) = match role {
            Role::Review => ("review", &self.review),
            Role::Automation => ("qa", &self.automation),
            _ => anyhow::bail!("not an assessor"),
        };
        Ok(a.as_ref()
            .context("assessment")?
            .findings
            .iter()
            .enumerate()
            .filter(|(_, f)| f.severity == "blocker")
            .map(|(i, f)| (format!("{label}-{}", i + 1), f))
            .collect())
    }
    // Ignore changing wording, agent-assigned category strings and display IDs.
    fn failures(&self) -> Result<BTreeSet<String>> {
        let mut failures = BTreeSet::new();
        for id in &self.checks.as_ref().context("checks")?.failed {
            failures.insert(id.clone());
        }
        for role in [Role::Automation, Role::Review] {
            for f in self.blockers(role)?.values() {
                failures.insert(f.key());
            }
        }
        Ok(failures)
    }
}
impl FindingV1 {
    fn key(&self) -> String {
        hash(serde_json::to_vec(&(&self.criterion, &self.actions)).expect("serializable finding"))
    }
}

impl Artifacts {
    pub fn inspect_version(&self, revision: usize) -> Result<Value> {
        let i = revision.checked_sub(1).context("revision")?;
        let round = self.rounds.get(i).context("unknown revision")?;
        let parent = if i == 0 {
            self.base.as_deref()
        } else {
            Some(self.rounds[i - 1].candidate.source.as_str())
        };
        Ok(json!({"revision":revision,"source":round.candidate.source,
            "digest":hash(&round.candidate.source),"parent":parent.map(hash),
            "addressed":round.candidate.addressed,"checks":round.checks,
            "automation":round.automation,"review":round.review}))
    }
    pub fn versions(&self) -> impl Iterator<Item = &str> {
        self.rounds.iter().map(|r| r.candidate.source.as_str())
    }
    pub fn note(&self) -> &str {
        &self.note
    }
    pub fn brief(&self) -> Option<&BriefV1> {
        self.brief.as_ref()
    }
    pub fn checks_count(&self) -> usize {
        self.rounds.iter().filter(|r| r.checks.is_some()).count()
    }

    // An added sequence can only exercise existing interface and replay invariants.
    // A new product expectation requires a new creator decision.
    fn regressions(&self) -> Result<Vec<Example>> {
        let r = self.rounds.last().context("candidate")?;
        let frozen = &self.brief.as_ref().context("brief")?.examples;
        let mut plan = r.plan.clone();
        for role in [Role::Automation, Role::Review] {
            for f in r.blockers(role)?.values() {
                if let Some(id) = f.criterion.strip_prefix("AC") {
                    let case = &r.plan[id.parse::<usize>()? - 1];
                    ensure!(case.actions == f.actions, "new expectation");
                    if case.field != "invariant" {
                        ensure!(
                            f.expected == case.expected
                                || (case.comparison == "contains"
                                    && f.expected.contains(&case.expected)),
                            "conflicting expectation"
                        );
                    }
                } else if !plan.iter().any(|e| e.actions == f.actions) {
                    ensure!(
                        plan.len() < 3
                            && f.actions
                                .iter()
                                .all(|a| frozen.iter().any(|e| e.actions.contains(a))),
                        "unsupported regression"
                    );
                    plan.push(Example {
                        actions: f.actions.clone(),
                        field: "invariant".into(),
                        comparison: "equals".into(),
                        expected: "deterministic".into(),
                    });
                }
            }
        }
        Ok(plan.split_off(frozen.len()))
    }

    fn disposition(&self, role: Role) -> Result<bool> {
        let r = self.rounds.last().context("candidate")?;
        let a = if role == Role::Automation {
            &r.automation
        } else {
            &r.review
        }
        .as_ref()
        .context("assessment")?;
        let Some(parent) = self.rounds.iter().rev().nth(1) else {
            return Ok(a.resolved.is_empty());
        };
        let prior = parent.blockers(role)?;
        let current = r.blockers(role)?;
        let resolved = a.resolved.iter().collect::<BTreeSet<_>>();
        if resolved.len() != a.resolved.len() || a.resolved.iter().any(|id| !prior.contains_key(id))
        {
            return Ok(false);
        }
        for (id, f) in prior {
            let repeated = current.values().any(|g| g.key() == f.key());
            if resolved.contains(&id) == repeated {
                return Ok(false);
            }
            if resolved.contains(&id)
                && r.checks
                    .as_ref()
                    .context("checks")?
                    .failed
                    .contains(&f.criterion)
            {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn decision(&self) -> Result<NextEffect> {
        use NextEffect::*;
        let r = self.rounds.last().context("candidate")?;
        let review = r.review.as_ref().context("review")?;
        let qa = r.automation.as_ref().context("QA")?;
        if review.verdict == "blocked" || qa.verdict == "blocked" {
            return Ok(Stop("blocked"));
        }
        if !self.disposition(Role::Review)? || !self.disposition(Role::Automation)? {
            return Ok(Stop("unresolved"));
        }
        let failures = r.failures()?;
        if failures.is_empty() && qa.verdict == "pass" && review.verdict == "pass" {
            return Ok(Verified(self.candidate_subject()?));
        }
        if self.rounds.len() >= 4 {
            return Ok(Stop("repair_limit"));
        }
        if self.regressions().is_err() {
            return Ok(Stop("needs_decision"));
        }
        for earlier in self.rounds.iter().rev().skip(1) {
            if earlier.failures()?.is_subset(&failures) {
                return Ok(Stop("no_progress"));
            }
        }

        Ok(Send(Role::Frontend))
    }
}

/// Consume exactly one response or sealed check result. The caller owns I/O and authorization.
pub fn advance(mut state: Artifacts, event: Event<'_>) -> Result<(Artifacts, NextEffect)> {
    use NextEffect::*;
    let next = match event {
        Event::Checked(report) => {
            state.record_checks(report)?;
            Send(Role::Automation)
        }
        Event::Reply(receipt, bytes) => {
            let role = receipt.role;
            state.validate_output(receipt, bytes)?;
            match role {
                Role::Intake => {
                    let brief = state.brief().context("brief")?;
                    match brief.outcome.as_str() {
                        "question" => Stop("question"),
                        "unsupported" => Stop("unsupported"),
                        _ if brief.profile == "unknown" || conflicting(brief) => {
                            Stop("needs_decision")
                        }
                        _ if brief.profile != "buttons" => Stop("unsupported"),
                        _ => Send(Role::Frontend),
                    }
                }
                Role::Frontend => {
                    let source = state.versions().last().context("candidate")?;
                    if state.base.as_deref() == Some(source)
                        || state
                            .versions()
                            .take(state.rounds.len() - 1)
                            .any(|s| s == source)
                    {
                        Stop("repeated_source")
                    } else {
                        Verify
                    }
                }
                Role::Automation => Send(Role::Review),
                Role::Review => state.decision()?,
            }
        }
    };
    Ok((state, next))
}
