//! Separate one-module evaluation CLI. No server endpoints or ambient pilot settings.
//! Read a pinned scope from disk and signed decisions from stdin. Keep prompts,
//! responses and module source out of the accounting database.
use super::{candidate, memory};
use crate::{Provider, Tariff, now};
use anyhow::{Context, Result, ensure};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use factorium_domain::{
    agent::TurnRequestV1,
    catalog::hash,
    discovery::{text, uuid},
};
use factorium_pilot::provider::trial::{ReviewedTurnV2, TurnReceiptV2};
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, crypto};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection, Row, postgres::PgConnectOptions};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    io::Read,
    path::PathBuf,
};

#[path = "module_release.rs"]
mod module_release;
#[path = "readiness.rs"]
mod readiness;

const PROMPT: &str = include_str!("../../../../config/module-prompt.json");
const ROLES: [&str; 9] = [
    "custodian",
    "isolation",
    "operator",
    "reviewer",
    "gateway",
    "usage",
    "builder",
    "verifier",
    "reproducer",
];
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Recipe {
    role: String,
    starter: String,
    instruction: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Scope {
    schema: String,
    trial: String,
    assignment: String,
    origin: String,
    endpoint: String,
    region: String,
    binding: String,
    tariff: Tariff,
    brief: String,
    starter: String,
    suites: [String; 2],
    terms: String,
    isolation: String,
    retention: String,
    stop_owner: String,
    issued: u64,
    expires: u64,
    calls: u8,
    limit: i64,
    identities: BTreeMap<String, String>,
    prompt: String,
    recipe: String,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Input {
    brief: String,
    prior: String,
    change: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Signed {
    payload: Value,
    signature: String,
}

#[derive(Deserialize)]
#[serde(tag = "action", deny_unknown_fields, rename_all = "snake_case")]
enum Command {
    Preview {
        role: String,
        access: Signed,
        input: Input,
    },
    Reserve {
        input: Input,
        operator: Signed,
        reviewer: Signed,
        baseline: Signed,
    },
    Dispatch {
        input: Input,
        lease: String,
    },
    Settle {
        usage: Signed,
    },
    Withdraw {
        decision: Signed,
    },
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Usage {
    schema: String,
    scope: String,
    lease: String,
    request: String,
    message_id: String,
    input_tokens: u64,
    output_tokens: u64,
    micros: i64,
}
fn digest(v: &Value) -> String {
    hash(v.to_string())
}
fn parse(raw: &[u8]) -> Result<Value> {
    ensure!(raw.len() <= 32768);
    let v: Value = serde_json::from_slice(raw)?;
    // Only exact canonical bytes are signed. Reject duplicate keys and alternate encodings.
    ensure!(v.to_string().as_bytes() == raw);
    Ok(v)
}
fn public_key_id(raw: &[u8]) -> Result<Vec<u8>> {
    let data = std::str::from_utf8(raw)?
        .trim()
        .strip_prefix("-----BEGIN PUBLIC KEY-----")
        .and_then(|s| s.strip_suffix("-----END PUBLIC KEY-----"))
        .context("SPKI")?;
    Ok(STANDARD.decode(data.split_whitespace().collect::<String>())?)
}

struct Gate {
    root: PathBuf,
    scope: Scope,
    recipe: Recipe,
    pin: String,
    keys: BTreeMap<String, DecodingKey>,
    signer: Option<EncodingKey>,
    reviewed: bool,
    owner_pin: Option<String>,
}
impl Gate {
    fn check(&self, role: &str, s: &Signed, expected: &Value) -> Result<()> {
        ensure!(&s.payload == expected);
        let sig = URL_SAFE_NO_PAD.encode(STANDARD.decode(&s.signature)?);
        let valid = crypto::verify(
            &sig,
            expected.to_string().as_bytes(),
            self.keys.get(role).context("role")?,
            Algorithm::RS256,
        )?;
        ensure!(valid);
        Ok(())
    }
    fn sign(&self, payload: Value) -> Result<Value> {
        let sig = crypto::sign(
            payload.to_string().as_bytes(),
            self.signer
                .as_ref()
                .context("no gateway signing authority")?,
            Algorithm::RS256,
        )?;
        let record = Signed {
            payload: payload.clone(),
            signature: STANDARD.encode(URL_SAFE_NO_PAD.decode(sig)?),
        };
        self.check("gateway", &record, &payload)?;
        Ok(json!(record))
    }
    fn active(&self) -> Result<()> {
        ensure!(
            fs::symlink_metadata(self.root.join("STOP"))
                .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
                && fs::read_to_string(self.root.join("active"))? == self.pin
        );
        ensure!(self.scope.issued <= now() && now() < self.scope.expires);
        Ok(())
    }
    fn open(root: PathBuf, signing: bool) -> Result<Self> {
        let grant = parse(&fs::read(root.join("scope.json"))?)?;
        ensure!(grant.as_object().is_some_and(|g| g.len() == 2));
        let value = &grant["custodian"]["payload"];
        let scope: Scope = serde_json::from_value(value.clone())?;
        let pin = digest(value);
        let recipe: Recipe = serde_json::from_str(PROMPT)?;
        ensure!(
            scope.schema == "module.scope.v1"
                && uuid(&scope.trial)
                && uuid(&scope.assignment)
                && uuid(&scope.binding)
                && scope.issued < scope.expires
                && scope.expires - scope.issued <= 86400
                && scope.calls == 2
                && scope.identities.len() == ROLES.len()
                && scope.trial != scope.assignment
                && scope.limit >= scope.tariff.maximum()?.checked_mul(2).context("maximum")?
        );
        ensure!(
            recipe.role == "frontend"
                && scope.starter == hash(&recipe.starter)
                && scope.prompt == hash(PROMPT)
                && text(&scope.region, 64)
                && text(&scope.stop_owner, 96)
                && scope.suites[0] != scope.suites[1]
                && [
                    &scope.brief,
                    &scope.terms,
                    &scope.retention,
                    &scope.isolation,
                    &scope.recipe,
                    &scope.suites[0],
                    &scope.suites[1]
                ]
                .iter()
                .all(|s| candidate::digest(s))
        );
        #[cfg(debug_assertions)]
        {
            let port = scope
                .endpoint
                .strip_prefix("http://127.0.0.1:")
                .and_then(|s| s.strip_suffix("/v1/responses"))
                .context("loopback")?
                .parse::<u16>()?;
            ensure!(
                port > 0
                    && scope.origin == "loopback"
                    && scope.tariff.provider == "openai"
                    && scope.tariff.model == "gpt-test"
            );
        }
        #[cfg(not(debug_assertions))]
        {
            ensure!(
                scope.origin == "live"
                    && !scope.tariff.model.to_ascii_lowercase().contains("test")
                    && scope.region != "test"
            );
            let endpoint =
                factorium_pilot::provider::catalog::Adapter::direct(&scope.tariff.provider)?
                    .direct_endpoint();
            ensure!(scope.endpoint == endpoint);
        }
        let mut keys = BTreeMap::new();
        let mut distinct = BTreeSet::new();
        for role in ROLES {
            let raw = fs::read(root.join(format!("{role}.pub")))?;
            ensure!(scope.identities.get(role) == Some(&hash(&raw)));
            ensure!(distinct.insert(public_key_id(&raw)?));
            keys.insert(role.to_owned(), DecodingKey::from_rsa_pem(&raw)?);
        }
        let signer = if signing && cfg!(debug_assertions) {
            Some(EncodingKey::from_rsa_pem(&fs::read(
                root.join("gateway.pem"),
            )?)?)
        } else {
            None
        };
        let gate = Self {
            root,
            recipe,
            scope,
            pin,
            keys,
            signer,
            reviewed: false,
            owner_pin: None,
        };
        for role in ["custodian", "isolation"] {
            gate.check(role, &serde_json::from_value(grant[role].clone())?, value)?;
        }
        if gate.signer.is_some() {
            gate.sign(json!(["check", gate.pin]))?;
        }
        Ok(gate)
    }
    fn provider(&self) -> Result<Provider> {
        #[cfg(debug_assertions)]
        {
            let s = &self.scope;
            let port = s
                .endpoint
                .strip_prefix("http://127.0.0.1:")
                .and_then(|v| v.strip_suffix("/v1/responses"))
                .context("port")?
                .parse()?;
            Provider::loopback(s.tariff.clone(), port)
        }
        #[cfg(not(debug_assertions))]
        {
            anyhow::bail!("release credential binding closed")
        }
    }
    fn preview(&self, input: &Input) -> Result<(Value, Value)> {
        let s = &self.scope;
        ensure!(memory::data(&input.brief) && hash(&input.brief) == s.brief);
        let changed = !input.change.is_empty();
        ensure!(if changed {
            memory::data(&input.change) && text(&input.prior, 1024)
        } else {
            input.prior.is_empty()
        });
        let base = if changed {
            &input.prior
        } else {
            &self.recipe.starter
        };
        let body = s.tariff.turn_body(&TurnRequestV1 {
            agent: self.recipe.role.clone(),
            instruction: self.recipe.instruction.clone(),
            goal: input.brief.clone(),
            excluded: "No imports, network, tools or new files".into(),
            previous: None,
            module: Some(json!({"schema":"module.v1","source":base,"change":input.change})),
        })?;
        let mut quote = json!({
            "schema":"module.quote.v1", "scope":self.pin, "assignment":s.assignment,
            "origin":s.origin, "endpoint":s.endpoint, "region":s.region, "model":s.tariff.model,
            "purpose":"app.mjs", "stage":u8::from(changed), "request":digest(&body),
            "input":digest(&json!(input)), "base":hash(base),
            "estimate":s.tariff.turn_estimate(body.to_string().len()),
            "maximum":s.tariff.maximum()?, "expires":s.expires
        });
        if self.reviewed {
            let (scope, pin) = readiness::current(self)?;
            quote["schema"] = json!("trial.quote.v2");
            quote["review"] = json!(ReviewedTurnV2 {
                schema: "trial.turn.v2".into(),
                scope: pin,
                tenant: scope.tenant,
                project: scope.project,
                product: scope.product,
                assignment: s.assignment.clone(),
                role: self.recipe.role.clone(),
                task: if changed { "change" } else { "original" }.into(),
                prompt: s.prompt.clone(),
                input: digest(&json!(input)),
                permitted_files: vec!["app.mjs".into()],
                request: digest(&body),
                endpoint: s.endpoint.clone(),
                model: s.tariff.model.clone(),
                tariff: digest(&json!(s.tariff)),
                binding: s.binding.clone(),
                binding_generation: scope.binding_generation,
                approver: scope.actors["reviewer"].clone(),
                maximum: s.tariff.maximum()?,
                expires_ms: scope.expires_ms,
                origin: scope.origin,
            });
        }
        Ok((body, quote))
    }
}

async fn audit(db: &mut PgConnection, event: &str, subject: &Value) -> Result<()> {
    sqlx::query("INSERT INTO module_audit(event,digest) VALUES($1,$2)")
        .bind(event)
        .bind(digest(subject))
        .execute(db)
        .await?;
    Ok(())
}

impl Gate {
    async fn settle(&self, db: &mut PgConnection, usage: &Signed) -> Result<Value> {
        self.check("usage", usage, &usage.payload)?;
        let u: Usage = serde_json::from_value(usage.payload.clone())?;
        ensure!(
            u.schema == "module.usage.v1"
                && u.scope == self.pin
                && text(&u.message_id, 192)
                && u.input_tokens > 0
                && u.micros == self.scope.tariff.charge(u.input_tokens, u.output_tokens)?
        );
        type LedgerRow = (String, Value, Option<String>, Option<Value>);
        let (state, quote, prior, receipt): LedgerRow = sqlx::query_as(
            "SELECT state,quote,usage_digest,settlement FROM module_attempt
             WHERE lease=$1 AND scope=$2",
        )
        .bind(&u.lease)
        .bind(&self.pin)
        .fetch_one(&mut *db)
        .await?;
        let fp = digest(&usage.payload);
        ensure!(quote["request"] == u.request && prior.as_ref().is_none_or(|p| p == &fp));
        if state == "settled" {
            return receipt.context("missing settlement");
        }
        ensure!(state == "held");
        let settled = self.sign(json!({
            "schema":"module.settlement.v1","scope":self.pin,
            "lease":u.lease,"usage":fp,"micros":u.micros
        }))?;
        sqlx::query(
            "UPDATE module_attempt SET state='settled',provider_id=$1,settled=$2,settlement=$3,usage_digest=$4
             WHERE lease=$5",
        )
        .bind(u.message_id)
        .bind(u.micros)
        .bind(&settled)
        .bind(fp)
        .bind(&u.lease)
        .execute(&mut *db).await?;
        audit(db, "settled", &settled).await?;

        Ok(settled)
    }

    async fn reserve(
        &self,
        db: &mut PgConnection,
        quote: &Value,
        operator: &Signed,
        reviewer: &Signed,
        baseline: &Signed,
    ) -> Result<Value> {
        let stage = i16::try_from(quote["stage"].as_i64().context("missing stage")?)?;
        let lease = digest(quote);
        let expected = if self.reviewed && stage == 1 {
            // Accounting alone cannot authorize another turn. Require both
            // signers to agree on the observed build, without exposing tests.
            let acceptance: Signed =
                serde_json::from_value(baseline.payload["acceptance"].clone())?;
            let observed = acceptance.payload["observed"]
                .as_str()
                .context("observation")?;
            ensure!(candidate::digest(observed));
            self.check(
                "operator",
                &acceptance,
                &json!({
                    "schema":"module.accept.v1","scope":self.pin,"stage":0,
                    "tree":quote["original"]["tree"],"lease":quote["original"]["lease"],
                    "observed":observed
                }),
            )?;
            json!({
                "schema":"trial.change.v2","subject":lease,"acceptance":acceptance,
                "suite":self.scope.suites[0],"passed":true
            })
        } else {
            json!({
                "schema":"module.baseline.v1","scope":self.pin,"stage":stage,
                "base":quote["base"],"suite":self.scope.suites[0],"passed":stage==1
            })
        };
        self.check("verifier", baseline, &expected)?;
        self.check(
            "operator",
            operator,
            &json!({"action":"send","role":"operator","quote":quote}),
        )?;
        self.check(
            "reviewer",
            reviewer,
            &json!({"action":"send","role":"reviewer","quote":quote}),
        )?;
        for event in ["preview.operator", "preview.reviewer"] {
            let seen: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM module_audit WHERE event=$1 AND digest=$2)",
            )
            .bind(event)
            .bind(&lease)
            .fetch_one(&mut *db)
            .await?;
            ensure!(seen);
        }
        // The release preview can verify both signed decisions but has no
        // activation grant. Do not create a reservation, lease or charge.
        if !cfg!(debug_assertions) && self.owner_pin.is_none() {
            ensure!(self.reviewed);
            return Ok(json!({"verified":true,"subject":lease,"dispatch":false}));
        }
        let activation = self
            .owner_pin
            .is_some()
            .then(|| self.activation(quote))
            .transpose()?;
        let max = self.scope.tariff.maximum()?;
        let inserted = sqlx::query(
            "INSERT INTO module_attempt(stage,scope,lease,quote,reserved,state)
             VALUES ($1,$2,$3,$4,$5,'reserved') ON CONFLICT DO NOTHING",
        )
        .bind(stage)
        .bind(&self.pin)
        .bind(&lease)
        .bind(quote)
        .bind(max)
        .execute(&mut *db)
        .await?;
        if inserted.rows_affected() == 0 {
            let same: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM module_attempt
             WHERE stage=$1 AND lease=$2 AND state='reserved')",
            )
            .bind(stage)
            .bind(&lease)
            .fetch_one(&mut *db)
            .await?;
            ensure!(same);
            if let Some(subject) = activation {
                Self::check_reservation(db, &subject).await?;
            }
        } else {
            if let Some(subject) = activation {
                Self::pin_binding(db, quote, &subject).await?;
                audit(db, "activation", &subject).await?;
            }
            audit(db, "reserved", quote).await?;
        }

        Ok(json!({"lease":lease,"reserved":max}))
    }

    // Reconstruct on preview, reservation and dispatch while holding the
    // assignment lock. Only hashes and the signed settlement leave the ledger.
    async fn link_original(
        &self,
        db: &mut PgConnection,
        source: &str,
        quote: &mut Value,
    ) -> Result<()> {
        let row = sqlx::query(
            "SELECT quote,lease,tree_digest,response_digest,settlement,usage_digest,settled
             FROM module_attempt
             WHERE stage=0 AND scope=$1 AND state='settled' AND source_digest=$2",
        )
        .bind(&self.pin)
        .bind(hash(source))
        .fetch_one(db)
        .await?;
        let original: Value = row.try_get("quote")?;
        // The legacy scope does not include tenant or project. Never
        // carry a settled source across overlays or command modes.
        ensure!(
            original["schema"] == quote["schema"]
                && original["review"]["scope"] == quote["review"]["scope"]
        );
        if self.reviewed {
            let settlement: Signed = serde_json::from_value(row.try_get("settlement")?)?;
            let lease = digest(&original);
            ensure!(lease == row.try_get::<&str, _>("lease")?);
            self.check(
                "gateway",
                &settlement,
                &json!({
                    "schema":"module.settlement.v1","scope":self.pin,"lease":lease,
                    "usage":row.try_get::<&str,_>("usage_digest")?,
                    "micros":row.try_get::<i64,_>("settled")?
                }),
            )?;
            quote["original"] = original_link(
                source,
                row.try_get("tree_digest")?,
                row.try_get("response_digest")?,
                &settlement,
            )?;
        }
        Ok(())
    }

    async fn handle(&self, mut db: PgConnection, cmd: Command) -> Result<Value> {
        let mut tx = db.begin().await?;
        let withdrawn: bool =
            sqlx::query_scalar("SELECT withdrawn FROM module_assignment WHERE pin=$1 FOR UPDATE")
                .bind(&self.pin)
                .fetch_one(&mut *tx)
                .await?;
        // Keep reconciliation possible after withdrawal. It has no send authority.
        if let Command::Settle { usage } = cmd {
            let settled = self.settle(&mut tx, &usage).await?;
            tx.commit().await?;
            return Ok(settled);
        }
        if let Command::Withdraw { decision } = cmd {
            self.check("operator", &decision, &json!(["withdraw", self.pin]))?;
            // This marker also revokes the separate verifier. Persist before
            // committing withdrawal so an interrupted write fails closed.
            if !self.root.join("STOP").try_exists()? {
                fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(self.root.join("STOP"))?
                    .sync_all()?;
            }
            sqlx::query("UPDATE module_assignment SET withdrawn=true")
                .execute(&mut *tx)
                .await?;
            sqlx::query("UPDATE module_attempt SET state='cancelled' WHERE state='reserved'")
                .execute(&mut *tx)
                .await?;
            audit(&mut tx, "withdrawn", &decision.payload).await?;
            tx.commit().await?;
            return Ok(json!({"state":"withdrawn"}));
        }
        ensure!(!withdrawn);
        self.active()?;
        let input = match &cmd {
            Command::Preview { input, .. }
            | Command::Reserve { input, .. }
            | Command::Dispatch { input, .. } => input,
            _ => anyhow::bail!("unexpected command"),
        };
        let (body, mut quote) = self.preview(input)?;
        let stage = i16::from(!input.change.is_empty());
        if stage == 1 {
            self.link_original(&mut tx, &input.prior, &mut quote)
                .await?;
        }
        let lease = digest(&quote);
        if let Command::Preview {
            ref role,
            ref access,
            ..
        } = cmd
        {
            ensure!(matches!(role.as_str(), "operator" | "reviewer"));
            let subject = if self.reviewed {
                json!([
                    "trial-preview",
                    quote["review"]["scope"],
                    role,
                    quote["input"]
                ])
            } else {
                json!(["preview", self.pin, role, quote["input"]])
            };
            self.check(role, access, &subject)?;
            audit(&mut tx, &format!("preview.{role}"), &quote).await?;
            tx.commit().await?;
            return Ok(json!({"quote":quote,"input":input,"body":body}));
        }
        if let Command::Reserve {
            ref operator,
            ref reviewer,
            ref baseline,
            ..
        } = cmd
        {
            let reserved = self
                .reserve(&mut tx, &quote, operator, reviewer, baseline)
                .await?;
            tx.commit().await?;
            return Ok(reserved);
        }
        let Command::Dispatch {
            lease: ref claimed, ..
        } = cmd
        else {
            anyhow::bail!("dispatch")
        };
        ensure!(
            (cfg!(debug_assertions) && self.scope.origin == "loopback") || self.owner_pin.is_some(),
            "live execution closed"
        );
        ensure!(claimed == &lease);
        if self.owner_pin.is_some() {
            // Fail before taking a hold if the key has already been revoked.
            self.approved_binding(&mut tx, &quote).await?;
        }
        // Commit the worst-case exposure BEFORE I/O. A crash at either boundary
        // leaves a hold. A second process cannot win this transition.
        let claimed = sqlx::query(
            "UPDATE module_attempt SET state='held',sent_at=clock_timestamp()
             WHERE stage=$1 AND lease=$2 AND quote=$3 AND state='reserved'",
        )
        .bind(stage)
        .bind(&lease)
        .bind(&quote)
        .execute(&mut *tx)
        .await?;
        ensure!(claimed.rows_affected() == 1);
        audit(&mut tx, "held", &quote).await?;
        tx.commit().await?;
        self.send_held(db, input, body, quote).await
    }

    async fn send_held(
        &self,
        mut db: PgConnection,
        input: &Input,
        body: Value,
        quote: Value,
    ) -> Result<Value> {
        let lease = digest(&quote);
        let max = self.scope.tariff.maximum()?;
        // Serialize withdrawal against the final dispatch check without rolling back the hold.
        let mut tx = db.begin().await?;
        let on: bool = sqlx::query_scalar(
            "SELECT NOT withdrawn FROM module_assignment WHERE pin=$1 FOR UPDATE",
        )
        .bind(&self.pin)
        .fetch_one(&mut *tx)
        .await?;
        ensure!(on);
        // Settlement could win the assignment lock between the hold and send.
        let outstanding: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM module_attempt
             WHERE lease=$1 AND state='held' AND usage_digest IS NULL)",
        )
        .bind(&lease)
        .fetch_one(&mut *tx)
        .await?;
        ensure!(outstanding);
        self.active()?;
        let (provider, activation) = if self.owner_pin.is_some() {
            let (provider, grant) = self.approved_binding(&mut tx, &quote).await?;
            (provider, Some(grant))
        } else {
            (self.provider()?, None)
        };
        let mut turn = None;
        let response = if self.reviewed {
            let review: ReviewedTurnV2 = serde_json::from_value(quote["review"].clone())?;
            let (scope, pin) = readiness::current(self)?;
            ensure!(pin == review.scope);
            let guard = || match &activation {
                Some(grant) => self.before_send(&quote, grant),
                None => Ok(()),
            };
            #[cfg(not(test))]
            let result = provider.trial_turn(&review, &scope, &body, guard).await;
            #[cfg(test)]
            let result = tests::in_memory(self, provider, &review, &scope, &body, guard);
            let record = json!(TurnReceiptV2::new(&review, &lease, result.as_ref().ok()));
            let Ok(response) = result else {
                let receipt = self.sign(record)?;
                audit(&mut tx, "uncertain", &receipt).await?;
                tx.commit().await?;
                return Ok(json!({"state":"held","held":max,"receipt":receipt}));
            };
            ensure!(readiness::current(self)?.1 == pin);
            if self.owner_pin.is_some() {
                self.approved_binding(&mut tx, &quote).await?;
            }
            turn = Some(record);
            response
        } else {
            let (sender, _) = tokio::sync::mpsc::channel(1);
            let Ok(response) = provider.turn(body, sender).await else {
                return Ok(json!({"state":"held","held":max}));
            };
            response
        };
        self.active()?;
        let source = response.answer["next"].as_str().context("module")?;
        ensure!(
            response.answer["kind"] == "proposal"
                && source != input.prior
                && source != self.recipe.starter
                && text(source, 1024)
        );
        let tree = candidate::distribution(&json!({"source":source}));
        let usage = Usage {
            schema: "module.usage.v1".into(),
            scope: self.pin.clone(),
            lease: lease.clone(),
            request: quote["request"].as_str().context("request")?.into(),
            message_id: response.message_id.clone(),
            input_tokens: response.input_tokens,
            output_tokens: response.output_tokens,
            micros: response.micros,
        };
        let fp = digest(&json!(usage));
        let response_hash = digest(&json!(response));
        let mut payload = json!({
            "schema":"module.gateway.v1","scope":self.pin,"origin":self.scope.origin,
            "quote":quote,"lease":lease,"usage":fp,"response":response_hash,
            "source":hash(source),"tree":tree,"at":now()
        });
        if let Some(receipt) = turn {
            payload["schema"] = json!("trial.gateway.v2");
            payload["turn"] = receipt;
        }
        let evidence = self.sign(payload)?;
        sqlx::query(
            "UPDATE module_attempt SET provider_id=$1,usage_digest=$2,response_digest=$3,source_digest=$4,tree_digest=$5
             WHERE lease=$6",
        )
        .bind(&response.message_id)
        .bind(fp)
        .bind(response_hash)
        .bind(hash(source))
        .bind(tree)
        .bind(lease)
      .execute(&mut *tx).await?;
        audit(&mut tx, "received", &evidence).await?;
        tx.commit().await?;
        Ok(json!({"state":"held","gateway":evidence,"response":response}))
    }
}

fn original_link(source: &str, tree: &str, response: &str, settlement: &Signed) -> Result<Value> {
    ensure!(
        candidate::digest(response) && candidate::distribution(&json!({"source":source})) == tree
    );
    Ok(json!({
        "lease":settlement.payload["lease"],"tree":tree,"response":response,
        "settlement":digest(&json!(settlement))
    }))
}

pub(crate) async fn run(command: &str) -> Result<()> {
    ensure!(env::vars_os().all(|(k, _)| matches!(
        k.to_str(),
        Some("PATH" | "LANG" | "LC_CTYPE" | "__CF_USER_TEXT_ENCODING")
    )));
    let mut args = env::args_os().skip(2);
    if command == "trial-readiness" {
        let root = if cfg!(debug_assertions) {
            PathBuf::from(args.next().context("fixture directory")?)
        } else {
            PathBuf::from("/etc/factorium/module-evaluation")
        };
        ensure!(args.next().is_none());
        println!("{}", readiness::report(root));
        return Ok(());
    }
    let reviewed = command == "trial-review";
    let (root, socket, database) = if cfg!(debug_assertions) {
        ensure!(reviewed || command == "module-rehearsal");
        let dir = PathBuf::from(args.next().context("root")?);
        (dir.clone(), dir, "postgres")
    } else {
        ensure!(reviewed || matches!(command, "module-evaluate" | "trial-dispatch"));
        (
            PathBuf::from("/etc/factorium/module-evaluation"),
            PathBuf::from("/run/factorium-module"),
            "factorium_module",
        )
    };
    ensure!(args.next().is_none());
    let mut raw = Vec::new();
    std::io::stdin().take(32769).read_to_end(&mut raw)?;
    println!("{}", execute(command, root, socket, database, &raw).await?);
    Ok(())
}

async fn execute(
    command: &str,
    root: PathBuf,
    socket: PathBuf,
    database: &str,
    raw: &[u8],
) -> Result<Value> {
    let cmd: Command = serde_json::from_value(parse(raw)?)?;
    let reviewed = command == "trial-review";
    let operator = command == "trial-dispatch";
    ensure!(!operator || (!cfg!(debug_assertions) && !matches!(cmd, Command::Preview { .. })));
    ensure!(
        cfg!(debug_assertions)
            || operator
            || matches!(cmd, Command::Preview { .. })
            || (reviewed && matches!(cmd, Command::Reserve { .. })),
        "release preview only"
    );
    let mut gate = Gate::open(root, true)?;
    gate.reviewed = reviewed || operator;
    if operator {
        match &cmd {
            Command::Withdraw { .. } => (),
            Command::Settle { .. } => gate.enable_signer()?,
            Command::Reserve { .. } | Command::Dispatch { .. } => gate.enable_operator()?,
            Command::Preview { .. } => anyhow::bail!("preview only"),
        }
    }
    let db = PgConnection::connect_with(
        &PgConnectOptions::new()
            .socket(socket)
            .port(5432)
            .database(database)
            .username("module_gateway"),
    )
    .await?;
    gate.handle(db, cmd).await
}

#[cfg(test)]
mod tests {
    use super::*;

    // Only this unit-test binary has a substitute for the outbound boundary.
    pub(super) fn in_memory(
        g: &Gate,
        _provider: Provider,
        review: &ReviewedTurnV2,
        scope: &factorium_domain::creation::TrialScopeV2,
        body: &Value,
        guard: impl FnOnce() -> Result<()>,
    ) -> Result<factorium_pilot::provider::Receipt> {
        use std::io::Write;
        review.validate(scope, &g.scope.tariff, body, now() * 1000)?;
        if let Ok(until) = env::var("PROBE_DELAY_UNTIL") {
            let at = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_millis();
            let delay = until.parse::<u128>()?.saturating_sub(at).min(5000);
            std::thread::sleep(std::time::Duration::from_millis(delay as u64 + 1));
        }
        guard()?;
        let mut log = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(g.root.join("probe.calls"))?;
        writeln!(log, "{}", digest(body))?;
        ensure!(env::var("PROBE_RESPONSE")? == "received");
        Ok(factorium_pilot::provider::Receipt {
            message_id: format!("fixture-{}", review.task),
            input_tokens: 25,
            output_tokens: 5,
            micros: 150,
            answer: json!({"kind":"proposal","summary":"Synthetic module","next":if review.task == "original" { "export const result = 1;" } else { "export const result = 2;" }}),
        })
    }

    #[cfg(not(debug_assertions))]
    #[tokio::test]
    #[ignore = "only with the disposable module ledger"]
    async fn release_command_probe() {
        let dir = PathBuf::from(env::var_os("PROBE_ROOT").unwrap());
        assert!(
            dir.parent() == Some(std::path::Path::new("/tmp"))
                && dir
                    .file_name()
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .starts_with("pilot-")
                && !dir.is_symlink()
        );
        let mut raw = Vec::new();
        std::io::stdin().read_to_end(&mut raw).unwrap();
        let result = execute(
            &env::var("PROBE_COMMAND").unwrap(),
            dir.clone(),
            dir,
            "postgres",
            &raw,
        )
        .await;
        println!("PROBE {}", json!(result.ok()));
    }

    #[test]
    fn original_link_requires_the_exact_sealed_source_and_response_digest() {
        let tree = candidate::distribution(&json!({"source":"original"}));
        let response = hash("reply");
        let settlement = Signed {
            payload: json!({"lease":hash("lease")}),
            signature: "fixture".into(),
        };
        let link = original_link("original", &tree, &response, &settlement).unwrap();
        assert_eq!(link["settlement"], digest(&json!(settlement)));
        assert_eq!(link["lease"], settlement.payload["lease"]);
        assert!(original_link("edited", &tree, &response, &settlement).is_err());
        assert!(original_link("original", &tree, "", &settlement).is_err());
    }
}
