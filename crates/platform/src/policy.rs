use super::*;
use factorium_domain::catalog::{PRACTICES, hash};
use factorium_experiment::evaluator;

fn definition(revision: i64, cap: i64, reason: &str) -> Value {
    let mut v = json!({"revision":revision,"cap":cap,"reason":reason,
        "constitution":PRACTICES["constitution"],"tests":evaluator(),
        "paths":["fixture/import.rs","fixture/retry.tsx"],"effects":"fixture_only"});
    v["digest"] = json!(hash(v.to_string()));
    v
}

pub async fn active(tx: &mut Tx) -> Api<Value> {
    let value:Option<Value>=sqlx::query_scalar("SELECT definition FROM policies WHERE steward IS NOT NULL AND platform IS NOT NULL ORDER BY revision DESC LIMIT 1").fetch_optional(&mut **tx).await?;
    Ok(value.unwrap_or_else(|| definition(1, 15000000, "Reviewed local baseline")))
}

pub async fn list(State(app): State<App>, Path(p): Path<String>, h: HeaderMap) -> Api<Json<Value>> {
    let mut a = access(&app, &h, &p, &[]).await?;
    let active = active(&mut a.tx).await?;
    let history:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('policy',definition,'platform',platform,'steward',steward,'author',author) FROM policies ORDER BY revision DESC").fetch_all(&mut *a.tx).await?;
    Ok(Json(json!({"active":active,"history":history})))
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    Draft {
        key: String,
        expected: i64,
        cap: i64,
        reason: String,
    },
    Approve {
        key: String,
        expected: i64,
        digest: String,
    },
    Check {
        key: String,
        expected: i64,
        paths: Vec<String>,
        tests: Vec<String>,
    },
}
pub async fn change(
    State(app): State<App>,
    Path(p): Path<String>,
    h: HeaderMap,
    Json(b): Json<Edit>,
) -> Api<Json<Value>> {
    csrf(&h)?;
    let roles: &[&str] = match b {
        Edit::Draft { .. } => &["admin", "editor"],
        Edit::Approve { .. } => &["admin", "approver"],
        _ => &["admin", "operator", "editor"],
    };
    let mut a = access(&app, &h, &p, roles).await?;
    let (key, expected) = match &b {
        Edit::Draft { key, expected, .. }
        | Edit::Check { key, expected, .. }
        | Edit::Approve { key, expected, .. } => (key, *expected),
    };
    let req = json!({"policy":hash(json!(b).to_string())});
    if let Some(v) = a.previous(key, &req).await? {
        return Ok(Json(v));
    }
    sqlx::query("SELECT 1 FROM projects FOR UPDATE")
        .execute(&mut *a.tx)
        .await?;
    let old = active(&mut a.tx).await?;
    if old["revision"] != expected {
        return Err(Error::Conflict);
    }
    let revision = expected + 1;
    let result = match &b {
        Edit::Check { paths, tests, .. } => {
            let (rule, owner, allowed) = if old["paths"] != json!(paths) {
                ("C2", "engineering_lead", false)
            } else if old["tests"] != json!(tests) {
                ("C3", "qa_lead", false)
            } else {
                ("C3", "qa_lead", true)
            };
            let verdict = json!({"allowed":allowed,"rule":rule,"owner":owner,"revision":expected,"digest":old["digest"],"evidence":req["policy"]});
            a.audit(
                if allowed {
                    "rule.allowed"
                } else {
                    "rule.denied"
                },
                verdict.clone(),
            )
            .await?;
            verdict
        }
        Edit::Draft { cap, reason, .. } => {
            if !(1000000..old["cap"].as_i64().ok_or(Error::Internal)?).contains(cap)
                || reason.trim().is_empty()
                || reason.len() > 256
            {
                return Err(Error::Invalid);
            }
            let v = definition(revision, *cap, reason);
            let n=sqlx::query("INSERT INTO policies(tenant,project,revision,definition,author) VALUES($1,$2,$3,$4,$5) ON CONFLICT DO NOTHING").bind(&a.tenant).bind(&p).bind(revision).bind(&v).bind(&a.actor).execute(&mut *a.tx).await?;
            if n.rows_affected() != 1 {
                return Err(Error::Conflict);
            }
            a.audit(
                "policy.proposed",
                json!({"from":old["cap"],"to":cap,"revision":revision,"digest":v["digest"]}),
            )
            .await?;
            v
        }
        Edit::Approve { digest, .. } => {
            let author: String = sqlx::query_scalar(
                "SELECT author FROM policies WHERE revision=$1 AND definition->>'digest'=$2",
            )
            .bind(revision)
            .bind(digest)
            .fetch_optional(&mut *a.tx)
            .await?
            .ok_or(Error::Conflict)?;
            if author == a.actor {
                a.audit("rule.denied",json!({"rule":"C6","owner":"platform_lead","revision":revision,"digest":digest,"evidence":"self approval"})).await?;
                a.tx.commit().await?;
                return Err(Error::Forbidden);
            }
            let signed=sqlx::query("UPDATE policies SET platform=CASE WHEN $1='admin' THEN $2 ELSE platform END, steward=CASE WHEN $1='approver' THEN $2 ELSE steward END WHERE revision=$3 AND (($1='admin' AND platform IS NULL) OR ($1='approver' AND steward IS NULL)) AND $2 IS DISTINCT FROM platform AND $2 IS DISTINCT FROM steward").bind(&a.role).bind(&a.actor).bind(revision).execute(&mut *a.tx).await?;
            if signed.rows_affected() != 1 {
                return Err(Error::Conflict);
            }
            let v = json!({"active":active(&mut a.tx).await?["revision"],"digest":digest,"review":a.role});
            a.audit("policy.reviewed", v.clone()).await?;
            v
        }
    };
    a.finish(key, req, result).await
}
