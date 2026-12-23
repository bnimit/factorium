//! A closed set of native controls. No scripts, arbitrary styling, links or assets.
use crate::{catalog::hash, discovery::text};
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
}
