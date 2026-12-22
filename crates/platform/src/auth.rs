use super::*;
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode};

#[derive(Deserialize)]
struct Claims {
    sub: String,
    jti: String,
    amr: Vec<String>,
    iat: u64,
    exp: u64,
}
#[derive(Deserialize)]
pub struct Login {
    assertion: String,
}

pub async fn login(
    State(app): State<App>,
    headers: HeaderMap,
    Json(req): Json<Login>,
) -> Api<impl IntoResponse> {
    csrf(&headers)?;
    let mut v = Validation::new(Algorithm::HS256);
    v.set_issuer(&["factorium-local"]);
    v.set_audience(&["factorium"]);
    v.set_required_spec_claims(&["iss", "aud", "exp", "sub"]);
    v.leeway = 0;
    let c = decode::<Claims>(
        &req.assertion,
        &DecodingKey::from_secret(app.issuer.as_bytes()),
        &v,
    )
    .map_err(|_| Error::Unauthorized)?
    .claims;
    let now = std::time::UNIX_EPOCH
        .elapsed()
        .map_err(|_| Error::Unauthorized)?
        .as_secs();
    if c.sub.starts_with("user-")
        || c.iat > now
        || c.exp <= now
        || c.exp > c.iat.saturating_add(300)
        || c.jti.is_empty()
        || !c.amr.iter().any(|m| m == "fixture-mfa")
    {
        return Err(Error::Unauthorized);
    }
    let tx = app.db.begin().await?;
    issue(tx, &c.sub, &c.jti).await
}
pub async fn issue(mut tx: Tx, actor: &str, nonce: &str) -> Api<axum::response::Response> {
    let token: String =
        sqlx::query_scalar("SELECT gen_random_uuid()::text || gen_random_uuid()::text")
            .fetch_one(&mut *tx)
            .await?;
    let created = sqlx::query(
        "INSERT INTO sessions(token_hash,nonce,actor,expires)
      SELECT sha256(convert_to($1,'UTF8')),$2,actor,now()+interval '30 minutes' FROM identities
      WHERE actor=$3 ON CONFLICT DO NOTHING",
    )
    .bind(&token)
    .bind(nonce)
    .bind(actor)
    .execute(&mut *tx)
    .await?;
    if created.rows_affected() != 1 {
        return Err(Error::Unauthorized);
    }
    tx.commit().await?;
    Ok((
        [(
            axum::http::header::SET_COOKIE,
            format!("factorium={token}; HttpOnly; SameSite=Strict; Path=/; Max-Age=1800"),
        )],
        Json(json!({"simulation":true})),
    )
        .into_response())
}

pub fn csrf(headers: &HeaderMap) -> Api<()> {
    if headers.get("x-factorium").and_then(|v| v.to_str().ok()) != Some("local") {
        return Err(Error::Forbidden);
    }
    Ok(())
}

pub struct Access {
    pub tx: Tx,
    pub tenant: String,
    pub project: String,
    pub actor: String,
    pub role: String,
}

pub async fn scope(tx: &mut Tx, tenant: &str, project: &str) -> Api<()> {
    sqlx::query(
        "SELECT set_config('factorium.tenant',$1,true),set_config('factorium.project',$2,true)",
    )
    .bind(tenant)
    .bind(project)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub fn cookie(headers: &HeaderMap) -> Api<&str> {
    headers
        .get("cookie")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| {
            s.split(';')
                .find_map(|s| s.trim().strip_prefix("factorium="))
        })
        .ok_or(Error::Unauthorized)
}

pub async fn access(app: &App, headers: &HeaderMap, project: &str, roles: &[&str]) -> Api<Access> {
    let token = cookie(headers)?;
    let mut tx = app.db.begin().await?;

    let (tenant, actor): (String, String) = sqlx::query_as(
        "SELECT tenant,actor FROM sessions JOIN identities USING(actor)
        WHERE token_hash=sha256(convert_to($1,'UTF8')) AND expires>now()",
    )
    .bind(token)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Error::Unauthorized)?;
    scope(&mut tx, &tenant, project).await?;
    let role: Option<String> = sqlx::query_scalar("SELECT role FROM memberships WHERE actor=$1")
        .bind(&actor)
        .fetch_optional(&mut *tx)
        .await?;
    let mut a = Access {
        tx,
        tenant,
        project: project.into(),
        actor,
        role: role.unwrap_or_default(),
    };
    if a.role.is_empty() || (!roles.is_empty() && !roles.contains(&a.role.as_str())) {
        a.audit("denied", json!({"reason":"membership or role"}))
            .await?;
        a.tx.commit().await?;
        return Err(Error::Forbidden);
    }
    Ok(a)
}

impl Access {
    pub async fn audit(&mut self, action: &str, detail: Value) -> Api<()> {
        sqlx::query("INSERT INTO audit(tenant,project,actor,action,detail) VALUES($1,$2,$3,$4,$5)")
            .bind(&self.tenant)
            .bind(&self.project)
            .bind(&self.actor)
            .bind(action)
            .bind(detail)
            .execute(&mut *self.tx)
            .await?;
        Ok(())
    }
    pub async fn emit(&mut self, topic: &str, payload: Value) -> Api<()> {
        sqlx::query("INSERT INTO outbox(tenant,project,topic,payload) VALUES($1,$2,$3,$4)")
            .bind(&self.tenant)
            .bind(&self.project)
            .bind(topic)
            .bind(payload)
            .execute(&mut *self.tx)
            .await?;
        Ok(())
    }
    pub async fn previous(&mut self, key: &str, request: &Value) -> Api<Option<Value>> {
        if key.is_empty() || key.len() > 128 {
            return Err(Error::Invalid);
        }
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
            .bind(key)
            .execute(&mut *self.tx)
            .await?;
        let prior: Option<(String, Value, Value)> =
            sqlx::query_as("SELECT actor, request,result FROM commands WHERE key=$1")
                .bind(key)
                .fetch_optional(&mut *self.tx)
                .await?;
        match prior {
            Some((actor, body, result)) if actor == self.actor && body == *request => {
                Ok(Some(result))
            }
            Some(_) => Err(Error::Conflict),
            None => Ok(None),
        }
    }
    pub async fn finish(mut self, key: &str, request: Value, result: Value) -> Api<Json<Value>> {
        sqlx::query("INSERT INTO commands VALUES($1,$2,$3,$4,$5,$6)")
            .bind(&self.tenant)
            .bind(&self.project)
            .bind(key)
            .bind(&self.actor)
            .bind(request)
            .bind(&result)
            .execute(&mut *self.tx)
            .await?;
        self.tx.commit().await?;
        Ok(Json(result))
    }
}
