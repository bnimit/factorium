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
    if c.review.log.batch.is_some() {
        check(
            metadata["requirements"]
                .as_array()
                .is_some_and(|items| items.len() == 1)
                && shareable_metadata(&metadata),
        )?;
    }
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
    if c.review.log.batch.is_some() {
        check(
            patch.len() == 5
                && patch.iter().all(|(path, text)| {
                    matches!(
                        path.as_str(),
                        "src/main.tsx"
                            | "src/features/0/View.tsx"
                            | "src/features/0/domain.mjs"
                            | "src/features/0/domain.test.mjs"
                            | "src/features/0/storage.mjs"
                    ) && shareable(text)
                }),
        )?;
    }
    files.extend(patch);
    check(json!(digests(&files)) == c.manifest["files"])?;
    Ok(files)
}
fn shareable_metadata(value: &Value) -> bool {
    match value {
        Value::String(s) => s.is_empty() || shareable(s),
        Value::Array(v) => v.iter().all(shareable_metadata),
        Value::Object(m) => m.values().all(shareable_metadata),
        _ => true,
    }
}
fn shareable(source: &str) -> bool {
    let lower = source.to_ascii_lowercase();
    discovery::permitted(source)
        && ![
            "github_pat_",
            "ghp_",
            "bearer ",
            "prompt:",
            "api-key",
            "-----begin",
            "\\x",
            "\\u",
        ]
        .iter()
        .any(|pattern| lower.contains(pattern))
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
    if c.review.log.batch.is_some() {
        return generated(c);
    }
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
    let mut files = base_files(src)?;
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
    seal(c, files, project, None)
}
fn base_files(src: Files) -> Api<Files> {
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
    files.insert("DEPENDENCIES.json".into(), json!(inventory).to_string());
    Ok(files)
}

fn generated(c: &Current) -> Api<Package> {
    let mut files = base_files(source(c)?)?;
    let work = c.review.work()?;
    let project = &work["project"];
    let receipt = field(&c.manifest, "receipt")?;
    let mut trace = json!({});
    for (path, item) in work["patch"]["trace"].as_object().ok_or(BAD)? {
        trace[path] = json!({"task":item["task"],"role":item["role"],"requirement":project["requirements"][0]["id"]});
    }
    let guide = format!(
        "# Using the app\n\nReviewed action\n\n    {}\n\nOpen the app with empty site storage. Activate the button by keyboard or pointer. Check that the number changes according to the reviewed rule in app/src/project.json and survives reload. Use fictional values on one device. Clearing site data loses the position.\n\n## Upgrade and restore\n\nKeep each build with its own origin and browser profile. Back up a closed profile separately with permission. Try upgrades on a copy first. For rollback, open the previous build and its matching copy in isolation. Never replace newer data. No automatic migration or hosted recovery is provided.\n",
        field(&project["requirements"][0], "action")?.replace(['\r', '\n'], " ")
    );
    let readme=README.replace("It tests the database migration, validation, record operations and builds the application.","It runs the scaffold tests, builds static assets and runs the generated rule test.");
    for (path, text) in [
        ("README.md", readme.as_str()),
        ("LICENSE", LICENSE),
        ("GUIDE.md", &guide),
        (
            "ARCHITECTURE.md",
            "# Local API\n\nReact mounts View from src/main.tsx. In src/features/0, domain.mjs exports step(number) and storage.mjs supplies load() and save(number) for one local numeric position. The button advances the value. Reload reads it from local storage. There is no server API. The nested README, IndexedDB settings, migration and store test belong to the unchanged starter only. No runtime settings or secrets are needed.\n",
        ),
        (
            "RELEASE.md",
            "# Private trial snapshot\n\nSingle numeric action with browser persistence. Independent verification and owner acceptance apply only to the tree and distribution in manifest.json. TRACE.json maps generated paths to their requirement and role. No accounts, synchronization or user data are included.\n",
        ),
        (
            "AGENTS.md",
            "# Working on this snapshot\n\nRead README.md and GUIDE.md. Follow TRACE.json to the reviewed files. Start a fresh branch. Preserve the local data format. Run sh verify.sh offline and rehearse the guide with keyboard, reload and an empty profile. Record new evidence separately. Obtain permission before changing data or publishing.\n",
        ),
        (
            "verify.sh",
            "#!/bin/sh\nset -eu\ncd app\nsh ci.sh\nnode --test src/features/0/domain.test.mjs\n",
        ),
    ] {
        files.insert(path.into(), text.into());
    }
    files.insert("TRACE.json".into(), trace.to_string());
    seal(c, files, project, Some(receipt))
}

fn seal(c: &Current, mut files: Files, project: &Value, receipt: Option<&str>) -> Api<Package> {
    let mut manifest = json!({"schema":"private-browser.v1","tree":c.manifest["tree"],"distribution":c.manifest["dist"],"files":digests(&files)});
    if let Some(pin) = receipt {
        manifest["schema"] = json!("numeric-browser.v1");
        manifest["receipt"] = json!(pin);
    }
    files.insert("manifest.json".into(), manifest.to_string());
    let bytes = archive(&files)?;
    let mut info = json!({"tree":c.manifest["tree"],"digest":hash(&bytes),"bytes":bytes.len(),"project":project,"files":digests(&files),"distribution":c.manifest["dist"]});
    if let Some(pin) = receipt {
        info["acceptance"] = json!(format!(
            "{}.{}.{}",
            pin,
            field(&manifest, "tree")?,
            field(&manifest, "distribution")?
        ));
    }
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
    let c = Current::handoff(&mut s, &id).await?;
    let mut info = package(&c)?.info;
    info["exported"] = json!(c.review.log.workspace["export"] == info["digest"]);
    if let Some(scope) = app
        .policy
        .products
        .as_ref()
        .and_then(|p| p.delivery.as_ref())
        .filter(|scope| !scope.live || c.review.log.batch.is_none())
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
    let mut c = Current::handoff(&mut s, &id).await?;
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

// The creator package has a distinct format and no repository delivery route.
// Reconstruct the final files only. Never serialize drafts, runs or cases.
fn browser_files() -> Files {
    let mut src = Files::new();
    macro_rules! fixed {
        ($($path:literal),*) => {$(src.insert($path.into(),include_str!(concat!(
            "../../../../fixtures/product-starters/browser-local-v1/",$path)).into());)*}
    }
    fixed!(
        "ci.sh",
        "imports.mjs",
        "index.html",
        "package.json",
        "package-lock.json",
        "tsconfig.json"
    );
    src
}
fn creator_source(w: &Value) -> Api<Files> {
    let inv = candidate::creator_tree(w)?;
    check(inv == w["inventory"] && inv["runtime"] == build::RUNTIME)?;
    let mut src = browser_files();
    let patches = w["patches"].as_object().ok_or(BAD)?;
    let edits = w["edits"].as_array().ok_or(BAD)?;
    let paths = [
        "src/domain.mjs",
        "src/storage.mjs",
        "src/domain.test.mjs",
        "src/main.tsx",
        "src/View.tsx",
        "src/style.css",
    ];
    check(patches.len() == paths.len())?;
    for path in paths {
        let patch = edits
            .iter()
            .rev()
            .find(|e| e["patch"]["path"] == path)
            .unwrap_or(&w["patches"][path]);
        let value = field(&patch["patch"], "content")?;
        // Separate numeric ranges in validation expressions before applying
        // the record scanner, while retaining contiguous phone and key markers.
        check(shareable(&value.replace(['[', '{', '|'], " ")) && patch["patch"]["path"] == path)?;
        src.insert(path.into(), value.into());
    }
    check(json!(digests(&src)) == inv["files"])?;
    Ok(src)
}

fn creator_package(app: &App, w: &Value) -> Api<Package> {
    use ring::signature::KeyPair;
    let signer = app.vault.creator_signer.as_ref().ok_or(S::CONFLICT)?;
    let mut files = base_files(creator_source(w)?)?;
    macro_rules! guides {
        ($($path:literal),*) => {$(files.insert($path.into(),include_str!(concat!(
            "../../../../fixtures/creator-handoff/",$path)).into());)*}
    }
    guides!(
        "README.md",
        "GUIDE.md",
        "ARCHITECTURE.md",
        "verify.sh",
        "serve.mjs",
        "replay.mjs"
    );
    files.insert("LICENSE".into(), LICENSE.into());
    let inv = &w["inventory"];
    let receipt = field(&w["evaluation"], "receipt")?;
    let tree = field(inv, "tree")?;
    let distribution = field(&w["build"], "distribution")?;
    let key = hash(signer.public_key().as_ref());
    let manifest = json!({"schema":"creator-browser.v1","profile":build::RUNTIME,
        "key":key,"image":inv["image"],"starter":inv["starter"],"tree":tree,
        "distribution":distribution,"receipt":receipt,"parent":w["subject"]["change"]["parent"],
        "change":"increment","files":digests(&files)});
    let bytes = manifest.to_string();
    files.insert(
        "manifest.sig".into(),
        STANDARD.encode(signer.sign(bytes.as_bytes()).as_ref()),
    );
    files.insert("manifest.json".into(), bytes);
    let archive = archive(&files)?;
    check(archive.len() <= 400000)?;
    let statement = json!({"schema":"creator-reproduction.v1","archive":hash(&archive),
        "manifest":hash(&files["manifest.json"]),"tree":tree,"distribution":distribution,
        "receipt":receipt,"claim":"Independent operator on a fresh second host verified identity, installed the pinned offline cache, passed public tests, rebuilt and replayed Add one and reload without edits, external access or Factorium."}).to_string();
    let independent = if app.vault.attested(statement.as_bytes()) {
        "attested"
    } else {
        "pending"
    };
    let info = json!({"schema":manifest["schema"],"tree":tree,"distribution":distribution,
        "acceptance":format!("{receipt}.{tree}.{distribution}"),"key":key,"digest":hash(&archive),
        "bytes":archive.len(),"files":digests(&files),"independent":independent,"statement":statement});
    Ok(Package {
        info,
        archive: STANDARD.encode(archive),
    })
}

pub(super) async fn creator_info(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path(id): Path<String>,
) -> Api<Json<Value>> {
    let mut s = Session::begin(&app, &h).await?;
    let d = s.snapshot(&id).await?;
    let (version, _) = creator_preview::accepted(&mut s, &d).await?;
    let mut info = creator_package(&app, &d["creator"]["work"])?.info;
    info["version"] = json!(version);
    s.finish(info).await
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CreatorRequest {
    action: String,
    command_id: String,
    expected_revision: i64,
    version: String,
    digest: String,
    consent: bool,
}
pub(super) async fn creator_download(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path(id): Path<String>,
    Json(a): Json<CreatorRequest>,
) -> Api<Json<Value>> {
    let mut s = Session::begin(&app, &h).await?;
    let d = s.snapshot(&id).await?;
    let (version, record) = creator_preview::accepted(&mut s, &d).await?;
    check(a.consent && a.version == version)?;
    let package = creator_package(&app, &d["creator"]["work"])?;
    check(package.info["digest"] == a.digest)?;
    let data = match a.action.as_str() {
        "download" => json!({"archive":package.archive,"digest":a.digest}),
        "backup" => {
            json!({"schema":"counter-backup.v1","value":record["value"],"revision":record["revision"]})
        }
        _ => return Err(BAD),
    };
    if previews::reserve(&mut s, &id, &d, &json!(a), "creator-export").await? {
        let event = format!("creator.{}", a.action);
        audit(
            &mut s.tx,
            &app.policy.operator,
            &event,
            &hash(json!([id, a]).to_string()),
        )
        .await?;
        tasks::iteration::event(&mut s, &id, 0, "docs", &event, None).await?;
    }
    s.finish(data).await
}

// Assemble from reviewed paths only. Trial data is a separate owner decision.
pub(super) fn trial_package(app: &App, r: &Value) -> Api<Package> {
    use factorium_domain::task_graph::OWNERS;
    use ring::signature::KeyPair;
    let signer = app.vault.creator_signer.as_ref().ok_or(S::CONFLICT)?;
    let w = &r["tasks"];
    let inv = &w["versions"][1]["inventory"];
    let a = &w["accepted"];
    check(
        r["paused"] == false
            && w["restored"].is_null()
            && r["incident"].is_null()
            && w["held"] == 0
            && w["verdict"]["outcome"] == "pass"
            && w["receipts"][11]["stage"] == "acceptance"
            && w["receipts"][11]["record"]["snapshot"] == a["digest"]
            && a["parent"] == w["previous"]["digest"]
            && a["tree"] == inv["tree"]
            && a["distribution"] == w["last_verified"]["distribution"]
            && inv["digest"] == w["last_verified"]["inventory"]
            && inv["counts"]["human"] == 0,
    )?;
    let mut src = browser_files();
    if inv["recipe"]["runtime"] == build::RECORDS {
        let imports = src["imports.mjs"].replace(
            "\"./storage.mjs\",",
            "\"./storage.mjs\",\n    \"./records.mjs\",",
        );
        src.insert("imports.mjs".into(), imports);
        src.insert(
            "src/records.mjs".into(),
            include_str!(
                "../../../../fixtures/product-starters/browser-records-v2/src/records.mjs"
            )
            .into(),
        );
    }
    let mut provenance = json!({});
    for (role, paths) in OWNERS {
        let contents = tools::trial_reads(w, role, &inv["files"], paths)?;
        for path in paths {
            let origin = &inv["origins"][*path];
            let code = field(&contents, path)?;
            check(
                origin["role"] == role
                    && matches!(origin["kind"].as_str(), Some("generated" | "repaired"))
                    && origin["origin"] == "offline_control"
                    && shareable(&code.replace(['[', '{', '|'], " ")),
            )?;
            provenance[*path] =
                json!({"kind":origin["kind"],"role":role,"receipt":hash(origin.to_string())});
            src.insert((*path).into(), code.into());
        }
    }
    check(json!(digests(&src)) == inv["files"] && hash(inv["files"].to_string()) == inv["tree"])?;
    let mut files = base_files(src)?;
    let example = &r["contract"]["examples"][0];
    let op = field(example, "operation")?;
    let unit = field(example, "unit")?;
    let usage = match op {
        "split" => {
            "Enter a bill in cents and the participant mask. Check the remainder, exclusions and the updated balances against the approved examples."
        }
        _ => {
            "Enter one local record. Check the displayed result against the approved examples and reopen the browser to test persistence."
        }
    };
    let guide = format!(
        r#"# Private browser app · {op} ({unit})

{usage}

This revision adds a locally persisted rule. Read app/src/domain.test.mjs for public examples, app/src/View.tsx for controls and app/src/storage.mjs for the saved format. Only one browser profile is supported. No account, server sync or hosted deployment is included.

## Install and test

Verify the archive and manifest with the separately supplied acceptance and public key first. Use a disposable offline host with the locked npm cache. From app run `sh ci.sh` then `npm test`. From the parent run `node serve.mjs` and open http://127.0.0.1:4173 in an isolated browser. Stop with Ctrl+C.

## Backup and restore

Keep the source archive and separately authorized replay file private. Use a fresh profile and replay the inputs in order. Check the final result after reload. Replaying restores the tested actions only. Keep a separate copy of your browser profile before replacing any data.

## Troubleshooting

If offline installation fails, verify the cache and lockfile on a clean host. If verification, reload or a result differs, stop and keep the prior copy. Do not edit the signed files.
"#
    );
    files.insert("README.md".into(), guide);
    files.insert(
        "serve.mjs".into(),
        include_str!("../../../../fixtures/creator-handoff/serve.mjs").into(),
    );
    files.insert("LICENSE".into(), LICENSE.into());
    let receipt = field(a, "digest")?;
    let key = hash(signer.public_key().as_ref());
    let manifest = json!({"schema":"trial.browser.v2","origin":"offline_control","receipt":receipt,
      "key":key,"source":inv["digest"],"tree":a["tree"],"distribution":a["distribution"],
      "recipe":inv["recipe"],"provenance":provenance,"verification":hash(w["verdict"].to_string()),
      "files":digests(&files)});
    let bytes = manifest.to_string();
    files.insert(
        "manifest.sig".into(),
        STANDARD.encode(signer.sign(bytes.as_bytes()).as_ref()),
    );
    files.insert("manifest.json".into(), bytes);
    let raw = archive(&files)?;
    check(raw.len() <= 400000)?;
    let statement=json!({"schema":"trial.reproduction.v2","origin":"offline_control","archive":hash(&raw),
      "manifest":hash(&files["manifest.json"]),"tree":a["tree"],"distribution":a["distribution"],
      "receipt":receipt,"claim":"Separate operator and clean host rebuilt the exact source offline, passed public tests, reproduced accepted output and persistence without edits or assistance."}).to_string();
    let independent = if app.vault.attested(statement.as_bytes()) {
        "attested"
    } else {
        "pending"
    };
    let info = json!({"schema":manifest["schema"],"bytes":raw.len(),"digest":hash(&raw),"key":key,"statement":statement,
       "receipt":receipt,"tree":a["tree"],"guide":hash(&files["README.md"]),"independent":independent});
    Ok(Package {
        info,
        archive: STANDARD.encode(raw),
    })
}

// The local renderer and its export templates are available only in developer builds.
#[cfg(not(debug_assertions))]
pub(super) fn local_package(_: &Value) -> Api<Package> {
    Err(BAD)
}

// Recreate from the locked starter and the exact accepted recipe. Nothing
// from the runtime, trials, product note or database is copied to the archive.
#[cfg(debug_assertions)]
pub(super) fn local_package(a: &Value) -> Api<Package> {
    let job = &a["source"];
    let recipe = &job["recipe"];
    check(a["job"].is_string() && a["job"] == job["id"] && recipe["exercise"].is_null())?;
    let bundle = factorium_pilot::provider::local_source::render(recipe).map_err(|_| BAD)?;
    let contract = include_str!("../../../../fixtures/local-demo/contract.json");
    let pins: Value = serde_json::from_str(contract).map_err(|_| BAD)?;
    check(hash(contract) == job["starter"] && bundle["catalog"] == job["catalog"])?;
    let mut files = browser_files();
    files.remove("imports.mjs");
    files.remove("ci.sh");
    macro_rules! server {
        ($($file:literal),*)=>{$(files.insert($file.into(),include_str!(concat!("../../../../fixtures/product-starters/local-web-v1/",$file)).into());)*}
    }
    server!(
        "ci.sh",
        "server/Cargo.toml",
        "server/Cargo.lock",
        "server/src/main.rs"
    );
    for (name, text) in &files {
        check(pins["web"][name] == hash(text) || pins["starter"][name] == hash(text))?;
    }
    for (name, text) in bundle["files"].as_object().ok_or(BAD)? {
        let source = text.as_str().ok_or(BAD)?;
        check(
            job["files"]
                .as_object()
                .ok_or(BAD)?
                .values()
                .filter(|v| v[name] == hash(source))
                .count()
                == 1
                && files.insert(name.clone(), source.into()).is_none(),
        )?;
    }
    let tree = hash(json!(digests(&files)).to_string());
    files.insert(
        "README.md".into(),
        include_str!("../../../../fixtures/local-build/portable/README.md").into(),
    );
    files.insert(
        "project.py".into(),
        include_str!("../../../../fixtures/local-build/portable/project.py").into(),
    );
    files.insert(
        "local_runtime.py".into(),
        include_str!("../../../../tools/local_runtime.py").into(),
    );
    files.insert("LICENSE.txt".into(), LICENSE.into());
    let seed = if recipe["kind"] == "journal" {
        json!({"mood":"Okay","note":"A walk at lunch"})
    } else {
        json!({"label":"Lunch","price":"10.00"})
    };
    files.insert("seed.json".into(), seed.to_string());
    let manifest = json!({"format":1,"app":recipe,"tree":tree,"files":digests(&files),"images":pins["runtime"]["toolchain"]});
    let manifest = manifest.to_string();
    let manifest_digest = hash(&manifest);
    files.insert("manifest.json".into(), manifest);
    let bytes = archive(&files)?;
    let digest = hash(&bytes);
    // Detached and deterministic so prior archive approvals remain byte compatible.
    let receipt = json!({
        "schema":"local.export.v1","profile":"offline","archive":digest,"bytes":bytes.len(),
        "manifest":manifest_digest,"tree":tree,"seal":a["seal"]
    });
    Ok(Package {
        info: json!({"digest":digest,"tree":tree,"seal":a["seal"],"bytes":bytes.len(),
            "receipt":receipt,"receipt_digest":hash(receipt.to_string())}),
        archive: STANDARD.encode(bytes),
    })
}

pub(super) fn consent_local(l: &mut Value, p: &Value) -> Api<()> {
    let a = &l["accepted"];
    check(a["seal"].is_string() && p == &json!({"digest":a["seal"],"consent":true}))?;
    l["delivery"] = local_package(a)?.info["digest"].clone();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::shareable;
    #[test]
    fn screen_untrusted_source() {
        assert!(shareable("export function step(n){return (3*n+7)%19}"));
        for text in [
            "// person@example.invalid",
            "// 4155550123",
            "// prompt: hidden",
            "const x='sk-fictional'",
            "// github_pat_example",
            r#"let name="\u0040""#,
        ] {
            assert!(!shareable(text));
        }
    }
}
