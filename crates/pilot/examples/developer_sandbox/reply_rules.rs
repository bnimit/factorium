//! Reply policy for the private app builder. A correction is data, never a grant.
use super::*;
use serde::de::{self, MapAccess, SeqAccess, Visitor};
use std::fmt;

// Independent of the underlying project contract so existing artifacts stay
// inspectable and a new approval pins the current response rules.
pub(super) fn version() -> &'static str {
    static VERSION: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        let rules = factorium_domain::catalog::CATALOG["agents"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| {
                let id = entry["id"].as_str().unwrap();
                (id, guidance(id).expect("catalog role has reply rules"))
            })
            .collect::<Vec<_>>();
        hash(json!(["field-correction.v1", rules]).to_string())
    });
    VERSION.as_str()
}

fn guidance(id: &str) -> Result<&'static str> {
    Ok(match id {
        "product" => {
            "Use at most four assumptions. Keep each recommendation and alternative within 140 UTF-8 bytes. Keep encoded answers and joined consequences each within 500 UTF-8 bytes."
        }
        "design" => {
            "Give a one-sentence reason under 120 UTF-8 bytes. Samples: real dates, numbers within ±1e12 or text up to 120 UTF-16 units. Use exact acceptance IDs."
        }
        "intake" => "Copy each quote literally. Keep each string within 240 UTF-8 bytes.",
        "market" | "research" => {
            "Give one nonempty plain string per field, at most 240 UTF-8 bytes each."
        }
        "feasibility" => {
            "Use nonempty plain text within 240 UTF-8 bytes. Only for supported fit may alternative and loss be empty."
        }
        "frontend" => {
            "Copy binding exactly. Headline must be a field ID. Only filter and total can be none."
        }
        "backend" => "Copy binding exactly. Keep every field ID and kind in contract order.",
        "automation" | "review" => {
            "Copy candidate exactly. Cite only available checks. A headline cannot be none. Choose a number field for totals or none."
        }
        "lead" | "qa" | "integration" | "security" | "performance" | "uat" | "docs"
        | "marketing" | "release" | "insights" => {
            "Copy subject exactly. Use nonempty plain text with the ID prefix included in each step's 240-byte limit."
        }
        _ => anyhow::bail!("unknown assignment"),
    })
}

// Value normally accepts duplicate keys. Reject ambiguous input before
// normalizing, retaining or merging any field.
struct Unique(Value);
impl<'de> Deserialize<'de> for Unique {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct Tree;
        impl<'de> Visitor<'de> for Tree {
            type Value = Unique;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("unique JSON fields")
            }
            fn visit_map<A: MapAccess<'de>>(
                self,
                mut a: A,
            ) -> std::result::Result<Unique, A::Error> {
                let mut out = serde_json::Map::new();
                while let Some((key, Unique(v))) = a.next_entry::<String, Unique>()? {
                    if out.insert(key, v).is_some() {
                        return Err(de::Error::custom("duplicate property"));
                    }
                }
                Ok(Unique(Value::Object(out)))
            }
            fn visit_seq<A: SeqAccess<'de>>(
                self,
                mut a: A,
            ) -> std::result::Result<Unique, A::Error> {
                let mut out = vec![];
                while let Some(Unique(v)) = a.next_element()? {
                    out.push(v);
                }
                Ok(Unique(Value::Array(out)))
            }
            fn visit_str<E: de::Error>(self, s: &str) -> std::result::Result<Unique, E> {
                Ok(Unique(json!(s)))
            }
            fn visit_bool<E: de::Error>(self, b: bool) -> std::result::Result<Unique, E> {
                Ok(Unique(json!(b)))
            }
            fn visit_unit<E: de::Error>(self) -> std::result::Result<Unique, E> {
                Ok(Unique(Value::Null))
            }
            fn visit_i64<E: de::Error>(self, n: i64) -> std::result::Result<Unique, E> {
                Ok(Unique(json!(n)))
            }
            fn visit_u64<E: de::Error>(self, n: u64) -> std::result::Result<Unique, E> {
                Ok(Unique(json!(n)))
            }
            fn visit_f64<E: de::Error>(self, n: f64) -> std::result::Result<Unique, E> {
                Ok(Unique(json!(n)))
            }
        }
        d.deserialize_any(Tree)
    }
}

fn parse(raw: &str) -> Option<Value> {
    serde_json::from_str::<Unique>(recovery::payload(raw))
        .ok()
        .map(|x| x.0)
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Patch {
    context: String,
    draft: Value,
    pointer: String,
    schema: Value,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct Audit {
    pub(super) adjustments: Vec<String>,
    pub(super) repaired: Option<String>,
    pub(super) strategy: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) original: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    patch: Option<Patch>,
}

fn schema(body: &Value) -> &Value {
    &body["output_config"]["format"]["schema"]
}

impl Patch {
    fn select(body: &Value, draft: &Value, field: &str) -> Option<Self> {
        // Resolve host paths only against trusted schema properties. A stale
        // review subject cannot be fixed by rebinding its old assessment.
        let props = schema(body)["properties"].as_object()?;
        let map = draft.as_object()?;
        if map.keys().any(|k| !props.contains_key(k))
            || props.keys().filter(|k| !map.contains_key(*k)).count() > 1
        {
            return None;
        }
        for key in ["binding", "candidate", "subject"] {
            if props.contains_key(key) && props[key]["enum"][0] != draft[key] {
                return None;
            }
        }
        let mut sub = schema(body);
        let mut v = draft;
        let mut pointer = String::new();
        for segment in field.split('.') {
            let (key, index) = match segment.split_once('[') {
                Some((key, index)) => (key, Some(index.strip_suffix(']')?.parse::<usize>().ok()?)),
                None => (segment, None),
            };
            sub = sub.get("properties")?.get(key)?;
            v.as_object()?;
            v = &v[key];
            pointer.push('/');
            pointer.push_str(key);
            if let Some(i) = index {
                v = v.get(i)?;
                sub = sub.get("items")?;
                pointer.push_str(&format!("/{i}"));
            }
        }
        if pointer.is_empty() || draft.to_string().len() > 8192 {
            return None;
        }
        Some(Self {
            context: hash(body.to_string()),
            draft: draft.clone(),
            pointer,
            schema: sub.clone(),
        })
    }

    fn apply(&self, raw: &str) -> Option<Value> {
        let mut patch = parse(raw)?;
        if patch.as_object()?.len() != 1 || patch.get("value").is_none() {
            return None;
        }
        let mut draft = self.draft.clone();
        let (parent, key) = self.pointer.rsplit_once('/')?;
        let node = draft.pointer_mut(parent)?;
        let value = patch["value"].take();
        if let Some(a) = node.as_array_mut() {
            *a.get_mut(key.parse::<usize>().ok()?)? = value;
        } else {
            node.as_object_mut()?.insert(key.into(), value);
        }
        (draft.to_string().len() <= 8192).then_some(draft)
    }
}

pub(super) fn normalize(id: &str, v: &mut Value) -> Vec<String> {
    let mut edits = vec![];
    // No conversions on identifiers, evidence, selections, samples, owner
    // quotes or findings. Trim only prose, and screen the entire original.
    for key in [
        "goal",
        "substitute",
        "tradeoff",
        "hypothesis",
        "test",
        "constraint",
        "alternative",
        "loss",
        "title",
        "scope",
        "reason",
        "empty",
        "populated",
        "loading",
        "error",
        "summary",
    ] {
        let Some(s) = v[key].as_str() else { continue };
        if !text(s, 4096) || s.contains(['<', '>']) {
            continue;
        }
        let trimmed = s.trim();
        if id == "design" && key == "reason" && trimmed.len() > 240 {
            let end = trimmed.floor_char_boundary(240 - '…'.len_utf8());
            v[key] = json!(format!("{}…", trimmed[..end].trim_end()));
            edits.push("reason shortened".into());
        } else if trimmed != s {
            v[key] = json!(trimmed);
            edits.push(format!("{key} trimmed"));
        }
    }
    if id == "product"
        && let Some(items) = v.get_mut("assumptions").and_then(Value::as_array_mut)
    {
        let n = items.len();
        let mut seen = std::collections::HashSet::new();
        items.retain(|v| v.as_str().is_none_or(|s| seen.insert(s.to_owned())));
        if n != items.len() {
            edits.push("duplicate assumptions removed".into());
        }
    }
    edits
}

// A parse location describes a failed document, not a distinct field.
fn retry_key(issue: &ReplyIssue) -> &str {
    if issue.field.starts_with("reply (line ") {
        "reply"
    } else {
        &issue.field
    }
}

impl Checkpoint {
    fn last_rejected(&self) -> Option<(&Rejection, &Audit)> {
        let r = self.receipts.last()?;
        if r.late
            || r.micros.is_none()
            || r.audit.strategy.as_deref() == Some("rechecked")
            || !self.matches_turn(&r.role)
        {
            return None;
        }
        Some((r.rejection.as_ref()?, &r.audit))
    }

    pub(super) fn prepare_reply(&self, body: &mut Value) -> Result<()> {
        let input: Value =
            serde_json::from_str(body["messages"][0]["content"].as_str().context("input")?)?;
        let role = input["role"].as_str().context("role")?;
        let mut system = body["system"].as_str().context("prompt")?.to_string();
        system.push(' ');
        system.push_str(guidance(role)?);
        if let Some((failure, audit)) = self.last_rejected() {
            ensure!(failure.retryable, "repeated validation failure");
            if audit.strategy.as_deref() == Some("constrained") {
                system.push_str(" Repeated error. Use the smallest valid answer. Check every bound and enum before returning. Use one short sentence for prose.");
            }
            if let Some(p) = &audit.patch {
                ensure!(
                    hash(body.to_string()) == p.context,
                    "correction inputs changed"
                );
                body["output_config"]["format"]["schema"] = json!({"type":"object","additionalProperties":false,"properties":{"value":p.schema},"required":["value"]});
                system.push_str(&format!(
                    " Correction only. Return a JSON object with just one key named value, containing the replacement for {}. {} All other fields are frozen.",
                    failure.issue.field, failure.issue.reason
                ));
            } else {
                system.push_str(&format!(
                    " Return a corrected reply. {} Follow the schema. Use the same inputs.",
                    failure.issue
                ));
            }
        }
        body["system"] = json!(system);
        ensure!(
            body.to_string().len() <= 8192,
            "validation guidance exceeds request bound"
        );
        Ok(())
    }

    pub(super) fn candidate_reply(
        &self,
        role: &str,
        raw: &str,
        audit: &mut Audit,
    ) -> Result<Value> {
        let mut draft = if let Some((r, a)) = self.last_rejected()
            && let Some(p) = &a.patch
        {
            audit.repaired = Some(r.issue.field.clone());
            p.apply(raw).context(ReplyIssue::new(
                r.issue.field.clone(),
                "Return exactly one replacement in value.",
            ))
        } else {
            parse(raw).context(ReplyIssue::new(
                "reply",
                "Use complete JSON with unique properties.",
            ))
        }?;
        audit.adjustments = normalize(role, &mut draft);
        if !audit.adjustments.is_empty() {
            audit.original = Some(raw.to_owned());
        }
        Ok(draft)
    }

    pub(super) fn reject_reply(
        &self,
        role: &str,
        raw: Option<String>,
        issue: ReplyIssue,
        draft: Option<&Value>,
        base: Option<&Value>,
        audit: &mut Audit,
    ) -> Rejection {
        let repeats = self
            .receipts
            .iter()
            .rev()
            .take_while(|r| {
                r.role == role
                    && r.audit.strategy.as_deref() != Some("rechecked")
                    && r.rejection
                        .as_ref()
                        .is_some_and(|e| retry_key(&e.issue) == retry_key(&issue))
            })
            .count();
        let retryable = repeats < 2;
        if retryable {
            audit.patch = match (draft, base) {
                (Some(v), Some(b)) => Patch::select(b, v, &issue.field),
                (None, _) => self.last_rejected().and_then(|(_, a)| a.patch.clone()),
                _ => None,
            };
        }
        audit.strategy = Some(
            if !retryable {
                "stopped"
            } else if repeats > 0 {
                "constrained"
            } else if audit.patch.is_some() {
                "field"
            } else {
                "regenerate"
            }
            .into(),
        );
        audit.original = None;
        Rejection {
            issue,
            raw,
            retryable,
        }
    }
}

// Reuse only the current failed proposal's settled design receipt. No model,
// new ticket, application execution or implicit approval is permitted.
impl Checkpoint {
    pub(super) fn rechecked_design(&self, now: u64) -> Result<Self> {
        ensure!(
            self.scope == Scope::Proposal
                && self.phase == Phase::Failed
                && self.reason == "invalid_reply"
                && self.pending.is_none()
                && self.artifacts.len() == 5
                && self.policy.autonomy() == Autonomy::Collaborative
                && self.prompt_version == discovery::version()
                && now >= self.updated
                && now < self.expires
        );
        let route = self.route.as_ref().context("route")?;
        ensure!(
            route.current()
                && route.next().as_deref() == Some("design")
                && route.state.pending.is_none()
        );
        let receipt = self.receipts.last().context("receipt")?;
        let (r, _) = self.last_rejected().context("not a settled failure")?;
        ensure!(receipt.role == "design" && r.issue.field == "reason");
        let mut request = base_request(self)?.context("missing design request")?;
        // Old retries appended the host's previous diagnostic if it fit.
        if let Some(prev) = self.receipts.iter().rev().nth(1)
            && prev.role == "design"
            && let Some(err) = &prev.rejection
            && err.retryable
        {
            let hint = format!(
                " Return a corrected reply. {} Follow the schema. Use the same inputs.",
                err.issue
            );
            if request.to_string().len() + hint.len() <= 8192 {
                request["system"] = json!(format!(
                    "{}{hint}",
                    request["system"].as_str().context("prompt")?
                ));
            }
        }
        ensure!(
            receipt.request == hash(request.to_string()),
            "design input changed"
        );
        let mut candidate =
            parse(r.raw.as_deref().context("no saved response")?).context("invalid design")?;
        let changes = normalize("design", &mut candidate);
        ensure!(!changes.is_empty());
        let artifact = discovery::decode(&self.note, &self.artifacts, &candidate.to_string())?;
        ensure!(matches!(&artifact, Artifact::Design(d) if d.fit==Fit::Supported));
        let reference = hash(serde_json::to_vec(&artifact)?);
        let mut c = self.clone();
        c.artifacts.push(artifact);
        let ticket = c.ticket.take().context("no previous claim")?;
        ensure!(ticket.work == Work::Design);
        c.apply(Event::Complete(
            ticket,
            Outcome::Artifact(engineering::digest(&c.artifacts)),
        ))?;
        c.host_step("design", reference, now)?;
        // Retain the paid rejection as evidence, but end the failed assignment.
        // A later creator edit is a new design request, never a correction.
        let resolved = c.receipts.last_mut().context("receipt")?;
        resolved.audit = Audit {
            adjustments: changes,
            strategy: Some("rechecked".into()),
            ..Default::default()
        };
        resolved.rejection.as_mut().context("rejection")?.retryable = false;
        c.next();
        ensure!(c.phase == Phase::AwaitingApproval);
        c.deadline = (now + RUN_SECONDS).min(c.expires);
        c.binding.clear();
        c.first_request = None;
        Ok(c)
    }
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::*;
    use factorium_pilot::provider::specialists as reports;

    #[test]
    fn validation_catalog_and_exact_field_boundaries() -> Result<()> {
        let mut checked = 0;
        let ctx = json!({"examples":["AC1","AC2"],"inputs":{"lead":"ref"}});
        for e in factorium_domain::catalog::CATALOG["agents"]
            .as_array()
            .unwrap()
        {
            let id = e["id"].as_str().unwrap();
            let a = reports::Assignment::new(id, &ctx)?;
            let body = reports::request(&a, &ctx)?;
            let mut v = reports::fixture(&serde_json::from_str(
                body["messages"][0]["content"].as_str().unwrap(),
            )?);
            v["summary"] = json!("  Local report  ");
            let mut request = body.clone();
            let c = Checkpoint::fresh("Notebook".into(), 1000000, Autonomy::Collaborative);
            c.prepare_reply(&mut request)?;
            assert!(request["system"].as_str().unwrap().contains(guidance(id)?));
            assert_eq!(normalize(id, &mut v), ["summary trimmed"]);
            v["steps"][1] = json!("AC1 wrong step");
            let error = reports::validate(&a, &v.to_string()).unwrap_err();
            assert_eq!(error.field, "steps[1]");
            let p = Patch::select(&body, &v, &error.field).unwrap();
            assert!(
                p.apply(r#"{"value":"AC2 ok","decision":"proceed"}"#)
                    .is_none()
            );
            assert!(
                p.apply(r#"{"value":"AC2 ok","value":"AC2 other"}"#)
                    .is_none()
            );
            let fixed = p.apply(r#"{"value":"AC2 ok"}"#).unwrap();
            assert_eq!(fixed["steps"][0], v["steps"][0]);
            assert_eq!(fixed["summary"], "Local report");
            reports::validate(&a, &fixed.to_string())?;
            let mut bad = fixed;
            bad["subject"] = json!("stale");
            assert!(Patch::select(&body, &bad, "subject").is_none());
            assert!(reports::validate(&a, &bad.to_string()).is_err());
            checked += 1;
        }
        assert_eq!(checked, 20);
        assert!(guidance("unknown").is_err());
        Ok(())
    }

    #[test]
    fn validation_strict_input_and_safe_display() {
        assert!(parse(r#"{"fields":[{"id":"AC1","id":"AC2"}]}"#).is_none());
        let mut value = json!({"reason":"x".repeat(260)+"<markup>","title":"x".repeat(241),"fields":[{"sample":"  yyyy  "}],"acceptance":[" AC1 "]});
        let copy = value.clone();
        assert!(normalize("design", &mut value).is_empty());
        assert_eq!(value, copy);
        let mut secret = json!({"reason":"y".repeat(260)+" sk-ant-fictional"});
        assert!(normalize("design", &mut secret).is_empty());
    }
}
