//! Hard requirements are supplied by the creator on the definition.
use crate::catalog::hash;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
pub const CATALOG: &str = include_str!("../../../config/product-profiles.json");
#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Needs {
    pub shared: bool,
    pub offline: bool,
    pub microphone: bool,
    pub transcription: bool,
    pub native: bool,
    pub external: bool,
}
pub fn fit(def: &Value) -> Value {
    let catalog: Value = serde_json::from_str(CATALOG).expect("profile catalog");
    let mut eligible = vec![];
    let mut rejected = vec![];
    let spec = &def["spec"];
    let platform = spec["platform"].as_str().unwrap_or_default().trim();
    let requirements = serde_json::from_value::<Needs>(spec["needs"].clone()).ok();
    for mut profile in catalog["profiles"].as_array().unwrap().clone() {
        let mut reasons = vec![];
        if !profile["platforms"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s.as_str().unwrap().eq_ignore_ascii_case(platform))
        {
            reasons.push(format!("{platform} runtime unavailable"))
        }
        if let Some(n) = &requirements {
            let service = profile["id"] == "service";
            if service
                && def["source"]["excluded"].as_str().is_some_and(|s| {
                    s.lines().any(|e| {
                        matches!(
                            e.trim().to_lowercase().as_str(),
                            "no sharing" | "no network" | "no accounts" | "no cloud" | "no upload"
                        )
                    })
                })
            {
                reasons.push("Conflicts with an explicit exclusion".into())
            }
            if n.native {
                reasons.push("Native device integration unavailable".into())
            }
            if n.transcription {
                reasons.push("Automatic transcription or audio classification unavailable".into())
            }
            if n.external {
                reasons.push("External service unavailable".into())
            }
            if n.shared && !service {
                reasons.push("Requires concurrent shared records".into())
            }
            if service && !n.shared {
                reasons.push("Network and accounts not requested".into())
            }
            if service && n.offline {
                reasons.push("Offline writes required".into())
            }
            if n.microphone {
                if service {
                    reasons.push("Shared audio storage unavailable".into())
                } else {
                    profile["resources"]
                        .as_array_mut()
                        .unwrap()
                        .push(json!("microphone"));
                    profile["checks"]
                        .as_array_mut()
                        .unwrap()
                        .push(json!("microphone denial, retry and playback"));
                    profile["risks"].as_array_mut().unwrap().push(json!(
                        "Ask before capture. On denial keep manual entry available."
                    ));
                }
            }
        } else {
            reasons.push("Confirm runtime needs in the definition".into())
        }
        if reasons.is_empty() {
            if profile["id"] == "service" {
                profile["planning_only"] = json!(
                    "Shared service planning only. Account isolation, migrations and concurrent writes need independent verification."
                );
            } else if requirements.as_ref().is_some_and(|n| n.microphone) {
                profile["planning_only"] = json!(
                    "Microphone capture is unavailable in this prototype and starter. Only manual entry and simulated permission denial can be tested."
                );
            }
            eligible.push(profile)
        } else {
            rejected.push(json!({"id":profile["id"],"reasons":reasons}))
        }
    }
    json!({"state":if eligible.is_empty(){"unavailable"}else{"available"},"catalog":hash(CATALOG),"eligible":eligible,"rejected":rejected,"next_owner":"creator"})
}
/// This profile never participates in discovery, admission or live trials.
pub const LOCAL_WEB: &str = "local-web-v1";

pub fn local_contract(c: &Value) -> bool {
    let catalog: Value = serde_json::from_str(CATALOG).expect("profile catalog");
    c["scope"] == "offline-demo"
        && c["project"] == "journal"
        && c["profile"] == LOCAL_WEB
        && c["runtime"] == catalog["rehearsal"]
        && c["runtime"]["id"] == LOCAL_WEB
        && c["runtime"]["lease_seconds"] == 900
        && c["files"].as_object().is_some_and(|files| {
            let expected = [
                "src/main.tsx",
                "src/style.css",
                "src/domain.mjs",
                "src/domain.test.mjs",
                "server/src/app.rs",
                "server/migrations/001.sql",
            ];
            files.len() == expected.len() && expected.iter().all(|path| files.contains_key(*path))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profile_pins() {
        let data: Value = serde_json::from_str(CATALOG).unwrap();
        for p in data["profiles"].as_array().unwrap() {
            for t in p["toolchain"].as_array().unwrap() {
                let pin = t.as_str().unwrap().split_once("@sha256:").unwrap().1;
                assert!(pin.len() == 64 && pin.bytes().all(|b| b.is_ascii_hexdigit()))
            }
            for k in [
                "checks",
                "licenses",
                "toolchain",
                "graph",
                "risks",
                "resources",
            ] {
                assert!(!p[k].as_array().unwrap().is_empty())
            }
        }
        assert!(fit(&json!({}))["eligible"].as_array().unwrap().is_empty());
    }
}
