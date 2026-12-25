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
    check(agent == "intake" && c["phase"] == "draft" && c["suggestion"].is_null())?;
    let mut fields = c["intent"].clone();
    fields.as_object_mut().ok_or(BAD)?.remove("quotes");
    let answers: Vec<_> = c["answers"]
        .as_array()
        .ok_or(BAD)?
        .iter()
        .map(|v| json!({"question":v["question"],"answer":v["answer"]}))
        .collect();
    let context = json!({"note":d["note"],"owner_fields":fields,"answers":answers}).to_string();
    check(discovery::permitted(&context))?;
    Ok(context)
}
