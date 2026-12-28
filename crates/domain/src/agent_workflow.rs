//! Volatile, version-bound handoffs for one local module. Only the host sets provenance.
mod assessment;
mod source;
mod validation;
use crate::{catalog::hash, discovery::text};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
pub use source::{MAX_CANDIDATE_REPLY, MAX_SOURCE};
pub use validation::CodeRejection;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Intake,
    Market,
    Research,
    Feasibility,
    Frontend,
    Automation,
    Review,
}
impl Role {
    pub fn id(self) -> &'static str {
        match self {
            Self::Intake => "intake",
            Self::Market => "market",
            Self::Research => "research",
            Self::Feasibility => "feasibility",
            Self::Frontend => "frontend",
            Self::Automation => "automation",
            Self::Review => "review",
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum Example {
    Buttons {
        #[serde(alias = "actions")]
        presses: Vec<String>,
        buttons: Vec<String>,
    },
    Text {
        #[serde(alias = "actions")]
        presses: Vec<String>,
        field: String,
        comparison: String,
        expected: String,
    },
}
impl Example {
    pub fn presses(&self) -> &[String] {
        match self {
            Self::Buttons { presses, .. } | Self::Text { presses, .. } => presses,
        }
    }

    fn agrees(&self, expected: &Expected) -> bool {
        match (self, expected) {
            (Self::Buttons { buttons, .. }, Expected::Buttons(actual)) => buttons == actual,
            (
                Self::Text {
                    field,
                    comparison,
                    expected,
                    ..
                },
                Expected::Text(actual),
            ) => {
                field == "invariant"
                    || expected == actual
                    || (comparison == "contains" && actual.contains(expected))
            }
            _ => false,
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(untagged)]
enum Expected {
    Text(String),
    Buttons(Vec<String>),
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
    expected: Expected,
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
    generated_bytes: usize,
    rejection: Option<CodeRejection>,
    checks: Option<Checks>,
    automation: Option<AssessmentV1>,
    review: Option<AssessmentV1>,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Insight {
    stage: Role,
    finding: String,
    recommendation: String,
    decision: String,
}
#[derive(Clone)]
pub struct Artifacts {
    run: String,
    note: String,
    base: Option<String>,
    source_limit: usize,
    brief: Option<BriefV1>,
    discovery: bool,
    insights: Vec<Insight>,
    normalized: bool,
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
        b.examples.iter().any(|other| {
            if a.presses() != other.presses() {
                return false;
            }
            match (a, other) {
                (Example::Buttons { buttons, .. }, Example::Buttons { buttons: right, .. }) => {
                    buttons != right
                }
                (
                    Example::Text {
                        field,
                        comparison,
                        expected,
                        ..
                    },
                    Example::Text {
                        field: f,
                        comparison: c,
                        expected: e,
                        ..
                    },
                ) if field == f && comparison == "equals" => {
                    if c == "equals" {
                        expected != e
                    } else {
                        !expected.contains(e)
                    }
                }
                _ => false,
            }
        })
    })
}

pub fn workflow_schema(role: Role) -> Value {
    fn object(properties: Value) -> Value {
        let required = properties
            .as_object()
            .expect("schema object")
            .keys()
            .collect::<Vec<_>>();
        json!({"type":"object","additionalProperties":false,"required":required,"properties":properties})
    }
    let s = json!({"type":"string"});
    let list = json!({"type":"array","items":s});
    let mut schema = match role {
        Role::Intake => object(json!({
            "profile":{"type":"string","enum":["buttons","native","audio","network","other","unknown"]},"outcome":{"type":"string","enum":["ready","question","unsupported"]},
            "intent":s,"assumptions":list,"exclusions":list,
            "examples":{"type":"array","items":{"anyOf":[
                object(json!({"presses":list,"buttons":list})),
                object(json!({"presses":list,"field":{"type":"string","enum":["title","body"]},"comparison":{"type":"string","enum":["equals","contains"]},"expected":s}))
            ]}}
        })),
        Role::Market | Role::Research | Role::Feasibility => object(json!({
            "stage":{"type":"string","enum":[role.id()]},"finding":s,"recommendation":s,
            "decision":{"type":"string","enum":if role==Role::Feasibility {vec!["continue","blocked"]}else{vec!["continue"]}}
        })),
        Role::Frontend => object(json!({"source":s,"addressed":list})),
        Role::Automation | Role::Review => object(json!({
            "verdict":{"type":"string","enum":["pass","revise","blocked"]},"resolved":list,
            "findings":{"type":"array","items":object(json!({
                "criterion":s,"severity":{"type":"string","enum":["blocker","suggestion"]},
                "category":s,"location":s,"actions":list,"expected":{"anyOf":[s,list]},"observed":s,"evidence":s,"fix":s,"test":s
            }))}
        })),
    };
    if matches!(role, Role::Automation | Role::Review) {
        assessment::Choices::preview().constrain(&mut schema);
    }
    schema
}

/// Construct guidance only from trusted field names, positions and constraints.
/// It can enter durable diagnostics and a paid correction prompt.
#[derive(Debug, Clone)]
pub struct OutputProblem {
    code: &'static str,
    guidance: String,
    final_attempt: bool,
    decision: Option<(&'static str, &'static str)>,
    blockers: assessment::Blockers,
}
impl OutputProblem {
    /// Only allowlisted presentation failures qualify for a second correction.
    pub fn category(&self) -> &'static str {
        match self.code {
            "workflow_json"
            | "workflow_shape"
            | "brief_intent"
            | "brief_assumptions"
            | "brief_exclusions"
            | "discovery_finding"
            | "discovery_recommendation"
            | "assessment_location"
            | "assessment_evidence"
            | "assessment_category"
            | "assessment_observed"
            | "assessment_fix"
            | "assessment_test" => "format",
            "candidate_size" => "source_size",
            _ => "contract",
        }
    }
    // Every assessor correction must preserve blocking decisions, even
    // when the original rejection was for a contract violation.
    fn protect_decision(&mut self, role: Role, bytes: &str) {
        let field = match role {
            Role::Intake if self.category() == "format" => "outcome",
            Role::Feasibility if self.category() == "format" => "decision",
            Role::Review | Role::Automation => "verdict",
            _ => return,
        };
        let Ok(v) = serde_json::from_str::<Value>(bytes) else {
            return;
        };
        if field == "verdict" && v.is_object() {
            if let Some(blockers) = assessment::Blockers::read(bytes) {
                self.blockers = blockers;
                if self.blockers.any() {
                    self.guidance.push_str(
                        " Keep all blockers, their criteria, actions and exact expectations.",
                    );
                }
            } else if v.get("findings").is_some_and(Value::is_array) {
                self.code = "ambiguous_assessment";
                self.guidance = "Cannot establish the original findings. Review this assessment before continuing.".into();
            }
        }
        let value = match (field, v[field].as_str()) {
            ("outcome", Some("unsupported")) => "unsupported",
            ("outcome", Some("question")) => "question",
            ("decision" | "verdict", Some("blocked")) => "blocked",
            ("verdict", Some("revise")) => "revise",
            _ => return,
        };
        self.decision = Some((field, value));
        self.guidance
            .push_str(&format!(" Keep {field} set to {value}."));
    }
    pub fn check_correction(&self, bytes: &str) -> Result<()> {
        ensure!(
            self.code != "ambiguous_assessment" && !self.decision_changed(bytes),
            issue(
                "decision_changed",
                "A correction changed a protected decision or blocker. Review the original issue before approving a new run."
            )
        );
        Ok(())
    }
    fn decision_changed(&self, bytes: &str) -> bool {
        !self.blockers.preserved(bytes)
            || self.decision.is_some_and(|(field, value)| {
                !serde_json::from_str::<Value>(bytes).is_ok_and(|v| v[field] == value)
            })
    }
    pub fn final_attempt(&self) -> bool {
        self.final_attempt
    }
    pub fn repeat_after(mut self, prior: &Self, role: Role) -> Option<Self> {
        let assessor = matches!(role, Role::Automation | Role::Review);
        if self.category() != "format"
            || prior.category() != "format"
            || (!assessor && self.code != prior.code)
            || prior.final_attempt
        {
            return None;
        }
        self.final_attempt = true;
        let hint = if assessor {
            " Final correction. Check every finding. Use view or update for location. Cite a matching evidence_ids entry or inferred. Preserve every blocker and verdict."
        } else if matches!(self.code, "workflow_shape" | "workflow_json") {
            " Final correction. Verify each required field and type. Return only a single complete JSON object."
        } else {
            " Final correction. Use short phrases well below the limits. Preserve every requirement, decision and test."
        };
        self.guidance.push_str(hint);
        Some(self)
    }
    pub fn code(&self) -> &'static str {
        self.code
    }
    pub fn guidance(&self) -> &str {
        &self.guidance
    }
}
fn issue(code: &'static str, guidance: impl Into<String>) -> OutputProblem {
    OutputProblem {
        code,
        guidance: guidance.into(),
        final_attempt: false,
        decision: None,
        blockers: assessment::Blockers::default(),
    }
}
impl std::fmt::Display for OutputProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code)
    }
}
impl std::error::Error for OutputProblem {}

// Visit only schema-defined keys. Never copy a submitted property name or parser message.
fn shape_error(schema: &Value, value: &Value, path: &str) -> Option<String> {
    if let Some(choices) = schema["anyOf"].as_array() {
        if choices
            .iter()
            .any(|choice| shape_error(choice, value, path).is_none())
        {
            return None;
        }
        // For an invalid example, point to the relevant shape without
        // reflecting any supplied labels or unrecognized field names.
        if choices.iter().all(|c| c["type"] == "object") {
            if value.get("buttons").is_none()
                && value.get("field").is_none()
                && value.get("expected").is_none()
                && value.get("comparison").is_none()
            {
                return Some(format!(
                    "Include presses and either buttons or field, comparison and expected in {path}."
                ));
            }
            let buttons = value.get("buttons").is_some();
            let choice = choices
                .iter()
                .find(|c| c["properties"].get("buttons").is_some() == buttons)?;
            return shape_error(choice, value, path);
        }
        return Some(format!("Use text or an array of button labels for {path}."));
    }
    let kind = schema["type"].as_str()?;
    match kind {
        "object" if value.is_object() => {
            let fields = schema["properties"].as_object()?;
            for (key, child) in fields {
                let field = format!("{path}.{key}");
                let Some(v) = value.get(key).or_else(|| {
                    if key == "presses" {
                        value.get("actions")
                    } else {
                        None
                    }
                }) else {
                    return Some(format!("Include required field {field}."));
                };
                if let Some(message) = shape_error(child, v, &field) {
                    return Some(message);
                }
            }
            (value.as_object()?.len() != fields.len())
                .then(|| format!("Remove extra fields from {path}."))
        }
        "array" if value.is_array() => value
            .as_array()?
            .iter()
            .enumerate()
            .find_map(|(i, v)| shape_error(&schema["items"], v, &format!("{path}[{i}]"))),
        "string" if value.is_string() => None,
        _ => Some(format!("Use type {kind} for {path}.")),
    }
}

fn parse_output<T: serde::de::DeserializeOwned>(role: Role, bytes: &str) -> Result<T> {
    let v: Value = serde_json::from_str(bytes).map_err(|_| {
        issue(
            "workflow_json",
            "Return a single valid JSON object without Markdown.",
        )
    })?;
    if let Some(message) = shape_error(&workflow_schema(role), &v, "reply") {
        return Err(issue("workflow_shape", message).into());
    }
    // Decode the original bytes so duplicate keys cannot be overwritten.
    serde_json::from_str(bytes).map_err(|_| {
        issue(
            "workflow_shape",
            "Include each required field exactly once.",
        )
        .into()
    })
}
fn check_text(value: &str, max: usize, code: &'static str, field: &str) -> Result<()> {
    ensure!(
        !value.trim().is_empty(),
        issue(code, format!("{field} cannot be blank."))
    );
    ensure!(
        value.len() <= max,
        issue(
            code,
            format!(
                "{field} is {} UTF-8 bytes. Limit {max}. Reduce by at least {} bytes.",
                value.len(),
                value.len() - max
            )
        )
    );
    ensure!(
        text(value, max),
        issue(
            code,
            format!("Remove sensitive or control text from {field}.")
        )
    );
    Ok(())
}
fn check_list(
    list: &[String],
    count: usize,
    max: usize,
    code: &'static str,
    field: &str,
) -> Result<()> {
    ensure!(
        list.len() <= count,
        issue(
            code,
            format!(
                "{field} has {} entries. Use at most {count}. Reduce by at least {} entries.",
                list.len(),
                list.len() - count
            )
        )
    );
    for (i, value) in list.iter().enumerate() {
        check_text(value, max, code, &format!("{field}[{i}]"))?;
    }
    Ok(())
}
fn check_buttons(buttons: &[String], path: &str, intake: bool) -> Result<()> {
    let code = if intake {
        "brief_labels"
    } else {
        "assessment_expected"
    };
    ensure!(
        !buttons.is_empty(),
        issue(
            if intake { "brief_buttons_empty" } else { code },
            format!("{path} is empty. List 1 to 8 visible buttons. Only presses may be empty.")
        )
    );
    check_list(buttons, 8, 64, code, path)?;
    for (i, label) in buttons.iter().enumerate() {
        if let Some(first) = buttons[..i].iter().position(|v| v == label) {
            let rule = if intake {
                "brief_buttons_duplicate"
            } else {
                code
            };
            let message = format!(
                "{path}[{i}] duplicates {path}[{first}]. List each button once. Repeated taps belong in presses."
            );
            return Err(issue(rule, message).into());
        }
    }
    Ok(())
}

// Descriptive fields only. Whitespace inside a value can be meaningful.
// Preserve the first occurrence and original order of distinct statements.
fn trim_prose(value: &mut String) -> bool {
    if value.trim().len() == value.len() {
        return false;
    }
    *value = value.trim().to_owned();
    true
}
fn normalize_list(entries: &mut Vec<String>) -> bool {
    let mut changed = false;
    let mut seen = BTreeSet::new();
    entries.retain_mut(|item| {
        changed |= trim_prose(item);
        let unique = seen.insert(item.clone());
        changed |= !unique;
        unique
    });
    changed
}
fn validate_brief(b: &mut BriefV1) -> Result<()> {
    check_text(&b.intent, 1024, "brief_intent", "intent")?;
    check_list(&b.assumptions, 8, 320, "brief_assumptions", "assumptions")?;
    check_list(&b.exclusions, 8, 320, "brief_exclusions", "exclusions")?;
    ensure!(
        matches!(
            b.profile.as_str(),
            "buttons" | "native" | "audio" | "network" | "other" | "unknown"
        ),
        issue(
            "brief_profile",
            "Set profile to buttons, native, audio, network, other or unknown."
        )
    );
    ensure!(
        matches!(b.outcome.as_str(), "ready" | "unsupported" | "question"),
        issue(
            "brief_outcome",
            "Use ready, unsupported or question for outcome."
        )
    );
    ensure!(
        match b.outcome.as_str() {
            "ready" => (1..=3).contains(&b.examples.len()),
            "question" | "unsupported" => b.examples.is_empty(),
            _ => false,
        },
        issue(
            "brief_examples",
            "Supply 1 to 3 examples for ready. Use [] for question or unsupported."
        )
    );
    for (i, case) in b.examples.iter_mut().enumerate() {
        check_list(
            case.presses(),
            32,
            64,
            "brief_actions",
            &format!("examples[{i}].presses"),
        )?;
        if let Example::Text {
            presses,
            field,
            comparison,
            expected,
        } = case
        {
            // Normalize protocol vocabulary only. Labels and expected text are exact.
            *field = field.trim().to_ascii_lowercase();
            *comparison = comparison.trim().to_ascii_lowercase();
            ensure!(
                matches!(comparison.as_str(), "equals" | "contains"),
                issue(
                    "brief_comparison",
                    format!("Use equals or contains for examples[{i}].comparison.")
                )
            );
            if field == "actions" {
                // Read the previous wire format once, before freezing the plan.
                ensure!(
                    comparison == "equals",
                    issue(
                        "brief_labels",
                        format!(
                            "Use presses and buttons for examples[{i}] with an exact list of visible buttons."
                        )
                    )
                );
                let buttons = serde_json::from_str::<Vec<String>>(expected).map_err(|_| {
                    issue(
                        "brief_labels",
                        format!("Use a buttons array of visible labels in examples[{i}]."),
                    )
                })?;
                *case = Example::Buttons {
                    presses: std::mem::take(presses),
                    buttons,
                };
            } else {
                ensure!(
                    matches!(field.as_str(), "body" | "title"),
                    issue(
                        "brief_field",
                        format!(
                            "Use title or body for examples[{i}].field, or supply a buttons array."
                        )
                    )
                );
                check_text(
                    expected,
                    256,
                    "brief_expected",
                    &format!("examples[{i}].expected"),
                )?;
            }
        }
        if let Example::Buttons { buttons, .. } = case {
            check_buttons(buttons, &format!("examples[{i}].buttons"), true)?;
        }
    }
    Ok(())
}

fn validate_assessment(
    a: &mut AssessmentV1,
    count: usize,
    checks: &Checks,
    source: &str,
) -> Result<bool> {
    let mut normalized = false;
    let lines = source.lines().count();
    ensure!(
        a.findings.len() <= 3,
        issue(
            "assessment_findings",
            format!(
                "Received {} findings. Limit 3. Reduce by at least {}.",
                a.findings.len(),
                a.findings.len() - 3
            )
        )
    );
    let blocker = a.findings.iter().any(|f| f.severity == "blocker");
    ensure!(
        match a.verdict.as_str() {
            "pass" => !blocker,
            "revise" => blocker,
            "blocked" => !a.findings.is_empty(),
            _ => false,
        },
        issue(
            "assessment_verdict",
            "Set verdict to pass without blockers, revise with blockers, or blocked with a finding."
        )
    );
    for (i, f) in a.findings.iter_mut().enumerate() {
        ensure!(
            check_id(&f.criterion, count),
            issue(
                "assessment_criterion",
                format!(
                    "Use AC1 through AC{count}, interface or replay for findings[{i}].criterion."
                )
            )
        );
        ensure!(
            matches!(f.severity.as_str(), "blocker" | "suggestion"),
            issue(
                "assessment_severity",
                format!("Use blocker or suggestion for findings[{i}].severity.")
            )
        );
        let location = assessment::location(&f.location, lines).ok_or_else(|| {
            issue(
                "assessment_location",
                format!("Set findings[{i}].location to view, update or a listed app.mjs line."),
            )
        })?;
        normalized |= location != f.location;
        f.location = location;
        check_list(
            &f.actions,
            32,
            64,
            "assessment_actions",
            &format!("findings[{i}].actions"),
        )?;
        let path = format!("findings[{i}].expected");
        match &f.expected {
            Expected::Text(value) => check_text(value, 256, "assessment_expected", &path)?,
            Expected::Buttons(labels) => check_buttons(labels, &path, false)?,
        }
        for (field, value, code, max) in [
            ("category", &f.category, "assessment_category", 96),
            ("observed", &f.observed, "assessment_observed", 512),
            ("fix", &f.fix, "assessment_fix", 768),
            ("test", &f.test, "assessment_test", 512),
        ] {
            check_text(value, max, code, &format!("findings[{i}].{field}"))?;
        }
        ensure!(
            f.evidence == "inferred"
                || (f.evidence == f.criterion
                    && (checks.failed.contains(&f.evidence) || criterion(&f.evidence, count))),
            issue(
                "assessment_evidence",
                format!(
                    "Set findings[{i}].evidence to its criterion if listed in evidence_ids, otherwise use inferred."
                )
            )
        );
    }
    Ok(normalized)
}

impl Artifacts {
    pub fn new(run: String, note: String, base: Option<String>) -> Result<Self> {
        Self::with_source_limit(run, note, base, MAX_SOURCE)
    }
    pub fn source_limit(&self) -> usize {
        self.source_limit
    }
    pub fn with_source_limit(
        run: String,
        note: String,
        base: Option<String>,
        source_limit: usize,
    ) -> Result<Self> {
        ensure!((1024..=MAX_SOURCE).contains(&source_limit));
        ensure!(
            text(&run, 128)
                && text(&note, 1500)
                && base.as_ref().is_none_or(|s| text(s, source_limit))
        );
        Ok(Self {
            run,
            note,
            base,
            source_limit,
            brief: None,
            discovery: false,
            insights: vec![],
            normalized: false,
            rounds: vec![],
            receipts: vec![],
        })
    }
    pub fn with_discovery(mut self) -> Result<Self> {
        ensure!(self.receipts.is_empty());
        self.discovery = true;
        Ok(self)
    }
    pub fn discovery(&self) -> bool {
        self.discovery
    }
    pub fn normalized(&self) -> bool {
        self.normalized
    }
    pub fn insights(&self) -> &[Insight] {
        &self.insights
    }
    fn next_discovery(&self) -> Option<Role> {
        self.discovery
            .then(|| {
                [Role::Market, Role::Research, Role::Feasibility]
                    .get(self.insights.len())
                    .copied()
            })
            .flatten()
    }
    pub fn receipts(&self) -> &[Receipt] {
        &self.receipts
    }
    pub fn check_plan(&self) -> Result<(&str, &[Example])> {
        let round = self.rounds.last().context("missing candidate")?;
        ensure!(round.checks.is_none() && round.rejection.is_none());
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

    // A static rejection has no replay or assessment. Preserve the exact test plan
    // and any earlier findings the rejected revision was already meant to address.
    fn validation_ids(round: &Round) -> Vec<String> {
        let mut ids = round.candidate.addressed.clone();
        if !ids.iter().any(|id| id == "validation") {
            ids.push("validation".into());
        }
        ids
    }
    fn occurrences(&self, issue: CodeRejection) -> usize {
        self.rounds
            .iter()
            .filter_map(|r| r.rejection)
            .filter(|earlier| earlier.rule == issue.rule)
            .count()
    }
    pub fn repair_strategy(&self) -> Option<&'static str> {
        let issue = self.rounds.last()?.rejection?;
        Some(issue.strategy(self.occurrences(issue)))
    }
    fn previous_assessment(&self) -> Option<&Round> {
        self.rounds
            .iter()
            .rev()
            .skip(1)
            .find(|r| r.rejection.is_none())
    }
    /// Independent assessors only receive the sealed candidate and common evidence.
    pub fn input(&self, role: Role) -> Result<Value> {
        let mut payload = match role {
            Role::Intake => {
                ensure!(self.brief.is_none());
                json!({"note":self.note})
            }
            Role::Market | Role::Research | Role::Feasibility => {
                ensure!(
                    self.next_discovery() == Some(role)
                        && self.brief.as_ref().is_some_and(|b| b.outcome == "ready"
                            && b.profile == "buttons"
                            && !conflicting(b))
                );
                json!({"note":self.note,"brief":self.brief,"hypotheses":self.insights})
            }
            Role::Frontend => {
                ensure!(
                    self.next_discovery().is_none()
                        && self.insights.iter().all(|i| i.decision == "continue")
                );
                ensure!(self.brief.as_ref().is_some_and(|b| b.outcome == "ready"
                    && b.profile == "buttons"
                    && !conflicting(b)));
                if self.rounds.is_empty() {
                    json!({"note":self.note,"brief":self.brief,"base":self.base})
                } else if let Some(r) = self.rounds.last().filter(|r| r.rejection.is_some()) {
                    ensure!(self.rounds.len() < 4);
                    let base = self.brief.as_ref().context("brief")?.examples.len();
                    json!({"parent":self.candidate_subject()?,"source":r.candidate.source,
                        "note":self.note,"brief":self.brief,
                        "validation":r.rejection.map(|issue| issue.repair(&r.candidate.source, self.occurrences(issue))),
                        "finding_ids":Self::validation_ids(r),"regressions":&r.plan[base..]})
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
                let choices = assessment::Choices::for_round(r)?;
                let mut input = json!({"note":self.note,"brief":self.brief,"candidate":r.candidate.source,
                    "checks":r.checks,"evidence_ids":choices.evidence});
                let base = self.brief.as_ref().context("brief")?.examples.len();
                if r.plan.len() > base {
                    input["regressions"] = json!(&r.plan[base..]);
                }
                if let Some(parent) = self.previous_assessment() {
                    input["prior_blockers"] = json!(parent.blockers(role)?);
                }
                input
            }
        };
        if role == Role::Frontend && self.discovery {
            payload["discovery"] = json!(self.insights);
        }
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
        let max_reply = if role == Role::Frontend {
            MAX_CANDIDATE_REPLY
        } else {
            8192
        };
        ensure!(text(bytes, max_reply) && receipt.input_digest == self.input_digest(role)?);
        if let Some(first) = self.receipts.first() {
            ensure!(first.model == receipt.model);
        }
        let mut normalized = false;
        match role {
            Role::Intake => {
                let mut b: BriefV1 = parse_output(role, bytes)?;
                normalized |= trim_prose(&mut b.intent);
                normalized |= normalize_list(&mut b.assumptions);
                normalized |= normalize_list(&mut b.exclusions);
                validate_brief(&mut b)?;
                self.brief = Some(b);
            }
            Role::Market | Role::Research | Role::Feasibility => {
                let mut insight: Insight = parse_output(role, bytes)?;
                normalized |= trim_prose(&mut insight.finding);
                normalized |= trim_prose(&mut insight.recommendation);
                ensure!(
                    insight.stage == role
                        && (insight.decision == "continue"
                            || (role == Role::Feasibility && insight.decision == "blocked")),
                    issue(
                        "discovery_decision",
                        "Use the assigned stage and a permitted decision."
                    )
                );
                check_text(&insight.finding, 1024, "discovery_finding", "finding")?;
                check_text(
                    &insight.recommendation,
                    768,
                    "discovery_recommendation",
                    "recommendation",
                )?;
                self.insights.push(insight);
            }
            Role::Frontend => {
                let mut candidate: CandidateV1 = parse_output(role, bytes)?;
                check_text(
                    &candidate.source,
                    MAX_CANDIDATE_REPLY,
                    "candidate_source",
                    "source",
                )?;
                let generated_bytes = candidate.source.len();
                let mut plan = self.brief.as_ref().context("brief")?.examples.clone();
                let expected = if let Some(previous) = self.rounds.last() {
                    if previous.rejection.is_some() {
                        plan = previous.plan.clone();
                        Self::validation_ids(previous)
                    } else {
                        let packet = self.repair_input(&self.candidate_subject()?)?;
                        plan.extend(packet.regressions);
                        packet.finding_ids
                    }
                } else {
                    vec![]
                };
                ensure!(
                    candidate.addressed == expected,
                    issue(
                        "candidate_addressed",
                        "Set addressed to [] on first build or copy finding_ids in order for repair."
                    )
                );
                source::fit(&mut candidate.source, self.source_limit)?;
                self.rounds.push(Round {
                    plan,
                    generated_bytes,
                    candidate,
                    rejection: None,
                    checks: None,
                    automation: None,
                    review: None,
                });
            }
            Role::Review | Role::Automation => {
                let mut a: AssessmentV1 = parse_output(role, bytes)?;
                for finding in &mut a.findings {
                    normalized |= trim_prose(&mut finding.category);
                    normalized |= trim_prose(&mut finding.fix);
                    normalized |= trim_prose(&mut finding.test);
                }
                let current = self.rounds.last_mut().context("candidate")?;
                normalized |= validate_assessment(
                    &mut a,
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
        self.normalized = normalized;
        self.receipts.push(receipt);
        Ok(())
    }
}

use std::collections::{BTreeMap, BTreeSet};

pub enum Event<'a> {
    Reply(Receipt, &'a str),
    Checked(Checks),
    Rejected(Subject, CodeRejection),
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
            "source_limit": self.source_limit,"source_bytes":round.candidate.source.len(),"generated_bytes":round.generated_bytes,
            "digest":hash(&round.candidate.source),"parent":parent.map(hash),
            "addressed":round.candidate.addressed,"checks":round.checks,"plan":round.plan,
            "validation":round.rejection.map(CodeRejection::detail),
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
                    ensure!(case.presses() == f.actions, "new expectation");
                    ensure!(case.agrees(&f.expected), "conflicting expectation");
                } else if !plan.iter().any(|e| e.presses() == f.actions) {
                    ensure!(
                        plan.len() < 3
                            && f.actions
                                .iter()
                                .all(|a| frozen.iter().any(|e| e.presses().contains(a))),
                        "unsupported regression"
                    );
                    plan.push(Example::Text {
                        presses: f.actions.clone(),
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
        let Some(parent) = self.previous_assessment() else {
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
        for earlier in self
            .rounds
            .iter()
            .rev()
            .skip(1)
            .filter(|r| r.rejection.is_none())
        {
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
        Event::Rejected(subject, issue) => {
            ensure!(subject == state.candidate_subject()?);
            ensure!(issue.fits(state.check_plan()?.0));
            state.rounds.last_mut().context("candidate")?.rejection = Some(issue);
            if state.rounds.len() >= 4 {
                Stop("repair_limit")
            } else {
                Send(Role::Frontend)
            }
        }
        Event::Checked(report) => {
            state.record_checks(report)?;
            Send(Role::Automation)
        }
        Event::Reply(receipt, bytes) => {
            let role = receipt.role;
            if let Err(mut error) = state.validate_output(receipt, bytes) {
                if let Some(issue) = error.downcast_mut::<OutputProblem>() {
                    issue.protect_decision(role, bytes);
                }
                return Err(error);
            }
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
                        _ => Send(state.next_discovery().unwrap_or(Role::Frontend)),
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
                Role::Market | Role::Research | Role::Feasibility => {
                    if state
                        .insights
                        .last()
                        .is_some_and(|i| i.decision == "blocked")
                    {
                        Stop("infeasible")
                    } else {
                        Send(state.next_discovery().unwrap_or(Role::Frontend))
                    }
                }
                Role::Automation => Send(Role::Review),
                Role::Review => state.decision()?,
            }
        }
    };
    Ok((state, next))
}
