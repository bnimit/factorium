//! Host validation for the separate local source workspace.
use crate::{
    catalog::{CATALOG, hash},
    discovery::text,
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const PROFILE: &str = "workspace-web-v1";
pub const PLANNERS: [&str; 9] = [
    "intake",
    "market",
    "research",
    "feasibility",
    "product",
    "design",
    "lead",
    "qa",
    "review",
];
pub const BUILDERS: [&str; 7] = [
    "frontend",
    "backend",
    "integration",
    "automation",
    "review",
    "uat",
    "docs",
];

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Task {
    pub id: String,
    pub owns: Vec<String>,
    pub after: Vec<String>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Check {
    pub id: String,
    pub steps: Vec<Vec<String>>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub note: String,
    pub title: String,
    pub scope: String,
    pub design: String,
    pub screens: Vec<String>,
    pub contract: String,
    pub data: String,
    pub reason: String,
    pub tasks: Vec<Task>,
    pub checks: Vec<Check>,
    pub questions: Vec<String>,
    pub review: String,
}
impl Plan {
    pub fn digest(&self) -> Result<String> {
        Ok(hash(serde_json::to_vec(&(PROFILE, self))?))
    }
    pub fn compile(&self) -> Result<BTreeMap<String, bool>> {
        ensure!(
            self.review == "pass" && self.questions.is_empty(),
            "Resolve outstanding decisions and independent review"
        );
        ensure!(
            text(&self.note, 1200)
                && text(&self.title, 80)
                && [
                    &self.scope,
                    &self.design,
                    &self.contract,
                    &self.data,
                    &self.reason
                ]
                .iter()
                .all(|s| text(s, 900))
        );
        ensure!((1..=6).contains(&self.screens.len()) && self.screens.iter().all(|s| text(s, 80)));
        ensure!(self.tasks.len() == 2 && (2..=8).contains(&self.checks.len()));
        let mut owned = BTreeSet::new();
        let mut roles = BTreeSet::new();
        for task in &self.tasks {
            ensure!(matches!(task.id.as_str(), "frontend" | "backend") && !task.owns.is_empty());
            ensure!(task.after.len() <= 1 && task.after.iter().all(|dep| roles.contains(dep)));
            ensure!(roles.insert(task.id.clone()));
            for id in &task.owns {
                ensure!(owned.insert(id));
            }
        }
        let mut negative = false;
        for check in &self.checks {
            ensure!(
                text(&check.id, 48)
                    && owned.remove(&check.id)
                    && (1..=20).contains(&check.steps.len()),
                "Unbound criterion"
            );
            let mut observable = false;
            for step in &check.steps {
                ensure!(step.iter().all(|s| text(s, 512)));
                match step.first().map(String::as_str) {
                    Some("click" | "see" | "conflict") if step.len() == 2 => {}
                    Some("fill" | "race") if step.len() == 3 => {}
                    Some("reload") if step.len() == 1 => {}
                    _ => anyhow::bail!("Invalid acceptance action"),
                }
                if matches!(step[0].as_str(), "conflict" | "race") {
                    negative = true;
                    for value in &step[1..] {
                        ensure!(serde_json::from_str::<serde_json::Value>(value)?.is_object());
                    }
                }
                observable |= matches!(step[0].as_str(), "conflict" | "race" | "see");
            }
            ensure!(observable);
        }
        ensure!(
            owned.is_empty() && negative,
            "Require a negative scenario and independent checks for all criteria"
        );
        Ok(CATALOG["agents"]
            .as_array()
            .unwrap()
            .iter()
            .map(|agent| {
                let id = agent["id"].as_str().unwrap();
                (
                    id.to_owned(),
                    PLANNERS.contains(&id) || BUILDERS.contains(&id),
                )
            })
            .collect())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn workspace_plans_differ() {
        let mut a: Plan =
            serde_json::from_str(include_str!("../../../fixtures/workspace-tests/menu.json"))
                .unwrap();
        let b: Plan = serde_json::from_str(include_str!(
            "../../../fixtures/workspace-tests/lending.json"
        ))
        .unwrap();
        assert_eq!(a.compile().unwrap(), b.compile().unwrap());
        assert_ne!(a.digest().unwrap(), b.digest().unwrap());
        a.checks[1].steps.pop();
        assert!(a.compile().is_err());
    }
}
