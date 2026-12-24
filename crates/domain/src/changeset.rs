//! Closed, versioned file operations for private record tools. No executable input.
use crate::catalog::hash;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    category: bool,
    kind: String,
    limit: u32,
    unit: String,
}

impl Record {
    pub fn valid(&self) -> bool {
        match self.kind.as_str() {
            "decimal" => {
                (1..=1_000_000).contains(&self.limit)
                    && self.unit.len() == 3
                    && self.unit.bytes().all(|v| v.is_ascii_uppercase())
            }
            "text" => (1..=500).contains(&self.limit) && self.unit.is_empty(),
            _ => false,
        }
    }
}

pub const ORDER: [&str; 3] = ["backend", "frontend", "integration"];
pub fn tasks(base: &str, id: &str) -> Value {
    let mut tasks = vec![];
    for (role, paths, check, risk) in [
        (
            "backend",
            vec!["src/rules.mjs", "src/records.mjs", "src/examples.test.mjs"],
            "Validation boundaries, storage API, correction and deletion",
            "Data loss or incorrect totals",
        ),
        (
            "frontend",
            vec!["src/Entry.tsx"],
            "Input, feedback and keyboard operation",
            "Unclear validation or inaccessible controls",
        ),
        (
            "integration",
            vec!["src/main.tsx"],
            "Bind the interfaces and rebuild together",
            "Schema or dependency drift",
        ),
    ] {
        let after = if role == "integration" {
            vec!["backend", "frontend"]
        } else {
            vec![]
        };
        tasks.push(json!({"id":format!("{id}/{role}"),"role":role,"after":after,"paths":paths,
          "api":"private.records.v1","checks":check,"risk":risk,"reserved_micros":0,
          "stop":"Stop on stale input, overlap, invalid output or failed checks",
          "operation":{"schema":"factorium.patch.v1","task":role,"base":base,"requirements":[id],"path":paths[0],"mode":"100644","variant":"standard"}}))
    }
    Value::Array(tasks)
}

pub fn proposal(tasks: &Value, operation: &Value, record: &Value) -> Option<Value> {
    let role = operation["task"].as_str()?;
    let task = tasks.as_array()?.iter().find(|t| t["role"] == role)?;
    let mut expected = task["operation"].clone();
    let alternate = operation["variant"] == "reverse";
    let guarded = operation["variant"] == "guarded";
    if guarded {
        expected["variant"] = json!("guarded");
    }
    if alternate {
        expected["variant"] = json!("reverse");
    }
    if &expected != operation {
        return None;
    }
    let record: Record = serde_json::from_value(record.clone()).ok()?;
    if !record.valid() {
        return None;
    }
    let mut files = compile(role, &record, alternate);
    if guarded {
        match role {
            "backend" => {
                let store = files.get_mut("src/records.mjs")?;
                *store=store.replace("value === null || !date", "value === null || !/^\\d{4}-\\d{2}-\\d{2}$/.test(date) || new Date(date).toISOString().slice(0,10) !== date");
                let rule = files.get_mut("src/rules.mjs")?;
                *rule = rule.replace(
                    "function parse(raw) {",
                    "function parse(raw) {\n  if (typeof raw !== \"string\") return null;",
                );
            }
            "frontend" => {
                let entry = files.get_mut("src/Entry.tsx")?;
                *entry = entry
                    .replace("<form onSubmit", "<form aria-label=\"Record\" onSubmit")
                    .replace(
                        "<input required",
                        "<input aria-describedby=\"feedback\" required",
                    )
                    .replace("<p role=\"status\"", "<p id=\"feedback\" role=\"status\"");
            }
            "integration" => {
                let main = files.get_mut("src/main.tsx")?;
                *main=main.replace("Local storage unavailable","Local storage unavailable <button onClick={() => location.reload()}>Retry</button>");
            }
            _ => return None,
        }
    }
    if record.category {
        if let Some(store) = files.get_mut("src/records.mjs") {
            *store=store.replace("store.put({ id, raw, value, date })",r#"store.put({ id, raw, value, date, category: (operation.category || "").trim().slice(0,32) })"#);
            let tests = files.get_mut("src/examples.test.mjs")?;
            tests.push_str(r#"assert.equal((await records("demo",true,{...entry,category:" Travel " }))[0].category,"Travel");
"#);
        }
        if let Some(entry) = files.get_mut("src/Entry.tsx") {
            *entry=entry.replace("  const [busy",r#"  const [category,tag] = useState("");
  const [filter,choose] = useState("");
  const [busy"#)
            .replace("date, raw, remove:", "date, raw, category, remove:")
            .replace("setDate(row.date);",r#"setDate(row.date);tag(row.category || "");"#)
            .replace("      <button disabled={busy}>{editing", r#"      <label>Category<input maxLength={32} value={category} onChange={e=>tag(e.target.value)} /></label>
      <button disabled={busy}>{editing"#)
            .replace("    <ul>",r#"    <label>Filter by category<input maxLength={32} value={filter} onChange={e=>choose(e.target.value)} /></label>
    <ul>"#)
            .replace(".map(row => <li",r#".filter(row=>!filter || (row.category || "").toLowerCase()===filter.trim().toLowerCase()).map(row => <li"#)
            .replace("{display(row.value)}",r#"{display(row.value)} {row.category}"#);
        }
    }
    if files.len() != task["paths"].as_array()?.len()
        || files.iter().any(|(path, s)| {
            !task["paths"].as_array().unwrap().contains(&json!(path)) || s.len() > 8192
        })
    {
        return None;
    }
    let digest = hash(json!([operation, files]).to_string());
    Some(json!({"role":role,"operation":operation,"files":files,"digest":digest}))
}

pub fn integrate(proposals: &[Value], selection: &[String]) -> Option<Value> {
    if selection.len() != ORDER.len() {
        return None;
    }
    let mut files = BTreeMap::new();
    let mut chunks = vec![];
    for role in ORDER {
        let p = proposals
            .iter()
            .find(|p| p["role"] == role && selection.iter().any(|d| p["digest"] == *d))?;
        let task = p["files"].as_object()?;
        for (path, source) in task {
            if files.insert(path, source).is_some() {
                return None;
            }
        }
        chunks.push(
            json!({"role":role,"paths":task.keys().collect::<Vec<_>>(),"digest":p["digest"]}),
        );
    }
    Some(json!({"chunks":chunks,"files":files}))
}

fn compile(role: &str, r: &Record, alternate: bool) -> BTreeMap<&'static str, String> {
    let mut files = BTreeMap::new();
    let decimal = r.kind == "decimal";
    match role {
        "backend" => {
            let rule = if decimal {
                format!(
                    r#"export function parse(raw) {{
  if (!/^(0|[1-9]\d{{0,6}})(\.\d{{1,2}})?$/.test(raw)) return null;
  const [whole, cents = ""] = raw.split(".");
  const amount = Number(whole) * 100 + Number(cents.padEnd(2, "0"));
  return amount > 0 && amount <= {} ? amount : null;
}}
export const display = value => (value / 100).toFixed(2) + " {}";
export const summary = (rows, month) => display(rows.filter(x => x.date.startsWith(month + "-")).reduce((sum, x) => sum + x.value, 0));
"#,
                    r.limit * 100,
                    r.unit
                )
            } else {
                format!(
                    r#"export function parse(raw) {{
  const text = raw.trim();
  return text.length > 0 && text.length <= {} ? text : null;
}}
export const display = value => value;
export const summary = rows => String(rows.length);
"#,
                    r.limit
                )
            };
            files.insert("src/rules.mjs", rule);
            files.insert(
                "src/records.mjs",
                STORE.replace(
                    "SORT",
                    if alternate {
                        "b.id.localeCompare(a.id)"
                    } else {
                        "a.id.localeCompare(b.id)"
                    },
                ),
            );
            let cases = if decimal {
                format!(
                    r#"assert.equal(parse("0.01"), 1);
assert.equal(parse("{}"), {});
assert.equal(parse("{}.01"), null);
assert.equal(parse("0.011"), null);
assert.equal(summary([{{date:"2025-01-31",value:1}},{{date:"2025-02-01",value:2}}],"2025-01"),"0.01 {}");"#,
                    r.limit,
                    r.limit * 100,
                    r.limit,
                    r.unit
                )
            } else {
                format!(
                    r#"assert.equal(parse("x".repeat({0})), "x".repeat({0}));
assert.equal(parse("x".repeat({0}+1)), null);
assert.equal(summary([{{}}]), "1");"#,
                    r.limit
                )
            };
            files.insert("src/examples.test.mjs", TEST.replace("CASES", &cases));
        }
        "frontend" => {
            files.insert("src/Entry.tsx",ENTRY.replace("      EXTRA",if decimal{r#"      <label>Date<input type="date" required value={date} onChange={e => setDate(e.target.value)} /></label>
      <label>Month<input type="month" required value={month} onChange={e => setMonth(e.target.value)} /></label>"#}else{""})
            .replace("INPUT_KIND",if decimal{"decimal"}else{"text"})
            .replace("DIRECTION",if alternate{"[...rows].reverse()"}else{"rows"})
            .replace("SHOW_DATE",if decimal{"{row.date} "}else{""})
            .replace("SUMMARY",if decimal{"Monthly total"}else{"Count"}));
        }
        "integration" => {
            files.insert(
                "src/main.tsx",
                MAIN.replace("SPACING", if alternate { "12" } else { "20" }),
            );
        }
        _ => {}
    }
    files
}

const STORE: &str = r#"import { openStore } from "../migrations/001.mjs";
import { parse } from "./rules.mjs";

export async function records(name, allowed, operation) {
  if (!allowed) throw Error("Access denied");
  const db = await openStore(name);
  try {
    return await new Promise((resolve, reject) => {
      const tx = db.transaction("records", operation ? "readwrite" : "readonly");
      const store = tx.objectStore("records");
      if (operation) {
        const {id, raw, date, remove} = operation;
        const value = parse(raw);
        if (!id || (!remove && (value === null || !date))) {
          tx.abort();
          reject(Error("Invalid entry"));
          return;
        }
        if (remove) store.delete(id);
        else store.put({ id, raw, value, date });
      }
      const result = store.getAll();
      tx.oncomplete = () => resolve(result.result.sort((a,b) => SORT));
      tx.onabort = () => reject(Error("Could not save"));
    });
  } finally { db.close(); }
}
"#;

const TEST: &str = r#"import "fake-indexeddb/auto";
import assert from "node:assert/strict";
import { parse, summary } from "./rules.mjs";
import { records } from "./records.mjs";

CASES
const entry = {id:"sample",raw:"1",date:"2025-01-01"};
assert.equal((await records("demo",true,entry)).length,1);
assert.equal((await records("demo",true,entry)).length,1);
assert.equal((await records("demo",true)).length,1);
assert.equal((await records("demo",true,{...entry,remove:true})).length,0);
"#;

const ENTRY: &str = r#"import React, { useState } from "react";
import { display, summary } from "./rules.mjs";
import project from "./project.json";

export default function Entry({ initial, commit }) {
  const now = new Date();
  const today = new Date(now.getTime()-now.getTimezoneOffset()*60000).toISOString().slice(0,10);
  const [date,setDate] = useState(today);
  const [month,setMonth] = useState(today.slice(0,7));
  const [rows,setRows] = useState(initial);
  const [raw,setRaw] = useState("");
  const [editing,setEditing] = useState("");
  const [message,show] = useState("");
  const [busy,lock] = useState(false);
  async function save(remove = "") {
    lock(true);
    try {
      setRows(await commit({id:remove || editing || crypto.randomUUID(), date, raw, remove:!!remove}));
      setRaw("");
      setEditing("");
      show(remove ? "Deleted" : "Saved");
    } catch { show("Could not save. Check the value and try again."); }
    finally { lock(false); }
  }
  return <>
    <h1>{project.title}</h1>
    <form onSubmit={e => { e.preventDefault(); void save(); }}>
      <label>{project.screens[0].caption}<input required inputMode="INPUT_KIND" value={raw} onChange={e => setRaw(e.target.value)} /></label>
      EXTRA
      <button disabled={busy}>{editing ? "Update" : "Save"}</button>
    </form>
    <p role="status">{message}</p>
    <p>SUMMARY · <output>{summary(rows,month)}</output></p>
    <ul>{DIRECTION.map(row => <li key={row.id}>
      SHOW_DATE{display(row.value)}{" "}
      <button disabled={busy} onClick={() => {setEditing(row.id);setRaw(row.raw);setDate(row.date);}}>Edit</button>
      <button disabled={busy} onClick={() => void save(row.id)}>Delete</button>
    </li>)}</ul>
  </>;
}
"#;

const MAIN: &str = r#"import React from "react";
import { createRoot } from "react-dom/client";
import project from "./project.json";
import { records } from "./records.mjs";
import Entry from "./Entry";

document.title = project.title;
const root = createRoot(document.getElementById("app")!);
const commit = operation => records(project.store,true,operation);
records(project.store,true).then(
  initial => root.render(<div style={{maxWidth:620, margin:"auto", padding:SPACING, overflowWrap:"anywhere", fontFamily:"system-ui"}}>
    <style>{"input,label{display:block;max-width:100%;box-sizing:border-box}input,button{font:inherit;padding:8px;margin:4px 0}ul{padding-left:16px}button{margin-right:6px}"}</style>
    <Entry initial={initial} commit={commit} />
  </div>),
  () => root.render(<p role="alert">Local storage unavailable</p>)
);
"#;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn record_sources_follow_format_contract() {
        for (kind, unit) in [("text", ""), ("decimal", "USD")] {
            let record = json!({"kind":kind,"unit":unit,"limit":20});
            for task in tasks("tree", "entry").as_array().unwrap() {
                for variant in ["standard", "reverse", "guarded"] {
                    let mut op = task["operation"].clone();
                    op["variant"] = json!(variant);
                    let files = proposal(&tasks("tree", "entry"), &op, &record).unwrap();
                    for (path, value) in files["files"].as_object().unwrap() {
                        let source = value.as_str().unwrap();
                        assert!(
                            source.ends_with('\n') && source.lines().all(|s| s.trim_end() == s),
                            "{kind} {variant} {path}"
                        );
                    }
                }
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceFile {
    path: String,
    source: String,
}

/// A provider can author bytes, never file modes, ownership or dependencies.
pub fn source_files(reply: &str, allowed: &Value) -> Option<BTreeMap<String, String>> {
    let files: Vec<SourceFile> = serde_json::from_str(reply).ok()?;
    let writes = allowed.as_array()?;
    if files.len() != writes.len() || files.is_empty() || reply.len() > 1024 {
        return None;
    }
    let mut output = BTreeMap::new();
    for f in files {
        let lower = f.source.to_ascii_lowercase();
        if !writes.contains(&json!(f.path))
            || f.source.trim().is_empty()
            || f.source.contains('\0')
            || [
                "#!",
                "http:",
                "https:",
                "fetch",
                "xmlhttprequest",
                "websocket",
                "sendbeacon",
                "eventsource",
                "import(",
                "require(",
                "process.",
                "node:",
                "eval(",
                "new function",
                "import.meta",
                "../",
                "navigator.",
                "worker(",
            ]
            .iter()
            .any(|s| lower.contains(s))
            || output.insert(f.path, f.source).is_some()
        {
            return None;
        }
    }
    Some(output)
}
