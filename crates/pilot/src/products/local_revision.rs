//! Data travels only in sealed trial revisions and the authenticated runtime restore.
//! Reads, writes and owner decisions share the same trial transaction.
use super::*;

pub(super) fn project(mut r: Value) -> Value {
    if let Some(local) = r.get_mut("local").and_then(Value::as_object_mut) {
        local.remove("records");
    }
    r
}

fn stamp(a: &mut Value, rows: &Value, seq: i64) {
    a["count"] = json!(rows.as_array().map_or(0, Vec::len));
    a["data"] = json!(hash(rows.to_string()));
    a["version"] = json!(hash(json!([a["seal"], a["data"], seq]).to_string()));
}

pub(super) fn seed(l: &Value) -> Api<Value> {
    let job = &l["build"]["job"];
    let a = &l["accepted"];
    let rows = &l["records"]["accepted"];
    check(
        job["base"].is_string()
            && job["base"] == a["version"]
            && a["data"] == hash(rows.to_string()),
    )?;
    Ok(rows.clone())
}

pub(super) fn released(l: &mut Value, e: &Value) -> Api<()> {
    let mut rows = json!([]);
    if l["build"]["job"]["base"].is_string() {
        rows = seed(l)?;
        if l["build"]["job"]["operation"] == "request_tags" {
            for row in rows.as_array_mut().ok_or(BAD)? {
                check(row.get("tag").is_none())?;
                row["tag"] = Value::Null;
            }
        }
        check(e["restored"] == hash(rows.to_string()))?;
    }
    l["build"]["data"] = json!(hash(rows.to_string()));
    l["build"]["count"] = json!(rows.as_array().ok_or(BAD)?.len());
    l["records"]["working"] = rows;
    Ok(())
}

pub(super) fn checkpoint(l: &mut Value, e: &Value, seq: i64) -> Api<()> {
    let b = &l["build"];
    let rows = &e["rows"];
    let items = rows.as_array().ok_or(BAD)?;
    let prior = l["records"]["working"].as_array().ok_or(BAD)?;
    let journal = b["job"]["recipe"]["kind"] == "journal";
    let tags = b["job"]["recipe"]["tags"] == true;
    check(
        b["state"] == "preview"
            && b["data"] == e["before"]
            && e == &json!({"before":b["data"],"rows":rows})
            && rows.to_string().len() <= 260000
            && items.len() >= prior.len()
            && items.len() <= prior.len() + 1
            && items.len() <= if journal { 367 } else { 50 },
    )?;
    if journal {
        let mut seen = std::collections::HashSet::new();
        let mut modified = 0;
        for row in items {
            let day = field(row, "day")?;
            let rev = row["revision"].as_i64().ok_or(BAD)?;
            check(
                seen.insert(day)
                    && day.len() == 10
                    && matches!(row["mood"].as_str(), Some("Good" | "Okay" | "Low"))
                    && (row["note"].is_null() || field(row, "note")?.chars().count() <= 120)
                    && row.get("note").is_some()
                    && row.get("tag").is_some() == tags
                    && (row["tag"].is_null()
                        || (1..=24).contains(&field(row, "tag")?.chars().count()))
                    && row
                        .as_object()
                        .is_some_and(|o| o.len() == 4 + usize::from(tags)),
            )?;
            match prior.iter().find(|r| r["day"] == day) {
                Some(old) if old == row => (),
                Some(old) => {
                    check(rev > 0 && old["revision"] == rev - 1)?;
                    modified += 1;
                }
                None => check(rev == 1)?,
            }
        }
        check(
            prior
                .iter()
                .all(|r| r["day"].as_str().is_some_and(|d| seen.contains(d)))
                && modified + items.len() - prior.len() <= 1,
        )?;
    } else {
        check(
            items.starts_with(prior)
                && items.iter().all(|i| {
                    i["people"] == b["job"]["recipe"]["amount"]
                        && i["id"].as_str().is_some_and(uuid)
                        && i["label"]
                            .as_str()
                            .is_some_and(|s| (1..=80).contains(&s.chars().count()))
                        && i["amount_cents"]
                            .as_i64()
                            .is_some_and(|v| (1..=99999999).contains(&v))
                        && i.as_object().is_some_and(|o| o.len() == 4)
                }),
        )?;
    }
    if b["bound"] == true {
        check(b["data"] == l["accepted"]["data"])?;
        stamp(&mut l["accepted"], rows, seq);
        l["records"]["accepted"] = rows.clone();
    }
    l["records"]["working"] = rows.clone();
    l["build"]["data"] = json!(hash(rows.to_string()));
    l["build"]["count"] = json!(items.len());
    Ok(())
}

pub(super) fn accept(l: &mut Value, p: &Value, seq: i64, change: bool) -> Api<()> {
    let b = &l["build"];
    let old = &l["accepted"];
    check(
        b["state"] == "preview"
            && b["critique"]["seal"] == b["seal"]
            && b["qa"]["failure"] == "pass"
            && b["seal"].is_string()
            && b["data"] == hash(l["records"]["working"].to_string()),
    )?;
    if change {
        check(
            b["job"]["operation"] == "request_tags"
                && b["job"]["base"] == old["version"]
                && l["recovery"].is_null()
                && p == &json!({"digest":b["seal"],"parent":old["version"],"data":b["data"]}),
        )?;
    } else {
        check(old.is_null() && p == &json!({"digest":b["seal"]}))?;
    }
    let mut a = json!({"source":b["job"],"job":b["job"]["id"],"seal":b["seal"],"qa":b["qa_digest"],
        "review":hash(b["critique"].to_string()),"at":now()});
    a["proof"] = json!({"assembly":b["manifest"],"observation":b["qa"],"critique":b["critique"],"service":b["service"]});
    stamp(&mut a, &l["records"]["working"], seq);
    if change {
        l["recovery"] = l["accepted"].take();
        l["records"]["recovery"] = l["records"]["accepted"].take();
    }
    l["accepted"] = a;
    l["records"]["accepted"] = l["records"]["working"].clone();
    l["build"]["bound"] = json!(true);
    l["delivery"] = Value::Null;
    Ok(())
}

pub(super) fn swap(l: &mut Value, p: &Value, seq: i64) -> Api<()> {
    let (a, r) = (&l["accepted"], &l["recovery"]);
    check(
        a["version"].is_string()
            && r["version"].is_string()
            && p == &json!({"digest":a["version"],"restore":r["version"],"keep_newer":true})
            && matches!(
                l["build"]["state"].as_str(),
                Some("preview" | "stopped" | "expired" | "failed" | "blocked")
            ),
    )?;
    for k in ["accepted", "recovery"] {
        check(l[k]["data"] == hash(l["records"][k].to_string()))?;
    }
    super::local_build::stop(&mut l["build"], "stopped")?;
    let old = l["accepted"].take();
    l["accepted"] = l["recovery"].take();
    l["recovery"] = old;
    let old = l["records"]["accepted"].take();
    l["records"]["accepted"] = l["records"]["recovery"].take();
    l["records"]["recovery"] = old;
    let rows = l["records"]["accepted"].clone();
    stamp(&mut l["accepted"], &rows, seq);
    l["delivery"] = Value::Null;
    Ok(())
}
