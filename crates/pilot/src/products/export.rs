//! Recreate only the verified file set, then add the independent handoff files.
use super::*;
use axum::extract::State;
use base64::{Engine, engine::general_purpose::STANDARD};
use previews::Current;
type Files = BTreeMap<String, String>;

fn source(c: &Current) -> Api<Files> {
    macro_rules! starter {
        ($path:expr) => {
            include_str!(concat!("../../../../fixtures/product-starters/", $path)).to_owned()
        };
    }
    let mut files = Files::new();
    macro_rules! add {($($path:literal),*)=>{$(files.insert($path.into(),starter!(concat!("web/",$path)));)*}}
    add!(
        "README.md",
        "ci.sh",
        "index.html",
        "migrations/001.mjs",
        "package-lock.json",
        "package.json",
        "settings.example.json",
        "tests/store.test.mjs"
    );
    let work = c.review.work()?;
    let layout = match field(&work, "profile")? {
        "compact" => starter!("compact/src/Layout.tsx"),
        "workspace" => starter!("workspace/src/Layout.tsx"),
        _ => return Err(BAD),
    };
    files.insert("src/Layout.tsx".into(), layout);
    let mut metadata = work["project"].clone();
    metadata.as_object_mut().ok_or(BAD)?.remove("store");
    check(definition::safe_strings(&metadata))?;
    let labels = metadata.to_string().to_ascii_lowercase();
    check(
        !["github_pat_", "ghp_", "bearer "]
            .iter()
            .any(|prefix| labels.contains(prefix))
            && !labels
                .split(|c: char| !c.is_alphanumeric() && c != '-' && c != '_')
                .any(|word| word.starts_with("sk-")),
    )?;
    files.insert("src/project.json".into(), work["project"].to_string());
    let patch: Files = serde_json::from_value(work["patch"]["files"].clone()).map_err(offline)?;
    files.extend(patch);
    check(json!(digests(&files)) == c.manifest["files"])?;
    Ok(files)
}
fn digests(files: &Files) -> Files {
    files
        .iter()
        .map(|(path, text)| (path.clone(), hash(text)))
        .collect()
}

const README: &str = r#"# Private browser app

Use the root instructions here. The README under app describes the original scaffold only.

## Quick start

Check the archive SHA-256 against the receipt you obtained separately. Extract into a fresh directory. Inspect the files and use a dedicated disposable environment with Node 22.24.0 and npm on Linux. No account, model key or environment secret is required. For a clean offline build, supply a populated npm cache matching the included lockfile and run the following command from the package root.

```sh
sh verify.sh
```

To populate a fresh cache with approved registry access, run `npm ci --ignore-scripts --no-audit --no-fund` in app first. This downloads locked dependencies. Run the verification again from the root. It tests the database migration, validation, record operations and builds the application. Serve app/dist on a dedicated private secure origin. For example, with Python 3 run `python3 -m http.server 8080 --bind 127.0.0.1 --directory app/dist` and open http://127.0.0.1:8080 in a fresh browser profile. Stop with Ctrl+C. Use a separate profile per product.

See GUIDE.md for operation and limits, ARCHITECTURE.md for the data contract, DEPENDENCIES.json for dependency rights and manifest.json for source traceability.
"#;
const ARCH: &str = r#"# Architecture and data contract

React mounts Entry in src/main.tsx. Vite bundles static assets. There is no HTTP application API or account server. src/records.mjs exports records(name, allowed, operation). Pass true for local device access. A denied call rejects. Omit the operation for a read. Supply a unique id, raw string and ISO calendar date to insert or replace a record. Set remove to true to delete that id. A successful transaction returns the list. The allowed argument is an application guard. It cannot isolate multiple users of the same browser.

IndexedDB schema 1 uses a records store keyed by id. migrations/001.mjs creates it on upgrade. The stored value is normalized text or integer hundredths. Optional categories are labels. A record never includes a credential. settings.example.json describes local defaults. No secrets are necessary.
"#;
const CONTEXT: &str = r#"# Contributor instructions

Use the root README to build and test from the lockfile. Read app/src/project.json for reviewed behavior and ARCHITECTURE.md for the local storage contract. Work on a new branch. Preserve record ids, unit arithmetic, keyboard access and offline behavior. Test invalid input, edits, deletion, reload and storage failure. Rehearse changes with fictional data and a backed-up store. Ask the owner before changing data scope, permissions or destination. Record new verification separately. The shipped manifest describes only this original snapshot.
"#;
const LICENSE: &str = "Private-use terms\n\nThe product owner and its authorized contributors may run, study and modify these original project files privately. Redistribution or publication requires separate permission from the applicable rights holders. Third-party dependencies retain the licenses identified in DEPENDENCIES.json. No warranty is provided.\n";

pub(super) struct Package {
    pub info: Value,
    pub archive: String,
}
pub(super) fn package(c: &Current) -> Api<Package> {
    c.accepted()?;
    let src = source(c)?;
    let project = &c.review.work()?["project"];
    let rule = &project["record"];
    let behavior = if rule["kind"] == "decimal" {
        format!(
            "Enter positive {} amounts up to {} with at most two fractional digits. Choose a date and select a month for its total.",
            field(rule, "unit")?,
            rule["limit"]
        )
    } else {
        format!(
            "Enter text up to {} UTF-16 code units. The count shows how many entries are saved.",
            rule["limit"]
        )
    };
    let category = if rule["category"] == true {
        " An optional category filter narrows the list only."
    } else {
        ""
    };
    let guide = format!(
        "# Product guide\n\n{behavior}{category} Choose Save. Edit and Update replace a record. Delete removes it. Reopen on the same origin in the same profile to read it again. On a failed write, check the value, site storage and available space before retrying.\n\n## Operations and limits\n\nThis is a single-device trial for fictional records. There is no cloud sync, hosted backup or production service. Clearing site data deletes records. Keep a private backup of the browser profile before upgrading. Retain the previous files and profile together. Restore a copy in a separate profile to avoid overwriting newer entries. Test keyboard use, save, reload and deletion after changes.\n"
    );
    let lock: Value = serde_json::from_str(&src["package-lock.json"]).map_err(offline)?;
    let mut inventory = vec![];
    for (name, pkg) in lock["packages"].as_object().ok_or(BAD)? {
        if name.is_empty() {
            continue;
        }
        check(
            matches!(
                field(pkg, "license")?,
                "MIT" | "ISC" | "BSD-3-Clause" | "Apache-2.0"
            ) && field(pkg, "resolved")?.starts_with("https://registry.npmjs.org/")
                && field(pkg, "integrity")?.starts_with("sha512-"),
        )?;
        inventory.push(json!({"path":name,"version":pkg["version"],"license":pkg["license"],"integrity":pkg["integrity"]}));
    }
    let mut files: Files = src
        .into_iter()
        .map(|(p, v)| (format!("app/{p}"), v))
        .collect();
    for (path, data) in [
        ("README.md", README),
        ("LICENSE", LICENSE),
        ("GUIDE.md", &guide),
        ("ARCHITECTURE.md", ARCH),
        ("AGENTS.md", CONTEXT),
        (
            "verify.sh",
            "#!/bin/sh\nset -eu\ncd app\nsh ci.sh\nnode --test src/examples.test.mjs\n",
        ),
    ] {
        files.insert(path.into(), data.into());
    }
    files.insert("DEPENDENCIES.json".into(), json!(inventory).to_string());
    let manifest = json!({"schema":"private-browser.v1","tree":c.manifest["tree"],"distribution":c.manifest["dist"],"files":digests(&files)});
    files.insert("manifest.json".into(), manifest.to_string());
    let bytes = archive(&files)?;
    let info = json!({"tree":c.manifest["tree"],"digest":hash(&bytes),"bytes":bytes.len(),"project":project,"files":digests(&files),"distribution":c.manifest["dist"]});
    Ok(Package {
        info,
        archive: STANDARD.encode(bytes),
    })
}

// A deterministic USTAR subset. No user-defined paths, modes or metadata.
fn archive(files: &Files) -> Api<Vec<u8>> {
    let mut out = Vec::new();
    for (path, contents) in files {
        check(
            path.len() < 100
                && path.is_ascii()
                && !path.starts_with('/')
                && !path.contains("..")
                && contents.len() < 100000,
        )?;
        let mut h = [0u8; 512];
        h[..path.len()].copy_from_slice(path.as_bytes());
        h[100..124].copy_from_slice(b"0000644\x000000000\x000000000\x00");
        h[124..136].copy_from_slice(format!("{:011o}\0", contents.len()).as_bytes());
        h[136..148].copy_from_slice(b"00000000000\0");
        h[148..156].fill(b' ');
        h[156] = b'0';
        h[257..265].copy_from_slice(b"ustar\x0000");
        let sum = h.iter().map(|b| *b as u32).sum::<u32>();
        h[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        out.extend(h);
        out.extend(contents.as_bytes());
        out.resize(out.len().next_multiple_of(512), 0);
    }
    out.resize(out.len() + 1024, 0);
    Ok(out)
}

pub(super) async fn inspect(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path(id): Path<String>,
) -> Api<Json<Value>> {
    let mut s = Session::begin(&app, &h).await?;
    let c = Current::load(&mut s, &id).await?;
    let mut info = package(&c)?.info;
    info["exported"] = json!(c.review.log.workspace["export"] == info["digest"]);
    if let Some(scope) = app
        .policy
        .products
        .as_ref()
        .and_then(|p| p.delivery.as_ref())
    {
        info["delivery"] = json!({"account":scope.account,"live":scope.live});
    }
    s.finish(info).await
}
pub(super) async fn download(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path(id): Path<String>,
    Json(a): Json<Value>,
) -> Api<Json<Value>> {
    let mut s = Session::begin(&app, &h).await?;
    let mut c = Current::load(&mut s, &id).await?;
    let package = package(&c)?;
    check(
        a["digest"] == package.info["digest"] && a["action"] == "download" && a["consent"] == true,
    )?;
    if previews::reserve(&mut s, &id, &c.doc, &a, "export").await? {
        c.review.log.workspace["export"] = package.info["digest"].clone();
        c.event("owner", "export")?;
        c.review.save(&mut s).await?;
        audit(
            &mut s.tx,
            &app.policy.operator,
            "product.export",
            field(&a, "command_id")?,
        )
        .await?;
    }
    s.finish(json!({"digest":package.info["digest"],"archive":package.archive}))
        .await
}
