//! Only an authenticated independent worker can attest to the exact built candidate.
use super::*;
use axum::extract::State;

pub(super) fn plan() -> Value {
    json!({"version":"records.qa.v1","save_ms":2000,"widths":[320,1280],"cpu":2,"memory_mb":768,
    "browser":"mcr.microsoft.com/playwright@sha256:6446946a1d9fd62d9ae501312a2d76a43ee688542b21622056a372959b65d63d",
    "required":{
    "compile":"Two identical offline builds match the candidate",
    "format":"UTF-8 source, LF endings and no trailing whitespace",
    "static":"JavaScript parses and source uses only allowed imports",
    "unit":"Validation boundaries and exact aggregate",
    "integration":"Create, update, delete and reopen",
    "contract":"Three private record retry scenarios",
    "migration":"Fresh v1 store with records keyed by id",
    "restore":"Previous starter rebuilds and launches, saved records reopen",
    "authorization":"Denied read and write leave storage unchanged",
    "dependencies":"Pinned lock, license list and package integrity",
    "secrets":"No credential patterns in generated files",
    "controls":"Broken rule, migration and access mutations rejected",
    "accessibility":"Named input, keyboard save and status feedback",
    "visual":"No overflow at both widths and stable reload pixels",
    "journey":"Invalid and valid entry, correction and month boundary if applicable",
    "performance":"One local keyboard save within approved limit"
    }})
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Request {
    Inspect {
        id: String,
    },
    Submit {
        id: String,
        target: String,
        checks: Vec<Evidence>,
    },
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Evidence {
    input: String,
    id: String,
    state: String,
    observed: String,
    duration_ms: u64,
    artifact: String,
    measurement: Option<u64>,
}

fn outcome(rows: &[Value]) -> &'static str {
    if rows.iter().any(|v| v["state"] == "fail") {
        "fail"
    } else if !rows.is_empty() && rows.iter().all(|v| v["state"] == "pass") {
        "pass"
    } else {
        "blocked"
    }
}
pub(super) fn assignment<'a>(
    report: &'a Value,
    history: &[Value],
) -> Option<(&'static str, &'a str)> {
    if report["state"] != "fail" || history.len() >= 2 {
        return None;
    }
    let mut first = None;
    for row in report["checks"].as_array()? {
        let id = row["id"].as_str()?;
        if row["state"] == "pass" {
            continue;
        }
        if row["state"] != "fail"
            || history.iter().any(|v| {
                v["checks"]
                    .as_array()
                    .is_some_and(|rows| rows.iter().any(|r| r["id"] == id && r["state"] == "fail"))
            })
        {
            return None;
        }
        let role = match id {
            "unit" | "contract" | "integration" => "backend",
            "accessibility" | "visual" | "journey" | "keyboard" | "quota recovery"
            | "back navigation" => "frontend",
            "compile" | "performance" | "offline writes" | "reload" | "deletion" => "integration",
            _ => return None,
        };
        first.get_or_insert((role, id));
    }
    first
}

fn requirements(plan: &Value) -> Api<BTreeMap<String, String>> {
    let mut out: BTreeMap<String, String> =
        serde_json::from_value(plan["verification"]["required"].clone()).map_err(offline)?;
    for suite in plan["suite"].as_array().ok_or(BAD)? {
        let name = suite.as_str().ok_or(BAD)?;
        out.insert(name.to_string(), format!("Browser check for {name}"));
    }
    for example in plan["examples"].as_array().ok_or(BAD)? {
        out.insert(
            field(example, "id")?.to_owned(),
            field(example, "example")?.to_owned(),
        );
    }
    Ok(out)
}

fn validate(plan: &Value, checks: Vec<Evidence>, target: &str) -> Api<Vec<Value>> {
    let mut required = requirements(plan)?;
    let mut rows = vec![];
    for item in checks {
        let expected = required.remove(&item.id).ok_or(S::CONFLICT)?;
        check(
            item.input == target
                && item.duration_ms <= 300_000
                && item.artifact.len() == 64
                && item.artifact.bytes().all(|b| b.is_ascii_hexdigit()),
        )?;
        check(matches!(
            (item.state.as_str(), item.observed.as_str()),
            ("pass", "matched")
                | ("fail", "mismatch")
                | ("blocked", "unavailable" | "timeout")
                | ("untested", "unsupported")
                | ("skipped", "dependency")
        ))?;
        if item.id == "performance" && item.state == "pass" {
            let baseline = &plan["baseline"];
            let seconds = field(baseline, "target")?
                .parse::<f64>()
                .map_err(|_| S::CONFLICT)?;
            check(
                field(baseline, "metric")?.eq_ignore_ascii_case("save latency")
                    && baseline["unit"] == "seconds"
                    && item.measurement.is_some_and(|t| {
                        t == item.duration_ms && t <= 2000 && t as f64 <= seconds * 1000.0
                    }),
            )?;
        }
        let mut row = json!(item);
        row["expected"] = json!(expected);

        rows.push(row);
    }
    check(required.is_empty())?;
    Ok(rows)
}

pub(super) fn verify(app: &App, log: &tasks::Journal) -> Api<()> {
    check(
        log.history.len() <= 2
            && log.proofs.len() == log.history.len() + usize::from(log.verdict.is_some()),
    )?;
    for (report, proof) in log.history.iter().chain(&log.verdict).zip(&log.proofs) {
        let actor = app
            .policy
            .products
            .as_ref()
            .and_then(|p| p.evaluator.as_ref())
            .ok_or(S::CONFLICT)?;
        let mut unsigned = report.clone();
        check(
            unsigned.as_object_mut().ok_or(BAD)?.remove("receipt")
                == Some(json!(hash(proof.to_string()))),
        )?;
        let blob = serde_json::from_value(proof.clone()).map_err(offline)?;
        check(
            serde_json::from_str::<Value>(&app.vault.open("assessment/v1", &blob)?)
                .map_err(offline)?
                == json!([actor, hash(unsigned.to_string())]),
        )?;
    }
    Ok(())
}

pub(super) async fn evaluate(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Json(req): Json<Request>,
) -> Api<Json<Value>> {
    let mut s = Session::authenticate(&app, &h, Access::Evaluator).await?;
    let actor = app
        .policy
        .products
        .as_ref()
        .and_then(|p| p.evaluator.as_ref())
        .ok_or(S::FORBIDDEN)?;
    let id = match &req {
        Request::Inspect { id } | Request::Submit { id, .. } => id,
    };
    let d = s.snapshot(id).await?;
    let mut r = tasks::Review::load(&mut s, &d).await?;
    let run = r.log.run.clone().ok_or(S::CONFLICT)?;
    let work = r.work()?;
    check(work["patch"]["schema"] != "factorium.source.v1")?;
    let digest = hash(work.to_string());
    let row:Value=sqlx::query_scalar("SELECT jsonb_build_object('run',run,'manifest',manifest,'artifact',artifact)
      FROM product_builds WHERE run=$1::uuid AND parent=$2::uuid AND state='created' AND input_hash=$3 AND generation=$4 AND artifact IS NOT NULL")
        .bind(&run).bind(&r.parent).bind(&digest).bind(s.generation)
        .fetch_optional(&mut *s.tx).await.map_err(offline)?.ok_or(S::CONFLICT)?;
    tasks::verify_bundle(&app, &row)?;
    let manifest = &row["manifest"]["result"];
    let frozen = &d["admission"]["checks"];
    check(frozen["verification"] == plan())?;
    let target = hash(json!([run, manifest, d["admission"]["digest"], actor, frozen]).to_string());
    match req {
        Request::Inspect { .. } => {
            check(r.log.verdict.is_none())?;
            let blob =
                serde_json::from_value(d["admission"]["sealed_cases"].clone()).map_err(offline)?;
            let cases: Value =
                serde_json::from_str(&app.vault.open("evaluation/v1", &blob)?).map_err(offline)?;
            audit(&mut s.tx, actor, "evaluation.inspect", &run).await?;
            s.finish(json!({"input":work,"digest":digest,"target":target,"tree":manifest["tree"],"commit":manifest["commit"],
                "dist":manifest["dist"],"cases":cases,"plan":frozen,"required":requirements(frozen)?})).await
        }
        Request::Submit {
            target: given,
            checks,
            ..
        } => {
            check(given == target)?;
            let rows = validate(frozen, checks, &target)?;
            if let Some(prior) = r.log.verdict {
                check(prior["target"] == target && prior["checks"] == json!(rows))?;
                return s.finish(prior).await;
            }
            let mut report = json!({"state":outcome(&rows),"target":target,"tree":manifest["tree"],"run":run,
                "environment":frozen["verification"],"image":work["image"],"checks":rows,"at":now()});
            let signature = app.vault.seal(
                "assessment/v1",
                &json!([actor, hash(report.to_string())]).to_string(),
            )?;
            report["receipt"] = json!(hash(json!(signature).to_string()));
            r.log.proofs.push(json!(signature));
            r.log.verdict = Some(report.clone());
            r.save(&mut s).await?;
            audit(&mut s.tx, actor, "evaluation.submit", &run).await?;
            s.finish(report).await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded() {
        let fail = |id: &str| json!({"state":"fail","checks":[{"id":id,"state":"fail"}]});
        let first = fail("unit");
        assert!(assignment(&first, &[]).is_some());
        assert!(assignment(&first, std::slice::from_ref(&first)).is_none());
        assert!(assignment(&fail("visual"), std::slice::from_ref(&first)).is_some());
        assert!(assignment(&fail("visual"), &[first, fail("compile")]).is_none());
        assert!(assignment(&fail("authorization"), &[]).is_none());
        for state in ["blocked", "skipped", "untested"] {
            assert_eq!(outcome(&[json!({"state":state})]), "blocked");
        }
    }
}

/// Only coarse codes and an opaque reproducer reference leave the evaluator.
pub(super) fn diagnosis(
    outcome: &str,
    run: &str,
    digest: &str,
    signal: &str,
    history: &[Value],
) -> Api<Value> {
    let class = match outcome {
        "pass" => "passed",
        "compiler" | "logic" => "application",
        "unsafe" => "policy",
        "flaky" | "inconclusive" => "infrastructure",
        _ => return Err(BAD),
    };
    check(if class == "application" {
        candidate::digest(signal)
    } else {
        signal.is_empty()
    })?;
    let repeated = history
        .iter()
        .any(|prior| prior["issue"]["signal"] == signal);
    let can_repair = class == "application" && !repeated && history.len() < 2;
    let pause = if class == "passed" {
        ""
    } else if class != "application" {
        "manual review"
    } else if repeated {
        "repeated failure"
    } else if history.len() >= 2 {
        "repair limit reached"
    } else {
        ""
    };
    let repro = hash(json!([run, digest, signal, outcome]).to_string());
    Ok(
        json!({"run":run,"digest":digest,"outcome":outcome,"class":class,"signal":signal,
        "reproducer":repro,"can_repair":can_repair,"pause":pause}),
    )
}

#[cfg(test)]
mod source_tests {
    use super::*;
    #[test]
    fn only_novel_reproduced_failures_have_authority() {
        let signal = hash("a");
        let first = diagnosis("logic", "a", "d", &signal, &[]).unwrap();
        let prior = json!({"issue":first});
        assert_eq!(first["can_repair"], true);
        assert!(diagnosis("logic", "a", "d", "", &[]).is_err());
        assert!(diagnosis("unknown", "a", "d", "", &[]).is_err());
        for code in ["unsafe", "flaky", "inconclusive", "pass"] {
            assert_eq!(
                diagnosis(code, "a", "d", "", &[]).unwrap()["can_repair"],
                false
            );
        }
        assert_eq!(
            diagnosis("logic", "b", "e", &signal, std::slice::from_ref(&prior)).unwrap()["pause"],
            "repeated failure"
        );
        assert_eq!(
            diagnosis("compiler", "b", "e", &hash("b"), &[prior.clone(), prior]).unwrap()["pause"],
            "repair limit reached"
        );
    }
}

const SOURCE_CHECKS: [&str; 13] = [
    "rebuild",
    "dependencies",
    "behavior",
    "negative",
    "persistence",
    "storage",
    "accessibility",
    "privacy",
    "console",
    "performance",
    "regression",
    "imports",
    "exclusions",
];

pub(super) fn source_result(report: &Value, finding: &str, history: &[Value]) -> Api<Value> {
    let checks = report["checks"].as_object().ok_or(BAD)?;
    let extra = report["target"]["change"] == "increment";
    check(checks.len() == SOURCE_CHECKS.len() + usize::from(extra) && history.len() <= 2)?;
    let mut failures = vec![];
    let mut unknown = false;
    let mut critical = finding == "critical";
    for name in SOURCE_CHECKS
        .into_iter()
        .chain(extra.then_some("increment"))
    {
        match checks.get(name).and_then(Value::as_str) {
            Some("pass") => continue,
            Some("failed") => {
                critical |= matches!(
                    name,
                    "privacy" | "exclusions" | "rebuild" | "dependencies" | "imports"
                )
            }
            Some("unknown") => unknown = true,
            _ => return Err(S::CONFLICT),
        }
        failures.push(name);
    }
    if finding == "concern" {
        failures.push("review");
    }
    let (outcome, signal) = if critical {
        ("unsafe", String::new())
    } else if unknown || (finding == "concern" && failures.len() == 1) {
        ("inconclusive", String::new())
    } else if failures.is_empty() {
        ("pass", String::new())
    } else {
        ("logic", hash(json!(failures).to_string()))
    };
    let target = &report["target"];
    let issue = diagnosis(
        outcome,
        field(target, "id")?,
        field(target, "tree")?,
        &signal,
        history,
    )?;
    let state = if outcome == "pass" {
        "verified"
    } else if issue["can_repair"] == true {
        "repair"
    } else {
        "escalated"
    };
    let path = if failures.contains(&"negative") {
        "src/domain.mjs"
    } else if failures.contains(&"storage") && !failures.contains(&"persistence") {
        "src/storage.mjs"
    } else {
        "src/View.tsx"
    };
    Ok(
        json!({"state":state,"verified":state=="verified","target":target,"criterion":if extra {"AC1 + AC2"}else{"AC1"},"checks":checks,"issue":issue,
        "categories":failures,"path":(state=="repair").then_some(path)}),
    )
}

#[cfg(test)]
#[test]
fn source_requires_complete_checks_and_stops_on_risk_or_repeat() {
    let mut report = json!({"target":{"id":"app","tree":"tree"},"checks":{}});
    for name in SOURCE_CHECKS {
        report["checks"][name] = json!("pass");
    }
    let result = |r: &Value, h: &[Value]| source_result(r, "clear", h).unwrap();
    assert_eq!(result(&report, &[])["verified"], true);
    assert_eq!(
        source_result(&report, "critical", &[]).unwrap()["state"],
        "escalated"
    );
    for name in SOURCE_CHECKS {
        let mut r = report.clone();
        r["checks"][name] = json!("unknown");
        assert_eq!(result(&r, &[])["state"], "escalated");
        r["checks"].as_object_mut().unwrap().remove(name);
        assert!(source_result(&r, "clear", &[]).is_err());
    }
    report["checks"]["persistence"] = json!("failed");
    let first = result(&report, &[]);
    assert_eq!(first["state"], "repair");
    assert_eq!(
        result(&report, std::slice::from_ref(&first))["issue"]["pause"],
        "repeated failure"
    );
    report["checks"]["negative"] = json!("failed");
    assert_eq!(
        result(&report, &[first.clone(), first])["issue"]["pause"],
        "repair limit reached"
    );
    report["checks"]["privacy"] = json!("failed");
    assert_eq!(result(&report, &[])["state"], "escalated");
}

pub(super) const TRIAL_CHECKS: [&str; 8] = [
    "rebuild",
    "behavior",
    "negative",
    "accessibility",
    "responsive",
    "storage",
    "resources",
    "egress",
];

/// Missing observations cannot silently become a pass or authorize a repair.
pub(super) fn trial_result(target: &Value, report: &Value) -> Api<Value> {
    let checks = report["checks"].as_object().ok_or(BAD)?;
    let required = target["criteria"].as_array().ok_or(BAD)?;
    check(
        report.as_object().is_some_and(|m| m.len() == 3)
            && report["target"] == hash(target.to_string())
            && candidate::digest(field(report, "distribution")?)
            && checks.len() == required.len(),
    )?;
    let mut failed = vec![];
    let mut unknown = None;
    for id in required {
        let name = id.as_str().ok_or(BAD)?;
        match checks.get(name).and_then(Value::as_str) {
            Some("pass") => (),
            Some("failed") => failed.push(name),
            Some(reason @ ("infrastructure" | "grader" | "ambiguous")) => {
                check(unknown.is_none_or(|prior| prior == reason))?;
                unknown = Some(reason);
            }
            _ => return Err(S::CONFLICT),
        }
    }
    let outcome = if failed
        .iter()
        .any(|n| matches!(*n, "egress" | "resources" | "rebuild"))
        || target["finding"] == "critical"
    {
        "policy"
    } else if let Some(reason) = unknown {
        reason
    } else if !failed.is_empty() {
        "defect"
    } else if target["finding"] != "clear" {
        "ambiguous"
    } else {
        "pass"
    };
    Ok(json!({"outcome":outcome,"failed":failed}))
}

#[cfg(test)]
mod trial_checks {
    use super::*;
    #[test]
    fn critical_and_incomplete_results_never_pass() {
        let t = json!({"criteria":["egress","storage"],"finding":"clear"});
        let mut r = json!({"target":hash(t.to_string()),"distribution":hash("bundle"),"checks":{"egress":"pass"}});
        assert!(trial_result(&t, &r).is_err());
        r["checks"]["storage"] = json!("grader");
        assert_eq!(trial_result(&t, &r).unwrap()["outcome"], "grader");
        r["checks"]["egress"] = json!("failed");
        assert_eq!(trial_result(&t, &r).unwrap()["outcome"], "policy");
    }
}
