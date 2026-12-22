use super::*;
use axum::{
    extract::Query,
    response::{Redirect, Response},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use ring::rand::{SecureRandom, SystemRandom};
use sha2::{Digest, Sha256};

fn random() -> Api<String> {
    let mut raw = [0u8; 32];
    SystemRandom::new()
        .fill(&mut raw)
        .map_err(|_| Error::Internal)?;
    Ok(URL_SAFE_NO_PAD.encode(raw))
}

pub(super) async fn status(State(app): State<App>, h: HeaderMap) -> Api<impl IntoResponse> {
    let mut login: Option<String> = None;
    if let Some(g) = &app.github
        && auth::cookie(&h).is_ok()
        && let Ok(mut a) = access(&app, &h, PROJECT, &[]).await
    {
        login =
            sqlx::query_scalar("SELECT login FROM github_identities WHERE actor=$1 AND realm=$2")
                .bind(a.actor)
                .bind(&g.realm)
                .fetch_optional(&mut *a.tx)
                .await?;
    }
    Ok((
        [("cache-control", "no-store")],
        Json(
            json!({"repositories":app.github.as_ref().is_some_and(|g|g.installation.is_some()),"sso":app.github.is_some(),"linked":login.is_some(),"login":login}),
        ),
    ))
}

#[derive(Deserialize)]
pub(super) struct Start {
    link: bool,
}

pub(super) async fn start(
    State(app): State<App>,
    h: HeaderMap,
    Json(b): Json<Start>,
) -> Api<impl IntoResponse> {
    csrf(&h)?;
    let g = app.github.as_ref().ok_or(Error::Forbidden)?;
    let session = if b.link {
        let a = access(&app, &h, PROJECT, &[]).await?;
        if !a.actor.starts_with("user-") {
            return Err(Error::Forbidden);
        }
        Some(Sha256::digest(auth::cookie(&h)?).to_vec())
    } else {
        None
    };
    let (state, browser, verifier) = (random()?, random()?, random()?);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(&verifier));
    let mut url = reqwest::Url::parse(&format!("{}/login/oauth/authorize", g.web))
        .map_err(|_| Error::Internal)?;
    url.query_pairs_mut().extend_pairs([
        ("client_id", &*g.client_id),
        ("state", &state),
        ("redirect_uri", &g.callback),
        ("code_challenge", &challenge),
        ("code_challenge_method", "S256"),
    ]);
    sqlx::query("DELETE FROM github_flows WHERE expires<=now()")
        .execute(&app.db)
        .await?;
    sqlx::query("INSERT INTO github_flows VALUES($1,$2,$3,$4,$5,now()+interval '5 minutes')")
        .bind(Sha256::digest(state).to_vec())
        .bind(Sha256::digest(&browser).to_vec())
        .bind(verifier)
        .bind(&g.realm)
        .bind(session)
        .execute(&app.db)
        .await?;
    Ok((
        [
            (
                "set-cookie",
                format!(
                    "gh_flow={browser}; HttpOnly; SameSite=Lax; Path=/v1/github/callback; Max-Age=300"
                ),
            ),
            ("cache-control", "no-store".to_string()),
        ],
        Json(json!({"url":url.as_str()})),
    ))
}

#[derive(Deserialize)]
pub(super) struct Callback {
    state: String,
    code: Option<String>,
}

pub(super) async fn callback(
    State(app): State<App>,
    h: HeaderMap,
    Query(q): Query<Callback>,
) -> Api<Response> {
    let g = app.github.as_ref().ok_or(Error::Forbidden)?;
    let cookie = h
        .get("cookie")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(';').find_map(|v| v.trim().strip_prefix("gh_flow=")))
        .ok_or(Error::Forbidden)?;
    // Burn the browser-bound state before any network call. A retry needs a new flow.
    let (verifier,session):(String,Option<Vec<u8>>)=sqlx::query_as("DELETE FROM github_flows WHERE state_hash=$1 AND browser_hash=$2 AND realm=$3 AND expires>clock_timestamp() RETURNING verifier,session_hash")
 .bind(Sha256::digest(q.state).to_vec()).bind(Sha256::digest(cookie).to_vec()).bind(&g.realm).fetch_optional(&app.db).await?.ok_or(Error::Forbidden)?;
    let result = complete(&app, g, q.code, verifier, session).await;
    let mut r =
        result.unwrap_or_else(|_| Redirect::to("/?account=login&github=failed").into_response());
    r.headers_mut().append(
        "set-cookie",
        "gh_flow=; HttpOnly; SameSite=Lax; Path=/v1/github/callback; Max-Age=0"
            .parse()
            .unwrap(),
    );
    r.headers_mut()
        .insert("cache-control", "no-store".parse().unwrap());
    r.headers_mut()
        .insert("referrer-policy", "no-referrer".parse().unwrap());
    Ok(r)
}

async fn complete(
    app: &App,
    g: &Connector,
    code: Option<String>,
    verifier: String,
    session: Option<Vec<u8>>,
) -> Api<Response> {
    let code = code.ok_or(Error::Unauthorized)?;
    let token = response(
        g.http
            .post(format!("{}/login/oauth/access_token", g.web))
            .header("Accept", "application/json")
            .form(&[
                ("code", &code),
                ("client_id", &g.client_id),
                ("client_secret", &g.secret),
                ("redirect_uri", &g.callback),
                ("code_verifier", &verifier),
            ]),
    )
    .await?;
    let user = response(g.request(
        "/user",
        token["access_token"].as_str().ok_or(Error::Unauthorized)?,
    ))
    .await?;
    let id = user["id"]
        .as_i64()
        .filter(|n| *n > 0)
        .ok_or(Error::Unauthorized)?;
    let login = user["login"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 100)
        .ok_or(Error::Unauthorized)?;
    let mut tx = runs::scoped(&app.db).await?;
    let (actor, event) = if let Some(hash) = session {
        let actor:String=sqlx::query_scalar("SELECT actor FROM accounts JOIN sessions USING(actor) JOIN memberships USING(tenant,project,actor) WHERE enabled AND token_hash=$1 AND expires>clock_timestamp() FOR SHARE")
 .bind(hash).fetch_optional(&mut *tx).await?.ok_or(Error::Unauthorized)?;
        let n = sqlx::query(
            "INSERT INTO github_identities VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT DO NOTHING",
        )
        .bind(TENANT)
        .bind(PROJECT)
        .bind(&g.realm)
        .bind(id)
        .bind(&actor)
        .bind(login)
        .execute(&mut *tx)
        .await?;
        if n.rows_affected() != 1 {
            return Err(Error::Conflict);
        }
        (actor, "github.link")
    } else {
        let actor:String=sqlx::query_scalar("SELECT actor FROM github_identities JOIN accounts USING(tenant,project,actor) JOIN memberships USING(tenant,project,actor) WHERE realm=$1 AND github_id=$2 AND enabled FOR SHARE OF accounts")
 .bind(&g.realm).bind(id).fetch_optional(&mut *tx).await?.ok_or(Error::Unauthorized)?;
        (actor, "github.login")
    };
    sqlx::query("INSERT INTO audit(tenant,project,actor,action,detail) VALUES($1,$2,$3,$4,$5)")
        .bind(TENANT)
        .bind(PROJECT)
        .bind(&actor)
        .bind(event)
        .bind(json!({"github_id":id}))
        .execute(&mut *tx)
        .await?;
    let mut r = Redirect::to("/?account=home").into_response();
    if event == "github.login" {
        let nonce = format!("{}{}", login_prefix(g, id), random()?);
        let issued = auth::issue(tx, &actor, &nonce).await?;
        r.headers_mut()
            .append("set-cookie", issued.headers()["set-cookie"].clone());
    } else {
        tx.commit().await?;
    }
    Ok(r)
}

pub(super) async fn unlink(State(app): State<App>, h: HeaderMap) -> Api<Json<Value>> {
    csrf(&h)?;
    let g = app.github.as_ref().ok_or(Error::Forbidden)?;
    let mut a = access(&app, &h, PROJECT, &[]).await?;
    let id: i64 = sqlx::query_scalar(
        "DELETE FROM github_identities WHERE actor=$1 AND realm=$2 RETURNING github_id",
    )
    .bind(&a.actor)
    .bind(&g.realm)
    .fetch_optional(&mut *a.tx)
    .await?
    .ok_or(Error::NotFound)?;
    sqlx::query("UPDATE sessions SET expires=now() WHERE actor=$1 AND token_hash<>sha256(convert_to($2,'UTF8')) AND expires>now()")
    .bind(&a.actor).bind(auth::cookie(&h)?).execute(&mut *a.tx).await?;
    a.audit("github.unlink", json!({"github_id":id})).await?;
    a.tx.commit().await?;
    Ok(Json(json!({"linked":false})))
}

pub(super) fn login_prefix(g: &Connector, id: i64) -> String {
    format!(
        "github-{}-",
        factorium_domain::catalog::hash(json!([g.realm, id]).to_string())
    )
}
