//! Shared policy overlays. Read and update only while holding the pilot_control lock.
use crate::{App, Policy, Provider, Tariff};
use anyhow::{Result, ensure};
use axum::http::StatusCode as S;
use factorium_domain::catalog::{CATALOG, role};
use ring::{
    aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey},
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::{collections::BTreeMap, fs, path::Path};
use zeroize::Zeroizing;

type Api<T> = Result<T, S>;
const INVALID: S = S::UNPROCESSABLE_ENTITY;
const UNAVAILABLE: S = S::SERVICE_UNAVAILABLE;

pub struct Vault {
    key: Option<LessSafeKey>,
    mounted: BTreeMap<String, Zeroizing<String>>,
    scope: String,
}

#[derive(Serialize, Deserialize)]
struct Sealed {
    nonce: [u8; 12],
    data: Vec<u8>,
}

impl Vault {
    pub fn load(dir: &Path, p: &Policy) -> Result<Self> {
        let path = dir.join("settings.key");
        let key = if path.try_exists()? {
            let material = Zeroizing::new(fs::read(path)?);
            ensure!(material.len() == 32);
            Some(LessSafeKey::new(
                UnboundKey::new(&AES_256_GCM, &material)
                    .map_err(|_| anyhow::anyhow!("settings key"))?,
            ))
        } else {
            None
        };
        let mut mounted = BTreeMap::new();
        for t in &p.tariffs {
            if cfg!(debug_assertions) {
                mounted.insert(t.provider.clone(), Zeroizing::new("test-only".into()));
            } else {
                let file = dir.join(format!("{}.key", t.provider));
                if file.try_exists()? {
                    mounted.insert(
                        t.provider.clone(),
                        Zeroizing::new(fs::read_to_string(file)?),
                    );
                }
            }
        }
        Ok(Self {
            key,
            mounted,
            scope: json!(["factorium-settings-v1", p.tenant, p.project]).to_string(),
        })
    }
    fn aad(&self, name: &str) -> Aad<Vec<u8>> {
        Aad::from(format!("{}/{name}", self.scope).into_bytes())
    }
    fn seal(&self, name: &str, secret: &str) -> Api<Sealed> {
        let mut nonce = [0; 12];
        SystemRandom::new()
            .fill(&mut nonce)
            .map_err(|_| UNAVAILABLE)?;
        let mut data = secret.as_bytes().to_vec();
        self.key
            .as_ref()
            .ok_or(UNAVAILABLE)?
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                self.aad(name),
                &mut data,
            )
            .map_err(|_| UNAVAILABLE)?;
        Ok(Sealed { nonce, data })
    }
    fn open(&self, name: &str, blob: &Sealed) -> Api<Zeroizing<String>> {
        let mut data = Zeroizing::new(blob.data.clone());
        let plain = self
            .key
            .as_ref()
            .ok_or(UNAVAILABLE)?
            .open_in_place(
                Nonce::assume_unique_for_key(blob.nonce),
                self.aad(name),
                &mut data,
            )
            .map_err(|_| UNAVAILABLE)?;
        Ok(Zeroizing::new(
            std::str::from_utf8(plain)
                .map_err(|_| UNAVAILABLE)?
                .to_owned(),
        ))
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    model: Option<String>,
    limit: Option<i64>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    cap: Option<i64>,
    agents: BTreeMap<String, Choice>,
    keys: BTreeMap<String, Option<Sealed>>,
}
pub type Spend = BTreeMap<String, i64>;
pub async fn spend(conn: &mut PgConnection) -> Api<Spend> {
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "SELECT subject->>'agent',sum(coalesce(charged,maximum))::bigint
 FROM pilot_jobs WHERE state IN ('complete','sending','uncertain') GROUP BY 1",
    )
    .fetch_all(conn)
    .await
    .map_err(|_| UNAVAILABLE)?;
    Ok(rows.into_iter().collect())
}
impl Settings {
    pub async fn load(conn: &mut PgConnection) -> Api<Self> {
        let sqlx::types::Json(settings) = sqlx::query_scalar("SELECT settings FROM pilot_control")
            .fetch_one(conn)
            .await
            .map_err(|_| UNAVAILABLE)?;
        Ok(settings)
    }
    pub fn cap(&self, p: &Policy) -> i64 {
        self.cap.unwrap_or(p.cap_micros).min(p.cap_micros)
    }
    pub fn allows(&self, p: &Policy, spent: &Spend, agent: &str, maximum: i64) -> bool {
        let limit = self
            .agents
            .get(agent)
            .and_then(|c| c.limit)
            .unwrap_or(p.cap_micros);
        spent.values().sum::<i64>() + maximum <= self.cap(p)
            && spent.get(agent).copied().unwrap_or(0) + maximum <= limit
    }
    pub fn route<'a>(
        &self,
        app: &'a App,
        agent: &str,
        provider: &str,
        model: Option<&str>,
    ) -> Api<(&'a Tariff, Provider)> {
        let pinned = self.agents.get(agent).and_then(|c| c.model.as_deref());
        if pinned.is_some() && model.is_some() && model != pinned {
            return Err(S::CONFLICT);
        }
        let tariff = app
            .policy
            .tariffs
            .iter()
            .find(|t| t.provider == provider && pinned.or(model).is_none_or(|m| t.model == m))
            .ok_or(S::CONFLICT)?;
        let key = match self.keys.get(provider) {
            Some(None) => return Err(S::CONFLICT),
            Some(Some(blob)) => app.vault.open(provider, blob)?,
            None => app
                .vault
                .mounted
                .get(provider)
                .cloned()
                .ok_or(S::CONFLICT)?,
        };
        let transport = app
            .runtime
            .provider(&key, tariff.clone())
            .map_err(|_| UNAVAILABLE)?;
        Ok((tariff, transport))
    }
    pub fn public(&self, app: &App, spent: &Spend) -> Value {
        let mut keys = BTreeMap::new();
        for t in &app.policy.tariffs {
            let name = &t.provider;
            let status = match self.keys.get(name.as_str()) {
                Some(None) => "removed",
                Some(Some(blob)) => {
                    if app.vault.open(name, blob).is_ok() {
                        "saved"
                    } else {
                        "unavailable"
                    }
                }
                None if app.vault.mounted.contains_key(name) => "mounted",
                None => "missing",
            };
            keys.insert(name, status);
        }
        let catalog: Vec<_> = CATALOG["agents"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| json!({"id":a["id"],"name":a["name"],"team":a["team"]}))
            .collect();
        let models: Vec<_> = app
            .policy
            .tariffs
            .iter()
            .map(|t| json!({"provider":t.provider,"model":t.model,"maximum":t.maximum().unwrap()}))
            .collect();
        json!({"cap":self.cap(&app.policy),"ceiling":app.policy.cap_micros,"agents":self.agents,"keys":keys,"can_store_keys":app.vault.key.is_some(),"catalog":catalog,"models":models,"spent":spent,"agent_tests":app.policy.allow_agent_tests,"issues":app.github.is_some()})
    }
    pub fn apply(
        &mut self,
        app: &App,
        cap: i64,
        agents: BTreeMap<String, Choice>,
        keys: BTreeMap<String, String>,
        spent: &Spend,
    ) -> Api<()> {
        let p = &app.policy;
        if !(spent.values().sum::<i64>()..=p.cap_micros).contains(&cap) {
            return Err(INVALID);
        }
        for (agent, c) in &agents {
            if role(agent).is_err()
                || c.model
                    .as_ref()
                    .is_some_and(|m| !p.tariffs.iter().any(|t| &t.model == m))
                || c.limit
                    .is_some_and(|l| l < spent.get(agent).copied().unwrap_or(0) || l > p.cap_micros)
            {
                return Err(INVALID);
            }
        }
        for (name, key) in keys {
            let key = Zeroizing::new(key);
            if !p.tariffs.iter().any(|t| t.provider == name) {
                return Err(INVALID);
            }
            let sealed = if key.is_empty() {
                None
            } else {
                let valid = if cfg!(debug_assertions) {
                    key.starts_with("fixture-")
                } else if name == "anthropic" {
                    key.starts_with("sk-ant-")
                } else {
                    key.starts_with("sk-") && !key.starts_with("sk-ant-")
                };
                if !valid
                    || !(12..=1024).contains(&key.len())
                    || !key.bytes().all(|b| b.is_ascii_graphic())
                {
                    return Err(INVALID);
                }
                Some(app.vault.seal(&name, &key)?)
            };
            self.keys.insert(name, sealed);
        }
        self.agents = agents;
        self.cap = Some(cap);
        Ok(())
    }
}
