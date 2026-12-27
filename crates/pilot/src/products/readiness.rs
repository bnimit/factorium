//! Signed read-only evidence inspection. Never opens a database or a credential.
use super::*;
use factorium_domain::creation::TrialScopeV2;
use std::time::{SystemTime, UNIX_EPOCH};

const CHECKS: [(&str, &str); 7] = [
    ("isolation", "isolation"),
    ("retention", "isolation"),
    ("stop_drill", "operator"),
    ("cleanup", "builder"),
    ("verification", "verifier"),
    ("restore", "reproducer"),
    ("authority", "custodian"),
];
const ORIGIN: &str = if cfg!(debug_assertions) {
    "fixture"
} else {
    "live"
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Check {
    schema: String,
    scope: String,
    check: String,
    passed: bool,
    issued_ms: u64,
    expires_ms: u64,
    proof: String,
}

fn signed(gate: &Gate, name: &str, role: &str) -> Result<Value> {
    let mut bytes = Vec::new();
    fs::File::open(gate.root.join(format!("{name}.json")))?
        .take(32769)
        .read_to_end(&mut bytes)?;
    let s: Signed = serde_json::from_value(parse(&bytes)?)?;
    gate.check(role, &s, &s.payload)?;
    Ok(s.payload)
}

fn overlay(gate: &Gate) -> Result<(TrialScopeV2, String)> {
    let value = signed(gate, "trial", "custodian")?;
    let pin = digest(&value);
    let s: TrialScopeV2 = serde_json::from_value(value)?;
    ensure!(s.matches_module(&gate.pin, ORIGIN, gate.scope.issued, gate.scope.expires));
    let mut identities = BTreeSet::new();
    ensure!(s.actors.len() == ROLES.len());
    for role in ROLES {
        let actor = s.actors.get(role).context("missing actor")?;
        ensure!(uuid(actor) && identities.insert(actor.to_ascii_lowercase()));
    }
    let images: Value =
        serde_json::from_str(include_str!("../../../../config/product-starters.json"))?;
    ensure!(
        images["image"] == s.images.builder
            && s.images.verifier
                == "mcr.microsoft.com/playwright@sha256:6446946a1d9fd62d9ae501312a2d76a43ee688542b21622056a372959b65d63d"
    );
    Ok((s, pin))
}

fn evidence(g: &Gate, s: &TrialScopeV2, pin: &str, name: &str, role: &str) -> Result<u64> {
    let c: Check = serde_json::from_value(signed(g, name, role)?)?;
    let at = u64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis())?;
    ensure!(
        c.schema == "trial.check.v2"
            && c.scope == pin
            && c.check == name
            && c.passed
            && candidate::digest(&c.proof)
            && s.issued_ms <= c.issued_ms
            && c.issued_ms <= at
            && at < c.expires_ms
            && c.expires_ms <= s.expires_ms
    );
    if name == "authority" {
        g.active()?;
        ensure!(
            c.expires_ms - c.issued_ms <= 60_000
                && fs::read_to_string(g.root.join("active-trial"))? == pin
        );
    }
    if name == "cleanup" {
        ensure!(
            fs::symlink_metadata(g.root.join("QUARANTINE"))
                .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        );
    }
    Ok(c.expires_ms)
}

/// Re-read the complete signed file set at each decision boundary.
pub(super) fn current(gate: &Gate) -> Result<(TrialScopeV2, String)> {
    let current = Gate::open(gate.root.clone(), false)?;
    ensure!(current.pin == gate.pin);
    let (scope, pin) = overlay(&current)?;
    for (name, role) in CHECKS {
        evidence(&current, &scope, &pin, name, role)?;
    }
    Ok((scope, pin))
}

pub(super) fn report(root: PathBuf) -> Value {
    let mut report = json!({"schema":"trial.readiness.v2","origin":ORIGIN,"dispatch":false,
        "status":"blocked","expires_ms":null,"checks":{},"blockers":["module"]});
    let Ok(g) = Gate::open(root, false) else {
        report["checks"]["module"] = json!({"role":"custodian","expires_ms":null});
        return report;
    };
    let Ok((scope, pin)) = overlay(&g) else {
        report["blockers"] = json!(["scope"]);
        report["checks"]["scope"] = json!({"role":"custodian","expires_ms":null});
        return report;
    };
    report["expires_ms"] = json!(scope.expires_ms);
    let mut blockers = Vec::new();
    for (name, role) in CHECKS {
        let result = evidence(&g, &scope, &pin, name, role);
        if result.is_err() {
            blockers.push(name);
        }
        report["checks"][name] = json!({"role":role,"expires_ms":result.ok()});
    }
    if blockers.is_empty() {
        report["status"] = json!("verified");
    }
    report["blockers"] = json!(blockers);
    report
}
