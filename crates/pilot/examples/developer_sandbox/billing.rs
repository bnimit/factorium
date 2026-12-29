//! Independent usage comparisons. Never reserve, send, release holds or reprice here.
use super::*;
use factorium_domain::catalog::hash;
use std::io::Read;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum State {
    Pending,
    Matched,
    Conflict,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Check {
    id: String,
    fingerprint: Option<String>,
    state: State,
    time: u64,
    model: String,
    role: String,
    input: u64,
    output: u64,
    micros: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Record {
    request_id: String,
    time: u64,
    model: String,
    input: u64,
    output: u64,
    micros: Option<i64>,
}

fn fingerprint(id: &str) -> Result<String> {
    ensure!(
        (1..=128).contains(&id.len())
            && id
                .bytes()
                .all(|x| x.is_ascii_alphanumeric() || b"_-".contains(&x))
    );
    Ok(hash(id.as_bytes()))
}

impl Check {
    pub(super) fn new(e: &Entry, request_id: Option<&str>) -> Result<Self> {
        Ok(Self {
            id: nonce(),
            fingerprint: request_id.map(fingerprint).transpose()?,
            state: State::Pending,
            time: e.time,
            model: e.model.clone(),
            role: e.role.clone(),
            input: e.input.context("meter")?,
            output: e.output.context("meter")?,
            micros: e.micros,
        })
    }

    fn matches(&self, r: &Record) -> bool {
        self.model == r.model
            && self.time.abs_diff(r.time) <= 120
            && self.input == r.input
            && self.output == r.output
            && r.micros.is_none_or(|m| m == self.micros)
    }
}

impl Ledger {
    pub(crate) fn new_receipt(&self, id: &str) -> Result<bool> {
        let key = fingerprint(id)?;
        Ok(!self
            .data
            .billing
            .iter()
            .any(|c| c.fingerprint.as_ref() == Some(&key)))
    }
    pub fn billing_blocked(&self) -> bool {
        self.data.billing.iter().any(|c| c.state == State::Conflict)
    }
    pub fn billing_view(&self) -> Value {
        let checks = &self.data.billing;
        let count = |state| checks.iter().filter(|c| c.state == state).count();
        let rows = checks
            .iter()
            .rev()
            .map(|c| {
                json!({
                    "id": c.id, "time": c.time, "model": c.model, "role": c.role,
                    "input": c.input, "output": c.output, "micros": c.micros,
                    "state": c.state, "identified": c.fingerprint.is_some()
                })
            })
            .collect::<Vec<_>>();
        json!({
            "rows": rows, "pending": count(State::Pending),
            "matched": count(State::Matched), "conflicts": count(State::Conflict)
        })
    }

    // The local operator explicitly selects a row. Older sessions lack a request
    // fingerprint, so require a unique nearby candidate and a fresh provider ID.
    pub fn reconcile(&mut self, id: &str, r: Record) -> Result<()> {
        let key = fingerprint(&r.request_id)?;
        let checks = &self.data.billing;
        let index = checks
            .iter()
            .position(|c| c.id == id)
            .context("unknown check")?;
        let check = &checks[index];
        ensure!(
            !checks
                .iter()
                .any(|c| c.id != id && c.fingerprint.as_ref() == Some(&key))
        );
        if let Some(expected) = &check.fingerprint {
            ensure!(*expected == key);
        } else {
            ensure!(check.model == r.model && check.time.abs_diff(r.time) <= 120);
            ensure!(!checks.iter().any(|c| c.id != id
                && c.fingerprint.is_none()
                && c.model == r.model
                && c.time.abs_diff(r.time) <= 120
                && c.input == r.input
                && c.output == r.output));
        }
        let state = if check.matches(&r) {
            State::Matched
        } else {
            State::Conflict
        };
        if state == check.state {
            return Ok(());
        }
        let mut next = self.data.clone();
        let row = &mut next.billing[index];
        row.state = state;
        if state == State::Matched {
            row.fingerprint = Some(key)
        }
        self.save(next)
    }

    // A bounded snapshot supplied by an operator's local log exporter. Unknown
    // IDs are ignored. Only explicit review can resolve a detected disagreement.
    pub fn poll_billing(&mut self) -> Result<()> {
        if self.data.billing.is_empty() {
            return Ok(());
        }
        let path = self.dir.join("billing-report.json");
        let meta = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e.into()),
        };
        const MAX: u64 = 256 * 1024;
        ensure!(meta.is_file() && meta.len() <= MAX);
        let mut bytes = Vec::new();
        File::open(path)?.take(MAX + 1).read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= MAX as usize);
        let entries: Vec<Record> = serde_json::from_slice(&bytes)?;
        ensure!(entries.len() <= 1024);
        let mut by_id = std::collections::HashMap::<String, Vec<Record>>::new();
        for entry in entries {
            by_id
                .entry(fingerprint(&entry.request_id)?)
                .or_default()
                .push(entry);
        }
        // A repeated response ID is ambiguous even when two rows have
        // identical tokens. Never allow one observation to verify both.
        let mut unique = std::collections::HashSet::new();
        let mut ambiguous = std::collections::HashSet::new();
        for key in self
            .data
            .billing
            .iter()
            .filter_map(|c| c.fingerprint.as_ref())
        {
            if !unique.insert(key) {
                ambiguous.insert(key);
            }
        }
        let mut next = self.data.clone();
        let mut changed = false;
        for check in &mut next.billing {
            let Some(rows) = check.fingerprint.as_ref().and_then(|k| by_id.get(k)) else {
                continue;
            };
            let state = if !check
                .fingerprint
                .as_ref()
                .is_some_and(|k| ambiguous.contains(k))
                && rows.iter().all(|r| check.matches(r))
            {
                State::Matched
            } else {
                State::Conflict
            };
            if check.state != State::Conflict && check.state != state {
                check.state = state;
                changed = true;
            }
        }
        if changed {
            self.save(next)?;
        }
        Ok(())
    }
}
