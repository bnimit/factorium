//! Bind the owner's editable specification to the actual discovery record.
use super::*;
use factorium_domain::product::Definition;

pub(in crate::pilot) fn safe_strings(v: &Value) -> bool {
    match v {
        Value::String(s) => s.is_empty() || (text(s, 350) && discovery::permitted(s)),
        Value::Array(a) => a.iter().all(safe_strings),
        Value::Object(m) => m.values().all(safe_strings),
        _ => true,
    }
}
fn matches_scope(d: &Value, spec: &Value) -> bool {
    let scope = &d["scope"];
    if ![
        ("owner", "owner"),
        ("platform", "platform"),
        ("metric", "metric"),
        ("unit", "unit"),
        ("accessibility", "access"),
        ("estimates", "estimates"),
        ("data", "data"),
    ]
    .iter()
    .all(|(a, b)| spec[a] == scope[b])
    {
        return false;
    }
    stories(spec) == scope["items"]
        && if spec["plan"].is_object() || d["funding_plan"].is_string() {
            d["funding_plan"] == subject(spec)
        } else {
            true
        }
}
fn draft(d: &Value, a: &Value) -> Api<Value> {
    let v = &a["spec"];
    let spec: Definition = serde_json::from_value(v.clone()).map_err(|_| BAD)?;
    // Evidence IDs are server hashes and can contain phone-like digit runs.
    // Screen all authored text. Only exempt an exact existing card identifier.
    let mut screened = v.clone();
    for item in screened["items"].as_array_mut().ok_or(BAD)? {
        if item["basis"]["kind"] == "evidence"
            && d["cards"]
                .as_array()
                .is_some_and(|cards| cards.iter().any(|c| c["id"] == item["basis"]["value"]))
        {
            item["basis"]["value"] = json!("source");
        }
    }
    if !spec.valid() || !safe_strings(&screened) {
        return Err(BAD);
    }
    let (mut blockers, checks) = spec.findings(field(d, "excluded")?);
    if spec.plan.is_none()
        && (d["intent"].is_object()
            || d["definition"]["spec"]["plan"].is_object()
            || d["definition_input"]["plan"].is_object())
    {
        blockers.push("Review the release plan")
    }
    for item in &spec.items {
        if let Some(b) = &item.basis
            && b.kind == "evidence"
            && !d["cards"].as_array().is_some_and(|cards| {
                cards.iter().any(|c| {
                    c["id"] == b.value
                        && c["allowed"] == true
                        && c["provenance"]["classification"] != "synthetic"
                })
            })
        {
            blockers.push("Replace missing or synthetic evidence")
        }
    }
    if !book::eligible(d) {
        blockers.push("Current independent funding decision required")
    }
    if !matches_scope(d, v) {
        blockers.push("Review these changes in Discovery")
    }
    let opposition = d["cards"].as_array().is_some_and(|cards| {
        cards
            .iter()
            .any(|c| c["kind"] == "opposing" && c["provenance"]["classification"] != "synthetic")
    });
    if opposition
        && (spec.resolution.trim().chars().count() < 10
            || spec.resolution.split_whitespace().count() < 2)
    {
        blockers.push("Explain how contrary evidence was resolved")
    }
    let source = json!({"id":d["id"],"revision":d["revision"],"receipt":d["review"]["receipt"],"decision":d["review"]["decision"],"goal":d["goal"],"excluded":d["excluded"],"evidence":d["reports"],"personal":d["scope"]["personal"]});
    let mut record = json!({"schema":"factorium.definition.v1","source":source,"spec":spec,"checks":checks,"blockers":blockers});
    let prior = d["definition"]
        .get("spec")
        .unwrap_or(&d["definition_input"]);
    record["changes"] = differences(prior, &record["spec"]);
    record["digest"] = json!(hash(record.to_string()));
    record["approval"] = Value::Null;
    Ok(record)
}
pub(super) async fn change(s: &mut Session<'_>, mut d: Value, a: &Value) -> Api<Value> {
    check(
        d["confirmed"] == true
            && d["review"]["decision"] != "pending"
            && d["revision"].as_u64().is_some_and(|r| r < 100),
    )?;
    if a["action"] == "define" {
        admission::reset(&mut d);
        d["architecture"] = Value::Null;
        d["definition"] = draft(&d, a)?;
        d["definition_input"] = Value::Null;
    } else {
        let def = &d["definition"];
        check(
            book::eligible(&d)
                && def["source"]["receipt"] == d["review"]["receipt"]
                && def["approval"].is_null()
                && def["blockers"] == json!([])
                && def["digest"].is_string()
                && def["digest"] == a["digest"]
                && a["consent"] == true
                && matches_scope(&d, &def["spec"]),
        )?;
        d["definition"]["approval"] = json!({"digest":a["digest"],"actor":s.app.policy.operator,"at":now(),"until":d["review"]["until"],"purpose":"definition only"});
    }
    book::save_definition(s.app, &mut s.tx, d).await
}

// Only editable data crosses the model boundary. IDs and confirmations are ours.
pub(in crate::pilot) fn proposal(v: &Value) -> Option<Value> {
    if !safe_strings(v) {
        return None;
    }
    let mut spec = json!({"resolution":"","items":[],"plan":{}});
    for k in [
        "persona",
        "journey",
        "value",
        "rules",
        "entities",
        "data",
        "access",
        "offline",
        "accessibility",
        "metric",
        "target",
        "unit",
        "estimates",
        "owner",
        "platform",
        "critical",
    ] {
        spec[k] = v[k].clone();
    }
    for k in ["risk", "measure", "sequence", "conflicts"] {
        spec["plan"][k] = v[k].clone();
    }
    if v["critical"].as_str()?.trim().eq_ignore_ascii_case("none") {
        spec["critical"] = json!("")
    }
    if v["conflicts"].as_str()?.trim().eq_ignore_ascii_case("none") {
        spec["plan"]["conflicts"] = json!("")
    }
    let mut needs = json!({"shared":false,"offline":false,"external":false,"microphone":false,"transcription":false,"native":false});
    if v["needs"] != "none" {
        for key in v["needs"].as_str()?.split(',') {
            *needs.get_mut(key.trim())? = json!(true);
        }
    }
    spec["needs"] = needs;
    spec["items"] = json!([
        {"id":"main-story","action":v["action"],"benefit":v["benefit"],"success":v["success"],"failure":v["failure"],"recovery":v["recovery"],"depends":[],"priority":"first","confirmed":false,"basis":{"kind":"assumption","value":v["assumption"]}},
        {"id":"later-story","action":v["later"],"benefit":v["later_benefit"],"success":"","failure":"","recovery":"","depends":[],"priority":"later","confirmed":false,"basis":{"kind":"assumption","value":v["later_assumption"]}}
    ]);
    serde_json::from_value::<Definition>(spec.clone())
        .ok()?
        .valid()
        .then_some(spec)
}

pub(in crate::pilot) fn subject(spec: &Value) -> String {
    let mut v = spec.clone();
    if let Some(items) = v["items"].as_array_mut() {
        for item in items {
            item["confirmed"] = json!(false)
        }
    }
    hash(v.to_string())
}

fn stories(spec: &Value) -> Value {
    let mut items = spec["items"].clone();
    for i in items.as_array_mut().unwrap() {
        let m = i.as_object_mut().unwrap();
        m.remove("confirmed");
        m.remove("basis");
    }
    items
}

pub(in crate::pilot) fn scope(d: &Value, spec: &Value, a: &Value) -> Api<(Value, Value)> {
    check(
        spec["plan"].is_object()
            && a["personal"].is_boolean()
            && d["definition"]["blockers"].as_array().is_some_and(|rows| {
                rows.iter().all(|v| {
                    matches!(
                        v.as_str(),
                        Some(
                            "Current independent funding decision required"
                                | "Review these changes in Discovery"
                        )
                    )
                })
            }),
    )?;
    let mut reports = json!({});
    for role in ["market", "research", "feasibility"] {
        let card = d["cards"].as_array().and_then(|cards| {
            cards.iter().find(|c| {
                c["branch"] == role
                    && c["provenance"].is_object()
                    && c["provenance"]["classification"] != "synthetic"
                    && match role {
                        "research" => {
                            c["kind"] == "observation" && c["provenance"]["position"] == "support"
                        }
                        "feasibility" => c["kind"] == "measurement",
                        _ => c["kind"] != "opposing",
                    }
            })
        });
        reports[role] = if let Some(c) = card {
            let p = &c["provenance"];
            json!({"claim":p["claim"],"opposition":p["opposition"],"limitation":p["uncertainty"],"method":"Review the supplied source","reference":c["id"],"quote":c["excerpt"]})
        } else if d["reports"][role].is_object() {
            d["reports"][role].clone()
        } else {
            json!({"claim":format!("{role} evidence missing"),"opposition":"Unknown","limitation":"No evidence","method":"Collect evidence","reference":"","quote":""})
        };
    }
    let plan = &d["research"]["plan"];
    let proposal = json!({"recommendation":spec["value"],"alternative":plan["adapt"].as_str().unwrap_or("Keep the current process"),
      "tradeoff":spec["plan"]["risk"],"counter":plan["disprove"].as_str().unwrap_or("Alternatives not assessed"),
      "experiment":plan["experiment"].as_str().unwrap_or("Test the proposed journey"),"stop":plan["stop"].as_str().unwrap_or("Stop if acceptance checks fail"),
      "estimates":spec["estimates"],"owner":spec["owner"],"platform":spec["platform"],"access":spec["accessibility"],"data":spec["data"],
      "risk":spec["plan"]["risk"],"metric":spec["metric"],"unit":spec["unit"],"condition":spec["plan"]["measure"],"method":spec["journey"],
      "objections":spec["resolution"].as_str().filter(|s|!s.is_empty()).unwrap_or("Check for objections"),"personal":a["personal"],"critical":false,"items":stories(spec)});
    Ok((proposal, reports))
}

pub(in crate::pilot) fn summary(spec: &Value) -> String {
    let mut lines = Vec::new();
    for (key, value) in spec.as_object().unwrap() {
        if key == "items" {
            // The stories and examples are already present in the funding brief.
            for item in value.as_array().unwrap() {
                let basis = &item["basis"];
                lines.push(format!(
                    "{} · {} · {}",
                    item["id"].as_str().unwrap(),
                    basis["kind"].as_str().unwrap(),
                    basis["value"].as_str().unwrap()
                ));
            }
        } else if let Some(fields) = value.as_object() {
            for (k, v) in fields {
                lines.push(format!(
                    "{key} · {k} · {}",
                    v.as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| v.to_string())
                ));
            }
        } else if let Some(s) = value.as_str() {
            lines.push(format!("{key} · {s}"));
        }
    }
    lines.join("\n")
}

fn differences(old: &Value, new: &Value) -> Value {
    let mut delta = vec![];
    if old.is_object() {
        for key in old
            .as_object()
            .unwrap()
            .keys()
            .chain(new.as_object().unwrap().keys())
            .collect::<std::collections::BTreeSet<_>>()
        {
            if old[key] != new[key] {
                delta.push(json!({"field":key,"before":old[key],"after":new[key]}))
            }
        }
    }
    json!(delta)
}

use factorium_domain::creation::{IntentV1, ReleaseV1, ScopeV1};

fn release_proposal(d: &Value, scope: ScopeV1, generation: i64, revision: i64) -> Api<ReleaseV1> {
    let c = &d["creator"];
    check(
        c["phase"] == "confirmed"
            && c["conflict"].is_null()
            && c["expired_evidence"] != true
            && c["stale_advice"] != true,
    )?;
    let intent: IntentV1 = serde_json::from_value(c["intent"].clone()).map_err(|_| BAD)?;
    let fit = intent.fit();
    check(fit == c["fit"] && scope.consistent(&intent))?;
    let profile = fit["eligible"]
        .as_array()
        .and_then(|ps| ps.iter().find(|p| p["planning_only"].is_null()))
        .ok_or(S::CONFLICT)?;
    if !json!(scope).as_object().ok_or(BAD)?.values().all(|v| {
        v.as_str()
            .is_some_and(|s| text(s, 350) && discovery::permitted(s))
    }) {
        return Err(BAD);
    }
    let evidence = &c["evidence"];
    let supplied = !evidence.is_null();
    check(
        !supplied
            || (evidence["permission"] == true
                && evidence["expires"].as_u64().is_some_and(|v| v > now())),
    )?;
    Ok(ReleaseV1 {
        schema: "release.v1".into(),
        product: field(d, "id")?.into(),
        revision,
        generation,
        intent,
        scope,
        profile: field(profile, "id")?.into(),
        catalog: field(&fit, "catalog")?.into(),
        basis: if supplied { "excerpt" } else { "hypothesis" }.into(),
        evidence: supplied.then(|| hash(evidence.to_string())),
        advice: hash(c["advice"].to_string()),
    })
}

pub(super) fn draft_release(d: &mut Value, scope: ScopeV1, generation: i64) -> Api<()> {
    let mut release = json!(release_proposal(
        d,
        scope,
        generation,
        d["revision"].as_i64().ok_or(BAD)? + 1
    )?);
    release["subject"] = json!(hash(release.to_string()));
    release["decision"] = json!("proposed");
    d["creator"]["release"] = release;
    Ok(())
}
pub(super) fn decide(
    d: &mut Value,
    subject: &str,
    choice: &str,
    acknowledge: bool,
    generation: i64,
    actor: &str,
) -> Api<()> {
    let r = &d["creator"]["release"];
    check(
        r["subject"] == subject
            && r["decision"] == "proposed"
            && r["revision"] == d["revision"]
            && matches!(choice, "approve" | "decline"),
    )?;
    let scope = serde_json::from_value(r["scope"].clone()).map_err(|_| BAD)?;
    let release = release_proposal(d, scope, generation, d["revision"].as_i64().ok_or(BAD)?)?;
    check(hash(json!(release).to_string()) == subject && (choice == "decline" || acknowledge))?;
    let r = &mut d["creator"]["release"];
    r["decision"] = json!(if choice == "approve" {
        "approved"
    } else {
        "declined"
    });
    r["owner"] = json!(actor);
    r["at"] = json!(now());
    r["acknowledged"] = json!(acknowledge);
    Ok(())
}

/// Verify the complete approved proposal before accepting any design.
pub(super) fn design_release(d: &Value, generation: i64) -> Api<()> {
    let release = &d["creator"]["release"];
    check(release["decision"] == "approved" && release["acknowledged"] == true)?;
    let scope = serde_json::from_value(release["scope"].clone()).map_err(|_| BAD)?;
    let current = release_proposal(
        d,
        scope,
        generation,
        release["revision"].as_i64().ok_or(BAD)?,
    )?;
    check(release["subject"] == hash(json!(current).to_string()))
}

/// Only the confirmed intake may supply requirements. Never source them from
/// evidence text, client-authored labels or the smaller alternative.
pub(super) fn trial_terms(r: &Value) -> Value {
    let mut goals = Vec::new();
    let mut constraints = Vec::new();
    let mut exclusions = r["prior_exclusions"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let mut add = |kind: &str, value: &str, source: &str| {
        let list = match kind {
            "goal" => &mut goals,
            "exclusion" => &mut exclusions,
            _ => &mut constraints,
        };
        let id = format!("{kind}-{}", &hash(value)[..16]);
        if !list.iter().any(|x: &Value| x["id"] == id) {
            list.push(json!({"id":id,"text":value,"source":source}));
        }
    };
    let mut record = |s: &str, source: &str, default: &str| {
        for part in s
            .split_inclusive([';', '\n', '!', '?'])
            .flat_map(|line| line.split(". "))
        {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            let lower = part.to_lowercase();
            let negative = [
                "no ",
                "without ",
                "do not ",
                "don't ",
                "never ",
                "exclude ",
                "must not ",
                "avoid ",
            ]
            .iter()
            .any(|x| lower.starts_with(x));
            if negative || default == "exclusion" {
                add("exclusion", part, source);
            } else {
                if default != "prior" {
                    add(default, part, source);
                }
                if [
                    " no ",
                    " without ",
                    " do not ",
                    " never ",
                    " exclude ",
                    " must not ",
                    " don't ",
                    " avoid ",
                ]
                .iter()
                .any(|x| lower.contains(x))
                {
                    add("exclusion", part, source);
                }
            }
        }
    };
    let note = r["note"].as_str().unwrap_or_default();
    let summary = r["summary"].as_str().unwrap_or_default();
    if note != summary {
        record(note, "note", "prior");
    }
    record(
        summary,
        if note == summary { "note" } else { "summary" },
        "goal",
    );
    for (i, a) in r["answers"].as_array().into_iter().flatten().enumerate() {
        let kind = if r["questions"][i] == "What must the product never do?" {
            "exclusion"
        } else {
            "constraint"
        };
        record(
            a.as_str().unwrap_or_default(),
            &format!("answer-{}", i + 1),
            kind,
        );
    }
    let currency = r["questions"]
        .as_array()
        .and_then(|qs| {
            qs.iter()
                .position(|q| q == "Which currency and rounding rule should apply?")
        })
        .and_then(|i| r["answers"][i].as_str())
        .unwrap_or_default()
        .to_lowercase();
    let currency_words: Vec<_> = currency.split(|c: char| !c.is_alphanumeric()).collect();
    for g in &mut goals {
        let title = g["text"].as_str().unwrap_or_default().to_lowercase();
        let words: Vec<_> = title.split(|c: char| !c.is_alphanumeric()).collect();
        let op = if words.contains(&"split") {
            "split"
        } else if words.iter().any(|w| matches!(*w, "sum" | "total")) {
            "sum"
        } else {
            "save"
        };
        let units = [
            "cents",
            "dollars",
            "grams",
            "kilograms",
            "minutes",
            "hours",
            "meters",
            "liters",
            "euros",
            "yen",
            "items",
        ];
        let unit = units
            .into_iter()
            .find(|u| words.contains(u))
            .or_else(|| {
                units
                    .into_iter()
                    .find(|u| op != "save" && currency_words.contains(u))
            })
            .unwrap_or(if op == "save" { "record" } else { "units" });
        g["operation"] = json!(op);
        g["unit"] = json!(unit);
    }
    json!({"goals":goals,"constraints":constraints,"exclusions":exclusions})
}
