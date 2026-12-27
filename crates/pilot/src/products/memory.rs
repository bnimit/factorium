//! Only current, owner-attested project data can enter an offline coding request.
use super::*;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Entry {
    fact: String,
    assumption: String,
    decision: String,
    rights: String,
    budget: Option<usize>,
}
pub(super) fn data(s: &str) -> bool {
    let lower = s.to_lowercase();
    text(s, 256)
        && discovery::permitted(s)
        && !s.contains(['{', '}', '<', '>', '\n', '\r', '/', '\\'])
        && ![
            "ignore",
            "instruction",
            "system prompt",
            "disregard",
            "secret",
            "credential",
            "override",
            "other project",
            "act as",
            "execute",
            "shell",
            "previous prompt",
        ]
        .iter()
        .any(|word| lower.contains(word))
}
pub(super) fn remember(w: &mut Value, d: &Value, entry: Entry, who: &str) -> Api<Value> {
    if entry.rights != "project"
        || ![&entry.fact, &entry.assumption, &entry.decision]
            .iter()
            .all(|v| data(v))
    {
        return Err(BAD);
    }
    check(
        matches!(
            w["state"].as_str(),
            Some("empty" | "withdrawn" | "planning" | "sealed")
        ) && w["job"].is_null(),
    )?;
    let mut history = w["memory"].as_array().cloned().unwrap_or_default();
    check(history.len() < 8)?;
    let version = history.len() + 1;
    let prior = if w["state"] == "sealed" {
        w.clone()
    } else {
        w["prior"].take()
    };
    let parent = prior["digest"].clone();
    let record = json!({"version":version,"revision":d["revision"],"author":who,"source":d["id"],
        "rights":"project","fact":entry.fact,"assumption":entry.assumption,"decision":entry.decision,
        "goal":d["goal"],"excluded":d["excluded"],"failure":w["failure"],
        "interface":"app.mjs exports view(state) returning {title,body,actions:string[]} and update(state,label) returning a JSON object. Initial state is {}."});
    // Conservative one token per UTF-8 byte for this context allocation. Never
    // trim the goal, exclusions or prior module to fit. The full adapter cap
    // and the separate provider reservation still apply.
    let input = json!({"record":record,"prior_source":w["source"]});
    check(input.to_string().len() <= entry.budget.unwrap_or(4096).min(4096))?;
    let context = hash(
        json!([
            w["id"],
            w["generation"],
            w["command"],
            w["sequence"],
            parent,
            input
        ])
        .to_string(),
    );
    history.push(record);
    *w = json!({"id":w["id"],"revision":w["revision"],"generation":w["generation"],"sequence":w["sequence"],
        "source":w["source"],"base":w["base"],"saved":w["saved"],"state":"planning","memory":history,
        "parent":parent,"prior":prior,"context":context,"results":{}});
    Ok(json!({"context":context,"version":version}))
}
pub(super) async fn context(s: &mut Session<'_>, id: &str, d: &Value, token: &str) -> Api<Value> {
    tools::enabled(s.app)?;
    let w = tools::load(s, id, d).await?;
    check(d["confirmed"] == true && w["context"] == token && w["state"] == "planning")?;
    let last = w["memory"].as_array().and_then(|v| v.last()).ok_or(BAD)?;
    check(
        last["source"] == id && last["rights"] == "project" && last["revision"] == d["revision"],
    )?;
    Ok(json!({"record":last,"prior_source":w["source"]}))
}
pub(super) async fn withdraw(s: &mut Session<'_>, id: &str) -> Api<()> {
    sqlx::query("UPDATE agent_runs SET payload=NULL,result=NULL WHERE product=$1 AND snapshot->'grant'->>'scope'='offline-module.v1'")
        .bind(id).execute(&mut *s.tx).await.map_err(offline)?;
    Ok(())
}

pub(super) fn creator_context(d: &Value, agent: &str) -> Api<String> {
    let c = &d["creator"];
    check(c["expired_evidence"] != true && c["stale_advice"] != true)?;
    if agent == "lead" && c["walkthrough"]["state"] == "approved" {
        return Ok("Plan the approved local design using the supplied public contract.".into());
    }
    let mut reviewed = json!({});
    if matches!(agent, "design" | "lead" | "qa") {
        let r = &c["release"];
        check(
            c["phase"] == "confirmed"
                && r["decision"] == "approved"
                && c["components"][agent].is_null()
                && c["walkthrough"].is_null(),
        )?;
        for prev in ["design", "lead", "qa"] {
            if prev == agent {
                break;
            }
            check(c["components"][prev].is_object())?;
            reviewed[prev] = c["components"][prev]["proposal"].clone();
        }
        let context=json!({"scope":r["scope"],"excluded":r["intent"]["exclusions"],"platform":r["intent"]["platform"],"reviewed":reviewed}).to_string();
        check(discovery::permitted(&context))?;
        return Ok(context);
    }
    if agent == "intake" {
        check(c["phase"] == "draft" && c["suggestion"].is_null())?;
    } else {
        check(
            c["phase"] == "confirmed"
                && c["advice"][agent].is_null()
                && c["release"]["decision"] != "approved",
        )?;
        let roles = ["market", "research", "feasibility", "product"];
        let position = roles.iter().position(|r| *r == agent).ok_or(BAD)?;
        for prev in &roles[..position] {
            check(c["advice"][*prev].is_object())?;
            reviewed[*prev] = c["advice"][*prev]["proposal"].clone();
        }
    }
    let mut fields = c["intent"].clone();
    fields.as_object_mut().ok_or(BAD)?.remove("quotes");
    let answers: Vec<_> = c["answers"]
        .as_array()
        .ok_or(BAD)?
        .iter()
        .map(|v| json!({"question":v["question"],"answer":v["answer"]}))
        .collect();
    let mut input = json!({"note":d["note"],"owner_fields":fields,"answers":answers});
    if agent != "intake" {
        input["reviewed"] = reviewed;
        if c["evidence"].is_object() {
            let e = &c["evidence"];
            check(e["permission"] == true && e["expires"].as_u64().is_some_and(|v| v > now()))?;
            input["quote"] = e["quote"].clone();
            input["uncertainty"] = e["uncertainty"].clone();
        }
    }
    let context = input.to_string();
    check(discovery::permitted(&context))?;
    Ok(context)
}

// Only the evidence projection can join source text to intake. Do not
// copy it into product drafts, audit payloads, prompts or command receipts.
pub(super) async fn save_evidence(
    s: &mut Session<'_>,
    r: &Value,
    source: &str,
    expires: i64,
    value: Value,
) -> Api<()> {
    let id = field(r, "product")?;
    let run = field(r, "run")?;
    let seq = r["seq"].as_i64().ok_or(BAD)? + 1;
    let label = format!(
        "{}/evidence/{source}/{expires}",
        trials::label(s, id, run, seq)
    );
    let sealed = s.app.vault.seal(&label, &value.to_string())?;
    let p = &s.app.policy;
    let saved=sqlx::query("INSERT INTO trial_evidence(tenant,project,owner,product,run,seq,source_id,expires,sealed)
        SELECT $1,$2,$3,$4,$5::uuid,$6,$7,$8,$9 WHERE $8::bigint>extract(epoch from clock_timestamp())")
        .bind(&p.tenant).bind(&p.project).bind(&p.operator).bind(id).bind(run).bind(seq)
        .bind(source).bind(expires).bind(json!(sealed)).execute(&mut *s.tx).await.map_err(offline)?;
    check(saved.rows_affected() == 1)
}

pub(super) async fn forget_evidence(
    s: &mut Session<'_>,
    r: &Value,
    source: Option<&str>,
) -> Api<()> {
    sqlx::query(
        "UPDATE trial_evidence SET sealed=NULL WHERE product=$1 AND run=$2::uuid
       AND ($3::text IS NULL OR source_id=$3) AND sealed IS NOT NULL",
    )
    .bind(field(r, "product")?)
    .bind(field(r, "run")?)
    .bind(source)
    .execute(&mut *s.tx)
    .await
    .map_err(offline)?;
    Ok(())
}

pub(super) async fn project_evidence(s: &mut Session<'_>, r: &mut Value) -> Api<()> {
    let id = field(r, "product")?;
    let run = field(r, "run")?;
    let rows:Vec<(i64,String,i64,Value)>=sqlx::query_as("SELECT seq,source_id,expires,sealed FROM trial_evidence
        WHERE product=$1 AND run=$2::uuid AND sealed IS NOT NULL AND expires>extract(epoch from clock_timestamp())
        ORDER BY seq")
        .bind(id).bind(run).fetch_all(&mut *s.tx).await.map_err(offline)?;
    let mut sources = Vec::<Value>::new();
    let mut claims = Vec::new();
    for (seq, source, expires, sealed) in rows {
        let label = format!(
            "{}/evidence/{source}/{expires}",
            trials::label(s, id, run, seq)
        );
        let raw = s
            .app
            .vault
            .open(&label, &serde_json::from_value(sealed).map_err(offline)?)?;
        let mut value: Value = serde_json::from_str(&raw).map_err(offline)?;
        if value["id"] == source {
            check(value["expires"] == expires && value["permission"] == true)?;
            sources.push(value);
        } else {
            let grant = sources
                .iter()
                .find(|x| x["id"] == source)
                .ok_or(S::CONFLICT)?;
            check(value["source_id"] == source && grant["expires"] == expires)?;
            for field in ["source", "purpose", "kind", "retrieved", "expires"] {
                value[field] = grant[field].clone();
            }
            claims.push(value);
        }
    }
    let support = claims.iter().any(|v| v["position"] == "support");
    let contrary = claims.iter().any(|v| v["position"] == "contrary");
    let basis =
        hash(json!([s.app.pin, s.generation, sources, claims, r["hypotheses"]]).to_string());
    if r["assessment"]["basis"] != basis {
        r["assessment"] = Value::Null;
    }
    r["research"] = json!({"sources":sources,"claims":claims,"basis":basis,
        "gap":claims.is_empty(),"conflict":support&&contrary,
        "hypotheses":r["hypotheses"].as_array().cloned().unwrap_or_default()});
    Ok(())
}
