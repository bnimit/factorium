use super::*;
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use std::{sync::Arc, time::UNIX_EPOCH};
pub(super) const READERS: &[&str] = &["admin", "approver", "operator", "editor"];

#[derive(Clone)]
pub(super) struct Installation {
    pub id: i64,
    pub allowed: Vec<i64>,
    key: Arc<EncodingKey>,
}
impl Installation {
    pub fn load(mode: &str) -> anyhow::Result<Option<Self>> {
        let Ok(raw) = env::var("FACTORIUM_GH_INSTALLATION") else {
            return Ok(None);
        };
        let id = raw.parse()?;
        let mut allowed = env::var("FACTORIUM_GH_REPOSITORIES")?
            .split(',')
            .map(|s| s.trim().parse())
            .collect::<Result<Vec<i64>, _>>()?;
        allowed.sort();
        allowed.dedup();
        anyhow::ensure!(
            id > 0 && allowed.len() <= 100 && allowed.iter().all(|r| *r > 0),
            "invalid installation policy"
        );
        let file = if mode == "test" {
            format!("{}/fixture.pem", env::var("FACTORIUM_SOCKET")?)
        } else {
            env::var("FACTORIUM_GH_KEY_FILE")?
        };
        let key = Arc::new(EncodingKey::from_rsa_pem(&std::fs::read(file)?)?);
        Ok(Some(Self { id, allowed, key }))
    }
}

pub(super) struct Verified {
    pub token: String,
    pub name: String,
    pub base: String,
}
pub(super) fn connector(app: &App) -> Api<(&Connector, &Installation)> {
    let g = app.github.as_ref().ok_or(Error::Forbidden)?;
    Ok((g, g.installation.as_ref().ok_or(Error::Forbidden)?))
}

impl Connector {
    pub(super) async fn verify_repo(&self, id: i64, permissions: Value) -> Api<Verified> {
        let i = self.installation.as_ref().ok_or(Error::Forbidden)?;
        if !i.allowed.contains(&id) {
            return Err(Error::Forbidden);
        }
        let now = UNIX_EPOCH.elapsed().map_err(|_| Error::Internal)?.as_secs();
        let jwt = encode(
            &Header::new(Algorithm::RS256),
            &json!({"iss":self.client_id,"iat":now-60,"exp":now+480}),
            &i.key,
        )
        .map_err(|_| Error::Internal)?;
        let token = response(
            self.api_request(
                reqwest::Method::POST,
                &format!("/app/installations/{}/access_tokens", i.id),
                &jwt,
            )
            .json(&json!({"repository_ids":[id],"permissions":permissions})),
        )
        .await?;
        let mut expected = permissions;
        expected["metadata"] = json!("read");
        if token["permissions"] != expected {
            return Err(Error::Forbidden);
        }
        let token = token["token"]
            .as_str()
            .filter(|t| !t.is_empty())
            .ok_or(Error::Upstream)?
            .to_owned();
        let visible =
            response(self.request("/installation/repositories?per_page=2", &token)).await?;
        let r = &visible["repositories"][0];
        if visible["total_count"] != 1
            || r["id"] != id
            || r["archived"] != false
            || r["disabled"] != false
        {
            return Err(Error::Conflict);
        }
        let name = r["full_name"].as_str().ok_or(Error::Upstream)?;
        if name.split('/').count() != 2
            || name.split('/').any(|part| {
                matches!(part, "" | "." | "..")
                    || !part
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            })
        {
            return Err(Error::Upstream);
        }
        Ok(Verified {
            token,
            name: name.to_string(),
            base: r["default_branch"]
                .as_str()
                .ok_or(Error::Upstream)?
                .to_string(),
        })
    }
}

pub(super) async fn list(State(app): State<App>, h: HeaderMap) -> Api<impl IntoResponse> {
    let mut a = access(&app, &h, PROJECT, READERS).await?;
    let (g, i) = connector(&app)?;
    let rows:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('id',repository,'name',name,'base',base,'version',version,'active',active) FROM github_repositories WHERE realm=$1 AND installation=$2 AND repository=ANY($3) ORDER BY name")
 .bind(&g.realm).bind(i.id).bind(&i.allowed).fetch_all(&mut *a.tx).await?;
    Ok((
        [("cache-control", "no-store")],
        Json(
            json!({"drafts":g.drafts.is_some(),"installation":i.id,"allowed":i.allowed,"role":a.role,"repositories":rows}),
        ),
    ))
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Change {
    key: String,
    action: String,
    repository: i64,
    expected: i64,
}
pub(super) async fn change(
    State(app): State<App>,
    h: HeaderMap,
    Json(b): Json<Change>,
) -> Api<Json<Value>> {
    csrf(&h)?;
    let mut a = access(&app, &h, PROJECT, &["admin"]).await?;
    let (g, i) = connector(&app)?;
    if !i.allowed.contains(&b.repository) {
        return Err(Error::Forbidden);
    }
    let req = json!({"installation":i.id,"realm":g.realm,"binding":b});
    if let Some(v) = a.previous(&b.key, &req).await? {
        return Ok(Json(v));
    }
    let active = match b.action.as_str() {
        "connect" => true,
        "disconnect" => false,
        _ => return Err(Error::Invalid),
    };
    let prior:Option<(i64,String,String)>=sqlx::query_as("SELECT version,name,base FROM github_repositories WHERE realm=$1 AND installation=$2 AND repository=$3 FOR UPDATE")
 .bind(&g.realm).bind(i.id).bind(b.repository).fetch_optional(&mut *a.tx).await?;
    if prior.as_ref().map_or(0, |p| p.0) != b.expected {
        return Err(Error::Conflict);
    }
    let (name, base) = if active {
        let r = g
            .verify_repo(b.repository, json!({"issues":"read"}))
            .await?;
        (r.name, r.base)
    } else {
        let (_, name, base) = prior.ok_or(Error::Conflict)?;
        (name, base)
    };
    let version:i64=sqlx::query_scalar("INSERT INTO github_repositories VALUES($1,$2,$3,$4,$5,$6,$7,$8,1)
 ON CONFLICT(tenant,project,realm,installation,repository) DO UPDATE SET name=excluded.name,base=excluded.base,active=excluded.active,version=github_repositories.version+1 WHERE github_repositories.version=$9 RETURNING version")
 .bind(TENANT).bind(PROJECT).bind(&g.realm).bind(i.id).bind(b.repository).bind(&name).bind(&base).bind(active).bind(b.expected).fetch_optional(&mut *a.tx).await?.ok_or(Error::Conflict)?;
    let result = json!({"id":b.repository,"name":name,"base":base,"version":version,"active":active,"installation":i.id});
    a.audit("github.repository", result.clone()).await?;
    a.finish(&b.key, req, result).await
}

pub(super) async fn bound(tx: &mut Tx, app: &App, id: i64) -> Api<(String, String, i64)> {
    let (g, i) = connector(app)?;
    if !i.allowed.contains(&id) {
        return Err(Error::Forbidden);
    }
    sqlx::query_as("SELECT name,base,version FROM github_repositories WHERE realm=$1 AND installation=$2 AND repository=$3 AND active FOR UPDATE")
 .bind(&g.realm).bind(i.id).bind(id).fetch_optional(&mut **tx).await?.ok_or(Error::Forbidden)
}
