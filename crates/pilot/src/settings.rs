//! Shared policy overlays. Read and update only while holding the pilot_control lock.
use crate::{App, Policy, Provider, Tariff};
use anyhow::{Result, ensure};
use axum::http::StatusCode as S;
use factorium_domain::catalog::{CATALOG, role};
use factorium_pilot::provider::catalog::{Catalog, direct_id};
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
    creator_proofs: Vec<(Vec<u8>, Vec<u8>)>,
    pub(crate) creator_signer: Option<ring::signature::Ed25519KeyPair>,
    key: Option<LessSafeKey>,
    mounted: BTreeMap<String, Zeroizing<String>>,
    scope: String,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Sealed {
    nonce: [u8; 12],
    data: Vec<u8>,
}

impl Vault {
    pub(crate) fn enrollment(p: &Policy, version: i32, material: &[u8]) -> Result<Self> {
        let key = UnboundKey::new(&AES_256_GCM, material)
            .map_err(|_| anyhow::anyhow!("invalid enrollment key"))?;
        Ok(Self {
            creator_proofs: vec![],
            creator_signer: None,
            key: Some(LessSafeKey::new(key)),
            mounted: BTreeMap::new(),
            scope: json!([
                "factorium-connections-v1",
                p.tenant,
                p.project,
                p.issuer,
                version
            ])
            .to_string(),
        })
    }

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
        let path = dir.join("creator-export.der");
        let creator_signer = if cfg!(debug_assertions)
            && p.products.as_ref().is_some_and(|p| p.creator && p.preview)
            && path.try_exists()?
        {
            let bytes = Zeroizing::new(fs::read(path)?);
            Some(
                ring::signature::Ed25519KeyPair::from_pkcs8_maybe_unchecked(&bytes)
                    .map_err(|_| anyhow::anyhow!("invalid creator export signing key"))?,
            )
        } else {
            None
        };
        // Only externally provisioned public keys and detached signatures.
        // A missing or incomplete pair leaves the export pending.
        let mut creator_proofs = Vec::new();
        if creator_signer.is_some() {
            for who in ["reproducer", "host"] {
                let public = dir.join(format!("creator-{who}.pub.der"));
                let signature = dir.join(format!("creator-{who}.sig"));
                if public.try_exists()? && signature.try_exists()? {
                    creator_proofs.push((fs::read(public)?, fs::read(signature)?));
                }
            }
        }
        Ok(Self {
            creator_proofs,
            creator_signer,
            key,
            mounted,
            scope: json!(["factorium-settings-v1", p.tenant, p.project]).to_string(),
        })
    }
    pub(crate) fn attested(&self, statement: &[u8]) -> bool {
        use ring::signature::{ED25519, KeyPair, UnparsedPublicKey};
        let Some(signer) = &self.creator_signer else {
            return false;
        };
        let [(operator, _), (host, _)] = self.creator_proofs.as_slice() else {
            return false;
        };
        operator != host
            && self.creator_proofs.iter().all(|(key, sig)| {
                // SubjectPublicKeyInfo for an Ed25519 public key.
                key.strip_prefix(b"\x30\x2a\x30\x05\x06\x03\x2b\x65\x70\x03\x21\x00")
                    .is_some_and(|raw| {
                        raw != signer.public_key().as_ref()
                            && UnparsedPublicKey::new(&ED25519, raw)
                                .verify(statement, sig)
                                .is_ok()
                    })
            })
    }

    fn aad(&self, name: &str) -> Aad<Vec<u8>> {
        Aad::from(format!("{}/{name}", self.scope).into_bytes())
    }
    pub(crate) fn seal(&self, name: &str, secret: &str) -> Api<Sealed> {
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
    pub(crate) fn open(&self, name: &str, blob: &Sealed) -> Api<Zeroizing<String>> {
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
    pub(crate) model: Option<String>,
    pub(crate) provider: Option<String>,
    limit: Option<i64>,
}

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Routing {
    Economy,
    #[default]
    Balanced,
    Quality,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    #[serde(skip_serializing_if = "Option::is_none")]
    direct_version: Option<u8>,
    #[serde(skip)]
    catalog: Option<Catalog>,
    cap: Option<i64>,
    pub(crate) routing: Routing,
    pub(crate) agents: BTreeMap<String, Choice>,
    keys: BTreeMap<String, Option<Sealed>>,
}
#[derive(Serialize, Deserialize, Debug, PartialEq, Eq, Clone, Copy, Default)]
#[serde(rename_all = "lowercase")]
pub enum Class {
    Quick,
    #[default]
    Standard,
    Advanced,
}
impl Policy {
    pub(crate) fn tier(&self, t: &Tariff) -> Class {
        self.model_classes
            .get(&t.model)
            .copied()
            .unwrap_or_default()
    }
}
pub(crate) fn complexity(agent: &str, src: &Value) -> (Class, &'static str) {
    let task = src["evidence"].as_str().unwrap_or_default().to_lowercase();
    if [
        "security",
        "migration",
        "payment",
        "authenticat",
        "permissions",
        "encryption",
    ]
    .iter()
    .any(|term| task.contains(term))
    {
        return (Class::Advanced, "Sensitive task");
    }
    if src["intent"]["kind"] == "idea" {
        return (Class::Standard, "Draft a project plan");
    }
    if src["intent"]["kind"] == "build" {
        return if src["complexity"] == "advanced" {
            (Class::Advanced, "Planner identified a complex change")
        } else {
            (
                Class::Standard,
                "Planner suggested a routine change, targeting standard for code",
            )
        };
    }
    if src["inspection"].is_object() && src["test"] != true {
        return (Class::Advanced, "Repository code change");
    }
    if task.len() > 1200 {
        return (Class::Advanced, "Long task description");
    }
    if matches!(agent, "intake" | "marketing" | "docs") && task.len() < 400 {
        return (Class::Quick, "Short drafting task");
    }
    if role(agent).is_ok_and(|r| {
        matches!(
            r["model_profile"].as_str(),
            Some("advanced" | "independent")
        )
    }) {
        return (Class::Advanced, "Engineering or independent review");
    }
    (Class::Standard, "General planning")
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
        let (sqlx::types::Json(mut settings), sqlx::types::Json(catalog)): (
            sqlx::types::Json<Self>,
            sqlx::types::Json<Catalog>,
        ) = sqlx::query_as("SELECT settings,direct_catalog FROM pilot_control")
            .fetch_one(conn)
            .await
            .map_err(|_| UNAVAILABLE)?;
        if settings.direct_version != Some(2) {
            return Err(UNAVAILABLE);
        }
        settings.catalog = Some(catalog);
        Ok(settings)
    }
    pub fn cap(&self, p: &Policy) -> i64 {
        self.cap.unwrap_or(p.cap_micros).min(p.cap_micros)
    }
    pub fn remaining(&self, p: &Policy, spent: &Spend, agent: &str) -> i64 {
        let limit = self
            .agents
            .get(agent)
            .and_then(|c| c.limit)
            .unwrap_or(p.cap_micros);
        (self.cap(p) - spent.values().sum::<i64>())
            .min(limit - spent.get(agent).copied().unwrap_or(0))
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
        src: &Value,
    ) -> Api<(&'a Tariff, Provider, Value)> {
        let choice = self.agents.get(agent);
        let pinned = choice.and_then(|c| c.model.as_deref());
        if choice
            .and_then(|c| c.provider.as_deref())
            .is_some_and(|v| v != provider)
            || (pinned.is_some() && model.is_some() && model != pinned)
        {
            return Err(S::CONFLICT);
        }
        let (wanted, why) = complexity(agent, src);
        let candidates =
            app.policy.tariffs.iter().filter(|t| {
                t.provider == provider && pinned.or(model).is_none_or(|m| t.model == m)
            });
        let tariff = candidates
            .min_by_key(|t| {
                let tier = app.policy.tier(t);
                let maximum = t.maximum().unwrap_or(i64::MAX);
                let cap = choice
                    .and_then(|c| c.limit)
                    .unwrap_or(self.cap(&app.policy))
                    .min(self.cap(&app.policy));
                (maximum > cap, (tier as u8).abs_diff(wanted as u8), maximum)
            })
            .ok_or(S::CONFLICT)?;
        let mode = if pinned.is_some() {
            "pinned"
        } else if model.is_some() {
            "manual"
        } else {
            "auto"
        };
        let routing =
            json!({"mode":mode,"target":wanted,"class":app.policy.tier(tariff),"reason":why});
        Ok((tariff, self.transport(app, tariff)?, routing))
    }
    pub(crate) fn transport(&self, app: &App, tariff: &Tariff) -> Api<Provider> {
        if self.catalog.as_ref() != Some(&app.catalog) {
            return Err(UNAVAILABLE);
        }
        let provider = tariff.provider.as_str();
        let id = direct_id(&app.policy.tenant, &app.policy.project, provider);
        let route = app
            .catalog
            .resolve(Some(&id), &tariff.model)
            .map_err(|_| UNAVAILABLE)?;
        if route.revision != factorium_domain::catalog::hash(json!(tariff).to_string()) {
            return Err(UNAVAILABLE);
        }
        let key = match self.keys.get(provider) {
            Some(None) => return Err(S::CONFLICT),
            Some(Some(blob)) => app.vault.open(&direct_label(&app.policy, provider), blob)?,
            None => app
                .vault
                .mounted
                .get(provider)
                .cloned()
                .ok_or(S::CONFLICT)?,
        };
        app.runtime
            .provider(&key, tariff.clone())
            .map_err(|_| UNAVAILABLE)
    }
    pub fn public(&self, app: &App, spent: &Spend) -> Value {
        let mut keys = BTreeMap::new();
        for t in &app.policy.tariffs {
            let name = &t.provider;
            let status = match self.keys.get(name.as_str()) {
                Some(None) => "removed",
                Some(Some(blob)) => {
                    if app
                        .vault
                        .open(&direct_label(&app.policy, name), blob)
                        .is_ok()
                    {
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
            .map(|a| {
                let id = a["id"].as_str().expect("catalog role");
                let route = crate::pilot::products::routing::recommendation(
                    app,
                    self,
                    id,
                    self.remaining(&app.policy, spent, id),
                    "",
                );
                json!({"id":id,"name":a["name"],"team":a["team"],"recommendation":route})
            })
            .collect();
        let models: Vec<_> = app
            .policy
            .tariffs
            .iter()
            .map(|t| json!({"route_id":app.catalog.resolve(None,&t.model).expect("validated catalog").id(),"provider":t.provider,"model":t.model,"maximum":t.maximum().unwrap(),"class":app.policy.tier(t)}))
            .collect();
        json!({"routing":self.routing,"cap":self.cap(&app.policy),"ceiling":app.policy.cap_micros,"agents":self.agents,"keys":keys,"can_store_keys":app.vault.key.is_some(),"catalog":catalog,"models":models,"spent":spent,"research_sources":app.policy.products.as_ref().map(|p|p.sources.len()).unwrap_or(0),"turns":app.policy.products.as_ref().is_some_and(|p|p.agents.is_some()),"agent_tests":app.policy.allow_agent_tests,"issues":app.github.is_some()})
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
            if c.provider.as_ref().is_some_and(|provider| {
                c.model.is_some() || !p.tariffs.iter().any(|t| &t.provider == provider)
            }) || role(agent).is_err()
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
                    key.starts_with("sk-")
                        && !key.starts_with("sk-ant-")
                        && !key.starts_with("sk-or-")
                };
                if !valid
                    || !(12..=1024).contains(&key.len())
                    || !key.bytes().all(|b| b.is_ascii_graphic())
                {
                    return Err(INVALID);
                }
                Some(app.vault.seal(&direct_label(p, &name), &key)?)
            };
            self.keys.insert(name, sealed);
        }
        self.agents = agents;
        self.cap = Some(cap);
        Ok(())
    }
}

fn direct_label(p: &Policy, name: &str) -> String {
    format!("direct-v2/{}", direct_id(&p.tenant, &p.project, name))
}

/// Run under the migration transaction. Never alter policy generation, trial
/// state or the ledger just to change the key envelope.
pub async fn migrate_direct(
    conn: &mut PgConnection,
    p: &Policy,
    dir: &Path,
    restore: bool,
) -> Result<()> {
    let sqlx::types::Json(mut settings): sqlx::types::Json<Settings> =
        sqlx::query_scalar("SELECT settings FROM pilot_control FOR UPDATE")
            .fetch_one(&mut *conn)
            .await?;
    ensure!(matches!(settings.direct_version, None | Some(2)));
    let catalog = Catalog::direct(&p.tenant, &p.project, &p.tariffs)?;
    for choice in settings.agents.values() {
        if let Some(model) = &choice.model {
            ensure!(choice.provider.is_none());
            catalog.resolve(None, model)?;
        }
        if let Some(provider) = &choice.provider {
            ensure!(p.tariffs.iter().any(|t| &t.provider == provider));
        }
    }
    let version = if restore { None } else { Some(2) };
    if settings.direct_version != version {
        if settings.keys.values().any(Option::is_some) {
            let vault = Vault::load(dir, p)?;
            for (name, blob) in &mut settings.keys {
                let Some(blob) = blob else { continue };
                factorium_pilot::provider::catalog::Adapter::direct(name)?;
                let new = direct_label(p, name);
                let (from, to) = if restore { (&new, name) } else { (name, &new) };
                let key = vault
                    .open(from, blob)
                    .map_err(|_| anyhow::anyhow!("cannot authenticate direct key"))?;
                *blob = vault
                    .seal(to, &key)
                    .map_err(|_| anyhow::anyhow!("cannot wrap direct key"))?;
            }
        }
        settings.direct_version = version;
        sqlx::query("INSERT INTO pilot_audit(actor,event,subject) VALUES(current_user,$1,$2)")
            .bind(if restore {
                "direct.restore"
            } else {
                "direct.migrate"
            })
            .bind(factorium_domain::catalog::hash(json!(&catalog).to_string()))
            .execute(&mut *conn)
            .await?;
    }
    sqlx::query("UPDATE pilot_control SET settings=$1,direct_catalog=$2")
        .bind(sqlx::types::Json(settings))
        .bind((!restore).then_some(sqlx::types::Json(catalog)))
        .execute(&mut *conn)
        .await?;
    Ok(())
}
