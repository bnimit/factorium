//! Immutable prompt versions. Changes and tests do not activate a draft.
use super::*;
use axum::extract::State;
use factorium_domain::catalog::{self, role};

async fn history(s: &mut Session<'_>, agent: &str) -> Api<Value> {
    let base = role(agent).map_err(|_| BAD)?;
    let existing: Option<Value> =
        sqlx::query_scalar("SELECT sealed FROM agent_prompts WHERE agent=$1")
            .bind(agent)
            .fetch_optional(&mut *s.tx)
            .await
            .map_err(offline)?;
    if let Some(v) = existing {
        return previews::decode(s.app, &format!("prompt/{agent}"), &v);
    }
    Ok(
        json!({"revision":0,"active":0,"epoch":0,"versions":[{"text":base["system_prompt"],"approved":true,"tested":true}]}),
    )
}
pub(super) async fn active(s: &mut Session<'_>, agent: &str) -> Api<(String, String)> {
    let h = history(s, agent).await?;
    let index = h["active"].as_u64().ok_or(BAD)? as usize;
    let raw = field(&h["versions"][index], "text")?;
    let instruction = format!(
        "{}\n{}",
        catalog::CATALOG["shared_instruction"].as_str().ok_or(BAD)?,
        raw
    );
    Ok((
        hash(json!([agent, index, h["epoch"], instruction]).to_string()),
        instruction,
    ))
}
pub(super) async fn read(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path(agent): Path<String>,
) -> Api<Json<Value>> {
    let (mut s, _, role) = agents::access(&app, &h, &["admin", "reviewer"]).await?;
    let mut out = history(&mut s, &agent).await?;
    out["roles"] = Value::Array(
        catalog::CATALOG["agents"]
            .as_array()
            .ok_or(BAD)?
            .iter()
            .map(|a| json!({"id":a["id"],"name":a["name"]}))
            .collect(),
    );
    out["reviewer"] = json!(role == "reviewer");
    out["valid_for"] = json!(s.until.saturating_sub(now()));
    s.finish(out).await
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Edit {
    action: String,
    revision: u64,
    version: usize,
    text: Option<String>,
}

pub(super) async fn edit(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path(agent): Path<String>,
    Json(a): Json<Edit>,
) -> Api<Json<Value>> {
    let required = if a.action == "approve" {
        "reviewer"
    } else {
        "admin"
    };
    let (mut s, who, _) = agents::access(&app, &h, &[required]).await?;
    let mut v = history(&mut s, &agent).await?;
    check(v["revision"] == a.revision && v["versions"].get(a.version).is_some())?;
    let current = &v["versions"][a.version];
    match a.action.as_str() {
        "draft" => {
            let raw = a.text.ok_or(BAD)?;
            if !text(&raw, 2000) || !discovery::permitted(&raw) || raw.contains(['{', '}']) {
                return Err(BAD);
            }
            let list = v["versions"].as_array_mut().ok_or(BAD)?;
            check(list.len() < 64)?;
            list.push(json!({"text":raw,"tested":false,"approved":false,"author":who}));
        }
        "test" => {
            check(current["approved"] == false)?;
            let result = catalog::evaluate(&agent, field(current, "text")?).map_err(|_| BAD)?;
            check(result["passed"] == true)?;
            v["versions"][a.version]["tested"] = json!(true);
            v["versions"][a.version]["checks"] = result["trials"].clone();
        }
        "approve" => {
            check(
                current["tested"] == true
                    && current["approved"] == false
                    && current["author"] != who,
            )?;
            v["versions"][a.version]["approved"] = json!(true);
            v["versions"][a.version]["reviewer"] = json!(who);
        }
        "activate" | "rollback" => {
            check(current["approved"] == true && v["active"] != a.version)?;
            if a.action == "rollback" {
                check(a.version == 0 || current["used"] == true)?;
            }
            v["versions"][a.version]["used"] = json!(true);
            v["active"] = json!(a.version);
            v["epoch"] = json!(a.revision + 1);
        }
        _ => return Err(BAD),
    }
    v["revision"] = json!(a.revision + 1);
    let blob = app.vault.seal(&format!("prompt/{agent}"), &v.to_string())?;
    let p = &app.policy;
    sqlx::query("INSERT INTO agent_prompts(tenant,project,owner,agent,sealed) VALUES($1,$2,$3,$4,$5) ON CONFLICT(tenant,project,owner,agent) DO UPDATE SET sealed=excluded.sealed")
        .bind(&p.tenant).bind(&p.project).bind(&p.operator).bind(&agent).bind(json!(blob)).execute(&mut *s.tx).await.map_err(offline)?;
    audit(
        &mut s.tx,
        &who,
        &format!("prompt.{}", a.action),
        &hash(json!([agent, a.version, v]).to_string()),
    )
    .await?;
    s.finish(v).await
}

pub(super) async fn turn(
    s: &mut Session<'_>,
    agent: &str,
    creating: bool,
) -> Api<(String, String)> {
    let (base, instruction) = active(s, agent).await?;
    if !creating {
        return Ok((base, instruction));
    }
    let instruction = format!("{instruction} {}", creator(agent)?);
    let digest = hash(json!(["creator.v1", base, instruction]).to_string());
    Ok((digest, instruction))
}

fn creator(agent: &str) -> Api<&'static str> {
    match agent {
        "backend" | "frontend" | "integration" => Ok(
            "For a reviewed work task produce only the assigned offline files. For source-change.v1 or source-repair.v1 return a single JSON object in next with the same path and corrected source. Never change dependencies, tests owned by the evaluator or build plumbing.",
        ),
        "review" => Ok(
            "Independently critique source against the public contract, including exclusions and safety. No tools. In next return a JSON object with a short reason and finding equal to clear, concern or critical. Never certify a build.",
        ),
        "docs" => Ok("Use only the public acceptance contract. No execution or external tools."),
        "design" => Ok(
            "Propose an inert single-record design respecting exclusions. In next return JSON encoded strings title, navigation (tabs or steps), field, action, records, empty and error. Distinct accessible labels, no code or links.",
        ),
        "lead" => Ok(
            "When given work-request.v1 plan tasks instead of a schema. Otherwise in next return an encoded JSON object of strings entity and property (identifiers), format (text or count), storage (indexeddb), write (add), read (list). No other operations.",
        ),
        "qa" => Ok(
            "In next return a JSON-encoded array of one object of strings id AC1, requirement R1, method save_reload, severity critical, owner qa, input, expected equal to input, error matching design, boundary (one character for text or zero for count), negative (empty for text or -1 for count). Only public examples. Refuse unverifiable behavior.",
        ),
        "market" => Ok(
            "Suggest one alternative to building. No invented demand or sources. In next return encoded JSON with proposal (string), uncertainty (string), quote (copy supplied quote exactly, otherwise null).",
        ),
        "research" => Ok(
            "Suggest a non-leading user validation question. Do not claim users were interviewed. In next return encoded JSON with proposal (string), uncertainty (string), quote (copy supplied quote exactly, otherwise null).",
        ),
        "feasibility" => Ok(
            "Identify one unresolved risk for the proposed single-device browser app. In next return encoded JSON with proposal (string), uncertainty (string), quote (copy supplied quote exactly, otherwise null).",
        ),
        "product" => Ok(
            "Suggest the smallest useful release consistent with reviewed input. Respect exclusions. No demand claims. In next return encoded JSON with proposal (object of strings requirement, example, success, lifecycle, deferred), uncertainty (string), quote (copy supplied quote exactly, otherwise null).",
        ),
        "intake" => Ok(
            "Interpret the original note and answers. Preserve explicit edits, negatives, devices and privacy. Ask only the single most consequential unresolved question. In next return encoded JSON with summary, question, why, conflict (empty if none) and quotes (1 to 4 objects with start, end and text from the note, zero-based Unicode scalar offsets, exclusive end). Never invent facts or offer unrelated example tasks.",
        ),
        _ => Err(BAD),
    }
}
