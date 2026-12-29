//! Closed discovery contracts. Data from a model is never a command or a grant.
use super::{CATALOG, MAX_OUTPUT, hash, role};
use anyhow::{Context, Result, bail, ensure};
use factorium_domain::{app_run::Issue, discovery::text};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::HashSet, sync::LazyLock};

pub const ROLES: [&str; 6] = [
    "intake",
    "market",
    "research",
    "feasibility",
    "product",
    "design",
];
static CONFIG: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../../config/app-run.json")).expect("app prompts")
});

trait Shape {
    fn schema() -> Value;
}
impl Shape for String {
    fn schema() -> Value {
        json!({"type":"string"})
    }
}
impl<T: Shape> Shape for Vec<T> {
    fn schema() -> Value {
        json!({"type":"array","items":T::schema()})
    }
}
// The wire schema and the decoder share a single list of required fields.
macro_rules! object {
    ($name:ident {$($field:ident:$ty:ty),+}) => {
        #[derive(Clone,Debug,Serialize,Deserialize)]
        #[serde(deny_unknown_fields)]
        pub struct $name {$(pub $field:$ty),+}
        impl Shape for $name {fn schema()->Value{
            json!({"type":"object","additionalProperties":false,
                "required":[$(stringify!($field)),+],
                "properties":{$(stringify!($field):<$ty>::schema()),+}})
        }}
    }
}
macro_rules! choices {
    ($name:ident, $($item:ident),+) => {
        #[derive(Clone,Copy,Debug,PartialEq,Eq,Hash,Serialize,Deserialize)]
        #[serde(rename_all="snake_case")]
        pub enum $name { $($item),+ }
        impl Shape for $name {fn schema()->Value{json!({"type":"string","enum":[$($name::$item),+]})}}
    }
}
choices!(Topic, Frequency, Identity, Workflow, Organization, Audience);
impl Topic {
    pub fn key(self) -> String {
        serde_json::to_value(self)
            .expect("topic")
            .as_str()
            .expect("text topic")
            .to_owned()
    }
}
choices!(Fit, Supported, Conflict, Unsupported);
choices!(Layout, List, Grid);
choices!(Accent, Violet, Blue, Orange, Green, Pink);
choices!(Kind, Text, Number, Date);
object!(Fact {
    topic: Topic,
    quote: String
});
object!(Intake{goal:String,facts:Vec<Fact>});
object!(Market {
    substitute: String,
    tradeoff: String,
    hypothesis: String
});
object!(Research {
    hypothesis: String,
    test: String
});
object!(Feasibility {
    fit: Fit,
    constraint: String,
    alternative: String,
    loss: String
});
object!(Question {
    topic: Topic,
    question: String,
    recommendation: String,
    consequence: String,
    alternative: String,
    tradeoff: String
});
object!(Example {
    id: String,
    action: String,
    expected: String
});
object!(Alternative {
    constraint: String,
    alternative: String,
    loss: String
});
object!(Brief{fallback:Vec<Alternative>,title:String,scope:String,assumptions:Vec<String>,examples:Vec<Example>,questions:Vec<Question>,fit:Fit});
object!(Field {
    label: String,
    kind: Kind,
    sample: String
});
object!(Sketch{fallback:Vec<Alternative>,fit:Fit,title:String,layout:Layout,accent:Accent,fields:Vec<Field>,action:String,empty:String,populated:String,loading:String,error:String,reason:String,acceptance:Vec<String>});

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Artifact {
    Intake(Intake),
    Market(Market),
    Research(Research),
    Feasibility(Feasibility),
    Product(Brief),
    Design(Sketch),
    // Only for reading encrypted summary-only history. Never accepted from a model.
    Legacy(String),
}
fn schema(i: usize) -> Result<Value> {
    Ok(match i {
        0 => Intake::schema(),
        1 => Market::schema(),
        2 => Research::schema(),
        3 => Feasibility::schema(),
        4 => Brief::schema(),
        5 => Sketch::schema(),
        _ => bail!("outside discovery"),
    })
}
pub fn version() -> String {
    hash(
        json!([
            *CONFIG,
            CATALOG["catalog_version"],
            ROLES
                .iter()
                .map(|id| role(id).unwrap()["version"].clone())
                .collect::<Vec<_>>()
        ])
        .to_string(),
    )
}
pub fn request(
    model: &str,
    idea: &str,
    prior: &[Artifact],
    answer: Option<&str>,
    feedback: &[String],
) -> Result<Value> {
    let i = prior.len();
    let id = *ROLES.get(i).context("no role")?;
    role(id)?;
    let prompt = CONFIG["roles"][id].as_str().context("prompt")?;
    ensure!(CONFIG["version"].as_u64().is_some_and(|n| n > 0) && text(prompt, 1500));
    let shared = CONFIG["shared"].as_str().context("shared")?;
    let decisions = answer.map(serde_json::from_str::<Value>).transpose()?;
    let mut inputs =
        json!({"idea":idea,"role":id,"prior":{},"decisions":decisions,"creator_feedback":feedback});
    for (index, output) in prior.iter().enumerate() {
        ensure!(!matches!(output, Artifact::Legacy(_)));
        // Design needs the agreed brief, constraints and owner facts. Do not pass unrelated research.
        if i == 5 && matches!(index, 1 | 2) {
            continue;
        }
        inputs["prior"][ROLES[index]] = json!(output);
    }
    let body = json!({"model":model,"stream":false,"max_tokens":MAX_OUTPUT,
        "system":format!("You are the {id} agent. {shared} {prompt}"),
        "messages":[{"role":"user","content":inputs.to_string()}],
        "output_config":{"format":{"type":"json_schema","schema":schema(i)?}}});
    ensure!(body.to_string().len() <= 8192, "context too large");
    Ok(body)
}
/// Safe to show in a receipt or a correction hint. Paths come from the host contract.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReplyIssue {
    pub field: String,
    pub reason: String,
}
impl ReplyIssue {
    pub fn new(field: impl Into<String>, reason: &'static str) -> Self {
        Self {
            field: field.into(),
            reason: reason.into(),
        }
    }
}
impl std::fmt::Display for ReplyIssue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} · {}", self.field, self.reason)
    }
}
impl std::error::Error for ReplyIssue {}

// Only inspect typed, host-owned keys. Never copy an unknown property into a diagnostic.
fn bounded(value: &Value, path: &str, supported: bool) -> Result<()> {
    match value {
        Value::String(s) => {
            if supported && matches!(path, "alternative" | "loss") && s.is_empty() {
                return Ok(());
            }
            ensure!(
                !s.trim().is_empty(),
                ReplyIssue::new(path, "Supply nonempty text.")
            );
            ensure!(
                s.len() <= 240,
                ReplyIssue::new(path, "Use at most 240 UTF-8 bytes.")
            );
            ensure!(
                text(s, 240) && !s.contains(['<', '>']),
                ReplyIssue::new(
                    path,
                    "Use plain text without markup, control characters or credentials."
                )
            );
        }
        Value::Object(map) => {
            for (k, v) in map {
                bounded(
                    v,
                    &if path.is_empty() {
                        k.clone()
                    } else {
                        format!("{path}.{k}")
                    },
                    supported,
                )?;
            }
        }
        Value::Array(items) => {
            ensure!(
                items.len() <= 8,
                ReplyIssue::new(path, "Supply at most eight items.")
            );
            for (i, v) in items.iter().enumerate() {
                bounded(v, &format!("{path}[{i}]"), supported)?;
            }
        }
        _ => bail!(ReplyIssue::new(path, "Supply text.")),
    }
    Ok(())
}
pub fn brief(prior: &[Artifact]) -> Option<&Brief> {
    if let Some(Artifact::Product(b)) = prior.get(4) {
        Some(b)
    } else {
        None
    }
}
pub fn alternative(prior: &[Artifact]) -> Option<Alternative> {
    if let Some(Artifact::Feasibility(f)) = prior.get(3)
        && f.fit != Fit::Supported
    {
        return Some(Alternative {
            constraint: f.constraint.clone(),
            alternative: f.alternative.clone(),
            loss: f.loss.clone(),
        });
    }
    if let Some(Artifact::Design(d)) = prior.get(5) {
        return d.fallback.first().cloned();
    }
    brief(prior)?.fallback.first().cloned()
}
impl Brief {
    pub fn answers(&self, values: &[String]) -> Result<String> {
        ensure!(!self.questions.is_empty() && self.questions.len() == values.len());
        let mut mapped = json!({});
        for (q, a) in self.questions.iter().zip(values) {
            ensure!(text(a, 140));
            mapped[q.topic.key()] = json!(a.trim());
        }
        let encoded = mapped.to_string();
        ensure!(text(&encoded, 500));
        Ok(encoded)
    }
    pub fn issue(&self, prior: &[Artifact]) -> Result<Issue> {
        let Some(Artifact::Feasibility(f)) = prior.get(3) else {
            bail!("missing feasibility")
        };
        if [self.fit, f.fit].contains(&Fit::Unsupported) {
            return Ok(Issue::Unsupported);
        }
        if [self.fit, f.fit].contains(&Fit::Conflict) {
            return Ok(Issue::Conflict);
        }
        if self.questions.is_empty() {
            return Ok(Issue::Clear);
        }
        let recommendation = self.answers(
            &self
                .questions
                .iter()
                .map(|q| q.recommendation.clone())
                .collect::<Vec<_>>(),
        )?;
        let reason = self
            .questions
            .iter()
            .map(|q| q.consequence.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        ensure!(text(&reason, 500));
        Ok(Issue::Reversible {
            recommendation,
            reason,
        })
    }
}
// Decode the contract selected by the host. The reply cannot select its stage.
pub fn decode(idea: &str, prior: &[Artifact], raw: &str) -> Result<Artifact> {
    let artifact = match prior.len() {
        0 => {
            let v: Intake = serde_json::from_str(raw)?;
            for (i, f) in v.facts.iter().enumerate() {
                ensure!(
                    idea.contains(&f.quote),
                    ReplyIssue::new(
                        format!("facts[{i}].quote"),
                        "Quote the idea exactly or omit this fact."
                    )
                );
            }
            Artifact::Intake(v)
        }
        1 => Artifact::Market(serde_json::from_str(raw)?),
        2 => Artifact::Research(serde_json::from_str(raw)?),
        3 => Artifact::Feasibility(serde_json::from_str(raw)?),
        4 => {
            let mut v: Brief = serde_json::from_str(raw)?;
            ensure!(
                (1..=4).contains(&v.examples.len()),
                ReplyIssue::new("examples", "Give one to four examples.")
            );
            ensure!(
                v.questions.len() <= 3,
                ReplyIssue::new("questions", "Ask at most three questions.")
            );
            ensure!(
                v.assumptions.len() <= 4,
                ReplyIssue::new("assumptions", "Use at most four assumptions.")
            );
            for (i, e) in v.examples.iter().enumerate() {
                ensure!(
                    e.id == format!("AC{}", i + 1),
                    ReplyIssue::new(
                        format!("examples[{i}].id"),
                        "Use AC1, AC2 and so on in order."
                    )
                );
            }
            let Some(Artifact::Intake(intake)) = prior.first() else {
                bail!("missing intake")
            };
            let mut topics: HashSet<_> = intake.facts.iter().map(|fact| fact.topic).collect();
            ensure!(
                v.fallback.len() == usize::from(v.fit != Fit::Supported),
                ReplyIssue::new(
                    "fallback",
                    "Give no fallback when supported and exactly one otherwise."
                )
            );
            let mut questions = HashSet::new();
            v.questions.retain(|q| {
                topics.insert(q.topic) && questions.insert(q.question.trim().to_lowercase())
            });
            for (i, q) in v.questions.iter().enumerate() {
                for (field, choice) in [
                    ("recommendation", &q.recommendation),
                    ("alternative", &q.alternative),
                ] {
                    ensure!(
                        text(choice, 140),
                        ReplyIssue::new(
                            format!("questions[{i}].{field}"),
                            "Use nonempty plain text within 140 UTF-8 bytes."
                        )
                    );
                }
                ensure!(
                    q.recommendation.trim().to_lowercase() != q.alternative.trim().to_lowercase(),
                    ReplyIssue::new(
                        format!("questions[{i}].alternative"),
                        "Give a distinct alternative."
                    )
                );
            }
            v.issue(prior).context(ReplyIssue::new(
                "questions",
                "Shorten the recommendations and consequences.",
            ))?;
            Artifact::Product(v)
        }
        5 => {
            let v: Sketch = serde_json::from_str(raw)?;
            ensure!(
                v.fallback.len() == usize::from(v.fit != Fit::Supported),
                ReplyIssue::new(
                    "fallback",
                    "Give no fallback when supported and exactly one otherwise."
                )
            );
            let b = brief(prior).context("missing brief")?;
            ensure!(
                (2..=6).contains(&v.fields.len()),
                ReplyIssue::new("fields", "Give two to six fields.")
            );
            ensure!(
                v.acceptance.iter().eq(b.examples.iter().map(|e| &e.id)),
                ReplyIssue::new("acceptance", "Include all approved example IDs in order.")
            );
            let mut labels = HashSet::new();
            for (i, field) in v.fields.iter().enumerate() {
                ensure!(
                    labels.insert(field.label.trim().to_lowercase()),
                    ReplyIssue::new(
                        format!("fields[{i}].label"),
                        "Give each field a unique label."
                    )
                );
                let sample = format!("fields[{i}].sample");
                match field.kind {
                    Kind::Number => ensure!(
                        field.sample.parse::<f64>().is_ok_and(|x| x.abs() <= 1e12),
                        ReplyIssue::new(sample, "Give a finite number within ±1e12.")
                    ),
                    Kind::Date => ensure!(
                        valid_date(&field.sample),
                        ReplyIssue::new(sample, "Give a real date in YYYY-MM-DD format.")
                    ),
                    Kind::Text => ensure!(
                        field.sample.encode_utf16().count() <= 120,
                        ReplyIssue::new(sample, "Use at most 120 UTF-16 units.")
                    ),
                }
            }
            Artifact::Design(v)
        }
        _ => bail!("unexpected role"),
    };
    bounded(
        &json!(artifact),
        "",
        matches!(&artifact,Artifact::Feasibility(f) if f.fit==Fit::Supported),
    )?;
    Ok(artifact)
}

fn valid_date(s: &str) -> bool {
    if s.len() != 10
        || !s.bytes().enumerate().all(|(i, c)| {
            if matches!(i, 4 | 7) {
                c == b'-'
            } else {
                c.is_ascii_digit()
            }
        })
    {
        return false;
    }
    let year = s[..4].parse::<u32>().unwrap_or_default();
    let month = s[5..7].parse::<u32>().unwrap_or_default();
    let day = s[8..].parse::<u32>().unwrap_or_default();
    let days = match month {
        2 if year.is_multiple_of(400) || (year.is_multiple_of(4) && !year.is_multiple_of(100)) => {
            29
        }
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => 0,
    };
    year > 0 && (1..=days).contains(&day)
}
