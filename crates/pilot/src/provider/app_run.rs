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
fn bounded(value: &Value) -> bool {
    match value {
        Value::String(s) => text(s, 240) && !s.contains(['<', '>']),
        Value::Object(map) => map.values().all(bounded),
        Value::Array(items) => items.len() <= 8 && items.iter().all(bounded),
        _ => false,
    }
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
            ensure!(
                v.facts.iter().all(|f| idea.contains(&f.quote)),
                "unattributed fact"
            );
            Artifact::Intake(v)
        }
        1 => Artifact::Market(serde_json::from_str(raw)?),
        2 => Artifact::Research(serde_json::from_str(raw)?),
        3 => Artifact::Feasibility(serde_json::from_str(raw)?),
        4 => {
            let mut v: Brief = serde_json::from_str(raw)?;
            ensure!(
                (1..=4).contains(&v.examples.len())
                    && v.questions.len() <= 3
                    && v.assumptions.len() <= 4
            );
            for (i, e) in v.examples.iter().enumerate() {
                ensure!(e.id == format!("AC{}", i + 1));
            }
            let Some(Artifact::Intake(intake)) = prior.first() else {
                bail!("missing intake")
            };
            let mut topics: HashSet<_> = intake.facts.iter().map(|fact| fact.topic).collect();
            ensure!(v.fallback.len() == usize::from(v.fit != Fit::Supported));
            let mut questions = HashSet::new();
            v.questions.retain(|q| {
                topics.insert(q.topic) && questions.insert(q.question.trim().to_lowercase())
            });
            for q in &v.questions {
                ensure!(text(&q.recommendation, 140) && text(&q.alternative, 140));
                ensure!(
                    q.recommendation.trim().to_lowercase() != q.alternative.trim().to_lowercase()
                );
            }
            v.issue(prior)?;
            Artifact::Product(v)
        }
        5 => {
            let v: Sketch = serde_json::from_str(raw)?;
            ensure!(v.fallback.len() == usize::from(v.fit != Fit::Supported));
            let b = brief(prior).context("missing brief")?;
            ensure!(
                (2..=6).contains(&v.fields.len())
                    && v.acceptance.iter().eq(b.examples.iter().map(|e| &e.id))
            );
            let mut labels = HashSet::new();
            for field in &v.fields {
                ensure!(labels.insert(field.label.trim().to_lowercase()));
                match field.kind {
                    Kind::Number => ensure!(field.sample.parse::<f64>().is_ok_and(f64::is_finite)),
                    Kind::Date => {
                        ensure!(
                            field.sample.len() == 10
                                && field.sample.bytes().enumerate().all(|(i, c)| {
                                    if i == 4 || i == 7 {
                                        c == b'-'
                                    } else {
                                        c.is_ascii_digit()
                                    }
                                })
                        );
                        let year = field.sample[..4].parse::<u32>()?;
                        let month = field.sample[5..7].parse::<u32>()?;
                        let day = field.sample[8..].parse::<u32>()?;
                        let days = match month {
                            2 if year.is_multiple_of(400)
                                || (year.is_multiple_of(4) && !year.is_multiple_of(100)) =>
                            {
                                29
                            }
                            2 => 28,
                            4 | 6 | 9 | 11 => 30,
                            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
                            _ => 0,
                        };
                        ensure!(year > 0 && (1..=days).contains(&day))
                    }
                    Kind::Text => {}
                }
            }
            Artifact::Design(v)
        }
        _ => bail!("unexpected role"),
    };
    ensure!(bounded(&json!(artifact)));
    Ok(artifact)
}
