//! Only digests of the isolated fictional screens cross into the trial log.
use super::*;

fn digest(v: &Value) -> bool {
    v.as_str().is_some_and(candidate::digest)
}

pub(super) fn observe(b: &mut Value, e: &Value) -> Api<()> {
    let plan = &b["job"]["quality"];
    check(
        b["state"] == "checking"
            && e["seal"] == b["seal"]
            && digest(&e["environment"])
            && e.as_object().is_some_and(|m| m.len() == 6),
    )?;
    let failure = field(e, "failure")?;
    let frames = e["frames"].as_array().ok_or(BAD)?;
    let limits = plan["limits"].as_object().ok_or(BAD)?;
    let metrics = e["metrics"].as_object().ok_or(BAD)?;
    check(metrics.len() == limits.len())?;
    let mut over = false;
    for (k, limit) in limits {
        let n = e["metrics"][k].as_u64().ok_or(BAD)?;
        check(n > 0)?;
        over |= n > limit.as_u64().ok_or(BAD)?;
    }
    let mut pairs = std::collections::HashSet::new();
    let mut images = std::collections::HashMap::new();
    let widths = plan["viewports"].as_array().ok_or(BAD)?;
    let states = plan["states"].as_array().ok_or(BAD)?;
    for frame in frames {
        check(
            frame.as_array().is_some_and(|v| v.len() == 4)
                && widths.iter().any(|w| w[0] == frame[0])
                && states.contains(&frame[1])
                && pairs.insert((&frame[0], &frame[1]))
                && digest(&frame[2])
                && digest(&frame[3])
                && frame[2] != frame[3]
                // Consecutive states may be visually identical (e.g. retry
                // before pressing Enter), but a viewport cannot reuse another
                // viewport's reference or implementation screenshot.
                && [2_usize,3].into_iter().all(|i| {
                    images.insert(&frame[i], &frame[0]).is_none_or(|old|old==&frame[0])
                }),
        )?;
    }
    let at = &e["at"];
    check(if failure == "pass" {
        frames.len() == widths.len() * states.len() && at == &json!([])
    } else {
        at.as_array().is_some_and(|a| a.len() == 2)
            && widths.iter().any(|w| w[0] == at[0])
            && states.contains(&at[1])
    })?;
    b["qa"] = e.clone();
    b["qa_digest"] = json!(hash(e.to_string()));
    if failure != "pass" || over {
        return repair::local_finding(b, if over { "budget" } else { failure });
    }
    b["state"] = json!("reviewing");
    Ok(())
}

pub(super) fn review(b: &mut Value, e: &Value) -> Api<()> {
    let criteria = b["job"]["quality"]["criteria"].as_array().ok_or(BAD)?;
    check(
        b["state"] == "reviewing"
            && e["seal"] == b["seal"]
            && e["qa"] == b["qa_digest"]
            && e["closure"] == b["job"]["correction"]["digest"]
            && e.as_object()
                .is_some_and(|o| o.len() == 4 && o.contains_key("closure"))
            && e["checks"]
                .as_object()
                .is_some_and(|m| m.len() == criteria.len()),
    )?;
    let mut pass = true;
    for key in criteria {
        let key = key.as_str().ok_or(BAD)?;
        let (width, state) = match key {
            "clarity" => (360, "empty"),
            "hierarchy" => (1440, "populated"),
            "legibility" => (768, "long-content"),
            "consistency" => (1440, "success"),
            "responsive" => (360, "populated"),
            "feedback" => (360, "error"),
            "correctness" => (768, "success"),
            _ => return Err(BAD),
        };
        let verdict = &e["checks"][key];
        check(
            verdict.as_array().is_some_and(|v| v.len() == 2)
                && b["qa"]["frames"]
                    .as_array()
                    .ok_or(BAD)?
                    .iter()
                    .any(|f| f[0] == width && f[1] == state && f[3] == verdict[1]),
        )?;
        pass &= verdict[0].as_bool().ok_or(BAD)?;
    }
    b["critique"] = e.clone();
    if !pass || b["job"]["recipe"]["exercise"].is_string() {
        return repair::local_finding(b, "review");
    }
    b["state"] = json!("verified");
    Ok(())
}
