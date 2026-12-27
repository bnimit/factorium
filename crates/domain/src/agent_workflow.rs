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

fn validate_brief(b: &BriefV1) -> Result<()> {
    ensure!(
        text(&b.intent, 512) && bounded(&b.assumptions, 4, 160) && bounded(&b.exclusions, 4, 160)
    );
    ensure!(match b.outcome.as_str() {
        "ready" => (1..=3).contains(&b.examples.len()),
        "question" | "unsupported" => b.examples.is_empty(),
        _ => false,
    });
    for case in &b.examples {
        ensure!(bounded(&case.actions, 32, 64) && text(&case.expected, 256));
        ensure!(matches!(case.comparison.as_str(), "equals" | "contains"));
        if case.field == "actions" {
            let labels: Vec<String> = serde_json::from_str(&case.expected)?;
            ensure!(
                case.comparison == "equals"
                    && !labels.is_empty()
                    && bounded(&labels, 8, 64)
                    && labels
                        .iter()
                        .collect::<std::collections::HashSet<_>>()
                        .len()
                        == labels.len()
            );
        } else {
            ensure!(matches!(case.field.as_str(), "body" | "title"))
        }
    }
    Ok(())
}

fn validate_assessment(a: &AssessmentV1, b: &BriefV1, checks: &Checks, source: &str) -> Result<()> {
    ensure!(a.findings.len() <= 3);
    let blocker = a.findings.iter().any(|f| f.severity == "blocker");
    ensure!(match a.verdict.as_str() {
        "pass" => !blocker,
        "revise" => blocker,
        "blocked" => !a.findings.is_empty(),
        _ => false,
    });
    for f in &a.findings {
        ensure!(
            check_id(&f.criterion, b.examples.len())
                && matches!(f.severity.as_str(), "blocker" | "suggestion")
        );
        ensure!(
            matches!(f.location.as_str(), "view" | "update")
                || f.location
                    .strip_prefix("app.mjs:")
                    .and_then(|s| s.parse::<usize>().ok())
                    .is_some_and(|n| (1..=source.lines().count()).contains(&n))
        );
        ensure!(text(&f.category, 48) && bounded(&f.actions, 32, 80));
        ensure!(
            [&f.expected, &f.observed, &f.fix, &f.test]
                .iter()
                .all(|s| text(s, 256))
        );
        ensure!(
            f.evidence == "inferred"
                || (f.evidence == f.criterion
                    && (checks.failed.contains(&f.evidence)
                        || criterion(&f.evidence, b.examples.len())))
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
        Ok((
            &round.candidate.source,
            &self.brief.as_ref().context("brief")?.examples,
        ))
    }
    pub fn candidate_subject(&self) -> Result<Subject> {
        let current = self.rounds.last().context("missing candidate")?;
        Ok(Subject {
            run: self.run.clone(),
            revision: self.rounds.len(),
            source_digest: hash(&current.candidate.source),
            plan_digest: hash(serde_json::to_vec(&self.brief)?),
        })
    }
    pub fn record_checks(&mut self, checks: Checks) -> Result<()> {
        ensure!(checks.subject == self.candidate_subject()?);
        let n = self.brief.as_ref().context("brief")?.examples.len();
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
                ensure!(self.brief.as_ref().is_some_and(|b| b.outcome == "ready"));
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
                json!({"note":self.note,"brief":self.brief,"candidate":r.candidate.source,"checks":r.checks})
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
                let b = serde_json::from_str(bytes)?;
                validate_brief(&b)?;
                self.brief = Some(b);
            }
            Role::Frontend => {
                let candidate: CandidateV1 = serde_json::from_str(bytes)?;
                ensure!(text(&candidate.source, 1024));
                let expected = if self.rounds.is_empty() {
                    vec![]
                } else {
                    self.repair_input(&self.candidate_subject()?)?.finding_ids
                };
                ensure!(candidate.addressed == expected);
                self.rounds.push(Round {
                    candidate,
                    checks: None,
                    automation: None,
                    review: None,
                });
            }
            Role::Review | Role::Automation => {
                let a = serde_json::from_str(bytes)?;
                let current = self.rounds.last_mut().context("candidate")?;
                validate_assessment(
                    &a,
                    self.brief.as_ref().context("brief")?,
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
