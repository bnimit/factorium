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

/// The renderer accepts this exact representation only. Text is inert.
pub fn trial_sketch(contract: &Value, layout: &str, seq: i64, until: u64) -> Option<Value> {
    let storage = contract["data"]["storage"].as_str()?;
    let stories = contract["stories"].as_array()?;
    if contract["confirmed"] != true
        || !matches!(layout, "guided" | "overview")
        || !matches!(storage, "local" | "session")
        || !matches!(
            contract["assessment"]["state"].as_str(),
            Some("candidate" | "unverified")
        )
        || contract["conflict"] == true
        || !(1..=12).contains(&stories.len())
    {
        return None;
    }
    let constraints = contract["terms"]["constraints"].as_array()?;
    let exclusions = contract["terms"]["exclusions"].as_array()?;
    for value in constraints
        .iter()
        .chain(exclusions)
        .map(|v| &v["text"])
        .chain([&contract["risk"]])
    {
        let value = value.as_str()?;
        if !text(value, 512) || value.contains(['<', '>']) {
            return None;
        }
    }
    // Decline a sketch when the selected lifetime contradicts an explicit need.
    for value in stories.iter().chain(constraints) {
        let line = value["text"].as_str()?.to_lowercase();
        let incompatible = if storage == "session" {
            [
                "across visits",
                "after restart",
                "after reopening",
                "between sessions",
            ]
        } else {
            [
                "session only",
                "no persistence",
                "until the tab closes",
                "clear on close",
            ]
        };
        if incompatible.iter().any(|phrase| line.contains(phrase)) {
            return None;
        }
    }
    let mut screens = vec![];
    for story in stories {
        let title = story["text"].as_str()?;
        if !label(title) || !matches!(story["operation"].as_str(), Some("split" | "sum" | "save")) {
            return None;
        }
        let examples: Vec<_> = contract["examples"]
            .as_array()?
            .iter()
            .filter(|v| v["story"] == story["id"])
            .collect();
        if examples.is_empty()
            || examples.iter().any(|x| {
                x["goal"] != story["goal"]
                    || x["unit"] != story["unit"]
                    || x["operation"] != story["operation"]
                    || !x["input"].as_str().is_some_and(label)
                    || !x["expected"].as_str().is_some_and(label)
            })
        {
            return None;
        }
        screens.push(json!({"story":story["id"],"goal":story["goal"],"title":title,"operation":story["operation"],"unit":story["unit"],"widget":"example-picker","label":"Choose an example","examples":examples}));
    }
    let mut deps = vec![];
    const LOCK: &str =
        include_str!("../../../fixtures/product-starters/browser-local-v1/package-lock.json");
    let lock: Value = serde_json::from_str(LOCK).ok()?;
    for name in ["react", "react-dom", "scheduler"] {
        let pkg = &lock["packages"][format!("node_modules/{name}")];
        deps.push(json!({"name":name,"version":pkg["version"].as_str()?,"integrity":pkg["integrity"].as_str()?}));
    }
    Some(
        json!({"schema":"trial.sketch.v1","scope":contract["digest"],"version":contract["version"],
        "seq":seq,"until":until,"layout":layout,"keyboard":true,
        "screens":screens,"states":["empty","ready","error","recovery"],
        "constraints":contract["terms"]["constraints"],"exclusions":contract["terms"]["exclusions"],
        "data":{"id":contract["data"]["id"],"storage":storage,"schema":"entries v1 (id, goal, input, result)","interfaces":["save(entry)","read(id)","remove(id)"]},
        "gap":contract["gap"],"risks":[contract["risk"],if storage=="local"{"Clearing browser data removes every entry."}else{"Closing the tab removes every entry."}],
        "lock":hash(LOCK),"dependencies":deps}),
    )
}

#[cfg(test)]
mod trial_tests {
    use super::*;
    #[test]
    fn reject_unrenderable_or_unsupported_sketch() {
        let mut c = json!({"confirmed":true,"risk":"Local loss","terms":{"constraints":[],"exclusions":[]},"data":{"storage":"local"},"assessment":{"state":"candidate"},
            "stories":[{"id":"a","text":"Save entry","operation":"save"}],
            "examples":[{"story":"a","operation":"save","input":"x","expected":"x"}]});
        assert!(trial_sketch(&c, "guided", 1, 1).is_some());
        assert!(trial_sketch(&c, "canvas", 1, 1).is_none());
        c["data"]["storage"] = json!("cloud");
        assert!(trial_sketch(&c, "guided", 1, 1).is_none());
        c["data"]["storage"] = json!("session");
        c["risk"] = json!("<img onerror=alert(1)>");
        assert!(trial_sketch(&c, "guided", 1, 1).is_none());
        c["risk"] = json!("Local loss");
        c["terms"] = json!({"constraints":[{"text":"Must persist across visits"}],"exclusions":[]});
        assert!(trial_sketch(&c, "guided", 1, 1).is_none());
        c["data"]["storage"] = json!("local");
        assert!(trial_sketch(&c, "guided", 1, 1).is_some());
        c["stories"][0]["text"] = json!("<svg>");
        assert!(trial_sketch(&c, "guided", 1, 1).is_none());
    }
}

/// Only semantic presets are accepted. Renderer never evaluates CSS, markup or URLs from turns.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DesignSpecV2 {
    schema: String,
    audience: String,
    title: String,
    widget: String,
    rationale: String,
    primary: String,
    secondary: String,
    layout: String,
    states: Vec<String>,
    breakpoint: u16,
    colors: [String; 3],
    typography: [u16; 3],
    spacing: [u16; 3],
    focus: String,
    motion: String,
    assets: String,
    screens: Vec<GoalScreen>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct GoalScreen {
    goal: String,
    action: String,
    outcome: String,
    acceptance: String,
}

impl DesignSpecV2 {
    pub fn propose(scope: &Value, reply: &Value, refine: bool) -> Option<Self> {
        let mut spec = crate::catalog::OUTPUTS["ux_spec.v2"].clone();
        let proposal = reply.as_object()?;
        if proposal.len() != 6 {
            return None;
        }
        for key in [
            "widget",
            "title",
            "rationale",
            "primary",
            "secondary",
            "layout",
        ] {
            spec[key] = proposal.get(key)?.clone();
        }
        if refine {
            spec["layout"] = json!(match spec["layout"].as_str()? {
                "task-first" => "summary-first",
                "summary-first" => "task-first",
                _ => return None,
            });
        }
        spec["audience"] = scope["audience"].clone();
        spec["screens"]=Value::Array(scope["goals"].as_array()?.iter().map(|g|
            json!({"goal":g["id"],"action":g["action"],"outcome":g["example"],"acceptance":g["acceptance"]})).collect());
        let result: Self = serde_json::from_value(spec).ok()?;
        result.matches(scope).then_some(result)
    }
    pub fn matches(&self, scope: &Value) -> bool {
        let ids = match self.widget.as_str() {
            "timeline" => ["record", "history"],
            "receipt" => ["items", "shares"],
            _ => return false,
        };
        self.schema == "ux_spec.v2"
            && self.audience == scope["audience"]
            && matches!(self.layout.as_str(), "task-first" | "summary-first")
            && self.colors == ["#14213d", "#ffffff", "#4338ca"]
            && self.typography == [16, 24, 32]
            && self.spacing == [8, 16, 24]
            && self.breakpoint == 600
            && self.focus == "visible"
            && self.motion == "none"
            && self.assets == "system fonts only"
            && self.states
                == [
                    "empty",
                    "pending",
                    "error",
                    "retry",
                    "success",
                    "populated",
                    "long-content",
                ]
            && [
                &self.audience,
                &self.title,
                &self.rationale,
                &self.primary,
                &self.secondary,
            ]
            .iter()
            .all(|x| label(x))
            && self.screens.len() == ids.len()
            && scope["goals"]
                .as_array()
                .is_some_and(|v| v.len() == ids.len())
            && self.screens.iter().enumerate().all(|(i, s)| {
                let g = &scope["goals"][i];
                s.goal == ids[i]
                    && s.goal == g["id"]
                    && s.action == g["action"]
                    && s.outcome == g["example"]
                    && s.acceptance == format!("AC-{}", s.goal)
                    && s.acceptance == g["acceptance"]
                    && label(&s.action)
                    && label(&s.outcome)
            })
    }
}

#[test]
fn design_intent() {
    let spec = &crate::catalog::OUTPUTS["ux_spec.v2"];
    let scope = json!({"audience":spec["audience"],"goals":spec["screens"].as_array().unwrap().iter().map(|v|
        json!({"id":v["goal"],"action":v["action"],"example":v["outcome"],"acceptance":v["acceptance"]})).collect::<Vec<_>>()});
    for (key, invalid) in [
        ("widget", json!("iframe")),
        ("assets", json!("https://invalid.test")),
        ("colors", json!(["white", "white", "white"])),
        ("screens", json!([spec["screens"][0]])),
        ("states", json!(["empty"])),
    ] {
        let mut v = spec.clone();
        v[key] = invalid;
        assert!(
            !serde_json::from_value::<DesignSpecV2>(v)
                .unwrap()
                .matches(&scope)
        );
    }
    assert!(
        serde_json::from_value::<DesignSpecV2>(spec.clone())
            .unwrap()
            .matches(&scope)
    );
}
