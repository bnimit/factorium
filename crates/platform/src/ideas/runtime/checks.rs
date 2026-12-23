//! Fixed expectations are independent of the generator and never run against owner rows.
use super::*;
use factorium_domain::catalog::hash;

pub(in crate::ideas) fn run(task: &Task, spec: &Value, layout: &Layout, revision: &str) -> Value {
    let seed = hash(json!(seeds(spec)).to_string());
    let mut tests = exercise(task.mode, spec, apply);
    if layout.week {
        let days = [
            "2026-05-12",
            "2026-05-13",
            "2026-05-17",
            "2026-05-18",
            "2026-05-14",
        ];
        let mut rows = Vec::new();
        for (i, d) in days.iter().enumerate() {
            let mut r = Row::new(format!("r{i}"), "Example".into());
            r.due = Some(d.to_string());
            r.closed = i == 4;
            rows.push(r);
        }
        let today = NaiveDate::from_ymd_opt(2026, 5, 13).unwrap();
        let actual: Vec<_> = rows
            .iter()
            .filter(|r| r.in_week(today))
            .map(|r| r.id.as_str())
            .collect();
        tests.push(("AC4","Start on Wed 13 May 2026. Include today and Sunday, exclude Tuesday, next Monday and closed entries.",actual==["r1","r2"]));
    }
    Value::Array(tests.into_iter().map(|(id,steps,pass)|json!({"id":id,"steps":steps,"status":if pass{"passed"}else{"failed"},"revision":revision,"suite":"studio.checks.v1","seed":seed,"runtime":spec["format"]})).collect())
}

type Step = (&'static str, &'static str, bool);
type Engine = fn(Mode, &Value, &mut Vec<Row>, Action, i64) -> Check<()>;
fn exercise(mode: Mode, spec: &Value, engine: Engine) -> Vec<Step> {
    let mut rows = seeds(spec);
    let add = |name: &str| Action::Add {
        name: name.into(),
        due: (mode == Mode::Track).then(|| "2026-05-12".into()),
    };
    let book = |start: &str, end: &str| Action::Reserve {
        resource: "s0".into(),
        person: "Ari".into(),
        start: format!("2026-05-13T{start}:00Z"),
        end: format!("2026-05-13T{end}:00Z"),
    };
    let first = || match mode {
        Mode::Track => add("Ari"),
        Mode::Loan => Action::Lend {
            resource: "s0".into(),
            person: "Ari".into(),
            due: "2026-05-12".into(),
        },
        Mode::Reserve => book("10:00", "11:00"),
    };
    let mut n = 0;
    let mut step = |rows: &mut Vec<Row>, cmd| {
        n += 1;
        engine(mode, spec, rows, cmd, n)
    };
    let created = step(&mut rows, first()).is_ok()
        && rows.last().is_some_and(|r| {
            r.id == "r1"
                && r.name == "Ari"
                && !r.closed
                && if mode == Mode::Reserve {
                    r.start.as_deref() == Some("2026-05-13T10:00:00Z")
                        && r.end.as_deref() == Some("2026-05-13T11:00:00Z")
                } else {
                    r.due.as_deref() == Some("2026-05-12")
                }
        });
    let frozen = json!(rows);
    let (bad, reason, negative) = match mode {
        Mode::Loan => (
            first(),
            "already_lent",
            "Try lending the first item twice. Refuse the second loan.",
        ),
        Mode::Reserve => (
            book("10:30", "11:30"),
            "overlap",
            "Try 10:30–11:30 in the same room. Reject overlap, allow 11–12.",
        ),
        Mode::Track => (
            add("ARI"),
            "duplicate_name",
            "Try ARI again with different capitalization. Reject the duplicate.",
        ),
    };
    let conflict = step(&mut rows, bad) == Err(reason) && json!(rows) == frozen;
    let boundary = if mode == Mode::Reserve {
        step(&mut rows, book("11:00", "12:00")).is_ok()
            && step(&mut rows, book("13:00", "13:00")) == Err("invalid_interval")
    } else {
        step(&mut rows, add("")) == Err("invalid_label")
    };
    let unique = if mode == Mode::Track {
        true
    } else {
        let name = rows[0].name.clone();
        step(&mut rows, add(&name)) == Err("duplicate_name")
    };
    let close = || Action::Close { id: "r1".into() };
    let recovered = step(&mut rows, close()).is_ok()
        && step(&mut rows, close()) == Err("not_active")
        && rows.iter().any(|r| r.id == "r1" && r.closed)
        && step(
            &mut rows,
            if mode == Mode::Track {
                add("Next")
            } else {
                first()
            },
        )
        .is_ok();
    vec![
        (
            "AC1",
            if mode == Mode::Reserve {
                "Book 10–11 UTC for Ari. Verify both times."
            } else {
                "Enter Ari, due 12 May 2026. Verify the saved date."
            },
            created,
        ),
        ("AC2", negative, conflict && boundary && unique),
        (
            "AC3",
            "Close the first entry. Reject another close and allow a fresh entry.",
            recovered,
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frozen_case_detects_disabled_conflict_guard() {
        fn broken(
            mode: Mode,
            spec: &Value,
            rows: &mut Vec<Row>,
            action: Action,
            n: i64,
        ) -> Check<()> {
            if matches!(action, Action::Reserve { .. }) && n == 2 {
                return Ok(());
            }
            apply(mode, spec, rows, action, n)
        }
        let t=serde_json::from_value::<Task>(json!({"mode":"reserve","record":"Desk","rule":"overlap","audience":"Staff","outcome":"Avoid conflicts"})).unwrap();
        let spec = definition(&t);
        assert!(exercise(t.mode, &spec, apply).iter().all(|s| s.2));
        assert!(!exercise(t.mode, &spec, broken)[1].2);
    }
}
