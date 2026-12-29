//! A preview lease is temporary. Accepted projects and their local stores
//! survive checkpoint expiry. A new version always gets a separate store.
use super::*;
use app_checks::Parent;
use std::{
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::Path,
};

#[derive(Serialize, Deserialize)]
struct Version {
    current: Parent,
    previous: Option<Parent>,
}

pub(super) fn candidate(root: &Path, folder: &str) -> Result<PathBuf> {
    ensure!(folder.len() == 64 && folder.bytes().all(|b| b.is_ascii_hexdigit()));
    let mut dir = root.to_owned();
    for part in ["candidates", "apps", folder] {
        dir.push(part);
        ensure!(dir.is_dir() && !dir.is_symlink());
    }
    Ok(dir)
}
pub(super) fn spec(dir: &Path) -> Result<Value> {
    let file = dir.join("spec.json");
    ensure!(!file.is_symlink() && file.metadata()?.len() < 32768);
    let raw = fs::read(file)?;
    ensure!(dir.file_name().and_then(|f| f.to_str()) == Some(hash(&raw).as_str()));
    Ok(serde_json::from_slice(&raw)?)
}
struct Store {
    path: PathBuf,
    _lock: fs::File,
    rows: Value,
}
impl Store {
    fn lock(dir: &Path) -> Result<Self> {
        let data = dir.join(".data");
        ensure!(!data.is_symlink());
        if !data.try_exists()? {
            fs::DirBuilder::new().mode(0o700).create(&data)?;
        }
        let path = data.join("current.json");
        ensure!(!path.is_symlink() && !data.join("lock").is_symlink());
        let lock = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(data.join("lock"))?;
        lock.try_lock()?;
        let rows = if path.try_exists()? {
            ensure!(path.is_file() && path.metadata()?.len() <= 500000);
            let mut value: Value = serde_json::from_slice(&fs::read(&path)?)?;
            let checksum = value
                .as_object_mut()
                .context("store")?
                .remove("digest")
                .context("checksum")?;
            ensure!(
                hash(value.to_string()) == checksum
                    && value["tree"] == dir.file_name().unwrap().to_string_lossy().as_ref()
            );
            ensure!(value["rows"].as_array().is_some_and(|a| a.len() <= 100));
            value["rows"].take()
        } else {
            json!([])
        };
        Ok(Self {
            path,
            _lock: lock,
            rows,
        })
    }
    fn fingerprint(&self) -> String {
        hash(self.rows.to_string())
    }
    fn translate(input: &Value, from: &Value, to: &Value) -> Result<Value> {
        let fields = |v: &Value| -> Result<Vec<Value>> {
            Ok(v["contract"]["fields"]
                .as_array()
                .context("schema")?
                .iter()
                .map(|f| json!([f["label"], f["kind"]]))
                .collect())
        };
        let src = fields(from)?;
        let dst = fields(to)?;
        ensure!(
            src.len() == dst.len() && src.iter().all(|f| dst.contains(f)),
            "incompatible collection"
        );
        let mut rows = input.clone();
        for row in rows.as_array_mut().context("rows")? {
            let cells = row["cells"].as_array().context("cells")?;
            ensure!(cells.len() == src.len());
            row["cells"] = json!(
                dst.iter()
                    .map(|f| &cells[src.iter().position(|x| x == f).expect("same fields")])
                    .collect::<Vec<_>>()
            );
        }
        Ok(rows)
    }
    fn migrate(&self, old: &Store, folder: &str, from: &Value, to: &Value) -> Result<String> {
        let rows = Self::translate(&old.rows, from, to)?;
        // A replay after interruption can use only the exact migrated copy.
        if self.path.exists() {
            ensure!(self.rows == rows);
        } else {
            let mut data = json!({"tree":folder,"rows":rows});
            data["digest"] = json!(hash(data.to_string()));
            let bytes = data.to_string();
            ensure!(bytes.len() <= 500000);
            let temp = self.path.with_file_name(nonce());
            let mut f = fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(&temp)?;
            f.write_all(bytes.as_bytes())?;
            f.sync_all()?;
            fs::rename(temp, &self.path)?;
        }
        Ok(hash(rows.to_string()))
    }
}
fn aad_project(project: &str) -> String {
    format!("accepted.v1/{project}")
}
impl Session {
    fn versions(&self) -> Result<Vec<Version>> {
        self.ledger
            .data
            .app_versions
            .iter()
            .map(|(id, bytes)| {
                let version: Version =
                    serde_json::from_value(self.ledger.history.decrypt(&aad_project(id), bytes)?)?;
                ensure!(&version.current.project == id);
                Ok(version)
            })
            .collect()
    }
    pub(crate) fn verified_versions(&self) -> Result<Value> {
        Ok(json!(self.versions()?.iter().map(|v|json!({"run":v.current.run,"revision":v.current.revision,"project":v.current.project,"source":v.current.source,"previous":v.previous.as_ref().map(|p|&p.source),"rollback":v.previous.is_some()})).collect::<Vec<_>>()))
    }
    fn version(&self, id: &str, revision: u64) -> Result<Version> {
        self.versions()?
            .into_iter()
            .find(|v| v.current.run == id && v.current.revision == revision)
            .context("stale version")
    }
    fn remember(&self, v: Version) -> Result<ledger::Balance> {
        let mut next = self.ledger.data.clone();
        let project = v.current.project.clone();
        next.app_versions.insert(
            project.clone(),
            self.ledger
                .history
                .encrypt(&aad_project(&project), &json!(v))?,
        );
        Ok(next)
    }
    pub(super) fn ensure_parent(&self, p: &Parent) -> Result<()> {
        let v = self.version(&p.run, p.revision)?;
        ensure!(
            v.current.folder == p.folder
                && v.current.project == p.project
                && v.current.source == p.source
        );
        ensure!(
            Store::lock(&candidate(&self.ledger.dir, &p.folder)?)?.fingerprint() == p.rows,
            "parent changed"
        );
        Ok(())
    }
    pub(super) fn rehearse_restore(&self, c: &Checkpoint) -> Result<()> {
        let p = c.checks.parent.as_ref().context("parent")?;
        self.ensure_parent(p)?;
        let path = candidate(&self.ledger.dir, &p.folder)?;
        let old = Store::lock(&path)?;
        ensure!(old.fingerprint() == p.rows);
        let before = spec(&path)?;
        let after = c.spec()?;
        let sample: Vec<_> = before["contract"]["fields"]
            .as_array()
            .context("fields")?
            .iter()
            .map(|f| f["sample"].clone())
            .collect();
        for rows in [&old.rows, &json!([{"cells":sample}])] {
            let staged = Store::translate(rows, &before, &after)?;
            ensure!(Store::translate(&staged, &after, &before)? == *rows);
        }
        Ok(())
    }
    pub(super) fn prepare_records(&self, c: &mut Checkpoint) -> Result<()> {
        let new = c.spec()?;
        let folder = hash(new.to_string());
        let target = Store::lock(&candidate(&self.ledger.dir, &folder)?)?;
        let baseline = if let Some(parent) = &c.checks.parent {
            self.ensure_parent(parent)?;
            let old = candidate(&self.ledger.dir, &parent.folder)?;
            let store = Store::lock(&old)?;
            ensure!(store.fingerprint() == parent.rows);
            target.migrate(&store, &folder, &spec(&old)?, &new)?
        } else {
            ensure!(!target.path.exists());
            target.fingerprint()
        };
        c.checks.baseline = Some(baseline);
        Ok(())
    }
    pub(super) fn version_command(&mut self, op: Control) -> Result<Value> {
        ensure!(!self.apps.busy());
        use Control::*;
        match op {
            Open {
                operation,
                run,
                revision,
            } => {
                ensure!(
                    operation_id(&operation)
                        && !self.personal.busy()
                        && self.apps.issued.insert(operation)
                );
                let (folder, source) = if let Ok(c) = self.current_app(&run, revision)
                    && c.phase == Phase::Ready
                {
                    ensure!(c.checks.baseline.is_some());
                    if c.route.is_some() {
                        app_delivery::prepare(&c)?;
                    }
                    if let Some(p) = &c.checks.parent {
                        self.ensure_parent(p)?;
                    }
                    (hash(c.spec()?.to_string()), c.source()?)
                } else {
                    let v = self.version(&run, revision)?;
                    (v.current.folder, v.current.source)
                };
                personal::verify_inputs(checks::ROOT.as_ref())?;
                let path = candidate(&self.ledger.dir, &folder)?;
                ensure!(spec(&path)?["contract"]["run"] == run);
                self.apps.invalidate();
                self.personal.launch(&run, path, Some(&source))?;
                self.apps.lease = Some((run, revision));
            }
            ClosePreview {
                operation,
                run,
                revision,
            } => {
                ensure!(
                    operation_id(&operation)
                        && self.apps.lease.as_ref() == Some(&(run.clone(), revision))
                        && self.apps.issued.insert(operation)
                );
                self.personal.stop(&run)?;
                self.apps.lease = None;
            }
            Accept {
                operation,
                run,
                revision,
                decision,
            } => {
                let mut c = self.current_app(&run, revision)?;
                ensure!(c.phase == Phase::Ready && self.personal.ready(&run));
                if c.route.is_some() {
                    app_delivery::prepare(&c)?;
                }
                let (subject, d) = c.decision().context("not verified")?;
                ensure!(subject == decision);
                c.command(operation)?;
                if let Some(p) = &c.checks.parent {
                    self.ensure_parent(p)?;
                }
                let current = Parent {
                    run,
                    revision: revision + 1,
                    project: c.project.clone(),
                    source: c.source()?,
                    folder: hash(c.spec()?.to_string()),
                    rows: c.checks.baseline.clone().context("baseline")?,
                };
                c.apply(Event::Accept(d))?;
                c.next();
                let balance = self.remember(Version {
                    current,
                    previous: c.checks.parent.clone(),
                })?;
                self.checkpoint(c, balance)?;
            }
            ObserveVersion {
                operation,
                run,
                revision,
                note,
                consent,
                limit,
            } => {
                ensure!(
                    self.apps.adaptive
                        && consent
                        && !self.personal.busy()
                        && self.apps.current.as_ref().is_none_or(|c| c.phase.closed())
                );
                ensure!(text(&note, 500) && (1..=1000000).contains(&limit));
                let mut p = self.version(&run, revision)?.current;
                p.rows = Store::lock(&candidate(&self.ledger.dir, &p.folder)?)?.fingerprint();
                let mut draft = Checkpoint::fresh(note, limit, Autonomy::Collaborative);
                draft.observe_version(p)?;
                return self.offer(draft, Scope::Discovery, 0, false, operation);
            }
            Change {
                operation,
                run,
                revision,
                note,
                limit,
                autonomy,
                repairs,
                correction,
            } => {
                ensure!(
                    !self.personal.busy()
                        && self.apps.current.as_ref().is_none_or(|c| c.phase.closed())
                );
                ensure!(text(&note, 500) && (1..=1_000_000).contains(&limit));
                let mut parent = self.version(&run, revision)?.current;
                let dir = candidate(&self.ledger.dir, &parent.folder)?;
                parent.rows = Store::lock(&dir)?.fingerprint();
                let previous = spec(&dir)?;
                let c = &previous["contract"];
                let fields = c["fields"]
                    .as_array()
                    .context("fields")?
                    .iter()
                    .map(|f| json!([f["label"], f["kind"]]))
                    .collect::<Vec<_>>();
                let idea = format!(
                    "Current app {}. {} Keep these exact fields and types {}. Requested change: {}",
                    c["title"],
                    c["scope"],
                    json!(fields),
                    note
                );
                ensure!(text(&idea, 1500));
                let mut draft = Checkpoint::fresh(idea, limit, autonomy);
                draft.project = parent.project.clone();
                draft.correction = correction;
                draft.checks.parent = Some(parent);
                if self.apps.adaptive {
                    ensure!(repairs == 0);
                    draft.enable_route(
                        Scope::Proposal,
                        adaptive::Options {
                            migration: true,
                            ..Default::default()
                        },
                    )?;
                    return self.offer(draft, Scope::Proposal, 0, false, operation);
                }
                return self.offer(draft, Scope::Verify, repairs, false, operation);
            }
            Rollback {
                operation,
                run,
                revision,
            } => {
                ensure!(
                    operation_id(&operation)
                        && !self.personal.busy()
                        && self.apps.current.as_ref().is_none_or(|c| c.phase.closed())
                );
                let v = self.version(&run, revision)?;
                let mut old = v.previous.context("no previous version")?;
                // Keep both stores locked until the new pointer is durable.
                let current_store = Store::lock(&candidate(&self.ledger.dir, &v.current.folder)?)?;
                let prior_store = Store::lock(&candidate(&self.ledger.dir, &old.folder)?)?;
                ensure!(current_store.fingerprint() == v.current.rows);
                ensure!(prior_store.fingerprint() == old.rows);
                old.revision = revision.max(old.revision) + 1;
                let next = self.remember(Version {
                    current: old,
                    previous: None,
                })?;
                if let Some(mut c) = self.apps.current.clone()
                    && c.id == run
                {
                    c.phase(Phase::Blocked, "rolled_back");
                    self.checkpoint(c, next)?;
                } else {
                    self.ledger.save(next)?;
                }
                self.apps.invalidate();
            }
            _ => anyhow::bail!("not a version command"),
        }
        Ok(self.apps.status())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rows(dir: &Path, revision: u64, cells: Value) -> Result<()> {
        let mut data = json!({"tree":dir.file_name().unwrap().to_str(),"rows":[{"day":"fictional","revision":revision,"cells":cells}]});
        data["digest"] = json!(hash(data.to_string()));
        fs::write(dir.join(".data/current.json"), data.to_string())?;
        Ok(())
    }
    #[test]
    fn app_run_repair_version_copy_and_rollback() -> Result<()> {
        let tmp = env::temp_dir().join(nonce());
        let mut s = Session::new(Ledger::open(&tmp)?);
        s.enable_app_fixture(1)?;
        let mut parent = Parent {
            run: nonce(),
            revision: 1,
            project: nonce(),
            folder: nonce(),
            source: nonce(),
            rows: String::new(),
        };
        let mut new = Parent {
            run: nonce(),
            revision: 2,
            folder: nonce(),
            source: nonce(),
            ..parent.clone()
        };
        let a = tmp.join("candidates/apps").join(&parent.folder);
        let b = tmp.join("candidates/apps").join(&new.folder);
        fs::create_dir_all(&a)?;
        fs::create_dir_all(&b)?;
        drop(Store::lock(&a)?);
        rows(&a, 1, json!(["old", "12"]))?;
        let from = json!({"contract":{"fields":[{"label":"Name","kind":"text"},{"label":"Amount","kind":"number"}]}});
        let to = json!({"contract":{"fields":[{"label":"Amount","kind":"number"},{"label":"Name","kind":"text"}]}});
        {
            let old = Store::lock(&a)?;
            assert!(Store::lock(&a).is_err());
            let target = Store::lock(&b)?;
            parent.rows = old.fingerprint();
            fs::write(b.join(".data/interrupted"), "partial")?;
            assert!(
                target
                    .migrate(&old, &new.folder, &from, &json!({"contract":{"fields":[]}}))
                    .is_err()
            );
            assert!(!target.path.exists());
            new.rows = target.migrate(&old, &new.folder, &from, &to)?;
        }
        assert_eq!(Store::lock(&b)?.rows[0]["cells"], json!(["12", "old"]));
        assert_eq!(Store::lock(&a)?.rows[0]["cells"], json!(["old", "12"]));
        let balance = s.remember(Version {
            current: new.clone(),
            previous: Some(parent.clone()),
        })?;
        s.ledger.save(balance)?;
        let rollback = || Control::Rollback {
            operation: nonce(),
            run: new.run.clone(),
            revision: new.revision,
        };
        for dir in [&a, &b] {
            let _writer = Store::lock(dir)?;
            assert!(s.version_command(rollback()).is_err());
        }
        rows(&b, 2, json!(["13", "old"]))?;
        assert!(s.version_command(rollback()).is_err());
        assert!(s.version(&new.run, 2).is_ok());
        rows(&b, 1, json!(["12", "old"]))?;
        rows(&a, 2, json!(["old", "13"]))?;
        assert!(s.version_command(rollback()).is_err());
        rows(&a, 1, json!(["old", "12"]))?;
        s.version_command(rollback())?;
        assert!(s.version_command(rollback()).is_err());
        assert_eq!(s.versions()?[0].current.run, parent.run);
        assert!(s.version(&parent.run, parent.revision).is_err());
        drop(s);
        fs::remove_dir_all(tmp)?;
        Ok(())
    }
}

#[cfg(all(test, debug_assertions))]
pub(super) fn accepted_fixture(s: &mut Session) -> Result<Parent> {
    let spec = json!({"contract":fixture_artifact("design")});
    let folder = hash(spec.to_string());
    let dir = s.ledger.dir.join("candidates/apps").join(&folder);
    fs::create_dir_all(&dir)?;
    fs::write(dir.join("spec.json"), spec.to_string())?;
    let current = Parent {
        run: nonce(),
        revision: 2,
        source: nonce(),
        project: nonce(),
        folder,
        rows: Store::lock(&dir)?.fingerprint(),
    };
    let balance = s.remember(Version {
        current: current.clone(),
        previous: None,
    })?;
    s.ledger.save(balance)?;
    Ok(current)
}
