//! Operator-only module authority. All paths are fixed by the release CLI.
//! The independently installed owner key is outside the signed module roster.
use super::*;
use std::os::unix::fs::PermissionsExt;
use zeroize::Zeroizing;

fn private_file(path: PathBuf) -> Result<Zeroizing<Vec<u8>>> {
    ensure!(fs::symlink_metadata(&path)?.is_file());
    let file = fs::File::open(path)?;
    let m = file.metadata()?;
    ensure!(m.is_file() && m.permissions().mode() & 0o077 == 0);
    let mut bytes = Zeroizing::new(Vec::new());
    file.take(16385).read_to_end(&mut bytes)?;
    ensure!(!bytes.is_empty() && bytes.len() <= 16384);
    Ok(bytes)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Grant {
    owner: Signed,
    custodian: Signed,
}

impl Gate {
    pub(super) fn enable_operator(&mut self) -> Result<()> {
        ensure!(!cfg!(debug_assertions) && self.reviewed && self.scope.origin == "live");
        let owner = fs::read(self.root.join("owner.pub"))?;
        let id = public_key_id(&owner)?;
        for role in ROLES {
            let key = fs::read(self.root.join(format!("{role}.pub")))?;
            ensure!(self.scope.identities[role] == hash(&key) && public_key_id(&key)? != id);
        }
        self.keys
            .insert("owner".into(), DecodingKey::from_rsa_pem(&owner)?);
        self.signer = Some(EncodingKey::from_rsa_pem(&private_file(
            self.root.join("gateway.pem"),
        )?)?);
        self.sign(json!(["check", self.pin]))?;
        self.operator = true;
        Ok(())
    }

    // A preview, ordinary scope, or stored pilot credential confers no authority.
    pub(super) fn activation(&self, quote: &Value) -> Result<Value> {
        ensure!(self.operator && self.reviewed);
        let (scope, pin) = readiness::current(self)?;
        let grant: Grant =
            serde_json::from_value(parse(&fs::read(self.root.join("activation.json"))?)?)?;
        let payload = &grant.owner.payload;
        let issued = payload["issued_ms"].as_u64().context("issue time")?;
        let expires = payload["expires_ms"].as_u64().context("expiry")?;
        let at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_millis();
        let key = payload["key_sha256"]
            .as_str()
            .context("binding fingerprint")?;
        ensure!(
            scope.issued_ms <= issued
                && u128::from(issued) <= at
                && at < u128::from(expires)
                && expires <= scope.expires_ms
                && candidate::digest(key)
                && quote["review"]["scope"] == pin
                && quote["review"]["binding_generation"] == scope.binding_generation
        );
        let expected = json!({
            "schema":"trial.activation.v1","scope":pin,"subject":digest(quote),
            "binding":self.scope.binding,"generation":scope.binding_generation,
            "key_sha256":key,"maximum":self.scope.tariff.maximum()?,
            "issued_ms":issued,"expires_ms":expires
        });
        self.check("owner", &grant.owner, &expected)?;
        self.check("custodian", &grant.custodian, &expected)?;
        if quote["stage"] == 0 {
            return Ok(expected);
        }
        // The original must have been independently reproduced before any
        // change can be reserved. Pin this observation through dispatch.
        let replay: Signed =
            serde_json::from_value(parse(&fs::read(self.root.join("original-replay.json"))?)?)?;
        let observation = replay.payload["observation"].as_str().context("replay")?;
        ensure!(candidate::digest(observation));
        self.check(
            "reproducer",
            &replay,
            &json!({
                "schema":"trial.original-replay.v1","scope":pin,
                "subject":digest(quote),"original":quote["original"],
                "host":scope.restore_host,"suite":self.scope.suites[0],
                "observation":observation,"passed":true
            }),
        )?;
        let mut authorization = expected;
        authorization["replay"] = json!(digest(&replay.payload));
        Ok(authorization)
    }

    // A new key requires a new generation and scope. A second approval for
    // the same binding identifier must not silently switch credentials.
    pub(super) async fn pin_binding(
        db: &mut PgConnection,
        quote: &Value,
        authorization: &Value,
    ) -> Result<()> {
        let first = quote["stage"] == 0;
        let parent = if first {
            digest(quote)
        } else {
            quote["original"]["lease"]
                .as_str()
                .context("parent")?
                .to_owned()
        };
        let subject = json!([parent, authorization["key_sha256"]]);
        if first {
            audit(db, "original_binding", &subject).await?;
        } else {
            let same: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM module_audit WHERE event='original_binding' AND digest=$1)"
            ).bind(digest(&subject)).fetch_one(db).await?;
            ensure!(same);
        }
        Ok(())
    }

    pub(super) async fn check_reservation(
        db: &mut PgConnection,
        authorization: &Value,
    ) -> Result<()> {
        let reserved: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM module_audit WHERE event='activation' AND digest=$1)",
        )
        .bind(digest(authorization))
        .fetch_one(db)
        .await?;
        ensure!(reserved);
        Ok(())
    }

    pub(super) async fn approved_binding(
        &self,
        db: &mut PgConnection,
        quote: &Value,
    ) -> Result<Provider> {
        let authorization = self.activation(quote)?;
        Self::check_reservation(db, &authorization).await?;
        // Database waits do not extend the signed window or freshness checks.
        ensure!(self.activation(quote)? == authorization);
        let key = private_file(self.root.join("binding.key"))?;
        ensure!(hash(&*key) == authorization["key_sha256"]);
        let secret = std::str::from_utf8(&key)?;
        ensure!(secret.trim() == secret);
        Provider::new(self.scope.tariff.clone(), secret)
    }
}
