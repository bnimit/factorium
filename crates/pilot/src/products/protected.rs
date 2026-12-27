//! Independent source evaluations. The evaluator's one-use key and private
//! suite never enter an author request, artifact, audit event or owner view.
use super::*;
use ring::{
    hmac,
    rand::{SecureRandom, SystemRandom},
};

pub(super) const REQUIRED: [&str; 10] = [
    "unit",
    "integration",
    "browser",
    "negative",
    "security",
    "persistence",
    "recovery",
    "accessibility",
    "performance",
    "mutation",
];

#[derive(Serialize, Deserialize)]
pub(super) struct Protection {
    contract: Value,
    approved: bool,
    #[serde(default)]
    key: Option<String>,
    #[serde(default)]
    until: u64,
}
impl Protection {
    pub(super) fn new(r: &Review, d: &Value, suite: &str, harness: &str) -> Api<Self> {
        check(
            candidate::digest(harness)
                && d["admission"]["subject"]["checks"]
                    == hash(d["admission"]["checks"].to_string())
                && r.log.discarded.is_empty(),
        )?;
        let mut contract = json!({"schema":"numeric-action.v1","id":d["id"],"revision":d["revision"],"admission":d["admission"]["digest"],
            "qa":d["admission"]["subject"]["checks"],"approval":d["definition"]["digest"],"graph":r.log.graph["digest"],"profile":r.input["profile"],
            "image":r.input["image"],"browser":verdicts::plan()["browser"],"harness":harness,"suite":suite,"required":REQUIRED,
            "max_ms":2000,"widths":[320,1280],"max_micros":0,"max_seconds":120});
        contract["digest"] = json!(hash(contract.to_string()));
        Ok(Self {
            contract,
            approved: false,
            key: None,
            until: 0,
        })
    }
    pub(super) fn approve(&mut self, digest: &str) -> Api<()> {
        check(!self.approved && self.contract["digest"] == digest)?;
        self.approved = true;
        Ok(())
    }
    pub(super) fn view(&self) -> Value {
        json!({"contract":self.contract,"approved":self.approved})
    }
    pub(super) fn approved(&self) -> bool {
        self.approved
    }
    pub(super) fn target(&self, run: &str, digest: &str, manifest: &Value) -> Api<Value> {
        check(
            self.approved
                && manifest["graph"] == self.contract["graph"]
                && manifest["image"] == self.contract["image"]
                && manifest["profile"] == self.contract["profile"]
                && candidate::digest(field(manifest, "tree")?),
        )?;
        Ok(
            json!({"run":run,"input":digest,"tree":manifest["tree"],"manifest":hash(manifest.to_string()),
            "distribution":manifest["distribution"],"contract":self.contract["digest"]}),
        )
    }
    pub(super) fn issue(&mut self, target: Value) -> Api<Value> {
        check(self.key.is_none() || self.until <= now())?;
        let mut secret = [0u8; 32];
        SystemRandom::new()
            .fill(&mut secret)
            .map_err(|_| S::SERVICE_UNAVAILABLE)?;
        self.key = Some(STANDARD.encode(secret));
        self.until = now() + 120;
        Ok(json!({"contract":self.contract,"target":target,"key":self.key}))
    }
    pub(super) fn grade(
        &mut self,
        target: &Value,
        report: &Report,
        tag: &str,
        repairs: &[Value],
    ) -> Api<Value> {
        check(self.until > now() && &report.target == target)?;
        let secret = STANDARD
            .decode(self.key.as_ref().ok_or(S::CONFLICT)?)
            .map_err(|_| BAD)?;
        let bytes = json!(report).to_string();
        hmac::verify(
            &hmac::Key::new(hmac::HMAC_SHA256, &secret),
            bytes.as_bytes(),
            &STANDARD.decode(tag).map_err(|_| BAD)?,
        )
        .map_err(|_| S::CONFLICT)?;
        check(
            report.checks.len() == REQUIRED.len()
                && REQUIRED.iter().all(|k| report.checks.contains_key(*k)),
        )?;
        let mut failures = Vec::new();
        let mut uncertain = false;
        for (name, item) in &report.checks {
            check(candidate::digest(&item.observed) && candidate::digest(&item.repeated))?;
            uncertain |= item.repeated != item.observed || item.state == "inconclusive";
            check(matches!(
                item.state.as_str(),
                "pass" | "failed" | "inconclusive"
            ))?;
            if item.state != "pass" {
                failures.push(name);
            }
        }
        check(
            report.elapsed_ms > 0
                && report.elapsed_ms <= 120000
                && report.action_ms <= report.elapsed_ms,
        )?;
        let (outcome, signal) = if uncertain {
            ("flaky", String::new())
        } else if report.checks["mutation"].state != "pass"
            || report.checks["security"].state != "pass"
            || report.action_ms == 0
        {
            ("inconclusive", String::new())
        } else if !failures.is_empty()
            || self.contract["max_ms"].as_u64().ok_or(BAD)? < report.action_ms
        {
            ("logic", hash(json!([failures, report.checks]).to_string()))
        } else {
            ("pass", String::new())
        };
        let mut result = verdicts::diagnosis(
            outcome,
            field(target, "run")?,
            field(target, "input")?,
            &signal,
            repairs,
        )?;
        result["target"] = target.clone();
        result["tree"] = target["tree"].clone();
        result["receipt"] = json!(hash(json!([report, tag]).to_string()));
        result["verified"] = json!(outcome == "pass");
        result["checks"] = json!(
            report
                .checks
                .iter()
                .map(|(k, v)| (
                    k,
                    if v.repeated != v.observed {
                        "flaky"
                    } else {
                        v.state.as_str()
                    }
                ))
                .collect::<BTreeMap<_, _>>()
        );
        result["action_ms"] = json!(report.action_ms);
        result["elapsed_ms"] = json!(report.elapsed_ms);
        self.key = None;
        Ok(result)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::pilot::products) struct Report {
    target: Value,
    checks: BTreeMap<String, Observation>,
    elapsed_ms: u64,
    action_ms: u64,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Observation {
    state: String,
    observed: String,
    repeated: String,
}

/// The independent evaluator commits a fresh secret when claiming a job.
/// Neither the secret nor the authenticated report enters the owner projection.
pub(in crate::pilot::products) fn authenticate_report(
    commitment: &Value,
    key: &str,
    tag: &str,
    report: &Value,
) -> Api<()> {
    let bytes = STANDARD.decode(key).map_err(|_| BAD)?;
    check(bytes.len() == 32 && *commitment == hash(&bytes))?;
    hmac::verify(
        &hmac::Key::new(hmac::HMAC_SHA256, &bytes),
        report.to_string().as_bytes(),
        &STANDARD.decode(tag).map_err(|_| BAD)?,
    )
    .map_err(|_| S::CONFLICT)
}

/// Each signature commits to the full set too, so rows from separate
/// observations cannot be spliced into a passing report.
pub(in crate::pilot::products) fn trial_signatures(
    key: &str,
    report: &Value,
    signatures: &Value,
) -> Api<()> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use ring::signature::{ED25519, UnparsedPublicKey};
    let public = UnparsedPublicKey::new(&ED25519, STANDARD.decode(key).map_err(|_| BAD)?);
    let digest = hash(report.to_string());
    let checks = report["checks"].as_object().ok_or(BAD)?;
    check(
        !checks.is_empty()
            && signatures
                .as_object()
                .is_some_and(|m| m.len() == checks.len()),
    )?;
    for name in checks.keys() {
        let bytes = STANDARD
            .decode(field(signatures, name)?)
            .map_err(|_| S::CONFLICT)?;
        let data = json!(["source.verdict.v2", digest, name]);
        check(public.verify(data.to_string().as_bytes(), &bytes).is_ok())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn independent_evidence_must_be_current_stable_and_in_budget() {
        let target = json!({"run":"trial","input":"frozen","tree":"a"});
        for fault in ["flaky", "expired", "budget", "mutation", "pass"] {
            let mut p = Protection {
                contract: json!({"max_ms":2000}),
                approved: true,
                key: None,
                until: 0,
            };
            p.issue(target.clone()).unwrap();
            let mut checks = REQUIRED
                .into_iter()
                .map(|k| {
                    (
                        k.to_owned(),
                        Observation {
                            state: "pass".into(),
                            observed: hash(k),
                            repeated: hash(k),
                        },
                    )
                })
                .collect::<BTreeMap<_, _>>();
            match fault {
                "flaky" => checks.get_mut("browser").unwrap().repeated = hash("different"),
                "expired" => p.until = 0,
                "mutation" => checks.get_mut("mutation").unwrap().state = "failed".into(),
                _ => {}
            }
            let report = Report {
                target: target.clone(),
                checks,
                action_ms: if fault == "budget" { 2001 } else { 20 },
                elapsed_ms: 3400,
            };
            let key = hmac::Key::new(
                hmac::HMAC_SHA256,
                &STANDARD.decode(p.key.as_ref().unwrap()).unwrap(),
            );
            let tag = STANDARD.encode(hmac::sign(&key, json!(report).to_string().as_bytes()));
            let result = p.grade(&target, &report, &tag, &[]);
            if fault == "expired" {
                assert!(result.is_err());
                continue;
            }
            assert_eq!(result.unwrap()["verified"], fault == "pass");
            assert!(p.grade(&target, &report, &tag, &[]).is_err());
        }
    }
}
