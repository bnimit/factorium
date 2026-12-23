//! Password accounts for the loopback fixture realm only.
use super::*;
use axum::response::Response;
use intake::{PROJECT, TENANT};
use ring::{
    pbkdf2,
    rand::{SecureRandom, SystemRandom},
};
use std::{
    io::Write,
    num::NonZeroU32,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
};

const ROUNDS: NonZeroU32 = NonZeroU32::new(600_000).unwrap();

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Credentials {
    email: String,
    password: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Address {
    email: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reset {
    token: String,
    password: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Password {
    current: String,
    password: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Member {
    actor: String,
    role: String,
    enabled: bool,
    version: i64,
}

fn email(value: &str) -> Api<String> {
    let value = value.trim().to_ascii_lowercase();
    let (user, host) = value.split_once('@').ok_or(Error::Invalid)?;
    if user.is_empty()
        || value.len() > 254
        || !user
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_+".contains(&b))
        || !host.contains('.')
        || host
            .split('.')
            .any(|s| s.is_empty() || !s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
    {
        return Err(Error::Invalid);
    }
    Ok(value)
}

async fn throttle(db: &PgPool, group: &str, id: &str) -> Api<()> {
    sqlx::query("DELETE FROM auth_limits WHERE until_at<now()")
        .execute(db)
        .await?;
    let hits:i32=sqlx::query_scalar("INSERT INTO auth_limits VALUES (sha256(convert_to($1,'UTF8')),1,now()+interval '5 minutes')
 ON CONFLICT(bucket) DO UPDATE SET hits=CASE WHEN auth_limits.until_at<=now() THEN 1 ELSE auth_limits.hits+1 END,
 until_at=CASE WHEN auth_limits.until_at<=now() THEN excluded.until_at ELSE auth_limits.until_at END RETURNING hits")
 .bind(format!("{group}:{id}")).fetch_one(db).await?;
    if hits > 10 {
        return Err(Error::Throttled);
    }
    Ok(())
}

async fn derive(password: String) -> Api<(Vec<u8>, Vec<u8>)> {
    if password.chars().count() > 256
        || password.chars().count() < 15
        || password.trim().is_empty()
        || password.len() > 1024
    {
        return Err(Error::Invalid);
    }
    let mut salt = vec![0; 16];
    SystemRandom::new()
        .fill(&mut salt)
        .map_err(|_| Error::Internal)?;
    tokio::task::spawn_blocking(move || {
        let mut out = vec![0; 32];
        pbkdf2::derive(
            pbkdf2::PBKDF2_HMAC_SHA256,
            ROUNDS,
            &salt,
            password.as_bytes(),
            &mut out,
        );
        (salt, out)
    })
    .await
    .map_err(|_| Error::Internal)
}

async fn verify(password: String, salt: Vec<u8>, expected: Vec<u8>) -> Api<()> {
    let ok = tokio::task::spawn_blocking(move || {
        pbkdf2::verify(
            pbkdf2::PBKDF2_HMAC_SHA256,
            ROUNDS,
            &salt,
            password.as_bytes(),
            &expected,
        )
        .is_ok()
    })
    .await
    .map_err(|_| Error::Internal)?;
    if !ok {
        return Err(Error::Unauthorized);
    }
    Ok(())
}

async fn audit(tx: &mut Tx, actor: &str, event: &str) -> Api<()> {
    sqlx::query("INSERT INTO audit(tenant,project,actor,action,detail) VALUES($1,$2,$3,$4,'{}')")
        .bind(TENANT)
        .bind(PROJECT)
        .bind(actor)
        .bind(event)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

async fn session(mut tx: Tx, actor: &str, event: &str) -> Api<Response> {
    let nonce: String = sqlx::query_scalar("SELECT gen_random_uuid()::text")
        .fetch_one(&mut *tx)
        .await?;
    audit(&mut tx, actor, event).await?;
    auth::issue(tx, actor, &nonce).await
}

pub async fn signup(
    State(app): State<App>,
    h: HeaderMap,
    Json(b): Json<Credentials>,
) -> Api<Response> {
    csrf(&h)?;
    let addr = email(&b.email)?;
    throttle(&app.db, "signup", &addr).await?;
    let (salt, verifier) = derive(b.password).await?;
    let mut tx = runs::scoped(&app.db).await?;
    let actor: String = sqlx::query_scalar(
        "INSERT INTO identities VALUES ('user-'||gen_random_uuid()::text,$1) RETURNING actor",
    )
    .bind(TENANT)
    .fetch_one(&mut *tx)
    .await?;
    let n=sqlx::query("INSERT INTO accounts(tenant,project,actor,email,salt,verifier) VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT DO NOTHING")
 .bind(TENANT).bind(PROJECT).bind(&actor).bind(addr).bind(salt).bind(verifier).execute(&mut *tx).await?;
    if n.rows_affected() != 1 {
        return Err(Error::Conflict);
    }
    sqlx::query("INSERT INTO memberships VALUES($1,$2,$3,'viewer')")
        .bind(TENANT)
        .bind(PROJECT)
        .bind(&actor)
        .execute(&mut *tx)
        .await?;
    session(tx, &actor, "account.created").await
}

pub async fn login(
    State(app): State<App>,
    h: HeaderMap,
    Json(b): Json<Credentials>,
) -> Api<Response> {
    csrf(&h)?;
    let addr = email(&b.email)?;
    throttle(&app.db, "login", &addr).await?;
    let mut tx = runs::scoped(&app.db).await?;
    let row: Option<(String, Vec<u8>, Vec<u8>)> = sqlx::query_as(
        "SELECT actor,salt,verifier FROM accounts WHERE email=$1 AND enabled FOR SHARE",
    )
    .bind(addr)
    .fetch_optional(&mut *tx)
    .await?;
    let (actor, salt, hash) = row.unwrap_or_else(|| (String::new(), vec![0; 16], vec![0; 32]));
    if verify(b.password, salt, hash).await.is_err() || actor.is_empty() {
        audit(&mut tx, "anonymous", "account.login_denied").await?;
        tx.commit().await?;
        return Err(Error::Unauthorized);
    }
    session(tx, &actor, "account.login").await
}

pub async fn logout(State(app): State<App>, h: HeaderMap) -> Api<impl IntoResponse> {
    csrf(&h)?;
    if let Ok(token) = auth::cookie(&h) {
        let mut tx = runs::scoped(&app.db).await?;
        let actor:Option<String>=sqlx::query_scalar("UPDATE sessions SET expires=now() WHERE token_hash=sha256(convert_to($1,'UTF8')) AND expires>now() RETURNING actor")
 .bind(token).fetch_optional(&mut *tx).await?;
        if let Some(actor) = actor {
            audit(&mut tx, &actor, "account.logout").await?;
        }
        tx.commit().await?;
    }
    Ok((
        [(
            "set-cookie",
            "factorium=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0",
        )],
        Json(json!({"ok":true})),
    ))
}

pub async fn me(State(app): State<App>, h: HeaderMap) -> Api<impl IntoResponse> {
    let mut a = access(&app, &h, PROJECT, &[]).await?;
    let addr: Option<String> =
        sqlx::query_scalar("SELECT email FROM accounts WHERE actor=$1 AND enabled")
            .bind(&a.actor)
            .fetch_optional(&mut *a.tx)
            .await?;
    let runs:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('id',id,'profile',plan->>'profile','phase',snapshot->>'phase') FROM runs WHERE plan IS NOT NULL AND ($1 OR id NOT LIKE 'factory-%') ORDER BY changed DESC,id LIMIT 10").bind(a.role!="viewer").fetch_all(&mut *a.tx).await?;
    Ok((
        [("cache-control", "no-store")],
        Json(json!({"actor":a.actor,"email":addr,"role":a.role,"runs":runs})),
    ))
}

fn deliver(addr: &str, token: &str) -> anyhow::Result<()> {
    let dir = std::path::PathBuf::from(env::var("FACTORIUM_SOCKET")?).join("mail");
    if !dir.exists() {
        std::fs::DirBuilder::new().mode(0o700).create(&dir)?;
    }
    let meta = dir.symlink_metadata()?;
    anyhow::ensure!(
        meta.is_dir() && meta.permissions().mode() & 0o077 == 0,
        "mail directory must be private"
    );
    let mut f = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(dir.join(format!("{}.txt", factorium_domain::catalog::hash(token))))?;
    let port: u16 = env::var("FACTORIUM_PORT")?.parse()?;
    writeln!(
        f,
        "Local recovery for {addr}\nhttp://127.0.0.1:{port}/?account=reset#{token}"
    )?;
    Ok(())
}

pub async fn forgot(
    State(app): State<App>,
    h: HeaderMap,
    Json(b): Json<Address>,
) -> Api<Json<Value>> {
    csrf(&h)?;
    let addr = email(&b.email)?;
    throttle(&app.db, "forgot", &addr).await?;
    let mut tx = runs::scoped(&app.db).await?;
    let token: String =
        sqlx::query_scalar("SELECT gen_random_uuid()::text||gen_random_uuid()::text")
            .fetch_one(&mut *tx)
            .await?;
    let actor:Option<String>=sqlx::query_scalar("UPDATE accounts SET reset_hash=sha256(convert_to($1,'UTF8')),reset_expires=clock_timestamp()+interval '15 minutes' WHERE email=$2 AND enabled RETURNING actor")
 .bind(&token).bind(&addr).fetch_optional(&mut *tx).await?;
    if let Some(actor) = actor {
        deliver(&addr, &token).map_err(|_| Error::Internal)?;
        audit(&mut tx, &actor, "account.recovery_requested").await?;
    }
    tx.commit().await?;
    Ok(Json(json!({"accepted":true})))
}

async fn invalidate(tx: &mut Tx, actor: &str) -> Api<()> {
    sqlx::query("UPDATE sessions SET expires=now() WHERE actor=$1 AND expires>now()")
        .bind(actor)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

async fn replace(mut tx: Tx, actor: &str, password: String, event: &str) -> Api<Json<Value>> {
    let (salt, hash) = derive(password).await?;
    sqlx::query(
        "UPDATE accounts SET salt=$1,verifier=$2,reset_hash=NULL,reset_expires=NULL WHERE actor=$3",
    )
    .bind(salt)
    .bind(hash)
    .bind(actor)
    .execute(&mut *tx)
    .await?;
    invalidate(&mut tx, actor).await?;
    audit(&mut tx, actor, event).await?;
    tx.commit().await?;
    Ok(Json(json!({"changed":true})))
}

pub async fn reset(State(app): State<App>, h: HeaderMap, Json(b): Json<Reset>) -> Api<Json<Value>> {
    csrf(&h)?;
    let mut tx = runs::scoped(&app.db).await?;
    let actor:String=sqlx::query_scalar("SELECT actor FROM accounts WHERE enabled AND reset_hash=sha256(convert_to($1,'UTF8')) AND reset_expires>clock_timestamp() FOR UPDATE")
 .bind(b.token).fetch_optional(&mut *tx).await?.ok_or(Error::Unauthorized)?;
    replace(tx, &actor, b.password, "account.reset").await
}

pub async fn password(
    State(app): State<App>,
    h: HeaderMap,
    Json(b): Json<Password>,
) -> Api<Json<Value>> {
    csrf(&h)?;
    // Release the pool connection before the independent rate-limit write.
    let actor = access(&app, &h, PROJECT, &[]).await?.actor;
    throttle(&app.db, "change", &actor).await?;
    let mut a = access(&app, &h, PROJECT, &[]).await?;
    let (salt, hash): (Vec<u8>, Vec<u8>) =
        sqlx::query_as("SELECT salt,verifier FROM accounts WHERE actor=$1 AND enabled FOR UPDATE")
            .bind(&a.actor)
            .fetch_optional(&mut *a.tx)
            .await?
            .ok_or(Error::Forbidden)?;
    verify(b.current, salt, hash).await?;
    replace(a.tx, &a.actor, b.password, "account.password_changed").await
}

pub async fn members(State(app): State<App>, h: HeaderMap) -> Api<impl IntoResponse> {
    let mut a = access(&app, &h, PROJECT, &["admin"]).await?;
    let members:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('actor',actor,'email',email,'enabled',enabled,'version',version,'role',role) FROM accounts JOIN memberships USING(tenant,project,actor) ORDER BY email")
 .fetch_all(&mut *a.tx).await?;
    Ok(([("cache-control", "no-store")], Json(members)))
}

pub async fn manage(
    State(app): State<App>,
    h: HeaderMap,
    Json(b): Json<Member>,
) -> Api<Json<Value>> {
    csrf(&h)?;
    let mut a = access(&app, &h, PROJECT, &["admin"]).await?;
    if !matches!(b.role.as_str(), "viewer" | "editor" | "operator") {
        return Err(Error::Invalid);
    }
    let version:i64=sqlx::query_scalar("UPDATE accounts SET enabled=$1,version=version+1,reset_hash=NULL,reset_expires=NULL WHERE actor=$2 AND version=$3 RETURNING version")
 .bind(b.enabled).bind(&b.actor).bind(b.version).fetch_optional(&mut *a.tx).await?.ok_or(Error::Conflict)?;
    let old: String = sqlx::query_scalar("SELECT role FROM memberships WHERE actor=$1 FOR UPDATE")
        .bind(&b.actor)
        .fetch_one(&mut *a.tx)
        .await?;
    sqlx::query("UPDATE memberships SET role=$1 WHERE actor=$2")
        .bind(&b.role)
        .bind(&b.actor)
        .execute(&mut *a.tx)
        .await?;
    invalidate(&mut a.tx, &b.actor).await?;
    a.audit(
        "account.membership",
        json!({"subject":b.actor,"from":old,"role":b.role,"enabled":b.enabled,"version":version}),
    )
    .await?;
    a.tx.commit().await?;
    Ok(Json(json!({"version":version})))
}
