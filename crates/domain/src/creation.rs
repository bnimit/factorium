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
