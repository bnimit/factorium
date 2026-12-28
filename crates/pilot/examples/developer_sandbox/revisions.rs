//! Checkout-local Manual Build history. The session lock serializes all writes.
//! No provider credentials, prompts, raw answers, approvals or executable test scripts.
use super::*;
use factorium_domain::{
    agent_workflow::{CodeRejection, Example},
    catalog::hash,
};
use history::{Store, now};

const KEEP: usize = 12;
const MAX_CASES: usize = 12;

// Keep the optional label outside the model's workflow schema. Existing
// archived examples retain their exact on-disk representation.
#[derive(Clone, Deserialize, Serialize)]
#[serde(untagged, deny_unknown_fields)]
pub(super) enum Case {
    Standard(Example),
    Labeled {
        presses: Vec<String>,
        label: String,
        expected: String,
    },
}

impl Case {
    fn plan(&self) -> (Example, Option<&str>) {
        match self {
            Self::Standard(example) => (example.clone(), None),
            Self::Labeled {
                presses,
                label,
                expected,
            } => (
                Example::Text {
                    presses: presses.clone(),
                    field: "body".into(),
                    comparison: "equals".into(),
                    expected: expected.clone(),
                },
                Some(label),
            ),
        }
    }
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Book {
    version: String,
    serial: u64,
    selected: Option<String>,
    rows: Vec<Row>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Row {
    id: String,
    number: u64,
    created: u64,
    expires: u64,
    role: String,
    model: String,
    micros: i64,
    source: String,
    digest: String,
    parent: Option<String>,
    parent_digest: Option<String>,
    root: Option<String>,
    cases: Vec<Case>,
    outcome: Value,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Action {
    List,
    Restore {
        version: String,
        id: String,
    },
    Delete {
        version: String,
        id: String,
    },
    Test {
        version: String,
        id: String,
        cases: Vec<Case>,
    },
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Options {
    version: String,
    parent: Option<String>,
    automatic: bool,
    cases: Vec<Case>,
}
impl Options {
    pub(super) fn automatic(&self) -> bool {
        self.automatic
    }
}
pub(super) struct Plan {
    version: String,
    parent: Option<String>,
    parent_digest: Option<String>,
    root: Option<String>,
    automatic: bool,
    cases: Vec<Case>,
}
fn validate(cases: &[Case]) -> Result<()> {
    ensure!(cases.len() <= MAX_CASES && serde_json::to_vec(cases)?.len() <= 8192);
    for case in cases {
        let (example, label) = case.plan();
        let case = &example;
        ensure!(case.presses().len() <= 32 && case.presses().iter().all(|x| text(x, 64)));
        match case {
            Example::Buttons { buttons, .. } => ensure!(
                (1..=8).contains(&buttons.len())
                    && buttons
                        .iter()
                        .enumerate()
                        .all(|(i, x)| text(x, 64) && !buttons[..i].contains(x))
            ),
            Example::Text {
                field,
                comparison,
                expected,
                ..
            } => ensure!(
                matches!(field.as_str(), "title" | "body")
                    && matches!(comparison.as_str(), "equals" | "contains")
                    && text(expected, if field == "title" { 96 } else { 512 })
                    && label.is_none_or(|name| display::valid(name, expected))
            ),
        }
    }
    Ok(())
}

impl Book {
    fn read(store: &Store) -> Result<Self> {
        let mut book: Self = store
            .manual()?
            .map(serde_json::from_value)
            .transpose()?
            .unwrap_or_default();
        ensure!(book.rows.len() <= KEEP);
        for row in &book.rows {
            ensure!(row.digest == hash(&row.source) && text(&row.source, 1024));
            validate(&row.cases)?;
        }
        book.remove_expired();
        Ok(book)
    }
    fn remove_expired(&mut self) {
        let time = now();
        self.rows.retain(|r| r.expires > time);
        if !self
            .rows
            .iter()
            .any(|r| Some(&r.id) == self.selected.as_ref())
        {
            self.selected = None;
        }
    }
    pub(super) fn prune(store: &Store) -> Result<()> {
        let Some(data) = store.manual()? else {
            return Ok(());
        };
        let mut book: Self = serde_json::from_value(data)?;
        let len = book.rows.len();
        book.remove_expired();
        if book.rows.len() != len {
            book.write(store)?;
        }
        Ok(())
    }
    fn write(&mut self, store: &Store) -> Result<()> {
        self.remove_expired();
        self.version = nonce();
        store.save_manual(&serde_json::to_value(self)?)?;
        Ok(())
    }
    fn row(&self, id: &str) -> Result<&Row> {
        self.rows
            .iter()
            .find(|r| r.id == id)
            .context("revision unavailable")
    }
    fn view(&self, store: &Store, launch: Option<&str>) -> Value {
        let active = self.selected.as_ref().and_then(|id| self.row(id).ok());
        let restore = active.filter(|r| {
            launch.is_none_or(|s| {
                r.source == s
                    || r.root.as_ref() == Some(&hash(s))
                    || r.parent_digest.as_ref() == Some(&hash(s))
            })
        });
        let runner = checks::runner_digest();
        let passed = self
            .rows
            .iter()
            .rev()
            .find(|r| r.outcome["state"] == "passed" && r.outcome["runner"] == runner);
        json!({"version":self.version,"days":store.days,"selected":self.selected,
          "restore":restore.map(|r|&r.id),"verified":passed.map(|r|&r.id),"rows":self.rows,
          "runner":runner})
    }
    pub(super) fn plan(store: &Store, source: &str, options: Option<Options>) -> Result<Plan> {
        let book = Self::read(store)?;
        let options = options.unwrap_or_else(|| Options {
            version: book.version.clone(),
            automatic: false,
            cases: vec![],
            parent: book
                .selected
                .clone()
                .filter(|id| book.row(id).is_ok_and(|r| r.source == source)),
        });
        ensure!(options.version == book.version);
        let parent = options
            .parent
            .as_deref()
            .map(|id| book.row(id))
            .transpose()?;
        ensure!(parent.is_none_or(|p| p.source == source));
        let mut cases = parent
            .filter(|_| store.days > 0)
            .map(|p| p.cases.clone())
            .unwrap_or_default();
        cases.extend(options.cases);
        validate(&cases)?;
        if store.days == 0 {
            ensure!(!options.automatic && cases.is_empty());
        }
        let digest = (!source.is_empty()).then(|| hash(source));
        Ok(Plan {
            version: options.version,
            parent: options.parent,
            parent_digest: digest.clone(),
            root: parent.and_then(|p| p.root.clone()).or(digest),
            automatic: options.automatic,
            cases,
        })
    }
    async fn save_build(store: &Store, plan: Plan, reply: &Value) -> Result<Value> {
        let mut book = Self::read(store)?;
        ensure!(book.version == plan.version && store.days > 0);
        let source = reply["result"]["next"].as_str().context("source")?;
        ensure!(text(source, 1024));
        let time = now();
        let id = nonce();
        book.serial += 1;
        book.rows.push(Row {
            id: id.clone(),
            number: book.serial,
            created: time,
            expires: time + store.days * 86400,
            role: "frontend".into(),
            model: reply["model"].as_str().context("model")?.into(),
            micros: reply["micros"].as_i64().context("cost")?,
            digest: hash(source),
            source: source.into(),
            parent: plan.parent,
            parent_digest: plan.parent_digest,
            root: plan.root,
            cases: plan.cases,
            outcome: json!({"state":"untested"}),
        });
        if book.rows.len() > KEEP {
            let runner = checks::runner_digest();
            let protect = book
                .rows
                .iter()
                .rposition(|r| r.outcome["state"] == "passed" && r.outcome["runner"] == runner);
            book.rows.remove(usize::from(protect == Some(0)));
        }
        book.selected = Some(id.clone());
        // Save before starting Docker. A failure or shutdown leaves the source available.
        book.write(store)?;
        if plan.automatic {
            book.test(store, &id, vec![]).await?;
        }
        Ok(book.view(store, None))
    }
    async fn test(&mut self, store: &Store, id: &str, extra: Vec<Case>) -> Result<()> {
        let _lock = store.replay_lock.try_lock()?;
        let row = self
            .rows
            .iter_mut()
            .find(|r| r.id == id)
            .context("revision unavailable")?;
        row.cases.extend(extra);
        validate(&row.cases)?;
        row.outcome = json!({"state":"incomplete"});
        self.write(store)?;
        let row = self
            .rows
            .iter_mut()
            .find(|r| r.id == id)
            .context("expired")?;
        row.outcome = evaluate(&row.source, &row.cases).await;
        history::redact(&mut row.outcome);
        self.write(store)
    }
}

async fn evaluate(source: &str, cases: &[Case]) -> Value {
    let smoke = [Case::Standard(Example::Text {
        presses: vec![],
        field: "invariant".into(),
        comparison: String::new(),
        expected: String::new(),
    })];
    let mut result = json!({"runner":checks::runner_digest(),"time":now(),"digest":hash(source),"state":"inconclusive"});
    let mut observed = vec![];
    let mut failures = vec![];
    let mut presentation = vec![];
    let deadline = Instant::now() + Duration::from_secs(60);
    for (i, case) in (if cases.is_empty() { &smoke[..] } else { cases })
        .iter()
        .enumerate()
    {
        let (_tx, rx) = tokio::sync::oneshot::channel();
        let (example, label) = case.plan();
        match checks::evaluate_with_label(
            source,
            std::slice::from_ref(&example),
            label,
            deadline,
            rx,
        )
        .await
        {
            Ok((observations, failed, _)) => {
                if !failed.is_empty() {
                    failures.push(i + 1);
                } else if let Case::Labeled { expected, .. } = case
                    && observations.first() != Some(expected)
                {
                    presentation.push(i + 1);
                }
                observed.extend(observations);
            }
            Err(e) => {
                if let Some(issue) = e.downcast_ref::<CodeRejection>() {
                    result["state"] = json!("rejected");
                    result["validation"] = issue.detail();
                }
                return result;
            }
        }
    }
    result["observations"] = json!(observed);
    result["failed"] = json!(failures);
    result["presentation"] = json!(presentation);
    result["state"] = json!(if !failures.is_empty() {
        "failed"
    } else if cases.is_empty() {
        "interface"
    } else {
        "passed"
    });
    result
}

impl Session {
    pub(super) fn build_quote(
        &mut self,
        note: String,
        source: String,
        options: Option<Options>,
    ) -> Result<Value> {
        let plan = Book::plan(&self.ledger.history, &source, options)?;
        let mut preview = self.quote("frontend".into(), note, source)?;
        preview["local"] = json!({"automatic":plan.automatic,"cases":plan.cases,"days":self.ledger.history.days,"parent_digest":plan.parent_digest});
        self.pending.as_mut().context("quote")?.plan = Some(plan);
        Ok(preview)
    }
    pub(super) async fn revisions(&mut self, action: Action) -> Result<Value> {
        let store = &self.ledger.history;
        let mut book = Book::read(store)?;
        match action {
            Action::List => (),
            Action::Restore { version, id } => {
                ensure!(version == book.version);
                book.row(&id)?;
                book.selected = Some(id);
                book.write(store)?;
                self.pending = None;
                self.review_source = None;
            }
            Action::Delete { version, id } => {
                ensure!(version == book.version);
                book.row(&id)?;
                book.rows.retain(|r| r.id != id);
                book.write(store)?;
                self.pending = None;
                self.last = None;
            }
            Action::Test { version, id, cases } => {
                ensure!(version == book.version);
                self.pending = None;
                book.test(store, &id, cases).await?;
            }
        }
        Ok(book.view(store, self.review_source.as_deref()))
    }
}

impl Plan {
    pub(super) fn current(&self, store: &Store) -> Result<()> {
        let book = Book::read(store)?;
        ensure!(book.version == self.version);
        if self.automatic {
            let _available = store.replay_lock.try_lock()?;
        }
        if let Some(id) = &self.parent {
            book.row(id)?;
        }
        Ok(())
    }
    pub(super) async fn record(self, store: &Store, reply: &mut Value) {
        if store.days == 0 {
            reply["persistence"] = json!("disabled");
            return;
        }
        match Book::save_build(store, self, reply).await {
            Ok(view) => reply["revisions"] = view,
            Err(_) => reply["persistence"] = json!("error"),
        }
    }
}

pub(super) fn cli(store: &Store, args: &[String]) -> Result<()> {
    let book = Book::read(store)?;
    match args {
        [op] if op == "revisions" => {
            let mut view = book.view(store, None);
            for row in view["rows"].as_array_mut().context("rows")? {
                row["state"] = row["outcome"]["state"].clone();
                let fields = row.as_object_mut().context("revision")?;
                for key in ["source", "cases", "outcome"] {
                    fields.remove(key);
                }
            }
            println!("{}", serde_json::to_string_pretty(&view)?);
        }
        [op, id] if op == "revision" => {
            println!("{}", serde_json::to_string_pretty(book.row(id)?)?)
        }
        [op, id] if op == "source" => {
            std::io::stdout().write_all(book.row(id)?.source.as_bytes())?
        }
        _ => anyhow::bail!("Expected revisions, revision ID or source ID"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const BASE: &str = "export function view(s){return {title:'Taps',body:String(s.n||0),actions:['Add']}} export function update(s){return {n:(s.n||0)+1}}";
    const CHANGE: &str = "export function view(s){return {title:'Taps',body:String(s.n||0),actions:['Add','Clear']}} export function update(s,a){return {n:a==='Clear'?0:(s.n||0)+1}}";
    fn example(labels: &[&str], expected: &str) -> Case {
        Case::Standard(Example::Text {
            presses: labels.iter().map(|s| s.to_string()).collect(),
            field: "body".into(),
            comparison: "equals".into(),
            expected: expected.into(),
        })
    }
    fn reply(source: &str) -> Value {
        json!({"result":{"next":source,"summary":"private summary"},"model":CLAUDE,"micros":123,"request_id":"private identifier"})
    }
    async fn build(
        store: &Store,
        source: &str,
        cases: Vec<Case>,
        automatic: bool,
    ) -> Result<Value> {
        let book = Book::read(store)?;
        let parent = book
            .selected
            .as_deref()
            .map(|id| book.row(id))
            .transpose()?;
        let plan = Book::plan(
            store,
            parent.map(|r| r.source.as_str()).unwrap_or(""),
            Some(Options {
                version: book.version.clone(),
                parent: book.selected.clone(),
                automatic,
                cases,
            }),
        )?;
        Book::save_build(store, plan, &reply(source)).await
    }
    #[tokio::test]
    async fn exact_restart_lineage_rollback_expiry_and_deletion() -> Result<()> {
        let path = env::temp_dir().join(nonce());
        let ledger = Ledger::open(&path)?;
        let store = &ledger.history;
        let a = build(store, BASE, vec![example(&["Add"], "1")], false).await?;
        let b = build(store, CHANGE, vec![], false).await?;
        let c = build(store, CHANGE, vec![], false).await?;
        assert_ne!(c["selected"], b["selected"]);
        assert_eq!(b["rows"][1]["parent"], a["selected"]);
        assert_eq!(b["rows"][1]["parent_digest"], hash(BASE));
        assert_eq!(b["rows"][1]["digest"], hash(CHANGE));
        assert!(!b.to_string().contains("private"));
        let file = path.join("history/manual.v1");
        assert!(!String::from_utf8_lossy(&fs::read(&file)?).contains("function view"));
        drop(ledger);
        let mut session = Session::new(Ledger::open(&path)?);
        let after = session.revisions(Action::List).await?;
        assert_eq!(c, after);
        assert_eq!(c["restore"], c["selected"]);
        session.review_source = Some(BASE.into());
        assert_eq!(
            session.revisions(Action::List).await?["restore"],
            c["selected"]
        );
        session.review_source = Some("different file".into());
        assert!(session.revisions(Action::List).await?["restore"].is_null());
        let id = a["selected"].as_str().unwrap().to_owned();
        let version = c["version"].as_str().unwrap().to_owned();
        let rollback = session
            .revisions(Action::Restore {
                id: id.clone(),
                version: version.clone(),
            })
            .await?;
        assert_eq!(rollback["restore"], id);
        assert!(
            session
                .revisions(Action::Delete {
                    id: id.clone(),
                    version
                })
                .await
                .is_err()
        );
        let store = &session.ledger.history;
        let branch = build(store, CHANGE, vec![], false).await?;
        assert_eq!(branch["rows"][3]["parent"], id);
        assert_eq!(branch["rows"][3]["cases"], a["rows"][0]["cases"]);
        let mut book = Book::read(store)?;
        let stale = Book::plan(store, CHANGE, None)?;
        book.rows[0].expires = 0;
        store.save_manual(&serde_json::to_value(&book)?)?;
        assert!(Book::read(store)?.row(&id).is_err());
        Book::prune(store)?;
        assert!(stale.current(store).is_err());
        let book = Book::read(store)?;
        let deleted = session
            .revisions(Action::Delete {
                version: book.version,
                id: book.selected.unwrap(),
            })
            .await?;
        assert!(deleted["selected"].is_null());
        assert_eq!(deleted["rows"].as_array().unwrap().len(), 2);
        assert_eq!(session.ledger.data.spent, 0);
        fs::write(file, b"invalid")?;
        assert!(session.revisions(Action::List).await.is_err());
        assert!(Book::plan(&session.ledger.history, BASE, None).is_err());
        fs::remove_dir_all(path)?;
        Ok(())
    }
    #[tokio::test]
    async fn capacity_disabled_recording_and_invalid_cases() -> Result<()> {
        let path = env::temp_dir().join(nonce());
        let mut ledger = Ledger::open(&path)?;
        let store = &mut ledger.history;
        assert!(validate(&[example(&["sk-secret"], "1")]).is_err());
        for label in ["", "All:", "A\tB", "sk-secret"] {
            let case = serde_json::from_value(json!({"presses":[],"expected":"1","label":label}))?;
            assert!(validate(&[case]).is_err());
        }
        assert!(serde_json::from_value::<Case>(json!({"presses":[],"field":"body","comparison":"contains","expected":"1","label":"Total"})).is_err());
        assert!(validate(&vec![example(&[], "1"); MAX_CASES + 1]).is_err());
        assert!(validate(&[example(&["x"; 33], "1")]).is_err());
        for _ in 0..=KEEP {
            build(store, BASE, vec![], false).await?;
        }
        let b = Book::read(store)?;
        assert_eq!(b.rows.len(), KEEP);
        assert_eq!(b.rows[0].number, 2);
        assert!(
            Book::plan(
                store,
                CHANGE,
                Some(Options {
                    version: b.version,
                    parent: b.selected,
                    cases: vec![],
                    automatic: false
                })
            )
            .is_err()
        );
        store.days = 0;
        let mut result = reply(BASE);
        Book::plan(store, "", None)?
            .record(store, &mut result)
            .await;
        assert_eq!(result["persistence"], "disabled");
        assert_eq!(Book::read(store)?.serial, (KEEP + 1) as u64);
        fs::remove_dir_all(path)?;
        Ok(())
    }
    #[tokio::test]
    async fn optional_body_label_is_local_inherited_and_never_relaxes_exact_checks() -> Result<()> {
        let labeled =
            serde_json::from_value(json!({"presses":["Add"],"label":"Total","expected":"1"}))?;
        validate(std::slice::from_ref(&labeled))?;
        if env::var_os("SANDBOX_DOCKER_TEST").is_none() {
            return Ok(());
        }
        let path = env::temp_dir().join(nonce());
        let ledger = Ledger::open(&path)?;
        let store = &ledger.history;
        let source = BASE.replace("body:String", "body:'Total: '+String");
        let a = build(store, &source, vec![labeled], true).await?;
        let result = &a["rows"][0]["outcome"];
        assert_eq!(result["state"], "passed");
        assert_eq!(result["presentation"], json!([1]));
        assert_eq!(result["observations"], json!(["Total: 1"]));
        let b = build(store, &source, vec![example(&["Add"], "1")], true).await?;
        assert_eq!(b["rows"][1]["cases"][0]["label"], "Total");
        assert_eq!(b["rows"][1]["outcome"]["failed"], json!([2]));
        assert_eq!(b["verified"], a["selected"]);
        let c = build(store, &source.replace("+1", "+10"), vec![], true).await?;
        assert_eq!(c["rows"][2]["outcome"]["failed"], json!([1, 2]));
        assert_eq!(ledger.data.spent, 0);
        fs::remove_dir_all(path)?;
        Ok(())
    }

    #[tokio::test]
    async fn automatic_checks_preserve_working_revision() -> Result<()> {
        if env::var_os("SANDBOX_DOCKER_TEST").is_none() {
            return Ok(());
        }
        let path = env::temp_dir().join(nonce());
        let ledger = Ledger::open(&path)?;
        let store = &ledger.history;
        let a = build(store, BASE, vec![example(&["Add"], "1")], true).await?;
        assert_eq!(a["verified"], a["selected"], "{a}");
        let b = build(store, CHANGE, vec![example(&["Add", "Clear"], "0")], true).await?;
        assert_eq!(b["verified"], b["selected"], "{b}");
        assert_eq!(b["rows"][1]["outcome"]["observations"], json!(["1", "0"]));
        let bad = build(store, BASE, vec![], true).await?;
        assert_eq!(bad["verified"], b["selected"]);
        assert_eq!(bad["rows"][2]["outcome"]["failed"], json!([2]));
        let invalid = build(store, "export function view(", vec![], true).await?;
        assert_eq!(invalid["rows"][3]["outcome"]["state"], "rejected");
        assert_eq!(evaluate(BASE, &[]).await["state"], "interface");
        assert_eq!(ledger.data.spent, 0);
        fs::remove_dir_all(path)?;
        Ok(())
    }
}
