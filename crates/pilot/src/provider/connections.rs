//! Write-only enrollment. A saved connection is never a dispatch credential.
use super::*;
use crate::Policy;
use axum::{
    Router,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use ring::rand::{SecureRandom, SystemRandom};
use settings::{Sealed, Vault};
use std::{env, fs, path::Path};
use zeroize::Zeroizing;

#[path = "endpoints.rs"]
mod endpoints;
#[path = "oauth.rs"]
mod oauth;
#[path = "openrouter.rs"]
mod openrouter;

pub fn routes() -> Router<Arc<App>> {
    Router::new()
        .route("/v1/connections", post(handle))
        .route("/v1/connections/callback", get(oauth::callback))
}

pub struct Enrollment {
    origin: String,
    router: Option<openrouter::Config>,
    endpoints: Vec<endpoints::Endpoint>,
    version: i32,
    wrappers: BTreeMap<i32, (Vault, String)>,
}
impl Enrollment {
    pub fn load(dir: &Path, p: &Policy) -> anyhow::Result<Option<Self>> {
        let Some(version) = env::var_os("PILOT_CONNECTIONS_VERSION") else {
            return Ok(None);
        };
        let version = version
            .into_string()
            .map_err(|_| anyhow::anyhow!("key version"))?
            .parse::<i32>()?;
        anyhow::ensure!(version > 0);
        let origin = env::var("PILOT_CONNECTIONS_ORIGIN")?;
        let url = reqwest::Url::parse(&origin)?;
        anyhow::ensure!(url.origin().ascii_serialization() == origin);
        if cfg!(debug_assertions) {
            anyhow::ensure!(origin == format!("http://127.0.0.1:{}", env::var("PILOT_PORT")?));
        } else {
            anyhow::ensure!(url.scheme() == "https");
        }
        let mut wrappers = BTreeMap::new();
        let settings = dir.join("settings.key");
        let existing = if settings.try_exists()? {
            Some(Zeroizing::new(fs::read(settings)?))
        } else {
            None
        };
        for file in fs::read_dir(dir)? {
            let file = file?;
            let name = file.file_name();
            let Some(n) = name
                .to_str()
                .and_then(|s| s.strip_prefix("connections-"))
                .and_then(|s| s.strip_suffix(".key"))
            else {
                continue;
            };
            let v = n.parse::<i32>()?;
            anyhow::ensure!(v > 0 && n == v.to_string());
            let bytes = Zeroizing::new(fs::read(file.path())?);
            anyhow::ensure!(existing.as_ref() != Some(&bytes));
            wrappers.insert(v, (Vault::enrollment(p, v, &bytes)?, hash(&*bytes)));
        }
        Ok(Some(Self {
            version,
            origin,
            router: openrouter::Config::load(dir, p)?,
            endpoints: endpoints::load(dir)?,
            wrappers,
        }))
    }
    // Bind each key version once. A missing or substituted mount must not
    // silently split the vault across replicas.
    async fn wrapper(&self, c: &mut PgConnection, v: i32, write: bool) -> Api<&Vault> {
        let (vault, fp) = self.wrappers.get(&v).ok_or(S::SERVICE_UNAVAILABLE)?;
        if write {
            sqlx::query(
                "INSERT INTO pilot_wrappers(version,fingerprint)
            VALUES($1,$2)
            ON CONFLICT DO NOTHING",
            )
            .bind(v)
            .bind(fp)
            .execute(&mut *c)
            .await
            .map_err(offline)?;
        }
        let valid: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM pilot_wrappers WHERE version=$1 AND fingerprint=$2)
            AND (NOT $3 OR NOT EXISTS(SELECT 1 FROM pilot_wrappers WHERE version>$1))",
        )
        .bind(v)
        .bind(fp)
        .bind(write)
        .fetch_one(c)
        .await
        .map_err(offline)?;
        valid.then_some(vault).ok_or(S::SERVICE_UNAVAILABLE)
    }
}

pub async fn revoke_departed(
    c: &mut PgConnection,
    p: &Policy,
    restore: bool,
) -> anyhow::Result<()> {
    if restore {
        let active: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM pilot_connections WHERE state<>'disconnected')
              OR EXISTS(SELECT 1 FROM pilot_oauth)",
        )
        .fetch_one(&mut *c)
        .await?;
        anyhow::ensure!(!active, "disconnect enrolled accounts before downgrade");
    }
    sqlx::query(
        "WITH revoked AS (UPDATE pilot_connections
            SET state='disconnected',secret=NULL,revision=revision+1
            WHERE state<>'disconnected'
            AND (issuer<>$1 OR (scope='personal' AND owner NOT IN ($2,$3)))
            RETURNING id)
        INSERT INTO pilot_audit(actor,event,subject)
            SELECT current_user,'connection.offboard',id FROM revoked",
    )
    .bind(&p.issuer)
    .bind(&p.operator)
    .bind(&p.admin)
    .execute(&mut *c)
    .await?;
    sqlx::query(
        "DELETE FROM pilot_oauth
            WHERE phase<>'exchanging'
            AND generation<>(SELECT generation FROM pilot_control)",
    )
    .execute(c)
    .await?;
    Ok(())
}
pub(super) async fn expire(c: &mut PgConnection) -> Api<()> {
    sqlx::query(
        "DELETE FROM pilot_oauth
            WHERE expires<=clock_timestamp()
            AND phase<>'exchanging'",
    )
    .execute(c)
    .await
    .map_err(offline)?;
    Ok(())
}
fn random() -> Api<String> {
    let mut bytes = [0; 32];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| S::SERVICE_UNAVAILABLE)?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Command {
    List {},
    Create {
        scope: String,
        provider: String,
        key: String,
    },
    Rotate {
        id: String,
        revision: i64,
        key: String,
    },
    Verify {
        id: String,
        revision: i64,
    },
    Disable {
        id: String,
        revision: i64,
    },
    Disconnect {
        id: String,
        revision: i64,
    },
    Refresh {
        id: String,
        revision: i64,
    },
    Catalog {
        id: String,
        revision: i64,
    },
    CheckRoute {
        id: String,
        revision: i64,
        digest: String,
        model: String,
    },
    Endpoints {},
    CheckEndpoint {
        id: String,
        digest: String,
        feature: endpoints::Feature,
    },
    Begin {},
    Finish {},
    Cancel {},
    ConfirmRevocation {},
}

#[derive(Deserialize)]
struct Connection {
    id: String,
    owner: String,
    scope: String,
    provider: String,
    revision: i64,
    key_version: i32,
    state: String,
    secret: Option<Sealed>,
}
impl Connection {
    fn label(&self) -> String {
        json!([
            "key",
            self.scope,
            self.owner,
            self.id,
            self.provider,
            self.revision
        ])
        .to_string()
    }
    fn public(&self) -> Value {
        json!({"id":self.id,"provider":self.provider,"scope":self.scope,"revision":self.revision,
            "key_version":self.key_version,"state":self.state,"dispatch":false})
    }
    async fn replace(
        &mut self,
        c: &mut PgConnection,
        e: &Enrollment,
        key: Zeroizing<String>,
    ) -> Api<()> {
        let valid = match self.provider.as_str() {
            "openai" | "anthropic" | "openrouter" if cfg!(debug_assertions) => {
                key.starts_with("fixture-")
            }
            "openai" => {
                key.starts_with("sk-") && !key.starts_with("sk-ant-") && !key.starts_with("sk-or-")
            }
            "anthropic" => key.starts_with("sk-ant-"),
            "openrouter" => key.starts_with("sk-or-"),
            _ => false,
        };
        if !valid || !(12..=1024).contains(&key.len()) || !key.bytes().all(|b| b.is_ascii_graphic())
        {
            return Err(S::UNPROCESSABLE_ENTITY);
        }
        self.key_version = e.version;
        self.secret = Some(
            e.wrapper(c, e.version, true)
                .await?
                .seal(&self.label(), &key)?,
        );
        self.state = "saved".into();
        Ok(())
    }
}

async fn create(
    c: &mut PgConnection,
    app: &App,
    e: &Enrollment,
    actor: &Claims,
    scope: String,
    provider: String,
    key: Zeroizing<String>,
) -> Api<Value> {
    let owner = match scope.as_str() {
        "personal" => actor.sub.clone(),
        "project" if actor.sub == app.policy.admin => app.policy.project.clone(),
        _ => return Err(S::FORBIDDEN),
    };
    if provider == "openrouter" {
        expire(c).await?;
        let blocked: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pilot_oauth WHERE actor=$1)")
                .bind(&actor.sub)
                .fetch_one(&mut *c)
                .await
                .map_err(offline)?;
        if blocked {
            return Err(S::CONFLICT);
        }
    }
    let mut row = Connection {
        id: random()?,
        owner,
        scope,
        provider,
        revision: 1,
        key_version: e.version,
        state: "saved".into(),
        secret: None,
    };
    row.replace(c, e, key).await?;
    let inserted = sqlx::query(
        "INSERT INTO pilot_connections(
                id,issuer,owner,scope,provider,revision,key_version,state,secret)
            VALUES($1,$2,$3,$4,$5,1,$6,'saved',$7)
            ON CONFLICT DO NOTHING",
    )
    .bind(&row.id)
    .bind(&app.policy.issuer)
    .bind(&row.owner)
    .bind(&row.scope)
    .bind(&row.provider)
    .bind(row.key_version)
    .bind(sqlx::types::Json(&row.secret))
    .execute(&mut *c)
    .await
    .map_err(offline)?;
    if inserted.rows_affected() != 1 {
        return Err(S::CONFLICT);
    }
    audit(c, &actor.sub, "connection.create", &row.id).await?;
    Ok(row.public())
}
async fn handle(State(app): State<Arc<App>>, headers: HeaderMap, body: Bytes) -> Api<Response> {
    let e = app.enrollment.as_ref().ok_or(S::NOT_FOUND)?;
    if ["origin", "authorization", "x-factorium", "sec-fetch-site"]
        .iter()
        .any(|k| headers.get_all(*k).iter().count() > 1)
    {
        return Err(S::FORBIDDEN);
    }
    let (actor, role) = app.auth(&headers)?;
    if role == "reviewer"
        || actor.project.as_ref() != Some(&app.policy.project)
        || headers
            .get("origin")
            .is_some_and(|v| v.as_bytes() != e.origin.as_bytes())
        || headers
            .get("sec-fetch-site")
            .is_some_and(|v| v != "same-origin")
    {
        return Err(S::FORBIDDEN);
    }
    if headers
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        != Some("application/json")
    {
        return Err(S::UNSUPPORTED_MEDIA_TYPE);
    }
    let cmd: Command = serde_json::from_slice(&body).map_err(|_| S::BAD_REQUEST)?;
    let (mut tx, enabled, generation) = app.lock().await?;
    if actor.exp <= now() || now().saturating_sub(actor.auth_time) > 300 {
        return Err(S::UNAUTHORIZED);
    }
    if !enabled
        && !matches!(
            cmd,
            Command::List {}
                | Command::Disable { .. }
                | Command::Disconnect { .. }
                | Command::Cancel {}
                | Command::ConfirmRevocation {}
        )
    {
        return Err(S::CONFLICT);
    }
    if matches!(cmd, Command::Endpoints {} | Command::CheckEndpoint { .. }) {
        if role != "admin" {
            return Err(S::FORBIDDEN);
        }
        return endpoints::handle(&app, e, tx, &actor, cmd, generation).await;
    }
    let result = match cmd {
        Command::List {} => {
            let rows = sqlx::query_scalar::<_, sqlx::types::Json<Connection>>(
                "SELECT to_jsonb(c)-'secret' FROM pilot_connections c
            WHERE issuer=$1 AND
                 ((scope='personal' AND owner=$2) OR (scope='project' AND $3))
            AND state<>'disconnected' ORDER BY id",
            )
            .bind(&app.policy.issuer)
            .bind(&actor.sub)
            .bind(role == "admin")
            .fetch_all(&mut *tx)
            .await
            .map_err(offline)?;
            let blocked: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM pilot_oauth WHERE actor=$1 AND phase='exchanging')",
            )
            .bind(&actor.sub)
            .fetch_one(&mut *tx)
            .await
            .map_err(offline)?;
            let setup:Option<String>=sqlx::query_scalar("SELECT phase FROM pilot_oauth WHERE actor=$1 AND expires>clock_timestamp() AND generation=$2 AND session_hash=$3")
                .bind(&actor.sub).bind(generation).bind(hash(headers.get("authorization").ok_or(S::UNAUTHORIZED)?.as_bytes()))
                .fetch_optional(&mut *tx).await.map_err(offline)?;
            json!({"setup":setup,"connections":rows.iter().map(|r|r.public()).collect::<Vec<_>>(),"revoke_upstream":blocked})
        }
        Command::Create {
            scope,
            provider,
            key,
        } => {
            create(
                &mut tx,
                &app,
                e,
                &actor,
                scope,
                provider,
                Zeroizing::new(key),
            )
            .await?
        }
        Command::Rotate {
            ref id, revision, ..
        }
        | Command::Disable { ref id, revision }
        | Command::Disconnect { ref id, revision }
        | Command::Refresh { ref id, revision }
        | Command::Catalog { ref id, revision }
        | Command::CheckRoute {
            ref id, revision, ..
        }
        | Command::Verify { ref id, revision } => {
            let sqlx::types::Json(mut row) =
                sqlx::query_scalar::<_, sqlx::types::Json<Connection>>(
                    "SELECT to_jsonb(c) FROM pilot_connections c
            WHERE id=$1
            AND issuer=$2 AND
               ((scope='personal' AND owner=$3) OR (scope='project' AND $4))
            AND state<>'disconnected' FOR UPDATE",
                )
                .bind(id)
                .bind(&app.policy.issuer)
                .bind(&actor.sub)
                .bind(role == "admin")
                .fetch_optional(&mut *tx)
                .await
                .map_err(offline)?
                .ok_or(S::NOT_FOUND)?;
            if row.revision != revision {
                return Err(S::CONFLICT);
            }
            if matches!(
                cmd,
                Command::Refresh { .. } | Command::Catalog { .. } | Command::CheckRoute { .. }
            ) {
                return openrouter::handle(&app, e, tx, &actor, row, cmd, generation).await;
            }
            let mut value = row.public();
            let event = if matches!(cmd, Command::Verify { .. }) {
                let blob = row.secret.as_ref().ok_or(S::CONFLICT)?;
                let _key = e
                    .wrapper(&mut tx, row.key_version, false)
                    .await?
                    .open(&row.label(), blob)?;
                value["verification"] = json!("local");
                "connection.verify"
            } else {
                row.revision += 1;
                let event = match cmd {
                    Command::Rotate { key, .. } => {
                        row.replace(&mut tx, e, Zeroizing::new(key)).await?;
                        "connection.rotate"
                    }
                    Command::Disable { .. } if row.state == "saved" => {
                        row.state = "disabled".into();
                        row.secret = None;
                        "connection.disable"
                    }
                    Command::Disconnect { .. } => {
                        row.state = "disconnected".into();
                        row.secret = None;
                        "connection.disconnect"
                    }
                    _ => return Err(S::CONFLICT),
                };
                sqlx::query(
                    "UPDATE pilot_connections
            SET revision=$2,key_version=$3,state=$4,secret=$5
            WHERE id=$1",
                )
                .bind(&row.id)
                .bind(row.revision)
                .bind(row.key_version)
                .bind(&row.state)
                .bind(row.secret.as_ref().map(sqlx::types::Json))
                .execute(&mut *tx)
                .await
                .map_err(offline)?;
                value = row.public();
                event
            };
            audit(
                &mut tx,
                &actor.sub,
                event,
                &format!("{id}:{}", row.revision),
            )
            .await?;
            value
        }
        other => return oauth::command(&app, e, tx, generation, &actor, &headers, other).await,
    };
    tx.commit().await.map_err(offline)?;
    Ok(Json(result).into_response())
}

// Only metered, explicitly requested loopback probes in a comparison project.
// The provider-specific quota and this project reservation commit together.
async fn hold_probe(
    conn: &mut PgConnection,
    app: &App,
    actor: &Claims,
    reference: Value,
    maximum: i64,
) -> Api<String> {
    let settings = Settings::load(conn).await?;
    let spent = settings::spend(conn).await?;
    if !settings.allows(&app.policy, &spent, "connection_check", maximum)
        || maximum > crate::comparison::allowance(conn, app).await?.left
        || actor.exp <= now()
        || actor.auth_time + 300 <= now()
    {
        return Err(S::CONFLICT);
    }
    let subject =
        json!({"agent":"connection_check","policy":app.pin,"route":reference,"maximum":maximum});
    let id = hash(subject.to_string());
    sqlx::query("INSERT INTO pilot_jobs(kind,digest,subject,requested_by,maximum) VALUES('probe',$1,$2,$3,$4)")
      .bind(&id).bind(subject).bind(&actor.sub).bind(maximum).execute(&mut *conn).await.map_err(offline)?;
    reserve(conn, &id, None).await?;
    audit(conn, &actor.sub, "probe.held", &id).await?;
    Ok(id)
}

async fn settle_probe(
    conn: &mut PgConnection,
    attempt: Option<String>,
    report: &mut Value,
) -> Api<()> {
    let Some(id) = attempt else { return Ok(()) };
    let charge = report["account_micros"]
        .as_i64()
        .filter(|_| report["status"] == "verified");
    let updated=sqlx::query("UPDATE pilot_jobs SET state=CASE WHEN $2::bigint BETWEEN 0 AND maximum THEN 'complete' ELSE 'uncertain' END,
       charged=CASE WHEN $2 BETWEEN 0 AND maximum THEN $2 END,
       result=CASE WHEN $2 BETWEEN 0 AND maximum THEN $3 END
       WHERE digest=$1 AND state='sending' AND kind='probe'")
       .bind(&id).bind(charge).bind(&*report).execute(&mut *conn).await.map_err(offline)?;
    if updated.rows_affected() != 1 {
        return Err(S::CONFLICT);
    }
    report["attempt"] = json!(id);
    Ok(())
}
