//! Owner-only, encrypted inspection snapshots. No grants, connection state or raw replies.
use super::*;
use factorium_domain::agent_workflow::{CodeRejection, Example};
use factorium_domain::catalog::hash;
use ring::aead::{self, Aad, LessSafeKey, Nonce, UnboundKey};
use std::{
    fs::File,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::Path,
};

const KEEP: usize = 30;
const MAX: u64 = 512 * 1024;
pub(super) fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn valid(id: &str) -> bool {
    id.len() == 64
        && id
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}
fn random<const N: usize>() -> [u8; N] {
    let mut b = [0; N];
    SystemRandom::new().fill(&mut b).expect("system random");
    b
}
fn protected(path: &Path, dir: bool) -> Result<()> {
    let meta = path.symlink_metadata()?;
    ensure!(
        (if dir {
            meta.is_dir()
        } else {
            meta.is_file() && meta.len() <= MAX
        }) && meta.permissions().mode() & 0o077 == 0,
        "Unsafe history path or permissions"
    );
    Ok(())
}
fn atomic(dir: &Path, path: &Path, data: &[u8]) -> Result<()> {
    let tmp = dir.join(format!(".{}.tmp", nonce()));
    let mut f = File::options()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&tmp)?;
    let result = (|| -> Result<()> {
        f.write_all(data)?;
        f.sync_all()?;
        fs::rename(&tmp, path)?;
        File::open(dir)?.sync_all()?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
#[derive(Clone)]
pub struct Store {
    dir: PathBuf,
    key: Arc<LessSafeKey>,
    pub days: u64,
    pub replay_lock: Arc<Mutex<()>>,
}
impl Store {
    pub fn open(base: &Path, writer: bool) -> Result<Self> {
        let days = env::var("FACTORIUM_HISTORY_DAYS")
            .unwrap_or_else(|_| "7".into())
            .parse::<u64>()?;
        ensure!(days <= 30, "Set FACTORIUM_HISTORY_DAYS to 0 through 30");
        let dir = base.join("history");
        if writer && !dir.try_exists()? {
            fs::DirBuilder::new().mode(0o700).create(&dir)?;
        }
        protected(&dir, true)?;
        let path = dir.join("key");
        if writer && !path.try_exists()? {
            ensure!(fs::read_dir(&dir)?.next().is_none(), "History key missing");
            atomic(&dir, &path, &*Zeroizing::new(random::<32>()))?;
        }
        protected(&path, false)?;
        let bytes = Zeroizing::new(fs::read(path)?);
        let key = UnboundKey::new(&aead::AES_256_GCM, &bytes)
            .map_err(|_| anyhow::anyhow!("Invalid history key"))?;
        let store = Self {
            dir,
            key: Arc::new(LessSafeKey::new(key)),
            days,
            replay_lock: Arc::new(Mutex::new(())),
        };
        if writer {
            store.prune(true)?;
        }
        Ok(store)
    }
    fn path(&self, id: &str) -> Result<PathBuf> {
        ensure!(valid(id), "Invalid run ID");
        protected(&self.dir, true)?;
        Ok(self.dir.join(format!("{id}.run")))
    }
    pub fn save(&self, v: &Value) -> Result<()> {
        let id = v["run"].as_str().context("run")?;
        let path = self.path(id)?;
        self.seal(&path, id, v)
    }
    fn seal(&self, path: &Path, id: &str, v: &Value) -> Result<()> {
        atomic(&self.dir, path, &self.encrypt(id, v)?)
    }
    pub(super) fn encrypt(&self, id: &str, v: &Value) -> Result<Vec<u8>> {
        protected(&self.dir, true)?;
        let iv = random::<12>();
        let mut data = Zeroizing::new(serde_json::to_vec(v)?);
        ensure!(data.len() + 28 <= MAX as usize);
        self.key
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(iv),
                Aad::from(id.as_bytes()),
                &mut *data,
            )
            .map_err(|_| anyhow::anyhow!("Cannot seal history"))?;
        let mut sealed = iv.to_vec();
        sealed.extend_from_slice(&data);
        Ok(sealed)
    }
    fn read(&self, id: &str) -> Result<Value> {
        let path = self.path(id)?;
        let v = self.unseal(&path, id)?;
        ensure!(v["run"] == id && v["schema"] == 1);
        Ok(v)
    }
    fn unseal(&self, path: &Path, id: &str) -> Result<Value> {
        protected(path, false)?;
        self.decrypt(id, &fs::read(path)?)
    }
    pub(super) fn decrypt(&self, id: &str, bytes: &[u8]) -> Result<Value> {
        ensure!(bytes.len() <= MAX as usize);
        let mut data = Zeroizing::new(bytes.to_vec());
        ensure!(data.len() >= 28);
        let (iv, cipher) = data.split_at_mut(12);
        let bytes = self
            .key
            .open_in_place(
                Nonce::assume_unique_for_key(iv.try_into()?),
                Aad::from(id.as_bytes()),
                cipher,
            )
            .map_err(|_| anyhow::anyhow!("Cannot authenticate history"))?;
        Ok(serde_json::from_slice(bytes)?)
    }
    // A separate file and associated data keep Manual source out of run lists and exports.
    pub(super) fn manual(&self) -> Result<Option<Value>> {
        protected(&self.dir, true)?;
        let path = self.dir.join("manual.v1");
        match path.symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            other => {
                other?;
                self.unseal(&path, "manual.v1").map(Some)
            }
        }
    }
    pub(super) fn save_manual(&self, v: &Value) -> Result<()> {
        protected(&self.dir, true)?;
        self.seal(&self.dir.join("manual.v1"), "manual.v1", v)
    }
    pub fn get(&self, id: &str) -> Result<Value> {
        let v = self.read(id)?;
        ensure!(
            v["expires"].as_u64().is_some_and(|t| t > now()),
            "History expired"
        );
        Ok(v)
    }
    // A disconnected run can still have one billable send in flight. Only a
    // matching ledger settlement may update a surviving terminal checkpoint.
    pub fn late_usage(
        &self,
        id: &str,
        reply: &factorium_pilot::provider::sandbox::SandboxReply,
    ) -> Result<()> {
        let Ok(mut v) = self.get(id) else {
            return Ok(());
        };
        ensure!(v["active"] == false);
        let t = v["transitions"]
            .as_array_mut()
            .and_then(|events| events.last_mut())
            .context("missing handoff")?;
        ensure!(t["micros"].is_null() && t["stage"] != "worker");
        t["late"] = json!(true);
        t["http"] = json!(reply.http);
        t["stop"] = json!(reply.stop);
        t["problem"] = json!(reply.problem);
        if let Some(m) = &reply.usage {
            t["input"] = json!(m.input);
            t["output"] = json!(m.output);
            t["micros"] = json!(m.micros);
            v["run_spent"] = json!(v["run_spent"].as_i64().context("run cost")? + m.micros);
        }
        diagnose(&mut v);
        self.save(&v)
    }
    pub fn delete(&self, id: &str) -> Result<()> {
        fs::remove_file(self.path(id)?)?;
        File::open(&self.dir)?.sync_all()?;
        Ok(())
    }
    fn ids(&self) -> Result<Vec<String>> {
        protected(&self.dir, true)?;
        let mut ids = vec![];
        for entry in fs::read_dir(&self.dir)? {
            let name = entry?.file_name();
            if let Some(id) = name
                .to_str()
                .and_then(|s| s.strip_suffix(".run"))
                .filter(|s| valid(s))
            {
                ids.push(id.to_owned());
            }
        }
        Ok(ids)
    }
    pub fn prune(&self, restart: bool) -> Result<()> {
        let mut retained = vec![];
        for id in self.ids()? {
            let Ok(mut v) = self.read(&id) else { continue };
            if v["expires"].as_u64().unwrap_or_default() <= now() {
                self.delete(&id)?;
                continue;
            }
            if restart && v["active"] == true {
                v["active"] = json!(false);
                v["state"] = json!("interrupted");
                diagnose(&mut v);
                self.save(&v)?;
            }
            retained.push((v["started_ms"].as_u64().unwrap_or_default(), id));
        }
        retained.sort_unstable();
        for (_, id) in retained.iter().rev().skip(KEEP) {
            self.delete(id)?;
        }
        Ok(())
    }
    pub fn list(&self) -> Result<Value> {
        let mut runs = vec![];
        for id in self.ids()? {
            match self.read(&id) {
                Ok(v) if v["expires"].as_u64().is_some_and(|t| t > now()) => runs.push(summary(&v)),
                Ok(_) => (),
                Err(_) => runs.push(json!({"run":id,"state":"unreadable"})),
            }
        }
        runs.sort_by_key(|v| std::cmp::Reverse(v["started_ms"].as_u64().unwrap_or_default()));
        Ok(json!({"runs":runs,"days":self.days}))
    }
}

fn summary(v: &Value) -> Value {
    let mut out = json!({});
    for key in [
        "run",
        "started_ms",
        "expires",
        "state",
        "active",
        "model",
        "elapsed_ms",
        "run_spent",
        "versions",
        "calls",
        "discovery",
        "diagnosis",
    ] {
        out[key] = v[key].clone();
    }
    out
}
fn diagnose(v: &mut Value) {
    let events = v["transitions"].as_array().expect("transitions");
    let mut seen = std::collections::BTreeSet::new();
    let mut issues = vec![];
    for e in events {
        if let Some(rule) = e["problem"].as_str() {
            let repeated = !seen.insert((e["stage"].clone().to_string(), rule));
            issues.push(json!({"sequence":e["sequence"],"stage":e["stage"],"revision":e["revision"],"rule":rule,"category":e["category"],"guidance":e["guidance"],"repeated":repeated}));
        }
    }
    let mut repairs = vec![];
    if let Some(revisions) = v["revisions"].as_array() {
        for pair in revisions.windows(2) {
            let (prior, next) = (&pair[0], &pair[1]);
            let rule = &prior["validation"]["rule"];
            let outcome = if next["validation"].is_object() {
                if rule == &next["validation"]["rule"] {
                    "Same validation rule"
                } else {
                    "Different validation rule"
                }
            } else if !next["checks"].is_object() {
                "No completed replay"
            } else if next["checks"]["failed"]
                .as_array()
                .is_some_and(|a| !a.is_empty())
            {
                "Replay checks failed"
            } else if next["automation"]["verdict"] == "pass" && next["review"]["verdict"] == "pass"
            {
                "Checks and assessments passed"
            } else {
                "Checks passed. Inspect assessments"
            };
            repairs.push(json!({"from":prior["revision"],"to":next["revision"],"rule":rule,"failed":prior["checks"]["failed"],"addressed":next["addressed"],"outcome":outcome}));
        }
    }
    let last = events.last().unwrap_or(&Value::Null);
    let advice = match v["state"].as_str().unwrap_or_default() {
        "verified" => "All checks and both assessments passed. Review the recorded revision.",
        "interrupted" | "accounting" | "unconfirmed" => {
            "Check the spending ledger before any new approval. No automatic restart."
        }
        "worker_unavailable" | "inconclusive_checks" | "stale_checks" => {
            "Check local Docker and the pinned worker, then replay offline."
        }
        "question" | "needs_decision" | "infeasible" | "unsupported" => {
            "Review the intake and feasibility decision before changing scope."
        }
        "cancelled" | "cleared" | "disconnected" => {
            "Run stopped by the operator. Sent requests may still be billed."
        }
        "insufficient_budget" => {
            "Too little budget remained for the next step and both reviews. No further request was sent."
        }
        "insufficient_time" => {
            "Too little time remained to finish verification. No further request was sent."
        }
        "ambiguous_assessment" => {
            "Review the original findings. Their blocking status could not be established."
        }
        "decision_changed" => {
            "A correction changed a decision or dropped a blocker. Review the handoffs before continuing."
        }
        "context_limit" => {
            "The next request exceeded the context limit and was never sent. Reduce the starting module or brief."
        }
        "correction_limit" if last["category"] == "format" => {
            "Formatting recovery stopped. Check the handoff rules and remaining calls before a new approval."
        }
        "source_limit" => "Review the source byte limit before approving a new build.",
        _ if v["active"] == true => "Run in progress.",
        _ if last["validation"] == true => {
            "Rejected before Docker. Inspect the indicated location and compare revisions before retrying."
        }
        _ if last["problem"].is_string() => "Check the final handoff rule and correction guidance.",
        _ => "Inspect the final handoff, failed checks and reviewer findings before retrying.",
    };
    v["diagnosis"] =
        json!({"stage":last["stage"],"advice":advice,"issues":issues,"repairs":repairs});
}

// Observed display text can be assembled at runtime, even from screened inputs.
pub(super) fn redact(v: &mut Value) {
    match v {
        Value::Object(map) => map.values_mut().for_each(redact),
        Value::Array(items) => items.iter_mut().for_each(redact),
        Value::String(s) if !s.trim().is_empty() && !text(s, MAX as usize) => {
            *v = json!("[redacted]")
        }
        _ => (),
    }
}
pub struct Recording {
    store: Store,
    started: u64,
    model: String,
}
impl Recording {
    pub fn new(store: &Store, model: String) -> Option<Self> {
        (store.days > 0).then(|| Self {
            store: store.clone(),
            started: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64,
            model,
        })
    }
    pub fn save(&self, mut v: Value) -> Result<()> {
        v["schema"] = json!(1);
        v["started_ms"] = json!(self.started);
        v["model"] = json!(self.model);
        v["expires"] = json!(self.started / 1000 + self.store.days * 86400);
        v["runner"] = json!(checks::runner_digest());
        redact(&mut v);
        diagnose(&mut v);
        self.store.save(&v)
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    List,
    Report { run: String },
    Show { run: String },
    Delete { run: String },
    Replay { run: String, revision: usize },
}

fn report(v: &Value) -> Value {
    let mut out = summary(v);
    out["transitions"] = v["transitions"].clone();
    out["revisions"]=Value::Array(v["revisions"].as_array().into_iter().flatten().map(|r|json!({
        "revision":r["revision"],"digest":r["digest"],"source_bytes":r["source_bytes"],
        "validation":r["validation"],"failed":r["checks"]["failed"],"qa":r["automation"]["verdict"],"review":r["review"]["verdict"]
    })).collect());
    out
}
pub async fn replay(v: &Value, revision: usize) -> Result<Value> {
    ensure!(v["active"] == false);
    let r = &v["revisions"][revision.checked_sub(1).context("revision")?];
    let source = r["source"].as_str().context("source unavailable")?;
    ensure!(r["revision"] == revision && r["digest"] == hash(source) && text(source, MAX_SOURCE));
    let plan: Vec<Example> = serde_json::from_value(r["plan"].clone())?;
    let (_tx, rx) = tokio::sync::oneshot::channel();
    let mut result = json!({"run":v["run"],"revision":revision,"digest":r["digest"],"runner_changed":v["runner"]!=checks::runner_digest(),"original":r["validation"],"original_failed":r["checks"]["failed"]});
    match checks::evaluate(source, &plan, Instant::now() + Duration::from_secs(48), rx).await {
        Ok((observed, failed, _)) => {
            result["state"] = json!(if failed.is_empty() {
                "passed"
            } else {
                "failed"
            });
            result["failed"] = json!(failed);
            result["observations"] = json!(observed);
        }
        Err(e) => {
            if let Some(issue) = e.downcast_ref::<CodeRejection>() {
                result["state"] = json!("rejected");
                result["validation"] = issue.detail()
            } else {
                result["state"] = json!("inconclusive")
            }
        }
    }
    redact(&mut result);
    Ok(result)
}
pub async fn api(app: &App, action: Action) -> Result<Value> {
    ensure!(app.worker == LOCAL);
    let mut s = app.session.lock().await;
    let store = s.ledger.history.clone();
    match action {
        Action::List => store.list(),
        Action::Report { run } => Ok(report(&store.get(&run)?)),
        Action::Show { run } => store.get(&run),
        Action::Delete { run } => {
            let _guard = store.replay_lock.try_lock()?;
            ensure!(!s.workflow.busy() && !s.apps.busy());
            store.delete(&run)?;
            s.workflow.forget(&run)?;
            Ok(json!({"deleted":true}))
        }
        Action::Replay { run, revision } => {
            ensure!(!s.workflow.busy() && !s.apps.busy());
            let v = store.get(&run)?;
            let _guard = store.replay_lock.try_lock()?;
            drop(s);
            replay(&v, revision).await
        }
    }
}

pub async fn cli(base: &Path, args: &[String]) -> Result<()> {
    let store = Store::open(base, false)?;
    if matches!(
        args.first().map(String::as_str),
        Some("revisions" | "revision" | "source")
    ) {
        return revisions::cli(&store, args);
    }
    let out = match args {
        [op] if op == "list" => store.list()?,
        [op, id] if op == "show" => store.get(id)?,
        [op, id] if op == "report" => report(&store.get(id)?),
        [op, id, n] if op == "replay" => replay(&store.get(id)?, n.parse()?).await?,
        _ => anyhow::bail!("Expected --history list, report RUN, show RUN or replay RUN REVISION"),
    };
    println!("{}", serde_json::to_string_pretty(&out)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn history_restart_encryption_expiry_cli_and_permissions() -> Result<()> {
        let base = env::temp_dir().join(nonce());
        fs::create_dir(&base)?;
        let mut store = Store::open(&base, true)?;
        let id = nonce();
        let row = json!({"schema":1,"run":id,"started_ms":1,"expires":now()+300,"active":true,"transitions":[],"state":"checking","brief":"private example","revisions":[]});
        store.save(&row)?;
        let path = store.path(&id)?;
        let bytes = fs::read(&path)?;
        assert!(!String::from_utf8_lossy(&bytes).contains("private example"));
        assert_eq!(path.metadata()?.permissions().mode() & 0o777, 0o600);
        assert_eq!(Store::open(&base, false)?.get(&id)?, row);
        assert!(store.get("../balance.json").is_err());
        let other = nonce();
        fs::write(store.path(&other)?, &bytes)?;
        fs::set_permissions(store.path(&other)?, fs::Permissions::from_mode(0o600))?;
        assert!(store.get(&other).is_err());
        store.delete(&other)?;
        store = Store::open(&base, true)?;
        assert_eq!(store.get(&id)?["state"], "interrupted");
        cli(&base, &["report".into(), id.clone()]).await?;
        let mut expired = row;
        expired["expires"] = json!(now());
        store.save(&expired)?;
        assert!(store.get(&id).is_err());
        store.prune(false)?;
        assert!(!path.exists());
        store.days = 0;
        assert!(Recording::new(&store, CLAUDE.into()).is_none());
        Ok(())
    }
    #[test]
    fn history_screens_generated_observations() {
        let mut v = json!({"observations":["Bearer example","ok"]});
        redact(&mut v);
        assert_eq!(v["observations"], json!(["[redacted]", "ok"]));
    }
    #[test]
    fn bounded_history_prunes_only_older_runs() -> Result<()> {
        let base = env::temp_dir().join(nonce());
        fs::create_dir(&base)?;
        let store = Store::open(&base, true)?;
        let mut ids = vec![];
        for i in 0..=KEEP {
            let run = nonce();
            store.save(&json!({"schema":1,"run":run,"started_ms":i,"expires":now()+86400,"active":false,"state":"verified"}))?;
            ids.push(run);
        }
        store.prune(false)?;
        let runs = store.list()?;
        assert_eq!(runs["runs"].as_array().unwrap().len(), KEEP);
        assert_eq!(runs["runs"][0]["run"], ids[KEEP]);
        assert!(store.get(&ids[0]).is_err());
        Ok(())
    }
}
