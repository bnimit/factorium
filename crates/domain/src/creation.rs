//! The rehearsal contract is deliberately disjoint from paid agent turns.
use crate::{catalog::hash, discovery::uuid};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrialV1 {
    pub trial: String,
    pub review_key: String,
    pub binding: String,
    pub provider: String,
    pub limit: i64,
    pub calls: i64,
}
impl TrialV1 {
    pub fn valid(&self, ceiling: i64) -> bool {
        uuid(&self.trial)
            && matches!(self.provider.as_str(), "anthropic" | "openai")
            && uuid(&self.binding)
            && self.binding != self.trial
            && (1..=ceiling).contains(&self.limit)
            && (1..=4).contains(&self.calls)
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum StateV1 {
    Waiting,
    Ready,
    Blocked,
    Cancelled,
    Held,
    Settled,
}

#[derive(Serialize)]
pub struct SubjectV1<'a> {
    pub trial: &'a TrialV1,
    pub policy: &'a str,
    pub generation: i64,
    pub product: &'a str,
    pub revision: i64,
    pub run: &'a str,
    pub operator: &'a str,
    pub reviewer: &'a str,
    pub prompt: &'a str,
    pub endpoint: &'a str,
    pub model: &'a str,
    pub tariff: &'a str,
    pub body: &'a str,
    pub maximum: i64,
}
impl SubjectV1<'_> {
    pub fn digest(&self) -> String {
        hash(serde_json::to_vec(&("creation.offline.v1", self)).expect("fixed subject"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_stale_authority() {
        let t = TrialV1 {
            trial: "trial".into(),
            review_key: "public".into(),
            binding: "unusable".into(),
            provider: "anthropic".into(),
            limit: 10,
            calls: 1,
        };
        let mut s = SubjectV1 {
            trial: &t,
            policy: "one",
            generation: 1,
            product: "a",
            revision: 1,
            run: "run",
            operator: "op",
            reviewer: "rev",
            prompt: "v",
            endpoint: "offline",
            model: "m",
            tariff: "rate",
            body: "digest",
            maximum: 2,
        };
        let before = s.digest();
        macro_rules! changed {
            ($field:ident,$v:expr) => {{
                let old = s.$field;
                s.$field = $v;
                assert_ne!(before, s.digest());
                s.$field = old;
            }};
        }
        changed!(policy, "two");
        changed!(prompt, "new");
        changed!(generation, 2);
        changed!(operator, "new");
        changed!(reviewer, "new");
        changed!(model, "new");
        changed!(tariff, "new");
        changed!(body, "new");
        changed!(endpoint, "new");
        changed!(maximum, 3);
        changed!(revision, 2);
        changed!(run, "new");
        assert_eq!(before, s.digest());
    }
}

/// Half-open Unicode scalar offsets into the unmodified note.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuoteV1 {
    pub start: usize,
    pub end: usize,
    pub text: String,
}
impl QuoteV1 {
    pub fn matches(&self, note: &str) -> bool {
        self.start < self.end
            && self.end <= note.chars().count()
            && !self.text.trim().is_empty()
            && note
                .chars()
                .skip(self.start)
                .take(self.end - self.start)
                .eq(self.text.chars())
    }
}
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IntentV1 {
    pub audience: String,
    pub job: String,
    pub outcome: String,
    pub devices: String,
    pub data: String,
    pub exclusions: String,
    pub uncertainties: String,
    pub quotes: Vec<QuoteV1>,
    pub platform: String,
    pub needs: crate::profiles::Needs,
}
impl IntentV1 {
    pub fn draft(note: &str) -> Self {
        Self {
            quotes: vec![QuoteV1 {
                start: 0,
                end: note.chars().count(),
                text: note.into(),
            }],
            ..Default::default()
        }
    }
    pub fn fields(&self) -> [&str; 8] {
        [
            &self.audience,
            &self.job,
            &self.outcome,
            &self.devices,
            &self.data,
            &self.platform,
            &self.exclusions,
            &self.uncertainties,
        ]
    }
    pub fn fit(&self) -> serde_json::Value {
        crate::profiles::fit(
            &serde_json::json!({"spec":{"platform":self.platform,"needs":self.needs},"source":{"excluded":self.exclusions}}),
        )
    }
}

/// The creator owns one testable slice. Additional features remain deferred.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScopeV1 {
    pub requirement: String,
    pub example: String,
    pub success: String,
    pub lifecycle: String,
    pub deferred: String,
    pub alternative: String,
    pub validation: String,
    pub risk: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReleaseV1 {
    pub schema: String,
    pub product: String,
    pub revision: i64,
    pub generation: i64,
    pub intent: IntentV1,
    pub scope: ScopeV1,
    pub profile: String,
    pub catalog: String,
    pub basis: String,
    pub evidence: Option<String>,
    pub advice: String,
}

impl ScopeV1 {
    pub fn consistent(&self, intent: &IntentV1) -> bool {
        // Exact contradictions are blockers. The owner reviews meaning and subtler conflicts.
        let norm = |s: &str| {
            s.split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase()
        };
        let required = norm(&self.requirement);
        let job = norm(&intent.job);
        let excluded = intent.exclusions.split(['\n', ',', ';']).map(norm);
        let conflicts = |v: &str| v == required || v == job;
        !excluded
            .into_iter()
            .any(|v| conflicts(&v) || v.strip_prefix("no ").is_some_and(conflicts))
            && !self
                .deferred
                .split(['\n', ',', ';'])
                .any(|s| norm(s) == required)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PatchV1 {
    pub task: String,
    pub input_tree: String,
    pub path: String,
    pub operation: String,
    pub base_hash: String,
    pub content: String,
    pub output_hash: String,
    pub criteria: Vec<String>,
}
impl PatchV1 {
    pub fn valid(
        &self,
        task: &crate::task_graph::WorkTask,
        tree: &str,
        base: Option<&str>,
    ) -> bool {
        self.criteria == ["AC1"]
            && self.valid_preimage(&task.role, &task.id, &task.write, &task.checks, tree, base)
    }

    pub fn valid_preimage(
        &self,
        owner: &str,
        id: &str,
        write: &[String],
        checks: &[String],
        tree: &str,
        base: Option<&str>,
    ) -> bool {
        let owned = crate::task_graph::OWNERS
            .iter()
            .any(|(role, paths)| *role == owner && paths.contains(&self.path.as_str()));
        owned
            && self.task == id
            && self.input_tree == tree
            && write.contains(&self.path)
            && self.operation == if base.is_some() { "replace" } else { "create" }
            && self.base_hash == base.map(str::to_owned).unwrap_or_else(|| hash([]))
            && self.output_hash != self.base_hash
            && self.output_hash == hash(self.content.as_bytes())
            && !checks.is_empty()
            && self.criteria == checks
            && !self.content.trim().is_empty()
            && self.content.len() <= 8192
            && !self.content.contains('\0')
    }
}

/// An immutable overlay on the signed module scope. Its digest binds the
/// assignment, route, prices, identities, prompt, recipe and call/spend caps
/// without translating the original seconds-based grant into a second policy.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrialScopeV2 {
    pub schema: String,
    pub kind: String,
    pub origin: String,
    pub module_scope: String,
    pub actors: std::collections::BTreeMap<String, String>,
    pub tenant: String,
    pub project: String,
    pub product: String,
    pub binding_generation: u64,
    pub revocation_epoch: u64,
    pub policy: String,
    pub images: TrialImages,
    pub host: String,
    pub restore_host: String,
    pub artifact: String,
    pub tools: Vec<String>,
    pub disclosure: Vec<String>,
    pub issued_ms: u64,
    pub expires_ms: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrialImages {
    pub builder: String,
    pub verifier: String,
}

impl TrialScopeV2 {
    pub fn matches_module(&self, pin: &str, origin: &str, issued_s: u64, expires_s: u64) -> bool {
        let label = |s: &str| {
            !s.is_empty()
                && s.len() <= 96
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
        };
        self.schema == "trial.scope.v2"
            && self.kind == "module"
            && self.origin == origin
            && self.module_scope == pin
            && label(&self.tenant)
            && label(&self.project)
            && uuid(&self.product)
            && self.binding_generation > 0
            && self.revocation_epoch > 0
            && self.host != self.restore_host
            && [&self.host, &self.restore_host, &self.policy, &self.artifact]
                .iter()
                .all(|s| {
                    s.len() == 64
                        && s.bytes()
                            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
                })
            && self.tools.is_empty()
            && self.disclosure == ["brief", "source", "change"]
            && issued_s.checked_mul(1000) == Some(self.issued_ms)
            && expires_s.checked_mul(1000) == Some(self.expires_ms)
            && self.expires_ms > self.issued_ms
            && self.expires_ms - self.issued_ms <= 86_400_000
    }
}
