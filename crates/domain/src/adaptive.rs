//! Pure local policy. Facts come from admission, never from the planner.
use crate::catalog::{CATALOG, hash};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap as Map, BTreeSet as Set};
const POLICY: &str = include_str!("../../../config/app-routes.json");
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Discovery,
    Proposal,
    Source,
    Verify,
    Change,
    Defect,
    Handoff,
    Observation,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Risk {
    Unknown,
    Local,
    Migration,
    Restricted,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    Client,
    Service,
    Both,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Facts {
    pub project: String,
    pub subject: String,
    pub outcome: Outcome,
    pub risk: Risk,
    pub change: Option<Change>,
    pub performance: bool,
    pub copy: bool,
    pub accepted: bool,
    pub consent: bool,
    pub prompts: Map<String, String>,
}
impl Facts {
    pub fn new(project: &str, subject: &str, outcome: Outcome) -> Self {
        Self {
            project: project.into(),
            subject: subject.into(),
            outcome,
            risk: Risk::Unknown,
            change: None,
            performance: false,
            copy: false,
            accepted: false,
            consent: false,
            prompts: Map::new(),
        }
    }
}
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Proposal {
    pub edges: Vec<(String, String)>,
}
impl Proposal {
    pub fn order(a: &str, b: &str) -> Self {
        Self {
            edges: vec![(a.into(), b.into())],
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteError {
    Admission,
    Registry,
    Dependency,
    Cycle,
    Authority,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Decision {
    pub selected: bool,
    pub reason: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Node {
    pub role: Option<String>,
    pub after: Set<String>,
    pub phase: u8,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Plan {
    pub digest: String,
    pub roles: Map<String, Decision>,
    pub nodes: Map<String, Node>,
}
impl Plan {
    pub fn agents(&self) -> impl Iterator<Item = &str> {
        self.nodes.values().filter_map(|n| n.role.as_deref())
    }
    fn add(&mut self, id: &str, phase: u8, after: &[&str], why: &str) -> Result<(), RouteError> {
        let role = if id.contains('.') {
            None
        } else {
            let d = self.roles.get_mut(id).ok_or(RouteError::Registry)?;
            d.selected = true;
            d.reason = why.into();
            Some(id.into())
        };
        let node = Node {
            role,
            phase,
            after: after.iter().map(|s| s.to_string()).collect(),
        };
        if self.nodes.insert(id.into(), node).is_some() {
            return Err(RouteError::Dependency);
        }
        Ok(())
    }
    pub fn validate(&self) -> Result<(), RouteError> {
        let mut seen = Set::new();
        for (id, n) in &self.nodes {
            if let Some(role) = &n.role
                && ((role != id && format!("{role}.review") != *id)
                    || !self.roles.get(role).is_some_and(|r| r.selected))
            {
                return Err(RouteError::Authority);
            }
            if matches!(id.as_str(), "frontend" | "backend") && !n.after.contains("gate.build") {
                return Err(RouteError::Authority);
            }
            if n.after
                .iter()
                .any(|p| self.nodes.get(p).is_none_or(|v| v.phase > n.phase))
            {
                return Err(RouteError::Dependency);
            }
        }
        while seen.len() < self.nodes.len() {
            let count = seen.len();
            for (id, n) in &self.nodes {
                if n.after.is_subset(&seen) {
                    seen.insert(id.clone());
                }
            }
            if seen.len() == count {
                return Err(RouteError::Cycle);
            }
        }
        Ok(())
    }
}
pub fn policy_version() -> String {
    crate::catalog::hash(POLICY)
}
pub fn compile(f: &Facts, proposal: Option<&Proposal>) -> Result<Plan, RouteError> {
    use Outcome::*;
    if !matches!(f.risk, Risk::Local | Risk::Migration)
        || f.project.trim().is_empty()
        || f.subject.trim().is_empty()
    {
        return Err(RouteError::Admission);
    }
    let policy: serde_json::Value =
        serde_json::from_str(POLICY).map_err(|_| RouteError::Registry)?;
    let ids: Vec<_> = policy
        .as_object()
        .unwrap()
        .values()
        .filter_map(|v| v.as_array())
        .flatten()
        .filter_map(|v| v.as_str())
        .collect();
    let mut p = Plan {
        digest: String::new(),
        roles: Map::new(),
        nodes: Map::new(),
    };
    for id in &ids {
        if crate::catalog::role(id).is_err() {
            return Err(RouteError::Registry);
        }
        let reason = match *id {
            "insights" => "Requires a separate consented observation",
            "security" => "No supported boundary change",
            "performance" => "No performance target",
            "marketing" => "No copy requested",
            "release" => "No migration or handoff",
            _ => "Outside this outcome or unchanged scope",
        };
        p.roles.insert(
            id.to_string(),
            Decision {
                selected: false,
                reason: reason.into(),
            },
        );
    }
    if p.roles.len() != 20
        || ids.len() != 20
        || CATALOG["agents"].as_array().unwrap().len() != 20
        || f.prompts.keys().any(|k| !p.roles.contains_key(k))
    {
        return Err(RouteError::Registry);
    }
    match f.outcome {
        Observation | Handoff => {
            if !f.accepted || (f.outcome == Observation && !f.consent) {
                return Err(RouteError::Admission);
            }
            if f.outcome == Observation {
                p.add("insights", 0, &[], "Consented observations")?
            } else {
                p.add("docs", 0, &[], "Accepted version guide")?;
                p.add("release", 1, &["docs"], "Local handoff")?;
                if f.copy {
                    p.add("marketing", 2, &["docs"], "Requested draft")?
                }
            }
        }
        _ => {
            let change = matches!(f.outcome, Change | Defect);
            p.add("intake", 0, &[], "Authorized note")?;
            let mut parent = "intake";
            if change {
                if !f.accepted || f.change.is_none() {
                    return Err(RouteError::Admission);
                }
                if f.outcome == Defect {
                    p.add("tool.reproduce", 1, &[parent], "")?;
                    parent = "tool.reproduce"
                }
            } else {
                for id in ["market", "research", "feasibility"] {
                    p.add(id, 1, &["intake"], "Independent discovery")?
                }
                p.add(
                    "product",
                    2,
                    &["market", "research", "feasibility"],
                    "Consolidate evidence and acceptance",
                )?;
                parent = "product";
            }
            let client = f.change != Some(self::Change::Service) || !change;
            let service = f.change != Some(self::Change::Client) || !change;
            if !service && f.risk == Risk::Migration {
                return Err(RouteError::Admission);
            }
            if f.outcome != Discovery && client {
                p.add("design", 3, &[parent], "Interaction changed")?;
                parent = "design"
            }
            if !matches!(f.outcome, Discovery | Proposal) {
                p.add("lead", 4, &[parent], "Architecture and ownership")?;
                p.add("qa", 5, &["lead"], "Independent test plan")?;
                let mut gates = vec!["qa"];
                if f.risk == Risk::Migration {
                    p.add("security", 5, &["lead"], "Migration boundary")?;
                    gates.push("security")
                }
                if f.performance {
                    p.add("performance", 5, &["lead"], "Measured latency target")?;
                    gates.push("performance")
                }
                p.add("gate.build", 6, &gates, "")?;
                let mut join = vec![];
                for (id, needed) in [("frontend", client), ("backend", service)] {
                    if needed {
                        p.add(id, 7, &["gate.build"], "Affected implementation")?;
                        join.push(id)
                    }
                }
                p.add("integration", 8, &join, "Reconcile contributions")?;
                p.add("tool.assemble", 9, &["integration"], "")?;
                if f.outcome != Source {
                    p.add("tool.checks", 10, &["tool.assemble"], "")?;
                    for id in ["automation", "review"] {
                        p.add(id, 11, &["tool.checks"], "Independent candidate assessment")?
                    }
                    let mut verdict = vec!["automation", "review"];
                    for (risk, id) in [
                        (f.risk == Risk::Migration, "security"),
                        (f.performance, "performance"),
                    ] {
                        if risk {
                            let key = format!("{id}.review");
                            p.add(&key, 11, &["tool.checks", id], "")?;
                            p.nodes.get_mut(&key).unwrap().role = Some(id.into());
                            verdict.push(if id == "security" {
                                "security.review"
                            } else {
                                "performance.review"
                            });
                        }
                    }
                    p.add("tool.verdict", 12, &verdict, "")?;
                    for id in ["uat", "docs"] {
                        p.add(id, 13, &["tool.verdict"], "Creator handoff")?
                    }
                    if f.copy {
                        p.add("marketing", 14, &["docs"], "Requested draft")?
                    }
                    if f.risk == Risk::Migration {
                        p.add("release", 14, &["docs"], "Restore rehearsal")?
                    }
                }
            }
        }
    }
    if let Some(s) = proposal {
        if s.edges.len() > 20 {
            return Err(RouteError::Dependency);
        }
        for (a, b) in &s.edges {
            let src = p.nodes.get(a).ok_or(RouteError::Dependency)?.clone();
            let dst = p.nodes.get_mut(b).ok_or(RouteError::Dependency)?;
            // Suggestions may only serialize independent peers within a phase.
            if src.phase != dst.phase
                || src.role.is_none()
                || dst.role.is_none()
                || src.phase == 11
                || !dst.after.insert(a.clone())
            {
                return Err(RouteError::Authority);
            }
        }
    }
    p.validate()?;
    p.digest = hash(serde_json::to_vec(&(POLICY, &*CATALOG, f, &p)).unwrap());
    Ok(p)
}
pub mod schedule;
