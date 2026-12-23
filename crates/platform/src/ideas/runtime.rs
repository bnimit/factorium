//! The only accepted definitions are compiled locally from the confirmed task.
pub(super) mod checks;
use super::outline::{Mode, Task, label};
use chrono::{DateTime, NaiveDate, SecondsFormat};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::LazyLock;

static LIBRARY: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../../config/studio-runtime.json"))
        .expect("reviewed preview templates")
});
pub(super) const MAX_BYTES: usize = 128 * 1024;
const MAX_ROWS: usize = 500;
pub(super) fn definition(task: &Task) -> Value {
    let mode = json!(task.mode);
    json!({"format":LIBRARY["version"],"task":task,"app":LIBRARY["templates"][mode.as_str().unwrap()],"zone":"UTC"})
}
fn within_limits(app: &Value, bytes: usize) -> bool {
    let list = |k: &str, n| {
        app[k]
            .as_array()
            .is_some_and(|v| !v.is_empty() && v.len() <= n)
    };
    bytes <= MAX_BYTES
        && list("records", 5)
        && list("screens", 8)
        && list("rules", 30)
        && app["records"].as_array().unwrap().iter().all(|r| {
            r["fields"]
                .as_object()
                .is_some_and(|f| !f.is_empty() && f.len() <= 20)
        })
}
pub(super) fn valid(spec: &Value, task: &Task) -> bool {
    within_limits(&spec["app"], spec.to_string().len()) && spec == &definition(task)
}

// Presentation changes cannot modify fields, permissions or row constraints.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Layout {
    first: String,
    pub(super) week: bool,
    title: String,
    field: String,
}
impl Layout {
    pub(super) fn initial(task: &Task) -> Self {
        let field = match task.mode {
            Mode::Track => "Item name",
            Mode::Loan => "Borrower",
            Mode::Reserve => "Guest",
        };
        Self {
            first: "list".into(),
            week: false,
            title: task.record.clone(),
            field: field.into(),
        }
    }
    pub(super) fn valid(&self, task: &Task) -> bool {
        matches!(self.first.as_str(), "list" | "form" | "filtered")
            && (!self.week || task.mode != Mode::Reserve)
            && label(&self.title, 48)
            && label(&self.field, 48)
    }
}

#[derive(Deserialize, Serialize, Debug)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
pub(super) enum Action {
    Open {},
    Check {
        evidence: i64,
    },
    Practice {
        evidence: i64,
        consent: bool,
        success: bool,
        assisted: bool,
        issue: String,
    },
    Withdraw {
        evidence: i64,
    },
    Edit {
        layout: Layout,
        confirm: bool,
    },
    Add {
        name: String,
        #[serde(default)]
        due: Option<String>,
    },
    Lend {
        resource: String,
        person: String,
        due: String,
    },
    Reserve {
        resource: String,
        person: String,
        start: String,
        end: String,
    },
    Close {
        id: String,
    },
    Reset {
        confirm: bool,
    },
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct Row {
    id: String,
    name: String,
    resource: Option<String>,
    due: Option<String>,
    start: Option<String>,
    end: Option<String>,
    closed: bool,
}
impl Row {
    pub(super) fn in_week(&self, today: NaiveDate) -> bool {
        use chrono::Datelike;
        !self.closed
            && self
                .due
                .as_deref()
                .and_then(|s| s.parse::<NaiveDate>().ok())
                .is_some_and(|d| {
                    (0..=i64::from(6 - today.weekday().num_days_from_monday()))
                        .contains(&(d - today).num_days())
                })
    }
    fn new(id: String, name: String) -> Self {
        Self {
            id,
            name,
            resource: None,
            due: None,
            start: None,
            end: None,
            closed: false,
        }
    }
}
pub(super) fn seeds(def: &Value) -> Vec<Row> {
    def["app"]["seed"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let record = def["task"]["record"].as_str().expect("validated task");
            let title = match (def["task"]["mode"].as_str(), record) {
                (Some("loan"), "Tool") | (Some("reserve"), "Room") => {
                    name.as_str().unwrap().to_owned()
                }
                _ => format!("{record} {}", i + 1),
            };
            Row::new(format!("s{i}"), title)
        })
        .collect()
}
type Check<T> = Result<T, &'static str>;
fn calendar(s: &str) -> Check<String> {
    if s.len() != 10 || NaiveDate::parse_from_str(s, "%Y-%m-%d").is_err() || s.starts_with("0000") {
        return Err("invalid_date");
    }
    Ok(s.into())
}
fn instant(s: &str) -> Check<String> {
    let dt = DateTime::parse_from_rfc3339(s)
        .map_err(|_| "offset_required")?
        .to_utc();
    let value = dt.to_rfc3339_opts(SecondsFormat::Secs, true);
    if value.len() != 20 || value.starts_with("0000") || dt.timestamp_subsec_nanos() != 0 {
        return Err("invalid_date");
    }
    Ok(value)
}
fn resource_exists(rows: &[Row], id: &str) -> Check<()> {
    if !rows.iter().any(|r| r.id == id && r.resource.is_none()) {
        return Err("unknown_resource");
    }
    Ok(())
}
pub(super) fn apply(
    mode: Mode,
    spec: &Value,
    rows: &mut Vec<Row>,
    action: Action,
    version: i64,
) -> Check<()> {
    let id = format!("r{version}");
    let row = match action {
        Action::Add { name, due } => {
            if !label(&name, 80) {
                return Err("invalid_label");
            }
            if rows
                .iter()
                .any(|r| r.resource.is_none() && r.name.to_lowercase() == name.to_lowercase())
            {
                return Err("duplicate_name");
            }
            let mut row = Row::new(id, name);
            match (mode, due) {
                (Mode::Track, Some(date)) => row.due = Some(calendar(&date)?),
                (Mode::Reserve | Mode::Loan, None) => {}
                _ => return Err("invalid_date"),
            }
            row
        }
        Action::Lend {
            resource,
            person,
            due,
        } if mode == Mode::Loan => {
            resource_exists(rows, &resource)?;
            if !label(&person, 80) {
                return Err("invalid_label");
            }
            if rows
                .iter()
                .any(|r| !r.closed && r.resource.as_ref() == Some(&resource))
            {
                return Err("already_lent");
            }
            let mut row = Row::new(id, person);
            row.resource = Some(resource);
            row.due = Some(calendar(&due)?);
            row
        }
        Action::Reserve {
            resource,
            person,
            start,
            end,
        } if mode == Mode::Reserve => {
            resource_exists(rows, &resource)?;
            if !label(&person, 80) {
                return Err("invalid_label");
            }
            let (start, end) = (instant(&start)?, instant(&end)?);
            if start >= end {
                return Err("invalid_interval");
            }
            if rows.iter().any(|r| {
                !r.closed
                    && r.resource.as_ref() == Some(&resource)
                    && r.start.as_ref().is_some_and(|a| a < &end)
                    && r.end.as_ref().is_some_and(|b| b > &start)
            }) {
                return Err("overlap");
            }
            let mut row = Row::new(id, person);
            row.resource = Some(resource);
            row.start = Some(start);
            row.end = Some(end);
            row
        }
        Action::Close { id } => {
            let row = rows
                .iter_mut()
                .find(|r| r.id == id && !r.closed && (mode == Mode::Track || r.resource.is_some()))
                .ok_or("not_active")?;
            row.closed = true;
            return Ok(());
        }
        Action::Reset { confirm: true } => {
            *rows = seeds(spec);
            return Ok(());
        }
        _ => return Err("unsupported_action"),
    };
    if rows.len() >= MAX_ROWS {
        return Err("row_limit");
    }
    rows.push(row);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn task() -> Task {
        serde_json::from_value(json!({"mode":"loan","record":"Tool","rule":"one","audience":"Me","outcome":"Return tools"})).unwrap()
    }
    #[test]
    fn definition_cannot_extend_runtime() {
        let t = task();
        let spec = definition(&t);
        assert!(valid(&spec, &t));
        for path in [
            "/format",
            "/app/actions/0",
            "/app/screens/1/id",
            "/app/records/1/fields/resource",
            "/app/rules/1",
            "/task/record",
        ] {
            let mut bad = spec.clone();
            *bad.pointer_mut(path).unwrap() = json!("unexpected");
            assert!(!valid(&bad, &t));
        }
        let mut limits = spec["app"].clone();
        let fields: serde_json::Map<String, Value> =
            (0..20).map(|i| (i.to_string(), json!("text"))).collect();
        limits["records"] = json!(vec![json!({"fields":fields}); 5]);
        limits["screens"] = json!(vec![0; 8]);
        limits["rules"] = json!(vec![0; 30]);
        assert!(within_limits(&limits, MAX_BYTES));
        assert!(!within_limits(&limits, MAX_BYTES + 1));
        for k in ["records", "screens", "rules"] {
            let mut bad = limits.clone();
            bad[k].as_array_mut().unwrap().push(limits[k][0].clone());
            assert!(!within_limits(&bad, MAX_BYTES));
        }
        limits["records"][0]["fields"]["extra"] = json!("text");
        assert!(!within_limits(&limits, MAX_BYTES));
    }
    #[test]
    fn loan_conflicts_and_limit() {
        let s = definition(&task());
        let mut rows = seeds(&s);
        let lend = || Action::Lend {
            resource: "s0".into(),
            person: "Sam".into(),
            due: "2026-05-12".into(),
        };
        apply(Mode::Loan, &s, &mut rows, lend(), 1).unwrap();
        assert_eq!(
            apply(Mode::Loan, &s, &mut rows, lend(), 2),
            Err("already_lent")
        );
        apply(
            Mode::Loan,
            &s,
            &mut rows,
            Action::Close { id: "r1".into() },
            2,
        )
        .unwrap();
        apply(Mode::Loan, &s, &mut rows, lend(), 3).unwrap();
        let add = |n| Action::Add {
            name: format!("Tool {n}"),
            due: None,
        };
        for n in 4..500 {
            apply(Mode::Loan, &s, &mut rows, add(n), n).unwrap()
        }
        assert_eq!(rows.len(), 500);
        assert_eq!(
            apply(Mode::Loan, &s, &mut rows, add(501), 501),
            Err("row_limit")
        );
        assert!(calendar("2026-02-29").is_err());
        assert!(instant("2026-05-12T10:15:00").is_err());
        assert_eq!(
            instant("2026-05-12T11:30:00+01:00").unwrap(),
            "2026-05-12T10:30:00Z"
        );
    }
}
