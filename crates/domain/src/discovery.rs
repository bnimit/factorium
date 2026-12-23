//! Discovery input is private. Only an explicitly selected projection may leave the host.
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    pub note: String,
    pub goal: String,
    pub features: Vec<String>,
    pub excluded: Vec<String>,
    pub answers: Vec<Answer>,
    pub evidence: Vec<Evidence>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answer {
    pub question: String,
    pub answer: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Evidence {
    pub source: String,
    pub observation: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Candidate {
    pub understanding: String,
    pub question: String,
}

pub fn text(s: &str, limit: usize) -> bool {
    !s.split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_')
        .any(|word| word.starts_with("sk-"))
        && !s.trim().is_empty()
        && s.len() <= limit
        && !s
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
        && ![
            "-----BEGIN",
            "github_pat_",
            "ghp_",
            "sk-ant-",
            "sk-proj-",
            "AKIA",
            "Bearer ",
        ]
        .iter()
        .any(|k| s.contains(k))
}
pub fn uuid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                c == b'-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
}
impl Draft {
    pub fn valid(&self) -> bool {
        let mut seen = HashSet::new();
        text(&self.note, 4096)
            && (self.goal.is_empty() || text(&self.goal, 500))
            && self.features.len() + self.excluded.len() <= 32
            && self
                .features
                .iter()
                .chain(&self.excluded)
                .all(|s| text(s, 200) && seen.insert(s.trim().to_lowercase()))
            && self.answers.len() <= 12
            && self
                .answers
                .iter()
                .all(|a| text(&a.question, 200) && text(&a.answer, 500))
            && self.evidence.len() <= 12
            && self
                .evidence
                .iter()
                .all(|e| text(&e.source, 200) && text(&e.observation, 500))
    }
}

#[test]
fn reject_unknown_fields_empty_notes_and_conflicting_scope() {
    let rows: Vec<serde_json::Value> =
        serde_json::from_str(include_str!("../../../fixtures/discovery-contract.json")).unwrap();
    for row in rows {
        assert_eq!(
            serde_json::from_value::<Draft>(row["draft"].clone()).is_ok_and(|d| d.valid()),
            row["valid"]
        );
    }
}
