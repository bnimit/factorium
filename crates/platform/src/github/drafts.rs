//! One independent decision authorizes one draft against existing same-repository refs.
//! Fixture receipts and worker roles are never accepted as GitHub approvals.
use super::*;
use factorium_domain::catalog::hash;
use reqwest::Method;

#[derive(Clone, Serialize)]
pub(super) struct Policy {
    reviewer: i64,
    check_app: i64,
    check: String,
}
impl Policy {
    pub fn load() -> anyhow::Result<Option<Self>> {
        if env::var("FACTORIUM_GH_DRAFTS").as_deref() != Ok("enabled") {
            return Ok(None);
        }
        let p = Self {
            reviewer: env::var("FACTORIUM_GH_REVIEWER")?.parse()?,
            check_app: env::var("FACTORIUM_GH_CHECK_APP")?.parse()?,
            check: env::var("FACTORIUM_GH_CHECK")?,
        };
        anyhow::ensure!(
            p.reviewer > 0 && p.check_app > 0 && !p.check.trim().is_empty(),
            "missing draft policy"
        );
        Ok(Some(p))
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Proposal {
    key: String,
    issue: i64,
    head: String,
    title: String,
    body: String,
    uat: String,
    cost_micros: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Decision {
    action: String,
    digest: String,
    reason: String,
}

async fn principal(a: &mut auth::Access, g: &Connector, h: &HeaderMap) -> Api<(i64, String)> {
    let (id,login,nonce):(i64,String,String)=sqlx::query_as("SELECT github_id,login,nonce FROM github_identities JOIN accounts USING(tenant,project,actor)
 JOIN sessions USING(actor) JOIN memberships USING(tenant,project,actor)
 WHERE enabled AND actor=$1 AND realm=$2 AND role=$3 AND token_hash=sha256(convert_to($4,'UTF8')) AND expires>clock_timestamp() FOR SHARE")
 .bind(&a.actor).bind(&g.realm).bind(&a.role).bind(auth::cookie(h)?).fetch_optional(&mut *a.tx).await?.ok_or(Error::Forbidden)?;
    if !nonce.starts_with(&identity::login_prefix(g, id))
        || !login
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err(Error::Forbidden);
    }
    Ok((id, login))
}

fn branch(name: &str) -> Api<()> {
    if name.len() > 180
        || name.contains("..")
        || name.split('/').any(|s| {
            s.is_empty()
                || s.starts_with('.')
                || s.ends_with('.')
                || s.ends_with(".lock")
                || !s
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        })
    {
        return Err(Error::Invalid);
    }
    Ok(())
}

async fn commit(g: &Connector, r: &repos::Verified, name: &str) -> Api<String> {
    branch(name)?;
    let row = response(g.request(
        &format!("/repos/{}/branches/{}", r.name, name.replace('/', "%2F")),
        &r.token,
    ))
    .await?;
    if row["name"] != name {
        return Err(Error::Conflict);
    }
    Ok(row["commit"]["sha"]
        .as_str()
        .filter(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or(Error::Upstream)?
        .to_owned())
}

async fn verify_check(g: &Connector, r: &repos::Verified, sha: &str, p: &Policy) -> Api<i64> {
    let runs = response(g.request(
        &format!(
            "/repos/{}/commits/{sha}/check-runs?filter=latest&per_page=100",
            r.name
        ),
        &r.token,
    ))
    .await?;
    let checks = runs["check_runs"].as_array().ok_or(Error::Upstream)?;
    if checks.is_empty()
        || runs["total_count"] != checks.len()
        || checks.iter().any(|c| {
            c["head_sha"] != sha || c["status"] != "completed" || c["conclusion"] != "success"
        })
    {
        return Err(Error::Conflict);
    }
    let mut matched = checks
        .iter()
        .filter(|c| c["name"] == p.check && c["app"]["id"] == p.check_app);
    let id = matched
        .next()
        .and_then(|c| c["id"].as_i64())
        .ok_or(Error::Conflict)?;
    if matched.next().is_some() {
        return Err(Error::Conflict);
    }
    Ok(id)
}

async fn current(
    tx: &mut Tx,
    app: &App,
    repo: i64,
    draft: &Value,
) -> Api<(Value, repos::Verified)> {
    let (g, i) = repos::connector(app)?;
    let policy = g.drafts.as_ref().ok_or(Error::Forbidden)?;
    let generation: i64 = sqlx::query_scalar("SELECT version FROM projects WHERE open FOR SHARE")
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(Error::Conflict)?;
    let (name, base, version) = repos::bound(tx, app, repo).await?;
    let head = draft["head"].as_str().ok_or(Error::Invalid)?;
    let issue = draft["issue"].as_i64().ok_or(Error::Invalid)?;
    if head == base {
        return Err(Error::Invalid);
    }
    let rules = policy::active(tx).await?;
    if draft["cost_micros"].as_i64() > rules["cap"].as_i64() {
        return Err(Error::Conflict);
    }
    let (revision,snapshot):(i64,Value)=sqlx::query_as("SELECT revision,snapshot FROM github_issues WHERE realm=$1 AND installation=$2 AND repository=$3 AND number=$4 ORDER BY revision DESC LIMIT 1")
 .bind(&g.realm).bind(i.id).bind(repo).bind(issue).fetch_optional(&mut **tx).await?.ok_or(Error::Conflict)?;
    let r = g
        .verify_repo(
            repo,
            json!({"issues":"read","checks":"read","contents":"read"}),
        )
        .await?;
    if name != r.name || base != r.base {
        return Err(Error::Conflict);
    }
    let fresh = response(g.request(&format!("/repos/{name}/issues/{issue}"), &r.token)).await?;
    if snapshot["state"] != "open" || issues::normalize(&fresh, &name)? != snapshot {
        return Err(Error::Conflict);
    }
    let head_sha = commit(g, &r, head).await?;
    let base_sha = commit(g, &r, &base).await?;
    if head_sha == base_sha {
        return Err(Error::Conflict);
    }
    let check = verify_check(g, &r, &head_sha, policy).await?;
    Ok((
        json!({"repository":repo,"installation":i.id,"realm":g.realm,"name":name,"binding":version,"generation":generation,"policy":policy,"rules":rules["digest"],
 "check":check,"head_sha":head_sha,"base_sha":base_sha,"base":base,"issue_revision":revision,"issue_digest":hash(snapshot.to_string())}),
        r,
    ))
}

pub(super) async fn propose(
    State(app): State<App>,
    Path(repo): Path<i64>,
    h: HeaderMap,
    Json(b): Json<Proposal>,
) -> Api<Json<Value>> {
    csrf(&h)?;
    let mut a = access(&app, &h, PROJECT, &["operator"]).await?;
    let (g, i) = repos::connector(&app)?;
    let p = g.drafts.as_ref().ok_or(Error::Forbidden)?;
    let (id, _) = principal(&mut a, g, &h).await?;
    if id == p.reviewer {
        return Err(Error::Forbidden);
    }
    branch(&b.head)?;
    if b.issue < 1
        || b.cost_micros < 0
        || b.title.trim() != b.title
        || b.title.contains(['\n', '\r'])
        || b.body.contains("<!-- factorium:")
        || [(&b.title, 180), (&b.body, 8000), (&b.uat, 512)]
            .iter()
            .any(|(s, max)| s.trim().is_empty() || s.len() > *max)
    {
        return Err(Error::Invalid);
    }
    let req = json!({"draft":hash(json!([repo,g.realm,i.id,b]).to_string())});
    if let Some(v) = a.previous(&b.key, &req).await? {
        return Ok(Json(v));
    }
    let uuid: String = sqlx::query_scalar("SELECT gen_random_uuid()::text")
        .fetch_one(&mut *a.tx)
        .await?;
    let mut subject = json!({"head":b.head,"issue":b.issue,"title":b.title,"body":format!("{}\n\nRefs #{}\n\n<!-- factorium:{uuid} -->",b.body,b.issue),
 "uat":b.uat,"cost_micros":b.cost_micros,"creator":id,"draft":true});
    subject["evidence"] = current(&mut a.tx, &app, repo, &subject).await?.0;
    let digest = hash(subject.to_string());
    let result:Value=sqlx::query_scalar("INSERT INTO github_drafts(tenant,project,realm,installation,repository,id,creator,subject,digest)
 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9) RETURNING jsonb_build_object('id',id,'subject',subject,'digest',digest,'status',status,'expires',expires)")
 .bind(TENANT).bind(PROJECT).bind(&g.realm).bind(i.id).bind(repo).bind(&uuid).bind(&a.actor).bind(&subject).bind(&digest)
 .fetch_one(&mut *a.tx).await?;
    a.audit(
        "github.draft_proposed",
        json!({"id":uuid,"digest":digest,"repository":repo,"github_id":id}),
    )
    .await?;
    a.finish(&b.key, req, result).await
}

pub(super) async fn list(
    State(app): State<App>,
    Path(repo): Path<i64>,
    h: HeaderMap,
) -> Api<impl IntoResponse> {
    let mut a = access(&app, &h, PROJECT, repos::READERS).await?;
    let (g, i) = repos::connector(&app)?;
    let policy = g.drafts.as_ref().ok_or(Error::Forbidden)?;
    let (name, base, _) = repos::bound(&mut a.tx, &app, repo).await?;
    let r = g.verify_repo(repo, json!({"issues":"read"})).await?;
    if r.name != name || r.base != base {
        return Err(Error::Conflict);
    }
    let rows:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('id',id,'subject',subject,'digest',digest,'status',status,'expires',expires,'expired',expires<=now(),'receipt',receipt) FROM github_drafts WHERE realm=$1 AND installation=$2 AND repository=$3 ORDER BY created DESC LIMIT 50")
 .bind(&g.realm).bind(i.id).bind(repo).fetch_all(&mut *a.tx).await?;
    let actor = match principal(&mut a, g, &h).await {
        Ok((id, _)) => Some(id),
        Err(Error::Forbidden) => None,
        Err(e) => return Err(e),
    };
    Ok((
        [("cache-control", "no-store")],
        Json(json!({"rows":rows,
 "review":a.role=="editor"&&actor==Some(policy.reviewer),"propose":a.role=="operator"&&actor.is_some_and(|id|id!=policy.reviewer)})),
    ))
}

fn receipt(pr: &Value, s: &Value) -> Option<Value> {
    let e = &s["evidence"];
    let n = pr["number"].as_i64().filter(|n| *n > 0)?;
    if pr["draft"] != true
        || pr["title"] != s["title"]
        || pr["body"] != s["body"]
        || pr["head"]["ref"] != s["head"]
        || pr["base"]["ref"] != e["base"]
        || pr["head"]["sha"] != e["head_sha"]
        || pr["base"]["sha"] != e["base_sha"]
        || pr["head"]["repo"]["id"] != e["repository"]
        || pr["base"]["repo"]["id"] != e["repository"]
    {
        return None;
    }
    Some(
        json!({"number":n,"url":format!("https://github.com/{}/pull/{n}",e["name"].as_str()?),"head_sha":e["head_sha"],"base_sha":e["base_sha"]}),
    )
}

async fn find(g: &Connector, r: &repos::Verified, s: &Value) -> Api<Vec<Value>> {
    let owner = r.name.split('/').next().ok_or(Error::Invalid)?;
    let head = s["head"].as_str().ok_or(Error::Invalid)?;
    let req = g
        .request(&format!("/repos/{}/pulls", r.name), &r.token)
        .query(&[
            ("state", "all"),
            ("head", &format!("{owner}:{head}")),
            ("base", &r.base),
            ("per_page", "100"),
        ]);
    response(req)
        .await?
        .as_array()
        .cloned()
        .ok_or(Error::Upstream)
}

async fn record(mut tx: Tx, id: &str, digest: &str, proof: Option<Value>) -> Api<Json<Value>> {
    let status = if proof.is_some() {
        "confirmed"
    } else {
        "uncertain"
    };
    let result: Value = sqlx::query_scalar(
        "UPDATE github_drafts SET status=$1,receipt=$2
 WHERE id=$3 AND digest=$4 AND status IN ('sending','uncertain')
 RETURNING jsonb_build_object('id',id,'status',status,'receipt',receipt,'digest',digest)",
    )
    .bind(status)
    .bind(proof)
    .bind(id)
    .bind(digest)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Error::Conflict)?;
    sqlx::query("INSERT INTO audit(tenant,project,actor,action,detail) VALUES($1,$2,'connector','github.draft_result',$3)")
 .bind(TENANT).bind(PROJECT).bind(&result).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(Json(result))
}

async fn create(g: &Connector, repo: i64, s: &Value, read: &repos::Verified) -> Api<Value> {
    let e = &s["evidence"];
    let r = g
        .verify_repo(repo, json!({"pull_requests":"write"}))
        .await?;
    if e["name"] != r.name
        || e["base"] != r.base
        || e["base_sha"] != commit(g, read, &r.base).await?
        || e["head_sha"] != commit(g, read, s["head"].as_str().ok_or(Error::Invalid)?).await?
    {
        return Err(Error::Conflict);
    }
    response(g.api_request(Method::POST,&format!("/repos/{}/pulls",r.name),&r.token)
 .json(&json!({"title":s["title"],"body":s["body"],"head":s["head"],"base":r.base,"draft":true,"maintainer_can_modify":false}))).await
}

pub(super) async fn decide(
    State(app): State<App>,
    Path((repo, id)): Path<(i64, String)>,
    h: HeaderMap,
    Json(b): Json<Decision>,
) -> Api<Json<Value>> {
    csrf(&h)?;
    let a = access(&app, &h, PROJECT, &["editor"]).await?;
    let actor = a.actor.clone();
    let action = match b.action.as_str() {
        "approve" | "reject" | "reconcile" => b.action.clone(),
        _ => return Err(Error::Invalid),
    };
    if id.len() != 36 || !id.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-') {
        return Err(Error::Invalid);
    }
    let result = attempt(app.clone(), repo, id.clone(), h, b, a).await;
    // A refused decision rolls back its transaction. Retain only safe attribution.
    let cause = match &result {
        Err(Error::Conflict) => "conflict",
        Err(Error::Forbidden) => "permission",
        Err(Error::Upstream) => "upstream",
        _ => return result,
    };
    let mut tx = runs::scoped(&app.db).await?;
    sqlx::query("INSERT INTO audit(tenant,project,actor,action,detail) VALUES($1,$2,$3,'github.draft_blocked',$4)")
     .bind(TENANT).bind(PROJECT).bind(actor).bind(json!({"id":id,"repository":repo,"decision":action,"cause":cause})).execute(&mut *tx).await?;
    tx.commit().await?;
    result
}

async fn attempt(
    app: App,
    repo: i64,
    id: String,
    h: HeaderMap,
    b: Decision,
    mut a: auth::Access,
) -> Api<Json<Value>> {
    let (g, i) = repos::connector(&app)?;
    let policy = g.drafts.as_ref().ok_or(Error::Forbidden)?;
    let (actor, login) = principal(&mut a, g, &h).await?;
    if actor != policy.reviewer {
        return Err(Error::Forbidden);
    }
    if b.reason.trim().is_empty() || b.reason.len() > 512 {
        return Err(Error::Invalid);
    }
    let row:Value=sqlx::query_scalar("SELECT jsonb_build_object('digest',digest,'creator',creator,'subject',subject,'status',status,'receipt',receipt,'expired',expires<=clock_timestamp())
 FROM github_drafts WHERE realm=$1 AND installation=$2 AND repository=$3 AND id=$4 FOR UPDATE")
 .bind(&g.realm).bind(i.id).bind(repo).bind(&id).fetch_optional(&mut *a.tx).await?.ok_or(Error::NotFound)?;
    let s = &row["subject"];
    if row["creator"] == a.actor || s["creator"] == actor {
        return Err(Error::Forbidden);
    }
    if row["digest"] != b.digest || hash(s.to_string()) != b.digest {
        return Err(Error::Conflict);
    }
    if row["status"] != "pending" && b.action != "reconcile" {
        if b.action == "approve" && row["status"] != "rejected" {
            return Ok(Json(
                json!({"id":id,"digest":b.digest,"status":row["status"],"receipt":row["receipt"]}),
            ));
        }
        return Err(Error::Conflict);
    }
    let detail = json!({"id":id,"digest":b.digest,"github_id":actor,"repository":repo,"installation":i.id,"reason":b.reason});
    if b.action == "reject" {
        sqlx::query("UPDATE github_drafts SET status='rejected',reviewer=$1 WHERE id=$2")
            .bind(&a.actor)
            .bind(&id)
            .execute(&mut *a.tx)
            .await?;
        a.audit("github.draft_rejected", detail).await?;
        a.tx.commit().await?;
        return Ok(Json(json!({"id":id,"status":"rejected"})));
    }
    if b.action == "reconcile" {
        if !matches!(row["status"].as_str(), Some("sending" | "uncertain")) {
            return Err(Error::Conflict);
        }
        let (name, _, _) = repos::bound(&mut a.tx, &app, repo).await?;
        let r = g.verify_repo(repo, json!({"pull_requests":"read"})).await?;
        if r.name != name || s["evidence"]["name"] != name {
            return Err(Error::Conflict);
        }
        let matches: Vec<_> = find(g, &r, s)
            .await?
            .iter()
            .filter_map(|pr| receipt(pr, s))
            .collect();
        if matches.len() != 1 {
            return Err(Error::Conflict);
        }
        a.audit("github.draft_reconciled", detail).await?;
        return record(a.tx, &id, &b.digest, matches.into_iter().next()).await;
    }
    if row["expired"] == true {
        return Err(Error::Conflict);
    }
    let author_present:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM github_identities JOIN accounts USING(tenant,project,actor) JOIN memberships USING(tenant,project,actor)
 WHERE actor=$1 AND github_id=$2 AND realm=$3 AND enabled AND role='operator' FOR SHARE)")
 .bind(row["creator"].as_str()).bind(s["creator"].as_i64()).bind(&g.realm).fetch_one(&mut *a.tx).await?;
    if !author_present {
        return Err(Error::Conflict);
    }
    let read = g.verify_repo(repo, json!({"pull_requests":"read"})).await?;
    if s["evidence"]["name"] != read.name {
        return Err(Error::Conflict);
    }
    let permission = response(g.request(
        &format!("/repos/{}/collaborators/{login}/permission", read.name),
        &read.token,
    ))
    .await?;
    if permission["user"]["id"] != actor
        || !matches!(
            permission["permission"].as_str(),
            Some("write" | "admin" | "maintain")
        )
    {
        return Err(Error::Forbidden);
    }
    let previous = find(g, &read, s).await?;
    if previous
        .iter()
        .any(|pr| pr["state"] == "open" || pr["head"]["sha"] == s["evidence"]["head_sha"])
    {
        return Err(Error::Conflict);
    }
    let (evidence, validated) = current(&mut a.tx, &app, repo, s).await?;
    if evidence != s["evidence"] {
        return Err(Error::Conflict);
    }
    // Recheck expiry after upstream requests. The transition is the durable one-use grant.
    let updated=sqlx::query("UPDATE github_drafts SET status='sending',reviewer=$1 WHERE id=$2 AND expires>clock_timestamp() AND EXISTS(SELECT 1 FROM sessions WHERE actor=$1 AND token_hash=sha256(convert_to($3,'UTF8')) AND expires>clock_timestamp())")
 .bind(&a.actor).bind(&id).bind(auth::cookie(&h)?).execute(&mut *a.tx).await
 .map_err(|e|if e.as_database_error().is_some_and(|d|d.is_unique_violation()){Error::Conflict}else{e.into()})?;
    if updated.rows_affected() != 1 {
        return Err(Error::Conflict);
    }
    a.audit("github.draft_approved", detail).await?;
    a.tx.commit().await?;
    // No retry after a lost reply. Reconciliation can only read and match a remote draft.
    let proof = create(g, repo, s, &validated)
        .await
        .ok()
        .and_then(|pr| receipt(&pr, s));
    record(runs::scoped(&app.db).await?, &id, &b.digest, proof).await
}
