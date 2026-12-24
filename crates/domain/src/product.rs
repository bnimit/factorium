//! Definition data only. Examples describe proposed checks, never executed tests.
use crate::discovery::text;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashSet;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReleasePlan {
    pub risk: String,
    pub measure: String,
    pub sequence: String,
    pub conflicts: String,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Basis {
    pub kind: String,
    pub value: String,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Requirement {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub basis: Option<Basis>,
    pub id: String,
    pub priority: String,
    pub confirmed: bool,
    pub depends: Vec<String>,
    pub action: String,
    pub benefit: String,
    pub success: String,
    pub failure: String,
    pub recovery: String,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<ReleasePlan>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record: Option<crate::changeset::Record>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs: Option<crate::profiles::Needs>,
    pub persona: String,
    pub journey: String,
    pub value: String,
    pub rules: String,
    pub entities: String,
    pub data: String,
    pub access: String,
    pub offline: String,
    pub accessibility: String,
    pub metric: String,
    pub unit: String,
    pub target: String,
    pub estimates: String,
    pub owner: String,
    pub platform: String,
    pub critical: String,
    pub resolution: String,
    pub items: Vec<Requirement>,
}

fn normal(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
impl Definition {
    pub fn valid(&self) -> bool {
        let mut seen = HashSet::new();
        self.record.as_ref().is_none_or(|r| {
            r.valid() && self.items.iter().filter(|i| i.priority == "first").count() == 1
        }) && !self.items.is_empty()
            && self.items.len() <= 12
            && self.items.iter().all(|r| {
                let mut deps = HashSet::new();
                r.basis
                    .as_ref()
                    .is_none_or(|b| matches!(b.kind.as_str(), "assumption" | "evidence"))
                    && text(&r.id, 32)
                    && r.id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
                    && matches!(r.priority.as_str(), "first" | "later" | "excluded")
                    && r.depends
                        .iter()
                        .all(|id| seen.contains(id) && deps.insert(id))
                    && (r.priority == "first" || r.depends.is_empty())
                    && seen.insert(&r.id)
            })
    }
    pub fn findings(&self, excluded: &str) -> (Vec<&'static str>, Vec<Value>) {
        let mut blockers = vec![];
        let mut checks = vec![];
        if !matches!(normal(&self.platform).as_str(), "web" | "browser") {
            blockers.push("Unsupported platform")
        }
        if !self.critical.trim().is_empty() {
            blockers.push("Resolve critical questions")
        }
        let absent = |s: &str| matches!(normal(s).as_str(), "" | "unknown" | "unsure" | "tbd");
        if [
            &self.persona,
            &self.journey,
            &self.value,
            &self.rules,
            &self.entities,
            &self.data,
            &self.access,
            &self.offline,
            &self.accessibility,
            &self.metric,
            &self.unit,
            &self.estimates,
            &self.owner,
        ]
        .iter()
        .any(|s| absent(s))
            || !self
                .target
                .parse::<f64>()
                .is_ok_and(|v| v.is_finite() && v > 0.)
        {
            blockers.push("Complete product details and a positive performance target")
        }
        if let Some(plan) = &self.plan {
            if !plan.conflicts.trim().is_empty() {
                blockers.push("Resolve conflicting goals")
            }
            if [&plan.risk, &plan.measure, &plan.sequence]
                .iter()
                .any(|v| absent(v))
            {
                blockers.push("Describe risks, success and release order")
            }
            if self
                .needs
                .as_ref()
                .is_none_or(|n| n.native || n.transcription || n.external || n.shared && n.offline)
            {
                blockers.push("Resolve unavailable or conflicting runtime needs")
            }
        }
        let mut included = HashSet::new();
        let mut actions = HashSet::new();
        for r in &self.items {
            if !r.confirmed || absent(&r.action) || absent(&r.benefit) {
                blockers.push("Confirm each action and benefit")
            }
            let action = normal(&r.action);
            if !actions.insert(action.clone())
                || r.priority != "excluded" && excluded.lines().any(|s| normal(s) == action)
            {
                blockers.push("Resolve duplicate or excluded behavior")
            }
            if self.plan.is_some() {
                if r.basis.as_ref().is_none_or(|b| absent(&b.value)) {
                    blockers.push("Link each story to evidence or an explicit assumption")
                }
                if r.priority != "first"
                    && [&r.success, &r.failure, &r.recovery]
                        .iter()
                        .any(|v| !v.is_empty())
                {
                    blockers.push("Move proposed checks to a first release story")
                }
                if r.priority == "first"
                    && [normal(&r.success), normal(&r.failure), normal(&r.recovery)]
                        .into_iter()
                        .collect::<HashSet<_>>()
                        .len()
                        != 3
                {
                    blockers.push("Distinguish success, failure and recovery")
                }
            }
            if r.priority != "first" {
                continue;
            }
            if !r.depends.iter().all(|id| included.contains(id)) {
                blockers.push("First release depends on deferred work")
            }
            included.insert(&r.id);
            for (kind, example) in [
                ("success", &r.success),
                ("failure", &r.failure),
                ("recovery", &r.recovery),
            ] {
                if absent(example) {
                    blockers.push("Complete observable examples");
                    continue;
                }
                checks.push(json!({"id":format!("{}/{kind}",r.id),"requirement":r.id,"kind":kind,"example":example,"state":"proposed"}));
            }
        }
        if included.is_empty() {
            blockers.push("Choose a first release action")
        }
        blockers.sort_unstable();
        blockers.dedup();
        (blockers, checks)
    }
}
