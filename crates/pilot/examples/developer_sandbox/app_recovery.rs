//! Rejected text lives only in the encrypted checkpoint. Hints use host-owned paths.
use super::*;
use discovery::ReplyIssue as Issue;

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Rejection {
    pub(super) issue: Issue,
    pub(super) raw: Option<String>,
    pub(super) retryable: bool,
}

pub(super) fn payload(raw: &str) -> &str {
    let trimmed = raw.trim().trim_start_matches('\u{feff}').trim();
    if let Some((header, body)) = trimmed.split_once('\n')
        && matches!(header.trim_end(), "```json" | "```" | "```JSON")
        && let Some(json) = body.strip_suffix("```")
    {
        return json.trim();
    }
    trimmed
}

// Explain deserialization failures with the exact schema that accompanied this turn.
// Never echo serde errors, unknown key names, provider strings or user data.
fn shape(schema: &Value, value: &Value, path: &str) -> Option<Issue> {
    match schema["type"].as_str()? {
        "object" => {
            let Some(map) = value.as_object() else {
                return Some(Issue::new(path, "Return a JSON object."));
            };
            let props = schema["properties"].as_object()?;
            for (key, sub) in props {
                let child = if path == "reply" {
                    key.clone()
                } else {
                    format!("{path}.{key}")
                };
                let Some(v) = map.get(key) else {
                    return Some(Issue::new(child, "Include this required field."));
                };
                if let Some(issue) = shape(sub, v, &child) {
                    return Some(issue);
                }
            }
            if map.len() != props.len() {
                return Some(Issue::new(path, "Remove unexpected properties."));
            }
        }
        "array" => {
            let Some(items) = value.as_array() else {
                return Some(Issue::new(path, "Supply an array."));
            };
            for (i, v) in items.iter().enumerate() {
                if let Some(issue) = shape(&schema["items"], v, &format!("{path}[{i}]")) {
                    return Some(issue);
                }
            }
        }
        "string" if !value.is_string() => return Some(Issue::new(path, "Supply a string.")),
        "string"
            if schema["enum"]
                .as_array()
                .is_some_and(|values| !values.contains(value)) =>
        {
            return Some(Issue::new(
                path,
                "Use an exact allowed value from this request.",
            ));
        }
        _ => {}
    }
    None
}

pub(super) fn diagnose(body: &Value, raw: &str, error: &anyhow::Error) -> Issue {
    if let Some(issue) = error.downcast_ref::<Issue>() {
        return issue.clone();
    }
    match serde_json::from_str::<Value>(raw) {
        Err(e) => Issue::new(
            format!("reply (line {}, column {})", e.line(), e.column()),
            "Return one complete JSON object.",
        ),
        Ok(value) => shape(&body["output_config"]["format"]["schema"], &value, "reply")
            .unwrap_or_else(|| {
                Issue::new(
                    "reply",
                    "Check duplicate fields and the current role contract.",
                )
            }),
    }
}

impl Checkpoint {
    pub(super) fn recoverable(&self) -> bool {
        self.phase == Phase::Failed
            && self.reason == "invalid_reply"
            && self.pending.is_none()
            && self.ticket.is_some()
            && self.receipts.last().is_some_and(|r| {
                !r.late
                    && r.micros.is_some()
                    && ROLES.get(self.dispatch_index()) == Some(&r.role.as_str())
                    && r.rejection.as_ref().is_some_and(|v| v.retryable)
            })
    }

    pub(super) fn corrections_left(&self) -> usize {
        usize::from(self.correction && !self.corrected)
    }

    pub(super) fn hint(&self, body: &mut Value) {
        if let Some(r) = self.receipts.last()
            && let Some(rejection) = &r.rejection
            && rejection.retryable
            && ROLES.get(self.dispatch_index()) == Some(&r.role.as_str())
            && let Some(system) = body["system"].as_str()
        {
            let extra = format!(
                " Return a corrected reply. {} Follow the schema. Use the same inputs.",
                rejection.issue
            );
            if body.to_string().len() + extra.len() <= 8192 {
                body["system"] = json!(format!("{system}{extra}"));
            }
        }
    }
}
