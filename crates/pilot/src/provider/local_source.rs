//! Render only the reviewed local catalog. No free-text substitution.
use anyhow::Result;
use serde_json::Value;

#[cfg(debug_assertions)]
pub fn render(input: &Value) -> Result<Value> {
    use anyhow::ensure;
    use base64::{Engine, engine::general_purpose::STANDARD};
    use factorium_domain::catalog::hash;
    use ring::signature::{ED25519, UnparsedPublicKey};
    use serde_json::json;
    let catalog = include_bytes!("../../../../fixtures/local-build/sources.json");
    let key = STANDARD.decode(include_str!("../../../../config/local-sources.pub").trim())?;
    let sig =
        STANDARD.decode(include_str!("../../../../fixtures/local-build/sources.sig").trim())?;
    UnparsedPublicKey::new(&ED25519, key).verify(catalog, &sig)?;
    let pins: Value = serde_json::from_slice(catalog)?;
    let rules = include_str!("../../../../config/local-quality.json");
    ensure!(pins["quality"] == hash(rules));
    let mut quality: Value = serde_json::from_str(rules)?;
    let count = input["amount"]
        .as_u64()
        .ok_or_else(|| anyhow::anyhow!("missing setting"))?;
    let first = match input["layout"].as_str() {
        Some("task-first") => "true",
        Some("summary-first") => "false",
        _ => anyhow::bail!("unknown layout"),
    };
    macro_rules! source {
        ($kind:literal,$file:literal) => {
            (
                concat!($kind, "/", $file),
                $file,
                include_str!(concat!(
                    "../../../../fixtures/local-build/",
                    $kind,
                    "/",
                    $file
                )),
            )
        };
    }
    macro_rules! owned {
        ($kind:literal) => {
            [
                source!($kind, "src/View.tsx"),
                source!($kind, "src/api.ts"),
                source!($kind, "src/view.test.tsx"),
                source!($kind, "src/style.css"),
                source!($kind, "server/migrations/001.sql"),
                source!($kind, "server/src/app.rs"),
                source!($kind, "server/tests/api.rs"),
                (
                    "main.tsx",
                    "src/main.tsx",
                    include_str!("../../../../fixtures/local-build/main.tsx"),
                ),
            ]
        };
    }
    let (path, title, files) = match input["kind"].as_str() {
        Some("journal") if (2..=31).contains(&count) => {
            ("/entries", "Daily reflections", owned!("journal"))
        }
        Some("expense") if (2..=12).contains(&count) => {
            ("/items", "Split the bill", owned!("expense"))
        }
        _ => anyhow::bail!("unavailable product"),
    };
    let mut rendered = json!({});
    for (id, file, raw) in files {
        ensure!(pins[id] == hash(raw));
        rendered[file] = json!(
            raw.replace("__COUNT__", &count.to_string())
                .replace("__FIRST__", first)
                .replace("__PATH__", path)
                .replace("__TITLE__", title)
        );
    }
    if input.get("tags").is_some() {
        ensure!(input["tags"] == true && path == "/entries" && input.get("exercise").is_none());
        for (id, file, raw) in [
            source!("tags", "src/View.tsx"),
            source!("tags", "src/api.ts"),
            source!("tags", "src/view.test.tsx"),
            source!("tags", "src/style.css"),
            source!("tags", "server/src/app.rs"),
            source!("tags", "server/tests/api.rs"),
            source!("tags", "server/migrations/002.sql"),
        ] {
            ensure!(pins[id] == hash(raw));
            rendered[file] = json!(
                raw.replace("__COUNT__", &count.to_string())
                    .replace("__FIRST__", first)
                    .replace("__PATH__", path)
            );
        }
    }
    // Only the signed, bounded exercises may depart from the clean source.
    // Each correction removes exactly one transformation.
    if let Some(name) = input.get("exercise") {
        let faults = quality["exercises"][name.as_str().unwrap_or_default()]
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("unknown exercise"))?;
        for id in faults {
            ensure!(id != "aggregate" || path == "/items");
            let patch = &quality["patches"][id.as_str().unwrap_or_default()];
            let part = |i: usize| {
                patch[i]
                    .as_str()
                    .ok_or_else(|| anyhow::anyhow!("unknown edit"))
            };
            let file = part(0)?;
            let text = rendered[file]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("missing file"))?;
            let from = part(1)?;
            rendered[file] = json!(if file == "src/style.css" {
                format!("{text}{from}\n")
            } else {
                ensure!(text.matches(from).count() == 1);
                text.replace(from, part(2)?)
            });
        }
    }
    if let Some(map) = quality.as_object_mut() {
        map.remove("exercises");
        map.remove("patches");
    }
    Ok(
        json!({"quality":quality,"starter":pins["starter"],"catalog":hash(catalog),"files":rendered}),
    )
}

#[cfg(not(debug_assertions))]
pub fn render(_: &Value) -> Result<Value> {
    anyhow::bail!("no rehearsal source")
}
