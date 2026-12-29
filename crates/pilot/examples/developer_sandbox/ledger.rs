//! A single atomic checkout balance and bounded, content-free diagnostic history.
use super::*;
use std::{fs::File, os::unix::fs::OpenOptionsExt, path::Path};

use factorium_domain::agent_workflow::OutputProblem;
use factorium_pilot::provider::sandbox::SandboxReply;
#[path = "billing.rs"]
mod billing;
pub(crate) use billing::Record;
const KEEP: usize = 20;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    effect: Option<String>,
    time: u64,
    role: String,
    model: String,
    resolution: String,
    micros: i64,
    http: Option<u16>,
    stop: Option<String>,
    problem: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    guidance: Option<String>,
    input: Option<u64>,
    output: Option<u64>,
}

impl Entry {
    fn pending(role: &str, model: &str, max: i64) -> Result<Self> {
        Ok(Self {
            effect: None,
            time: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_secs(),
            role: role.into(),
            model: model.into(),
            resolution: "held".into(),
            micros: max,
            http: None,
            stop: None,
            problem: Some("unconfirmed".into()),
            guidance: None,
            input: None,
            output: None,
        })
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Balance {
    pub limit: i64,
    pub spent: i64,
    pub held: i64,
    pub hold_id: String,
    #[serde(default)]
    pub current_format: bool,
    #[serde(default)]
    pub reported: i64,
    #[serde(default)]
    history: Vec<Entry>,
    #[serde(default)]
    billing: Vec<billing::Check>,
    // Legacy balances migrate lazily. The ciphertext and charge share one rename.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub(super) app_runs: std::collections::BTreeMap<String, Vec<u8>>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub(super) app_versions: std::collections::BTreeMap<String, Vec<u8>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) app_head: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) app_epoch: Option<u32>,
}

impl Balance {
    pub(super) fn annotate_rejection(&mut self, effect: &str, guidance: String) -> Result<()> {
        let entry = self.history.last_mut().context("missing receipt")?;
        ensure!(entry.effect.as_deref() == Some(effect) && entry.resolution == "verified");
        entry.guidance = Some(guidance);
        Ok(())
    }
}

pub struct Ledger {
    pub history: history::Store,
    pub(super) dir: PathBuf,
    _lock: CheckoutLock,
    pub data: Balance,
}

struct CheckoutLock(File);

impl Drop for CheckoutLock {
    fn drop(&mut self) {
        // A concurrent process spawn may briefly inherit a duplicate descriptor
        // before exec. End ownership when this ledger is dropped.
        let _ = self.0.unlock();
    }
}

impl Ledger {
    pub fn open(dir: &Path) -> Result<Self> {
        fs::create_dir_all(dir)?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(0o600)
            .open(dir.join("lock"))?;
        lock.try_lock()
            .context("Another sandbox is running in this checkout")?;
        let mut data: Balance = match fs::read(dir.join("balance.json")) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Balance {
                limit: 1_000_000,
                spent: 0,
                held: 0,
                hold_id: String::new(),
                current_format: true,
                reported: 0,
                history: vec![],
                billing: vec![],
                app_runs: Default::default(),
                app_versions: Default::default(),
                app_head: None,
                app_epoch: None,
            },
            Err(e) => return Err(e.into()),
        };
        ensure!(
            (1..=100_000_000).contains(&data.limit)
                && (0..=data.limit).contains(&data.spent)
                && (0..=data.spent).contains(&data.reported)
                && (0..=data.limit - data.spent).contains(&data.held)
                && (data.held == 0) == data.hold_id.is_empty()
        );
        ensure!(data.history.len() <= KEEP);
        if data.held > 0 && data.history.is_empty() {
            // A legacy balance has no timestamp, role or failure reason.
            let mut entry = Entry::pending("legacy", "unknown", data.held)?;
            entry.time = 0;
            entry.problem = Some("legacy".into());
            data.history.push(entry);
        }
        ensure!(data.history.last().is_some_and(|e| e.resolution == "held") == (data.held > 0));
        // Carry forward only the last successful manual build. Never infer
        // a new charge or a match from older diagnostic history.
        let upgrade = data.billing.is_empty()
            && data.history.last().is_some_and(|e| {
                e.effect.is_none()
                    && e.role == "frontend"
                    && e.resolution == "verified"
                    && e.problem.is_none()
                    && e.http == Some(200)
                    && e.time > 0
                    && e.input.is_some()
                    && e.output.is_some()
            });
        if upgrade {
            data.billing.push(billing::Check::new(
                data.history.last().context("entry")?,
                None,
            )?);
        }
        let mut ledger = Self {
            history: history::Store::open(dir, true)?,
            dir: dir.to_owned(),
            _lock: CheckoutLock(lock),
            data,
        };
        if upgrade {
            ledger.save(ledger.data.clone())?;
        }
        Ok(ledger)
    }
    pub(super) fn save(&mut self, next: Balance) -> Result<()> {
        let path = self.dir.join(format!(".{}.tmp", nonce()));
        let mut file = File::options()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&path)?;
        file.write_all(&serde_json::to_vec(&next)?)?;
        file.sync_all()?;
        fs::rename(path, self.dir.join("balance.json"))?;
        self.data = next;
        File::open(&self.dir)?.sync_all()?;
        Ok(())
    }
    pub fn limit(&mut self, limit: i64) -> Result<()> {
        ensure!(
            (1..=100_000_000).contains(&limit) && limit >= self.data.spent && self.data.held == 0
        );
        self.save(Balance {
            limit,
            ..self.data.clone()
        })
    }
    pub fn hold(&mut self, max: i64, role: &str, model: &str) -> Result<()> {
        self.reserve(max, role, model, None)
    }
    pub fn hold_workflow(
        &mut self,
        max: i64,
        role: factorium_domain::agent_workflow::Role,
        model: &str,
        effect: String,
    ) -> Result<String> {
        ensure!(effect.len() == 64 && effect.bytes().all(|b| b.is_ascii_hexdigit()));
        ensure!(
            !self
                .data
                .history
                .iter()
                .any(|e| e.effect.as_ref() == Some(&effect))
        );
        self.reserve(max, role.id(), model, Some(effect))?;
        Ok(self.data.hold_id.clone())
    }
    fn reserve(&mut self, max: i64, role: &str, model: &str, effect: Option<String>) -> Result<()> {
        self.save(self.prepare_hold(max, role, model, effect)?)
    }
    pub(super) fn prepare_hold(
        &self,
        max: i64,
        role: &str,
        model: &str,
        effect: Option<String>,
    ) -> Result<Balance> {
        ensure!(
            !self.billing_blocked()
                && self.data.held == 0
                && max > 0
                && max <= self.data.limit - self.data.spent
        );
        let mut history = self.data.history.clone();
        if history.len() == KEEP {
            history.remove(0);
        }
        history.push(Entry {
            effect,
            ..Entry::pending(role, model, max)?
        });
        Ok(Balance {
            history,
            current_format: true,
            held: max,
            hold_id: nonce(),
            ..self.data.clone()
        })
    }
    // Old balances lack a model binding. Only accept explicit operator
    // confirmation when the selected model has the same reservation.
    pub fn record_usage(
        &mut self,
        hold: &str,
        rate: &Tariff,
        input: u64,
        output: u64,
    ) -> Result<()> {
        ensure!(
            !self.data.current_format
                && self.data.hold_id == hold
                && self.data.held == rate.maximum()?
        );
        ensure!(input > 0 && output > 0);
        let mut entry = self.pending()?;
        entry.model = rate.model.clone();
        entry.input = Some(input);
        entry.output = Some(output);
        self.finish(entry, rate.charge(input, output)?, "reported")
    }

    fn pending(&self) -> Result<Entry> {
        let e = self.data.history.last().context("missing reservation")?;
        ensure!(self.data.held > 0 && e.resolution == "held");
        Ok(e.clone())
    }
    pub fn record_reply(&mut self, reply: &SandboxReply) -> Result<()> {
        self.record_result(reply, None)
    }
    fn record_result(&mut self, reply: &SandboxReply, issue: Option<&OutputProblem>) -> Result<()> {
        self.save(self.prepare_reply(reply, issue)?)
    }
    fn prepare_reply(
        &self,
        reply: &SandboxReply,
        issue: Option<&OutputProblem>,
    ) -> Result<Balance> {
        let mut entry = self.pending()?;
        entry.guidance = issue.map(|problem| problem.guidance().to_owned());
        entry.http = reply.http;
        entry.stop = reply.stop.map(str::to_owned);
        entry.problem = reply.problem.map(str::to_owned);
        if let Some(meter) = &reply.usage {
            entry.input = Some(meter.input);
            entry.output = Some(meter.output);
            self.settlement(entry, meter.micros, "verified", reply.request_id.as_deref())
        } else {
            let mut next = self.data.clone();
            *next.history.last_mut().context("reservation")? = entry;
            Ok(next)
        }
    }
    pub(super) fn confirmed_format_failure(&self, effect: &str) -> bool {
        self.data.history.iter().any(|e| {
            e.effect.as_deref() == Some(effect)
                && e.resolution == "verified"
                && e.problem.as_deref() == Some("app_format")
                && e.http == Some(200)
                && e.stop.as_deref() == Some("end_turn")
        })
    }
    pub(super) fn app_receipt(
        &self,
        effect: &str,
        hold: &str,
        reply: Option<&SandboxReply>,
    ) -> Result<Balance> {
        let entry = self.pending()?;
        ensure!(hold == self.data.hold_id && entry.effect.as_deref() == Some(effect));
        match reply {
            Some(r) => self.prepare_reply(r, None),
            None => self.settlement(entry, 0, "unsent", None),
        }
    }
    // A delayed completion must never touch a later reservation.
    pub fn finish_workflow(
        &mut self,
        hold: &str,
        reply: Option<&SandboxReply>,
        issue: Option<&OutputProblem>,
    ) -> Result<bool> {
        if self.data.hold_id != hold || hold.is_empty() {
            return Ok(false);
        }
        let pending = self.pending()?;
        ensure!(pending.effect.is_some());
        if let Some(reply) = reply {
            self.record_result(reply, issue)?;
        } else {
            self.finish(pending, 0, "unsent")?;
        }
        Ok(true)
    }
    pub(super) fn app_maximum(&self, effect: &str) -> Result<Balance> {
        let entry = self.pending()?;
        ensure!(entry.effect.as_deref() == Some(effect));
        self.settlement(entry, self.data.held, "maximum", None)
    }
    pub fn count_maximum(&mut self) -> Result<()> {
        self.finish(self.pending()?, self.data.held, "maximum")
    }
    fn finish(&mut self, entry: Entry, amount: i64, method: &str) -> Result<()> {
        self.save(self.settlement(entry, amount, method, None)?)
    }
    fn settlement(
        &self,
        mut entry: Entry,
        amount: i64,
        method: &str,
        request_id: Option<&str>,
    ) -> Result<Balance> {
        ensure!(self.data.held > 0 && (0..=self.data.held).contains(&amount));
        entry.micros = amount;
        entry.resolution = method.into();
        let mut next = self.data.clone();
        if method == "verified" {
            next.billing.push(billing::Check::new(&entry, request_id)?);
        }
        *next.history.last_mut().context("reservation")? = entry;
        next.current_format = true;
        if method == "reported" {
            next.reported += amount;
        }
        next.spent += amount;
        next.held = 0;
        next.hold_id.clear();
        Ok(next)
    }
}
