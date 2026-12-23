use super::*;
pub(super) fn brief(s: &Value) -> Value {
    if s["outline"].is_object() {
        return outline::brief(s);
    }
    let a = &s["input"]["answers"];
    let answer = |k: &str, default: &str| {
        a[k].as_str()
            .filter(|v| !v.trim().is_empty() && *v != "Unsure")
            .unwrap_or(default)
            .to_owned()
    };
    let shared = s["scope"] == "shared";
    let bills = s["input"]["note"]
        .as_str()
        .unwrap_or_default()
        .to_lowercase()
        .contains("bill");
    let audience = answer("audience", "Intended user to confirm");
    let outcome = answer(
        "success",
        if bills {
            "Identify unpaid bills without help"
        } else {
            "Complete the proposed task without help"
        },
    );
    let need = answer("pain", s["input"]["note"].as_str().unwrap_or_default());
    let case = s["case"].as_str().unwrap_or_default();
    let (choice, reason) = match case {
        "existing" => (
            "keep",
            "U3 found no advantage over existing options. Avoid switching costs.",
        ),
        "supported" => (
            "define",
            "U1 supports prototyping. One observation cannot establish ongoing demand.",
        ),
        "disputed" => (
            "investigate",
            "U1 and U2 disagree. Compare repeat use before expanding scope.",
        ),
        "outage" => (
            "investigate",
            "The comparison is unavailable. Restore the source or use a bounded experiment.",
        ),
        _ => (
            "investigate",
            "No observed user evidence. Compare the current method before committing.",
        ),
    };
    let object = if bills { "bill" } else { "item" };
    let source = if matches!(case, "supported" | "disputed") {
        "U1"
    } else {
        "hypothesis"
    };
    let features = json!([
    {"id":"F1","bucket":"First release","title":format!("Add a {object}"),"story":format!("As a member of {audience}, I need to record a {object} once."),"source":source,"why":"Start with one reversible entry. Duplicate records would distort progress.","owner":"frontend","days":[1,2],"after":[],"ac":"AC1","pass":"Adding a named record shows it once after reopening.","fail":"Blank or duplicate input leaves the list unchanged."},
    {"id":"F2","bucket":"First release","title":if bills{"Mark paid and undo"}else{"Complete and undo"},"story":format!("As a member of {audience}, I want to see what remains so I can {outcome}."),"source":source,"why":"Make progress visible and recover from mistakes.","owner":"backend","days":[1,3],"after":["F1"],"ac":"AC2","pass":"Completing one of two records leaves one outstanding. Undo restores both.","fail":"Interrupted updates preserve the original state and can be retried."},
    {"id":"F3","bucket":"Later","title":"Shared access","story":"A collaborator can help manage a list.","source":"hypothesis","why":"Needs scoped permissions and security review. Adds an estimated 3–6 days.","owner":"lead","days":[3,6],"after":["F2"],"ac":"AC3","pass":"An invited user sees shared records.","fail":"Revoked users lose access."},
    {"id":"F4","bucket":"Out of scope","title":"External automation","story":"A user can sync an outside service.","source":"hypothesis","why":"Data sharing and recovery risks need a separate feasibility study.","owner":"integration","days":[5,10],"after":["F2"],"ac":"AC4","pass":"Sync imports an item once.","fail":"An unavailable service leaves local data intact."}
    ]);
    let questions: Vec<_> = [
        "audience",
        "pain",
        "workaround",
        "access",
        "success",
        "business",
        "constraints",
    ]
    .into_iter()
    .filter(|k| answer(k, "").is_empty())
    .collect();
    let business = answer("business", "Buyer unknown");
    json!({"schema":"product.v1","choice":choice,"reason":reason,"audience":audience,"need":need,"outcome":outcome,
 "current":answer("workaround","Observe the current workflow first"),"constraints":answer("constraints","Confirm exclusions with the owner"),
 "commercial":format!("{business}. Test adoption through a small opt-in trial. Compare time saved with maintenance effort. Price and willingness to pay remain unverified. Local trial hosting assumption $0, ongoing costs unknown."),
 "position":"Test whether visible progress and undo beat an existing checklist. Manual updates may prevent adoption.",
 "options":if shared{"Paper test 1–2 hours · solo MVP 2–5 days · shared version 5–11 days including permission design"}else{"Paper test 1–2 hours · solo MVP 2–5 days · integration 7–15 days"},
 "measurement":"Product owner records baseline unaided completions using the current method. Proposed one-week trial with five fictional tasks. Require 4/5 unaided completions, improvement over baseline and zero lost records. Stop on data loss or no improvement. Two hours of study time, $0 external spend.",
 "features":features,"questions":questions,"confidence":"Illustrative ranges for one engineer and a local list. Confirm the fit and estimate before building."})
}
pub(super) fn decide(mut s: Value, cmd: &Command, actor: &str, now: i64) -> Api<Value> {
    let choice = cmd.data["choice"].as_str().ok_or(Error::Invalid)?;
    if s["brief"] != brief(&s) || (choice == "fund" && s["brief"]["choice"] != "define") {
        return Err(Error::Conflict);
    }
    let stage = match choice {
        "fund" => "funded",
        "experiment" => "experiment",
        "investigate" => "investigate",
        "stop" | "keep" => "closed",
        _ => return Err(Error::Invalid),
    };
    s["g1"] = decision(&s, cmd, actor, now)?;
    s["stage"] = json!(stage);
    Ok(s)
}
