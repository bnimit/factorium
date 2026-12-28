//! The provider receives only options derived from the sealed candidate.
//! The host still checks field relationships and any legacy line references.
use super::{Artifacts, Role, Round, hash};
use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

// Bound enum size even for source containing thousands of short lines.
// Both function names remain available throughout the file.
const LINE_CHOICES: usize = 32;
const INVARIANTS: [&str; 2] = ["interface", "replay"];

pub(super) struct Choices {
    criteria: Vec<String>,
    pub(super) evidence: Vec<String>,
    locations: Vec<String>,
}

impl Choices {
    pub(super) fn preview() -> Self {
        Self::new(3, LINE_CHOICES, |_| true)
    }

    pub(super) fn for_round(round: &Round) -> Result<Self> {
        let checks = round.checks.as_ref().context("missing checks")?;
        Ok(Self::new(
            checks.observations.len(),
            round.candidate.source.lines().count(),
            |name| checks.failed.iter().any(|id| id == name),
        ))
    }

    fn new(count: usize, lines: usize, failed: impl Fn(&str) -> bool) -> Self {
        let mut criteria: Vec<_> = (1..=count).map(|i| format!("AC{i}")).collect();
        let mut evidence = criteria.clone();
        for id in INVARIANTS {
            criteria.push(id.into());
            if failed(id) {
                evidence.push(id.into());
            }
        }
        evidence.push("inferred".into());
        let mut locations = vec!["view".into(), "update".into()];
        locations.extend((1..=lines.min(LINE_CHOICES)).map(|n| format!("app.mjs:{n}")));
        Self {
            criteria,
            evidence,
            locations,
        }
    }

    pub(super) fn constrain(&self, schema: &mut Value) {
        let fields = &mut schema["properties"]["findings"]["items"]["properties"];
        fields["location"]["enum"] = json!(self.locations);
        fields["criterion"]["enum"] = json!(self.criteria);
        fields["evidence"]["enum"] = json!(self.evidence);
    }
}

impl Artifacts {
    pub fn response_schema(&self, role: Role) -> Result<Value> {
        let mut schema = super::workflow_schema(role);
        if matches!(role, Role::Automation | Role::Review) {
            Choices::for_round(self.rounds.last().context("candidate")?)?.constrain(&mut schema);
        }
        Ok(schema)
    }
}

// A location has to name a known function or a single existing source line.
// Never infer a function from arbitrary prose or drop a foreign filename.
pub(super) fn location(raw: &str, lines: usize) -> Option<String> {
    let value = raw.trim();
    match value {
        "view" | "view()" | "view(state)" | "view(s)" => return Some("view".into()),
        "update"
        | "update()"
        | "update(state, action)"
        | "update(state,action)"
        | "update(s, a)"
        | "update(s,a)" => return Some("update".into()),
        _ => {}
    }
    let digits = [
        "app.mjs:line ",
        "app.mjs:L",
        "app.mjs:",
        "app.mjs#L",
        "line ",
        "Line ",
    ]
    .iter()
    .find_map(|prefix| value.strip_prefix(prefix))?
    .trim();
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let line = digits.parse::<usize>().ok()?;
    (1..=lines)
        .contains(&line)
        .then(|| format!("app.mjs:{line}"))
}

// Use a separate, lenient projection because the original finding may
// itself be missing fields. Serde rejects duplicate obligation keys.
#[derive(Deserialize)]
struct Report {
    #[serde(default)]
    verdict: Value,
    #[serde(default)]
    findings: Vec<Finding>,
}

#[derive(Deserialize)]
struct Finding {
    #[serde(default)]
    severity: Value,
    #[serde(default)]
    criterion: Value,
    #[serde(default)]
    actions: Value,
    #[serde(default)]
    expected: Value,
}

// Only retain counts and fingerprints. A reworded recommendation or a
// changed location must not remove, reassign or collapse an existing blocker.
#[derive(Clone, Debug, Default)]
pub(super) struct Blockers(BTreeMap<String, usize>);

impl Blockers {
    pub(super) fn read(bytes: &str) -> Option<Self> {
        let report: Report = serde_json::from_str(bytes).ok()?;
        let mut counts = BTreeMap::new();
        for f in report.findings {
            if f.severity == "blocker" || report.verdict == "blocked" {
                let key = hash(
                    serde_json::to_vec(&(f.severity, f.criterion, f.actions, f.expected)).ok()?,
                );
                *counts.entry(key).or_default() += 1;
            }
        }
        Some(Self(counts))
    }
    pub(super) fn any(&self) -> bool {
        !self.0.is_empty()
    }
    pub(super) fn preserved(&self, bytes: &str) -> bool {
        !self.any()
            || Self::read(bytes).is_some_and(|next| {
                self.0
                    .iter()
                    .all(|(key, n)| next.0.get(key).is_some_and(|v| v >= n))
            })
    }
}
