use super::*;
use factorium_domain::catalog::{self, CATALOG};
use intake::{PROJECT, TENANT};

pub async fn seed(db: &PgPool) -> anyhow::Result<()> {
    catalog::check(&CATALOG, &catalog::GRAPH)?;
    let mut tx = db.begin().await?;
    for a in CATALOG["agents"].as_array().unwrap() {
        let role = a["id"].as_str().unwrap();
        let prompt = a["system_prompt"].as_str().unwrap();
        let evaluation = catalog::evaluate(role, prompt)?;
        sqlx::query("INSERT INTO fixture_policy VALUES($1,$2,$3,$4) ON CONFLICT DO NOTHING")
            .bind(role)
            .bind(&a["tools"])
            .bind(a["max_calls"].as_i64().unwrap() as i32)
            .bind(a["model_profile"].as_str().unwrap())
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "INSERT INTO agent_versions VALUES($1,$2,$3,1,'seed',$4,$5) ON CONFLICT DO NOTHING",
        )
        .bind(TENANT)
        .bind(PROJECT)
        .bind(role)
        .bind(prompt)
        .bind(evaluation)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO agent_heads(tenant,project,role) VALUES($1,$2,$3) ON CONFLICT DO NOTHING",
        )
        .bind(TENANT)
        .bind(PROJECT)
        .bind(role)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

pub async fn list(
    State(app): State<App>,
    Path((p, id)): Path<(String, String)>,
    h: HeaderMap,
) -> Api<Json<Value>> {
    let mut a = access(&app, &h, &p, &[]).await?;
    let row:Value=sqlx::query_scalar("SELECT jsonb_build_object('active',active,'generation',generation,
 'versions',jsonb_agg(jsonb_build_object('version',version,'author',author,'prompt',prompt,'evaluation',evaluation) ORDER BY version DESC))
 FROM agent_heads JOIN agent_versions USING(tenant,project,role) WHERE role=$1 GROUP BY active,generation")
 .bind(id).fetch_optional(&mut *a.tx).await?.ok_or(Error::NotFound)?;
    Ok(Json(row))
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    action: String,
    expected: i64,
    key: String,
    reason: String,
    prompt: Option<String>,
    version: Option<i64>,
}

pub async fn edit(
    State(app): State<App>,
    Path((p, id)): Path<(String, String)>,
    h: HeaderMap,
    Json(b): Json<Edit>,
) -> Api<Json<Value>> {
    csrf(&h)?;
    let draft = match b.action.as_str() {
        "draft" if b.version.is_none() => true,
        "activate" if b.prompt.is_none() => false,
        _ => return Err(Error::Invalid),
    };
    let mut a = access(
        &app,
        &h,
        &p,
        if draft { &["editor"] } else { &["approver"] },
    )
    .await?;
    if b.reason.trim().is_empty() || b.reason.len() > 512 {
        return Err(Error::Invalid);
    }
    let req = json!({"agent":id,"edit":b});
    if let Some(result) = a.previous(&b.key, &req).await? {
        return Ok(Json(result));
    }
    let (generation, active): (i64, i64) =
        sqlx::query_as("SELECT generation,active FROM agent_heads WHERE role=$1 FOR UPDATE")
            .bind(&id)
            .fetch_optional(&mut *a.tx)
            .await?
            .ok_or(Error::NotFound)?;
    if generation != b.expected {
        return Err(Error::Conflict);
    }
    let version;
    let result;
    if draft {
        let prompt = b.prompt.as_deref().ok_or(Error::Invalid)?;
        if prompt.len() > 12000 || prompt.contains('\0') {
            return Err(Error::Invalid);
        }
        version =
            sqlx::query_scalar::<_, i64>("SELECT max(version)+1 FROM agent_versions WHERE role=$1")
                .bind(&id)
                .fetch_one(&mut *a.tx)
                .await?;
        let evaluation = catalog::evaluate(&id, prompt)
            .unwrap_or_else(|e| json!({"passed":false,"trials":0,"error":e.to_string()}));
        sqlx::query("INSERT INTO agent_versions VALUES($1,$2,$3,$4,$5,$6,$7)")
            .bind(&a.tenant)
            .bind(&p)
            .bind(&id)
            .bind(version)
            .bind(&a.actor)
            .bind(prompt)
            .bind(&evaluation)
            .execute(&mut *a.tx)
            .await?;
        result =
            json!({"version":version,"passed":evaluation["passed"],"trials":evaluation["trials"]});
    } else {
        version = b.version.ok_or(Error::Invalid)?;
        let (author, prompt, eval): (String, String, Value) = sqlx::query_as(
            "SELECT author,prompt,evaluation FROM agent_versions WHERE role=$1 AND version=$2",
        )
        .bind(&id)
        .bind(version)
        .fetch_optional(&mut *a.tx)
        .await?
        .ok_or(Error::NotFound)?;
        if author == a.actor {
            return Err(Error::Forbidden);
        }
        if active == version
            || eval["passed"] != true
            || catalog::evaluate(&id, &prompt).ok() != Some(eval)
        {
            return Err(Error::Conflict);
        }
        result = json!({"active":version});
    }
    sqlx::query("UPDATE agent_heads SET active=$1,generation=generation+1 WHERE role=$2")
        .bind(if draft { active } else { version })
        .bind(&id)
        .execute(&mut *a.tx)
        .await?;
    let detail = json!({"role":id,"version":version,"prior":active,"key":b.key,"action":b.action,"reason":b.reason,"result":result});
    a.audit("agent.version", detail.clone()).await?;
    a.emit("agent.version", detail).await?;
    a.finish(&b.key, req, result).await
}
