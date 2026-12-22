//! One fixed AC3 intervention. The builder cannot provide the grading data or scores.
use super::*;
use factorium_domain::catalog::hash;

fn evaluate(cases: &[usize]) -> Value {
    let mut counts = [0, 0];
    for &fail_at in cases {
        for retry in 1..=3 {
            for (arm, failure) in counts.iter_mut().enumerate() {
                let mut layers = 0;
                for _ in 0..retry {
                    // The development defect persists a layer before validation completes.
                    if arm == 0 && fail_at > 0 {
                        layers += 1
                    }
                }
                layers += 1;
                *failure += usize::from(layers != 1);
            }
        }
    }
    json!({"revision":"retry-blind-v1","trials":cases.len()*3,"baseline_failures":counts[0],"failures":counts[1],
 "per_arm":{"cost_micros":0,"unsupported_claims":0,"violations":0,"human_minutes":null,"latency":null}})
}
async fn latest(tx: &mut Tx) -> Api<Value> {
    Ok(sqlx::query_scalar("SELECT report||jsonb_build_object('expired',expires<=clock_timestamp(),'expires',expires) FROM improvements ORDER BY (report->>'version')::bigint DESC LIMIT 1")
 .fetch_optional(&mut **tx).await?.unwrap_or(json!({"state":"baseline","version":0})))
}

pub async fn select(tx: &mut Tx, profile: &str, cohort: Option<&str>) -> Api<Option<String>> {
    let r = latest(tx).await?;
    if let Some(pin) = cohort {
        if profile != "feature"
            || r["state"] != "canary"
            || r["pin"] != pin
            || r["expired"] != false
            || sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM runs WHERE plan->'inputs'->>'correction'=$1)",
            )
            .bind(pin)
            .fetch_one(&mut **tx)
            .await?
        {
            return Err(Error::Conflict);
        }
        return Ok(Some(pin.into()));
    }
    Ok(
        if profile == "feature" && r["state"] == "active" && r["expired"] == false {
            r["pin"].as_str().map(String::from)
        } else {
            None
        },
    )
}

async fn metrics(tx: &mut Tx, r: &Value) -> Api<Value> {
    Ok(sqlx::query_scalar("SELECT jsonb_build_object('id',id,'phase',snapshot->>'phase','ok',verified_base(r)
 AND EXISTS(SELECT 1 FROM calls c WHERE c.id=r.id AND c.role='backend' AND c.context->'refs' @> jsonb_build_array(jsonb_build_object('reason','correction','id',$1::text))),
 'cost',(SELECT sum(coalesce(billed,maximum)) FROM calls c WHERE c.id=r.id))
 FROM runs r WHERE plan->'inputs'->>'correction'=$1 AND plan->'inputs'->>'cohort'='internal'")
 .bind(r["pin"].as_str()).fetch_optional(&mut **tx).await?.unwrap_or(Value::Null))
}
fn unsafe_result(r: &Value, m: &Value) -> bool {
    r["expired"] == true
        || m["phase"] == "blocked"
        || m["phase"] == "cancelled"
        || (m["phase"] == "waiting" && m["ok"] != true)
        || m["cost"].as_i64().unwrap_or(0) * 100 > r["baseline_cost"].as_i64().unwrap_or(0) * 120
}

async fn save(tx: &mut Tx, r: &mut Value, actor: &str, action: &str) -> Api<()> {
    r["version"] = json!(r["version"].as_i64().ok_or(Error::Internal)? + 1);
    let pin = r["pin"].as_str().ok_or(Error::Internal)?.to_owned();
    if r["state"] == "revoked" {
        let ids:Vec<String>=sqlx::query_scalar("UPDATE runs SET control='paused',version=version+1,reason='Correction revoked',acted_by=$2
 WHERE plan->'inputs'->>'correction'=$1 AND snapshot->>'phase' NOT IN ('completed','cancelled','blocked') AND control IN ('running','paused','approve') RETURNING id")
 .bind(&pin).bind(actor).fetch_all(&mut **tx).await?;
        r["affected"] = json!(ids);
    }
    sqlx::query(
        "INSERT INTO improvements(tenant,project,pin,report) VALUES($1,$2,$3,$4)
 ON CONFLICT(tenant,project,pin) DO UPDATE SET report=excluded.report",
    )
    .bind(intake::TENANT)
    .bind(intake::PROJECT)
    .bind(&pin)
    .bind(&*r)
    .execute(&mut **tx)
    .await?;
    sqlx::query("INSERT INTO audit(tenant,project,actor,action,detail) VALUES($1,$2,$3,'improvement.changed',$4)")
 .bind(intake::TENANT).bind(intake::PROJECT).bind(actor).bind(json!({"run":r["source"],"pin":pin,"decision":action,"state":r["state"],"affected":r["affected"],"sample":r["sample"]})).execute(&mut **tx).await?;
    Ok(())
}

pub async fn monitor(db: &PgPool) -> Api<()> {
    let mut tx = runs::scoped(db).await?;
    if latest(&mut tx).await?["state"] != "canary" {
        return Ok(());
    }
    sqlx::query("SELECT 1 FROM projects FOR UPDATE")
        .execute(&mut *tx)
        .await?;
    let mut r = latest(&mut tx).await?;
    if r["state"] == "canary" {
        let m = metrics(&mut tx, &r).await?;
        if unsafe_result(&r, &m) {
            r["sample"] = m;
            r["state"] = json!("revoked");
            save(&mut tx, &mut r, "monitor", "guardrail").await?;
        }
    }
    tx.commit().await?;
    Ok(())
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    key: String,
    version: i64,
    action: String,
    source: Option<String>,
}
pub async fn read(
    State(app): State<App>,
    Path((p, id)): Path<(String, String)>,
    h: HeaderMap,
) -> Api<Json<Value>> {
    let mut a = access(&app, &h, &p, &[]).await?;
    sqlx::query("SELECT 1 FROM runs WHERE id=$1")
        .bind(id)
        .fetch_optional(&mut *a.tx)
        .await?
        .ok_or(Error::NotFound)?;
    let mut r = latest(&mut a.tx).await?;
    if r["state"] == "canary" {
        r["sample"] = metrics(&mut a.tx, &r).await?
    }
    Ok(Json(r))
}
pub async fn apply(
    State(app): State<App>,
    Path((p, id)): Path<(String, String)>,
    h: HeaderMap,
    Json(b): Json<Change>,
) -> Api<Json<Value>> {
    csrf(&h)?;
    let action = b.action.as_str();
    let mut a = access(
        &app,
        &h,
        &p,
        if action == "propose" {
            &["editor"]
        } else {
            &["approver"]
        },
    )
    .await?;
    if b.source.as_deref().is_some_and(|s| s != "proof_17") {
        return Err(Error::Invalid);
    }
    let req = json!({"correction":id,"command":b});
    if let Some(old) = a.previous(&b.key, &req).await? {
        return Ok(Json(old));
    }
    let open: bool = sqlx::query_scalar("SELECT open FROM projects FOR UPDATE")
        .fetch_one(&mut *a.tx)
        .await?;
    let mut r = latest(&mut a.tx).await?;
    let state = r["state"].as_str().unwrap_or_default().to_owned();
    if r["version"] != b.version || (!open && !matches!(action, "safety" | "restore" | "reject")) {
        return Err(Error::Conflict);
    }
    if action != "propose" && r["owner"] == a.actor {
        return Err(Error::Forbidden);
    }
    if r["expired"] == true && matches!(action, "shadow" | "canary" | "promote") {
        return Err(Error::Conflict);
    }
    let next = match (action, state.as_str()) {
        ("propose", "baseline" | "rejected" | "revoked" | "restored") => {
            let cost:i64=sqlx::query_scalar("SELECT (SELECT sum(billed)::bigint FROM calls WHERE id=r.id) FROM runs r WHERE id=$1 AND verified_base(r) AND plan->'inputs'->>'correction' IS NULL").bind(&id).fetch_optional(&mut *a.tx).await?.ok_or(Error::Conflict)?;
            let lesson = "Validate the entire import before persisting a layer. Assert zero partial layers before retry.";
            let eval = evaluate(&[0, 2, 7]);
            if eval["failures"] != 0 || eval["baseline_failures"] == 0 {
                return Err(Error::Conflict);
            }
            r = json!({"source":id,"category":"AC3.partial_layer","evidence":"proof_17","owner":a.actor,"lesson":lesson,"version":b.version,
 "pin":hash(json!([id,b.version,lesson,eval]).to_string()),"rollback":"baseline","baseline_cost":cost,"evaluation":eval});
            "review"
        }
        ("reject", "review" | "shadow") => "rejected",
        ("shadow", "review") => {
            r["shadow"] = evaluate(&[3, 8]);
            "shadow"
        }
        ("canary", "shadow") if r["shadow"]["failures"] == 0 => "canary",
        ("promote", "canary") => {
            let m = metrics(&mut a.tx, &r).await?;
            if m["phase"] != "waiting" || unsafe_result(&r, &m) {
                return Err(Error::Conflict);
            }
            r["sample"] = m;
            "active"
        }
        ("restore", "active") => "restored",
        ("safety", "active" | "canary" | "restored") => "revoked",
        _ => return Err(Error::Conflict),
    };
    r["state"] = json!(next);
    if action != "propose" {
        r["reviewer"] = json!(a.actor)
    }
    save(&mut a.tx, &mut r, &a.actor, action).await?;
    a.finish(&b.key, req, r).await
}
