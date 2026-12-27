//! Per-checkout budget. Only amounts and a hold ID survive a restart.
use super::*;
use std::{fs::File, os::unix::fs::OpenOptionsExt, path::Path};

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Balance {
    pub limit: i64,
    pub spent: i64,
    pub held: i64,
    pub hold_id: String,
}

pub struct Ledger {
    dir: PathBuf,
    _lock: File,
    pub data: Balance,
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
        let data: Balance = match fs::read(dir.join("balance.json")) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Balance {
                limit: 1_000_000,
                spent: 0,
                held: 0,
                hold_id: String::new(),
            },
            Err(e) => return Err(e.into()),
        };
        ensure!(
            (1..=100_000_000).contains(&data.limit)
                && (0..=data.limit).contains(&data.spent)
                && (0..=data.limit - data.spent).contains(&data.held)
                && (data.held == 0) == data.hold_id.is_empty()
        );
        Ok(Self {
            dir: dir.to_owned(),
            _lock: lock,
            data,
        })
    }
    fn save(&mut self, next: Balance) -> Result<()> {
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
    pub fn hold(&mut self, max: i64) -> Result<()> {
        ensure!(self.data.held == 0 && max > 0 && max <= self.data.limit - self.data.spent);
        self.save(Balance {
            held: max,
            hold_id: nonce(),
            ..self.data.clone()
        })
    }
    pub fn settle(&mut self, amount: i64) -> Result<()> {
        ensure!(self.data.held > 0 && (0..=self.data.held).contains(&amount));
        self.save(Balance {
            spent: self.data.spent + amount,
            held: 0,
            hold_id: String::new(),
            ..self.data.clone()
        })
    }
}
