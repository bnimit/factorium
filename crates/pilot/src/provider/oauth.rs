//! Server-held PKCE material. Only the isolated loopback exchange is enabled.
use super::*;
use axum::{http::Uri, response::Redirect};
#[cfg(debug_assertions)]
use ring::digest::{SHA256, digest};

const CALLBACK: &str = "/v1/connections/callback";
const COOKIE: &str = "factorium_enrollment";

fn ticket(headers: &HeaderMap) -> Api<String> {
    let mut cookies = headers
        .get_all("cookie")
        .iter()
        .filter_map(|h| h.to_str().ok())
        .flat_map(|s| s.split(';'))
        .filter_map(|s| s.trim().split_once('='))
        .filter(|(k, _)| *k == COOKIE);
    let (_, value) = cookies.next().ok_or(S::FORBIDDEN)?;
    if cookies.next().is_some() || value.len() != 43 {
        return Err(S::FORBIDDEN);
    }
    Ok(hash(value))
}

#[derive(Deserialize)]
struct Pending {
    actor: String,
    session_hash: String,
    phase: String,
    generation: i64,
    key_version: i32,
    payload: Option<Sealed>,
}
impl Pending {
    fn label(&self, id: &str) -> String {
        json!([
            "oauth",
            id,
            self.actor,
            self.session_hash,
            self.generation,
            self.phase
        ])
        .to_string()
    }
    async fn load(c: &mut PgConnection, id: &str, generation: i64) -> Api<Self> {
        let sqlx::types::Json(row): sqlx::types::Json<Self> = sqlx::query_scalar(
            "SELECT to_jsonb(t) FROM pilot_oauth t
               WHERE ticket=$1 AND generation=$2
               AND expires>clock_timestamp() AND phase<>'exchanging' FOR UPDATE",
        )
        .bind(id)
        .bind(generation)
        .fetch_optional(c)
        .await
        .map_err(offline)?
        .ok_or(S::CONFLICT)?;
        Ok(row)
    }
    fn read(&self, vault: &Vault, id: &str) -> Api<Zeroizing<String>> {
        vault.open(&self.label(id), self.payload.as_ref().ok_or(S::CONFLICT)?)
    }
}

pub(super) async fn callback(
    State(app): State<Arc<App>>,
    headers: HeaderMap,
    uri: Uri,
) -> Api<Redirect> {
    // Even a denied browser navigation must leave the code-bearing URL.
    let navigating = headers
        .get("sec-fetch-mode")
        .is_some_and(|v| v == "navigate");
    let result = record_callback(&app, &headers, &uri).await;
    if navigating {
        return Ok(Redirect::to("/settings"));
    }
    result
}

async fn record_callback(app: &App, headers: &HeaderMap, uri: &Uri) -> Api<Redirect> {
    let e = app
        .enrollment
        .as_ref()
        .filter(|_| cfg!(debug_assertions))
        .ok_or(S::NOT_FOUND)?;
    let authority = e.origin.split_once("://").ok_or(S::FORBIDDEN)?.1;
    if uri.path() != CALLBACK || headers.get("host").is_none_or(|h| h != authority) {
        return Err(S::FORBIDDEN);
    }
    let id = ticket(headers)?;
    let code = uri
        .query()
        .and_then(|q| q.strip_prefix("code="))
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 1024
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b))
        })
        .ok_or(S::BAD_REQUEST)?;
    let (mut tx, enabled, generation) = app.lock().await?;
    let mut row = Pending::load(&mut tx, &id, generation).await?;
    if !enabled || row.phase != "pending" {
        return Err(S::CONFLICT);
    }
    let vault = e.wrapper(&mut tx, row.key_version, false).await?;
    let verifier = row.read(vault, &id)?;
    row.phase = "returned".into();
    let pair = Zeroizing::new(format!("{}:{code}", verifier.as_str()));
    let payload = vault.seal(&row.label(&id), &pair)?;
    sqlx::query("UPDATE pilot_oauth SET phase='returned',payload=$2 WHERE ticket=$1")
        .bind(&id)
        .bind(sqlx::types::Json(payload))
        .execute(&mut *tx)
        .await
        .map_err(offline)?;
    tx.commit().await.map_err(offline)?;
    Ok(Redirect::to("/settings"))
}

#[cfg(debug_assertions)]
async fn begin(
    app: &App,
    e: &Enrollment,
    mut tx: Tx<'_>,
    generation: i64,
    actor: &Claims,
    session: String,
) -> Api<Response> {
    expire(&mut tx).await?;
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM pilot_connections
            WHERE owner=$1
            AND scope='personal'
            AND provider='openrouter'
            AND state<>'disconnected')",
    )
    .bind(&actor.sub)
    .fetch_one(&mut *tx)
    .await
    .map_err(offline)?;
    if exists {
        return Err(S::CONFLICT);
    }
    let nonce = random()?;
    let id = hash(&nonce);
    let verifier = Zeroizing::new(random()?);
    let challenge = URL_SAFE_NO_PAD.encode(digest(&SHA256, verifier.as_bytes()));
    let row = Pending {
        actor: actor.sub.clone(),
        session_hash: session,
        phase: "pending".into(),
        generation,
        key_version: e.version,
        payload: None,
    };
    let sealed = e
        .wrapper(&mut tx, e.version, true)
        .await?
        .seal(&row.label(&id), &verifier)?;
    let inserted = sqlx::query(
        "INSERT INTO pilot_oauth(
                actor,ticket,session_hash,generation,expires,key_version,phase,payload)
            VALUES($1,$2,$3,$4,LEAST(clock_timestamp()+interval '5 minutes',to_timestamp($5)),
                   $6,'pending',$7)
            ON CONFLICT DO NOTHING",
    )
    .bind(&actor.sub)
    .bind(&id)
    .bind(&row.session_hash)
    .bind(generation)
    .bind(actor.exp.min(actor.auth_time + 300) as f64)
    .bind(e.version)
    .bind(sqlx::types::Json(sealed))
    .execute(&mut *tx)
    .await
    .map_err(offline)?;
    if inserted.rows_affected() != 1 {
        return Err(S::CONFLICT);
    }
    audit(&mut tx, &actor.sub, "connection.begin", &id).await?;
    tx.commit().await.map_err(offline)?;
    let mut url =
        reqwest::Url::parse(&format!("{}/auth", app.runtime.fixture_origin())).map_err(offline)?;
    url.query_pairs_mut()
        .append_pair("callback_url", &format!("{}{CALLBACK}", e.origin))
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256");
    let cookie =
        format!("{COOKIE}={nonce}; HttpOnly; SameSite=Lax; Path=/v1/connections; Max-Age=300");
    Ok((
        [("set-cookie", cookie)],
        Json(json!({"authorization_url":url.as_str()})),
    )
        .into_response())
}

#[cfg(debug_assertions)]
async fn exchange(app: &App, code: &str, verifier: &str) -> Api<Zeroizing<String>> {
    let request = factorium_pilot::provider::client()
        .map_err(offline)?
        .post(format!("{}/api/v1/auth/keys", app.runtime.fixture_origin()))
        .json(&json!({"code":code,"code_verifier":verifier,"code_challenge_method":"S256"}));
    let mut response = factorium_pilot::provider::bounded(request, 4096)
        .await
        .map_err(offline)?;
    match response["key"].take() {
        Value::String(key) => Ok(Zeroizing::new(key)),
        _ => Err(S::BAD_GATEWAY),
    }
}
#[cfg(not(debug_assertions))]
async fn exchange(_app: &App, _code: &str, _verifier: &str) -> Api<Zeroizing<String>> {
    Err(S::NOT_FOUND)
}

pub(super) async fn command(
    app: &App,
    e: &Enrollment,
    mut tx: Tx<'_>,
    generation: i64,
    actor: &Claims,
    headers: &HeaderMap,
    cmd: Command,
) -> Api<Response> {
    if !cfg!(debug_assertions) {
        return Err(S::NOT_FOUND);
    }
    let session = hash(
        headers
            .get("authorization")
            .ok_or(S::UNAUTHORIZED)?
            .as_bytes(),
    );
    if matches!(cmd, Command::Begin {}) {
        #[cfg(debug_assertions)]
        return begin(app, e, tx, generation, actor, session).await;
        #[cfg(not(debug_assertions))]
        return Err(S::NOT_FOUND);
    }
    if matches!(cmd, Command::ConfirmRevocation {}) {
        let id: String = sqlx::query_scalar(
            "DELETE FROM pilot_oauth
            WHERE actor=$1
            AND phase='exchanging'
            AND expires<clock_timestamp()
            RETURNING ticket",
        )
        .bind(&actor.sub)
        .fetch_optional(&mut *tx)
        .await
        .map_err(offline)?
        .ok_or(S::CONFLICT)?;
        audit(&mut tx, &actor.sub, "connection.revocation_confirmed", &id).await?;
        tx.commit().await.map_err(offline)?;
        return Ok(Json(json!({"confirmed":true})).into_response());
    }
    let id = ticket(headers)?;
    let row = Pending::load(&mut tx, &id, generation).await?;
    if row.actor != actor.sub || row.session_hash != session {
        return Err(S::FORBIDDEN);
    }
    if matches!(cmd, Command::Cancel {}) {
        sqlx::query("DELETE FROM pilot_oauth WHERE ticket=$1")
            .bind(&id)
            .execute(&mut *tx)
            .await
            .map_err(offline)?;
        audit(&mut tx, &actor.sub, "connection.cancel", &id).await?;
        tx.commit().await.map_err(offline)?;
        return Ok(Json(json!({"cancelled":true})).into_response());
    }
    if row.phase != "returned" || row.key_version != e.version {
        return Err(S::CONFLICT);
    }
    let pair = row.read(e.wrapper(&mut tx, e.version, true).await?, &id)?;
    let (verifier, code) = pair.split_once(':').ok_or(S::CONFLICT)?;
    // Commit a durable, non-retryable fence before any exchange. An interrupted
    // attempt stays blocked until the owner confirms upstream revocation.
    sqlx::query("UPDATE pilot_oauth SET payload=NULL,phase='exchanging' WHERE ticket=$1")
        .bind(&id)
        .execute(&mut *tx)
        .await
        .map_err(offline)?;
    audit(&mut tx, &actor.sub, "connection.exchange", &id).await?;
    tx.commit().await.map_err(offline)?;
    let save = async {
        let key = exchange(app, code, verifier).await?;
        let (mut tx, enabled, current) = app.lock().await?;
        if !enabled
            || generation != current
            || actor.exp <= now()
            || now().saturating_sub(actor.auth_time) > 300
        {
            return Err(S::CONFLICT);
        }
        let accepted = sqlx::query(
            "DELETE FROM pilot_oauth WHERE ticket=$1
            AND phase='exchanging' AND expires>clock_timestamp()",
        )
        .bind(&id)
        .execute(&mut *tx)
        .await
        .map_err(offline)?;
        if accepted.rows_affected() != 1 {
            return Err(S::CONFLICT);
        }
        let saved = create(
            &mut tx,
            app,
            e,
            actor,
            "personal".into(),
            "openrouter".into(),
            key,
        )
        .await?;
        tx.commit().await.map_err(offline)?;
        Ok::<_, S>(saved)
    }
    .await;
    Ok(match save {
        Ok(saved) => Json(saved).into_response(),
        Err(_) => (S::BAD_GATEWAY, Json(json!({"revoke_upstream":true}))).into_response(),
    })
}
