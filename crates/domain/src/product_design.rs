//! A closed set of native controls. No scripts, arbitrary styling, links or assets.
use crate::{catalog::hash, discovery::text};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
pub const STATES: [&str; 6] = [
    "ready",
    "loading",
    "empty",
    "error",
    "permission",
    "recovery",
];

pub fn label(s: &str) -> bool {
    let lower = s.to_lowercase();
    text(s, 100)
        && !s.contains(['<', '>', '{', '}', '`', '\\'])
        && ![
            "javascript:",
            "data:",
            "file:",
            "//",
            "onerror=",
            "onclick=",
            "url(",
        ]
        .iter()
        .any(|s| lower.contains(s))
}

pub fn suggestion(v: &Value) -> bool {
    matches!(v["layout"].as_str(), Some("guided" | "overview"))
        && matches!(v["palette"].as_str(), Some("ocean" | "plum" | "citrus"))
        && matches!(v["control"].as_str(), Some("field" | "note" | "toggle"))
        && v["title"].as_str().is_some_and(label)
}

pub fn compose(doc: &Value, a: &Value) -> Option<Value> {
    let items = doc["definition"]["spec"]["items"].as_array()?;
    let first: Vec<_> = items.iter().filter(|r| r["priority"] == "first").collect();
    let keys = [
        "command_id",
        "action",
        "expected_revision",
        "architecture",
        "layout",
        "palette",
        "control",
        "title",
        "captions",
        "order",
        "breakpoint",
    ];
    if !a.as_object()?.keys().all(|k| keys.contains(&k.as_str())) {
        return None;
    }
    let mut options = json!({"layout":"guided","palette":"plum","control":"field","title":"My workspace","breakpoint":640,"captions":{},"order":first.iter().map(|r|r["id"].clone()).collect::<Vec<_>>()});
    for (key, v) in a.as_object()? {
        if options.get(key).is_some() {
            options[key] = v.clone()
        }
    }
    if !suggestion(&options) || !(400..=1100).contains(&options["breakpoint"].as_u64()?) {
        return None;
    }
    let order = options["order"].as_array()?;
    let captions = options["captions"].as_object()?;
    if order.len() != first.len()
        || order.is_empty()
        || captions
            .iter()
            .any(|(id, t)| !order.contains(&json!(id)) || !t.as_str().is_some_and(label))
    {
        return None;
    }
    let mut screens = vec![];
    for (i, id) in order.iter().enumerate() {
        let r = first.iter().find(|r| r["id"] == *id)?;
        if order[..i].contains(id)
            || r["depends"]
                .as_array()?
                .iter()
                .any(|dep| !order[..i].contains(dep))
        {
            return None;
        }
        let caption = captions.get(id.as_str()?).unwrap_or(&r["action"]);
        if !label(caption.as_str()?) {
            return None;
        }
        screens.push(json!({"requirement":id,"caption":caption,"control":options["control"],"next":order.get(i+1),"previous":i.checked_sub(1).and_then(|j|order.get(j))}));
    }
    let mut result = json!({"schema":"factorium.design.v1","definition":doc["definition"]["digest"],"architecture":doc["architecture"]["digest"],"options":options,"screens":screens,"states":STATES,"data":"fictional only"});
    result["digest"] = json!(hash(result.to_string()));
    Some(result)
}
/// One required initial feature. Navigation and form labels are data only.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SketchV1 {
    pub title: String,
    pub navigation: String,
    pub field: String,
    pub action: String,
    pub records: String,
    pub empty: String,
    pub error: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InterfaceV1 {
    pub entity: String,
    pub property: String,
    pub format: String,
    pub storage: String,
    pub write: String,
    pub read: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AcceptanceV1 {
    pub id: String,
    pub requirement: String,
    pub method: String,
    pub severity: String,
    pub owner: String,
    pub input: String,
    pub expected: String,
    pub boundary: String,
    pub negative: String,
    pub error: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WalkthroughV1 {
    pub sketch: SketchV1,
    pub model: InterfaceV1,
    pub criteria: Vec<AcceptanceV1>,
}
fn permitted_label(value: &str, release: &Value) -> bool {
    let normalize = |s: &str| {
        s.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    let name = normalize(value);
    label(value)
        && value.chars().any(char::is_alphanumeric)
        && !["alert(", "eval(", "function(", "=>"]
            .iter()
            .any(|pattern| name.contains(pattern))
        && !value.contains(['\n', '\r', '\t'])
        && value.trim() == value
        && [
            &release["intent"]["exclusions"],
            &release["scope"]["deferred"],
        ]
        .iter()
        .all(|v| {
            v.as_str().is_some_and(|s| {
                s.split(['\n', ',', ';']).all(|line| {
                    let item = normalize(line);
                    let item = item.strip_prefix("no ").unwrap_or(&item);
                    item.is_empty() || !format!(" {name} ").contains(&format!(" {item} "))
                })
            })
        })
}
impl SketchV1 {
    pub fn valid(&self, r: &Value) -> bool {
        matches!(self.navigation.as_str(), "tabs" | "steps")
            && !self.field.eq_ignore_ascii_case(&self.action)
            && !self.action.eq_ignore_ascii_case(&self.records)
            && !self.field.eq_ignore_ascii_case(&self.records)
            && !self.records.eq_ignore_ascii_case("New entry")
            && [
                &self.title,
                &self.field,
                &self.action,
                &self.records,
                &self.empty,
                &self.error,
            ]
            .iter()
            .all(|s| permitted_label(s, r))
    }
}
impl InterfaceV1 {
    pub fn valid(&self, r: &Value) -> bool {
        self.storage == "indexeddb"
            && self.write == "add"
            && self.read == "list"
            && matches!(self.format.as_str(), "text" | "count")
            && [
                "local storage",
                "indexeddb",
                "browser storage",
                "save",
                "reload",
            ]
            .iter()
            .all(|s| permitted_label(s, r))
            && [&self.entity, &self.property].iter().all(|s| {
                !matches!(s.to_ascii_lowercase().as_str(), "constructor" | "prototype")
                    && permitted_label(s, r)
                    && s.len() <= 40
                    && s.starts_with(|c: char| c.is_ascii_alphabetic())
                    && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            })
    }
    pub fn accepts(&self, input: &str) -> bool {
        match self.format.as_str() {
            "text" => label(input) && input.trim() == input && !input.contains(['\n', '\r', '\t']),
            "count" => input
                .parse::<u32>()
                .is_ok_and(|n| n <= 999999 && n.to_string() == input),
            _ => false,
        }
    }
}
impl WalkthroughV1 {
    pub fn valid(&self, r: &Value) -> bool {
        let [test] = self.criteria.as_slice() else {
            return false;
        };
        self.sketch.valid(r)
            && self.model.valid(r)
            && test.id == "AC1"
            && test.requirement == "R1"
            && test.method == "save_reload"
            && test.severity == "critical"
            && test.owner == "qa"
            && test.expected == test.input
            && test.input != test.boundary
            && self.model.accepts(&test.input)
            && self.model.accepts(&test.boundary)
            && !self.model.accepts(&test.negative)
            && test.error == self.sketch.error
            && if self.model.format == "text" {
                test.boundary.chars().count() == 1 && test.negative.is_empty()
            } else {
                test.boundary == "0" && test.negative == "-1"
            }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn layout_is_closed_and_ordered() {
        let d = json!({"definition":{"spec":{"items":[{"id":"a","action":"Add","priority":"first","depends":[]},{"id":"b","action":"Review","priority":"first","depends":["a"]}]}}});
        assert!(compose(&d, &json!({})).is_some());
        for invalid in [
            json!({"order":["b","a"]}),
            json!({"order":["a","a"]}),
            json!({"captions":{"a":"javascript:foo"}}),
            json!({"control":"record"}),
            json!({"href":"x"}),
            json!({"breakpoint":null}),
        ] {
            assert!(compose(&d, &invalid).is_none())
        }
    }

    #[test]
    fn design_excludes_incompatible_storage_and_deferred_actions() {
        let release = json!({"intent":{"exclusions":"No upload, local storage"},"scope":{"deferred":"Photos"}});
        let model:InterfaceV1=serde_json::from_value(json!({"entity":"Entry","property":"count","format":"count","storage":"indexeddb","write":"add","read":"list"})).unwrap();
        assert!(!model.valid(&release));
        assert!(permitted_label("Enter a count", &release));
        assert!(!permitted_label("Upload file", &release));
        assert!(!permitted_label("Add photos", &release));
        for s in ["0", "1", "999999"] {
            assert!(model.accepts(s));
        }
        for s in ["", "01", "+1", "-1", "1.2", "1000000"] {
            assert!(!model.accepts(s));
        }
    }
}
