use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    Approve,
    Cancel,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Decision {
    pub tenant: String,
    pub actor: String,
    pub subject: String,
    pub choice: Choice,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Patch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    pub role: String,
    pub file: String,
    pub check: Option<String>,
}

impl Patch {
    pub fn verified_for(&self, role: &str) -> bool {
        // Independent fixture oracle. A producer's arbitrary nonempty report is insufficient.
        self.role == role
            && matches!(
                (role, self.file.as_str(), self.check.as_deref()),
                (
                    "backend",
                    "fixture/import.rs",
                    Some("retry persists one layer")
                ) | (
                    "frontend",
                    "fixture/retry.tsx",
                    Some("retry control restores keyboard focus")
                )
            )
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Receipt {
    pub id: String,
    pub subject: String,
}

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
pub struct Run {
    pub id: String,
    pub simulation: bool,
    pub project: String,
    pub issue: String,
    pub revision: u32,
    pub criterion: String,
    pub documentation_impact: String,
    pub rules: Vec<String>,
    pub budget_usd_micros: u64,
    pub phase: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gate: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub packet: Option<serde_json::Value>,
    pub subject: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub discovery: Vec<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reports: Vec<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failures: Vec<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification: Option<serde_json::Value>,
    pub patches: Vec<Patch>,
    pub receipt: Option<Receipt>,
    pub events: Vec<serde_json::Value>,
    pub(crate) decision: Option<Choice>,
}

impl Run {
    // A duplicate upstream defect must never invalidate a newer candidate.
    pub fn fail_candidate(&mut self, candidate: u64, trace: &str, observed: u32) {
        if self.failures.iter().any(|v| v["candidate"] == candidate) || self.phase == "blocked" {
            return;
        }
        self.subject = None;
        self.verification = None;
        self.manifest = None;
        self.patches.clear();
        self.decision = None;
        if self.failures.len() >= 2 {
            self.transition("blocked", "Repair limit reached · engineering_lead");
            return;
        }
        let subject = factorium_domain::catalog::hash(format!("{}:{candidate}:{trace}", self.id));
        self.failures.push(serde_json::json!({"candidate":candidate,"subject":subject,"criterion":"AC3","trace":trace,"owner":"backend","observed":observed,"expected":1,"verdict":"fail"}));
        self.record(
            "verification",
            "backend",
            "AC3 failure · invalidate previous checks and repair",
        );
    }

    pub fn record(&mut self, kind: &str, actor: &str, detail: &str) {
        self.events.push(serde_json::json!({
            "seq":self.events.len()+1,"kind":kind,"actor":actor,"detail":detail,
            "run":self.id,"simulation":true,"subject":self.subject,
        }));
    }
    pub fn transition(&mut self, phase: &str, detail: &str) {
        self.phase = phase.into();
        self.record(phase, "workflow", detail);
    }
    pub fn decide(&mut self, cmd: Decision) -> String {
        if cmd.tenant != "fixture_tenant"
            || !(cmd.actor == "fixture_maintainer"
                || (cmd.choice == Choice::Cancel
                    && matches!(
                        cmd.actor.as_str(),
                        "fixture_operator" | "fixture_admin" | "fixture_relay"
                    )))
            || self.subject.as_ref() != Some(&cmd.subject)
        {
            self.record("denied", "workflow", "identity or subject mismatch");
            return "denied".into();
        }
        if self.decision.as_ref() == Some(&cmd.choice) {
            return "duplicate".into();
        }
        if self.phase != "waiting" || self.decision.is_some() {
            self.record("denied", "workflow", "review closed");
            return "denied".into();
        }
        let phase = match cmd.choice {
            Choice::Approve => "recording",
            Choice::Cancel => "cancelled",
        };
        self.phase = phase.into();
        self.decision = Some(cmd.choice);
        self.record(phase, &cmd.actor, "fixture review decision");
        "accepted".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn evidence_from_a_different_check_cannot_pass_the_join() {
        let mut patch = Patch {
            source: None,
            role: "backend".into(),
            file: "fixture/import.rs".into(),
            check: Some("retry created two layers".into()),
        };
        assert!(!patch.verified_for("backend"));
        patch.check = Some("retry persists one layer".into());
        assert!(patch.verified_for("backend"));
        patch.file = "fixture/unrelated.rs".into();
        assert!(!patch.verified_for("backend"));
    }
    fn pending() -> (Run, Decision) {
        let run = Run {
            id: "test".into(),
            phase: "waiting".into(),
            subject: Some("candidate-a".into()),
            ..Default::default()
        };
        let command = Decision {
            tenant: "fixture_tenant".into(),
            actor: "fixture_maintainer".into(),
            subject: "candidate-a".into(),
            choice: Choice::Approve,
        };
        (run, command)
    }
    #[test]
    fn only_the_fixture_reviewer_can_approve_the_current_subject() {
        let (mut run, cmd) = pending();
        for bad in [
            Decision {
                tenant: "wrong".into(),
                ..cmd.clone()
            },
            Decision {
                actor: "fixture_operator".into(),
                ..cmd.clone()
            },
            Decision {
                subject: "candidate-b".into(),
                ..cmd.clone()
            },
        ] {
            assert_eq!(run.decide(bad), "denied");
            assert_eq!(run.phase, "waiting");
        }
        assert_eq!(run.decide(cmd), "accepted");
        assert_eq!(run.phase, "recording");
    }
    #[test]
    fn operator_can_only_cancel_and_keeps_attribution() {
        let (mut run, mut cmd) = pending();
        cmd.actor = "fixture_operator".into();
        cmd.choice = Choice::Cancel;
        assert_eq!(run.decide(cmd), "accepted");
        assert_eq!(run.events[0]["actor"], "fixture_operator");
    }
    #[test]
    fn duplicate_defects_do_not_reset_the_shared_repair_budget() {
        let (mut run, cmd) = pending();
        run.fail_candidate(4, "proof_17", 2);
        run.fail_candidate(4, "proof_17", 2);
        assert_eq!(run.failures.len(), 1);
        assert_eq!(run.decide(cmd), "denied");
        assert!(run.subject.is_none() && run.verification.is_none());
        run.fail_candidate(5, "proof_18", 2);
        run.fail_candidate(6, "proof_19", 2);
        assert_eq!(run.phase, "blocked");
        assert_eq!(run.failures.len(), 2);
    }
    #[test]
    fn repeat_and_conflicting_decisions_do_not_change_accepted_work() {
        let (mut run, cmd) = pending();
        assert_eq!(run.decide(cmd.clone()), "accepted");
        let count = run.events.len();
        assert_eq!(run.decide(cmd.clone()), "duplicate");
        assert_eq!(count, run.events.len());
        assert_eq!(
            run.decide(Decision {
                choice: Choice::Cancel,
                ..cmd
            }),
            "denied"
        );
        assert_eq!(run.phase, "recording");
    }
}
