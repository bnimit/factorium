//! A task is private until the owner shares a confirmed revision for discovery.
use super::*;

#[derive(Serialize, Deserialize, PartialEq, Debug, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub(super) enum Mode {
    Loan,
    Reserve,
    Track,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub(super) struct Task {
    pub mode: Mode,
    pub record: String,
    audience: String,
    outcome: String,
    rule: String,
}

pub(super) fn label(text: &str, len: usize) -> bool {
    let clean = text.trim();
    clean == text
        && !clean.is_empty()
        && !clean.eq_ignore_ascii_case("unsure")
        && safe(clean, len)
        && !clean.contains(['<', '>', '{', '}', '`'])
        && !clean.contains("://")
        && !clean.to_lowercase().contains("javascript:")
        && !clean.chars().any(char::is_control)
}

impl Task {
    pub fn parse(data: &Value) -> Api<Self> {
        let task: Self = serde_json::from_value(data.clone()).map_err(|_| Error::Invalid)?;
        let expected = match task.mode {
            Mode::Loan => "one",
            Mode::Reserve => "overlap",
            Mode::Track => "unique",
        };
        if task.rule != expected
            || !label(&task.record, 48)
            || !label(&task.audience, 160)
            || !label(&task.outcome, 240)
        {
            return Err(Error::Invalid);
        }
        Ok(task)
    }

    pub(super) fn checks(&self) -> Value {
        let r = &self.record;
        let (action, pass, conflict, view, filter) = match self.mode {
            Mode::Loan => (
                "Lend",
                "A borrower and due date survive reopening.",
                "A second active loan for the same record is refused.",
                "Overdue",
                "Only unreturned loans due before today appear.",
            ),
            Mode::Reserve => (
                "Reserve",
                "The booking retains the guest, start and end.",
                "Overlapping reservations for the same record are refused. Adjacent times are allowed.",
                "Schedule",
                "A cancelled booking frees its time slot.",
            ),
            Mode::Track => (
                "Track",
                "A named item retains its due date and status.",
                "Blank or duplicate names are refused.",
                "Overdue",
                "Completing an item removes it from the overdue list.",
            ),
        };
        json!([
            {"id":"AC1","title":format!("{action} · {r}"),"expect":pass},
            {"id":"AC2","title":"Prevent conflicts","expect":conflict},
            {"id":"AC3","title":view,"expect":filter}
        ])
    }
}

fn matches_sample(s: &Value) -> bool {
    let library: Value =
        serde_json::from_str(factorium_experiment::ideas::STUDIO).expect("studio library");
    let sample = &library["sample"];
    s["input"]["note"] == sample["note"]
        && s["outline"]["task"] == sample["task"]
        && s["input"]["answers"] == json!({})
        && s["input"]["kind"] != "change"
        && s["input"]["summary"] == ""
        && s["input"]["linked"].is_null()
}

pub(super) fn draft(mut s: Value, b: &Command) -> Api<Value> {
    let t = Task::parse(&b.data["task"])?;
    let relation = match t.mode {
        Mode::Loan => "A loan links one record to a borrower and a due date.",
        Mode::Reserve => "A booking links one record to a guest and a time interval.",
        Mode::Track => "Each item has its own status and due date.",
    };
    s["outline"] = json!({"format":"studio.task.v1","task":t,"checks":t.checks(),"relation":relation,
        "exclusions":"Single operator, fictional data only. No other users, messages, payments or integrations."});
    s["outline"]["sample"] = json!(matches_sample(&s));
    Ok(s)
}

pub(super) fn admit(s: &mut Value, b: &Command, case: &str) -> Api<()> {
    let t = Task::parse(&s["outline"]["task"])?;
    if b.data["confirmed"] != true
        || b.data["subject"] != hash(s.to_string())
        || s["outline"]["checks"] != t.checks()
        || !(case == "studio-missing" || (case == "studio-loan" && matches_sample(s)))
    {
        return Err(Error::Invalid);
    }
    s["scope"] = json!("solo");
    Ok(())
}

pub(super) fn brief(s: &Value) -> Value {
    let o = &s["outline"];
    let t = &o["task"];
    let supported = s["case"] == "studio-loan" && matches_sample(s);
    let features:Vec<_>=o["checks"].as_array().expect("saved task checks").iter().enumerate().map(|(i,c)|json!({
        "id":format!("F{}",i+1),"ac":c["id"],"bucket":"Preview","title":c["title"],"story":t["outcome"],
        "pass":c["expect"],"fail":"Any deviation needs review.","why":o["relation"],
        "source":if supported {"Fictional walkthrough"} else {"Creator hypothesis"}
    })).collect();
    json!({"schema":"studio.brief.v1","choice":if supported {"define"} else {"investigate"},
        "reason":if supported {"A matching fictional study supports a simulated definition decision only."} else {"Demand is unknown. Try a limited experiment before seeking funding."},
        "need":s["input"]["note"], "audience":t["audience"],"outcome":t["outcome"],"current":"Compare a paper register and a spreadsheet.",
        "constraints":o["exclusions"],"commercial":"No evidence of willingness to pay.","position":o["relation"],
        "measurement":"Try the confirmed task without assistance.","options":"Local trial · $0","confidence":"Demand unverified.",
        "features":features,"questions":[]})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_matching_rules_and_fictional_scope() {
        for (mode, rule) in [("loan", "one"), ("reserve", "overlap"), ("track", "unique")] {
            let mut value = json!({"mode":mode,"record":"Item","audience":"Team","outcome":"Check status","rule":rule});
            let Ok(t) = Task::parse(&value) else {
                panic!("valid task")
            };
            assert_eq!(t.checks()[2]["id"], "AC3");
            for bad in ["unsure", "allow", ""] {
                value["rule"] = json!(bad);
                assert!(Task::parse(&value).is_err());
            }
        }
        for bad in ["", "Unsure", "<img>", "https://example.org", "ghp_hidden"] {
            assert!(!label(bad, 64));
        }
    }
}
