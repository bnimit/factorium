//! Typed, offline-only subject construction. No transports or dispatch grants.
use anyhow::{Result, ensure};
#[cfg(any(debug_assertions, test))]
use base64::{Engine, engine::general_purpose::STANDARD};
use factorium_domain::{
    catalog::{hash, role},
    profiles::LOCAL_WEB,
};
#[cfg(any(debug_assertions, test))]
use ring::signature::{ED25519, UnparsedPublicKey};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const ROLES: [&str; 12] = [
    "intake",
    "market",
    "research",
    "feasibility",
    "product",
    "design",
    "lead",
    "frontend",
    "backend",
    "integration",
    "review",
    "docs",
];

#[cfg(any(debug_assertions, test))]
fn verify(bytes: &[u8]) -> Result<Value> {
    let key = STANDARD.decode("Se9CX6irG3om2GMrnnnWTw3grbmrkL5xgAKa1xA3kfo=")?;
    let sig = STANDARD.decode(
        "mS6sl5bagOSS+K474Q6Ew8wofgUJmNIaAW8FYEbmr13Z8G6WoLOv0P06leZNPqkqMecnN3IQ/MJXaPr6e6ZACw==",
    )?;
    UnparsedPublicKey::new(&ED25519, key).verify(bytes, &sig)?;
    let data: Value = serde_json::from_slice(bytes)?;
    ensure!(data["schema"] == "offline.product.v1");
    Ok(data)
}

pub fn responses() -> Result<Value> {
    #[cfg(debug_assertions)]
    return verify(include_bytes!("../../../../config/local-responses.json"));
    #[cfg(not(debug_assertions))]
    anyhow::bail!("offline product replies unavailable")
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProductTurnV1 {
    pub project: String,
    pub run: String,
    pub revision: i64,
    pub stage: String,
    pub actor: String,
    pub prompt: String,
    pub input: String,
    pub parent: String,
    pub until: u64,
    pub ordinal: u64,
}

impl ProductTurnV1 {
    pub fn consume(&self, kind: &str, variant: &str, at: u64) -> Result<(Value, Value)> {
        ensure!(
            self.until > at
                && self.until <= at.saturating_add(86400)
                && self.revision > 0
                && !self.run.is_empty()
                && !self.project.is_empty()
        );
        ensure!(
            [&self.prompt, &self.parent, &self.input]
                .iter()
                .all(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        );
        let expected = match self.actor.as_str() {
            "intake" => "interpretation",
            "market" | "research" | "product" => "scope",
            "feasibility" => "feasibility",
            "design" => "design",
            "lead" => "planning",
            _ => anyhow::bail!("role unavailable"),
        };
        ensure!(
            expected == self.stage
                && (self.ordinal == 1 || (self.actor == "design" && self.ordinal == 2))
        );
        ensure!(matches!(kind, "journal" | "expense"));
        let replies = responses()?;
        let key = match variant {
            "standard" => self.actor.as_str(),
            "alternate" if self.actor == "intake" && kind == "journal" => "alternate",
            _ => anyhow::bail!("unknown revision"),
        };
        let output = &replies[kind][key];
        ensure!(output.is_object() && hash(output.to_string()) != self.input);
        let subject = json!({"schema":"product.turn.v1","scope":self,"role_version":role(&self.actor)?["version"],
            "profile":LOCAL_WEB,"model":"offline-fixture","files":[],"maximum":0,"origin":"simulated",
            "catalog":hash(replies.to_string()),"scenario":kind,"variant":variant});
        let receipt = json!({"subject":subject,"body":hash(subject.to_string()),"output":hash(output.to_string())});
        Ok((output.clone(), receipt))
    }
}

/// No production consumer accepts the synthetic decision. The rehearsal tests
/// the complete dependency chain separately from the module gateway.
pub fn rehearsal_ready(approval: &Value, at: u64) -> bool {
    cfg!(debug_assertions)
        && approval["origin"] == "simulated"
        && approval["profile"] == LOCAL_WEB
        && approval["model"] == "offline-fixture"
        && approval["local_pair"] == true
        && approval["image_input"] == true
        && approval["image_tariff"].as_u64().is_some()
        && ROLES.iter().all(|role| {
            let proof = &approval["qualifications"][role];
            proof["role"] == *role
                && proof["model"] == approval["model"]
                && proof["passed"] == proof["total"]
                && proof["total"].as_u64().is_some_and(|n| n > 0)
                && proof["until"].as_u64().is_some_and(|v| v > at)
        })
        && ["formal_a", "scope_review", "runtime_review", "example_b"]
            .iter()
            .all(|k| {
                let proof = &approval[k];
                proof["pass"] == true
                    && proof["until"].as_u64().is_some_and(|v| v > at)
                    && proof["model"] == approval["model"]
                    && proof["profile"] == approval["profile"]
            })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trial_boundary() {
        let mut a = json!({"profile":LOCAL_WEB,"origin":"simulated","model":"offline-fixture","local_pair":true});
        a["image_input"] = json!(true);
        a["image_tariff"] = json!(0);
        for role in ROLES {
            a["qualifications"][role] =
                json!({"role":role,"model":"offline-fixture","passed":3,"total":3,"until":11});
        }
        for k in ["formal_a", "scope_review", "runtime_review", "example_b"] {
            assert!(!rehearsal_ready(&a, 10));
            a[k] = json!({"model":"offline-fixture","profile":LOCAL_WEB,"pass":true,"until":11});
        }
        assert_eq!(rehearsal_ready(&a, 10), cfg!(debug_assertions));
        assert!(!rehearsal_ready(&a, 11));
        for (stage, key, value) in [
            ("formal_a", "pass", json!(false)),
            ("scope_review", "model", json!("changed")),
            ("example_b", "profile", json!("browser-local-v1")),
        ] {
            let mut stale = a.clone();
            stale[stage][key] = value;
            assert!(!rehearsal_ready(&stale, 10));
        }
        for role in ROLES {
            for (k, v) in [
                ("model", json!("substitute")),
                ("until", json!(10)),
                ("passed", json!(2)),
            ] {
                let mut drift = a.clone();
                drift["qualifications"][role][k] = v;
                assert!(!rehearsal_ready(&drift, 10));
            }
        }
        a["origin"] = json!("live");
        assert!(!rehearsal_ready(&a, 10));
        assert!(verify(b"{}").is_err());
        if !cfg!(debug_assertions) {
            assert!(responses().is_err());
        }
    }
    #[cfg(debug_assertions)]
    #[test]
    fn product_turns() {
        let mut turn = ProductTurnV1 {
            project: "p".into(),
            run: "r".into(),
            revision: 1,
            stage: "interpretation".into(),
            actor: "intake".into(),
            prompt: hash("prompt"),
            input: hash("recent moods"),
            parent: hash("start"),
            until: 60,
            ordinal: 1,
        };
        let (first, receipt) = turn.consume("journal", "standard", 1).unwrap();
        let (other, next) = turn.consume("journal", "alternate", 1).unwrap();
        assert_ne!(first["question"], other["question"]);
        assert_ne!(receipt, next);
        turn.input = hash(first.to_string());
        assert!(turn.consume("journal", "standard", 1).is_err());
        turn.actor = "review".into();
        assert!(turn.consume("journal", "standard", 1).is_err());
    }
}
