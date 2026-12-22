//! Closed, deterministic trial runner. No builder code, process execution or network.
use super::*;
use factorium_domain::catalog::hash;
const ARMS: [&str; 3] = ["baseline", "indexed", "shortcut"];

fn sample(pair: usize, arm: &str) -> Value {
    let mut layers = 0;
    let mut observations = vec![];
    for valid in [false, true] {
        if valid || arm == "shortcut" {
            layers += 1
        }
        observations.push(layers);
    }
    // Synthetic work units, matched request seeds. Discard ten warmup requests.
    let mut values = Vec::new();
    for n in 0..110 {
        let units = match arm {
            "shortcut" => 54,
            "indexed" => 80,
            _ => 100,
        } + (n * 17 + pair * 7) % 11;
        if n >= 10 {
            values.push(units)
        }
    }
    values.sort_unstable();
    json!({"arm":arm,"p95":values[94],"samples":values,"retry":observations,"cost":200000})
}

fn compare(rows: &[Value]) -> Value {
    let mut result = json!({"choice":"baseline","reason":"Incomplete samples","variants":{}});
    if rows.len() != 5 {
        return result;
    }
    let numbers = |arm: &str| -> Option<Vec<i64>> {
        rows.iter()
            .map(|pair| {
                let r = pair.as_array()?.iter().find(|v| v["arm"] == arm)?;
                if r["samples"].as_array()?.len() != 100 {
                    return None;
                }
                r["p95"].as_i64()
            })
            .collect()
    };
    let median = |xs: &[i64]| {
        let mut v = xs.to_vec();
        v.sort();
        v[2]
    };
    let Some(base) = numbers("baseline") else {
        return result;
    };
    let target = median(&base);
    if base.iter().any(|n| (n - target).abs() * 10 > target) {
        result["reason"] = json!("Unstable baseline");
        return result;
    }
    let mut best = target;
    result["reason"] = json!("No qualifying improvement");
    for arm in ARMS {
        let Some(ns) = numbers(arm) else {
            return json!({"choice":"baseline","reason":"Incomplete samples","variants":{}});
        };
        let m = median(&ns);
        let wins = ns.iter().zip(&base).filter(|(n, b)| n < b).count();
        let ac3 = rows.iter().all(|pair| {
            pair.as_array()
                .unwrap()
                .iter()
                .any(|v| v["arm"] == arm && v["retry"] == json!([0, 1]))
        });
        let reason = if !ac3 {
            "AC3 failed"
        } else if arm == "baseline" {
            "Reference"
        } else if m * 100 > target * 110 {
            "AC6 failed"
        } else if wins < 4 || m * 100 > target * 95 {
            "Insufficient gain"
        } else {
            if m < best {
                best = m;
                result["choice"] = json!(arm);
                result["reason"] = json!("Recommendation only")
            }
            "Qualified"
        };
        let mean = ns.iter().sum::<i64>() as f64 / 5.;
        let variance = ns.iter().map(|x| (*x as f64 - mean).powi(2)).sum::<f64>() / 5.;
        result["variants"][arm] = json!({"median":m,"wins":wins,"variance":variance,"reason":reason,"p95":ns,"complexity":if arm=="baseline"{0}else{1}});
    }
    result
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    key: String,
    action: String,
    version: i64,
}

pub async fn read(
    State(app): State<App>,
    Path((p, id)): Path<(String, String)>,
    h: HeaderMap,
) -> Api<Json<Value>> {
    let mut a = access(&app, &h, &p, &[]).await?;
    let report:Value=sqlx::query_scalar("SELECT coalesce(report,'{\"state\":\"disabled\",\"version\":0}') FROM runs LEFT JOIN trials USING(tenant,project,id) WHERE id=$1").bind(id).fetch_optional(&mut *a.tx).await?.ok_or(Error::NotFound)?;
    Ok(Json(report))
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
        if action == "approve" {
            &["approver"]
        } else {
            &["operator"]
        },
    )
    .await?;
    let req = json!({"experiment":id,"edit":b});
    if let Some(r) = a.previous(&b.key, &req).await? {
        return Ok(Json(r));
    }
    let (generation, open): (i64, bool) =
        sqlx::query_as("SELECT version,open FROM projects FOR UPDATE")
            .fetch_one(&mut *a.tx)
            .await?;
    let (subject,valid,room):(Option<String>,bool,bool)=sqlx::query_as("SELECT snapshot->'manifest'->>'digest',coalesce(verified_candidate(r) AND control='running' AND snapshot->>'phase'='waiting' AND expires>clock_timestamp() AND EXISTS(SELECT 1 FROM work_items w WHERE w.issue=r.issue AND w.revision=r.revision),false), fits_budget(tenant,project,id,3000000) FROM runs r WHERE id=$1 FOR UPDATE").bind(&id).fetch_optional(&mut *a.tx).await?.ok_or(Error::NotFound)?;
    let (mut r,expired):(Value,bool)=sqlx::query_as("SELECT report,coalesce(deadline<=clock_timestamp(),false) FROM trials WHERE id=$1 FOR UPDATE").bind(&id).fetch_optional(&mut *a.tx).await?.unwrap_or((json!({"state":"disabled","version":0}),false));
    if r["version"] != b.version {
        return Err(Error::Conflict);
    }
    let safe = valid && open && !expired;
    let current =
        safe && r["plan"]["generation"] == generation && r["plan"]["base"] == json!(subject);
    match (action, r["state"].as_str()) {
        ("propose", Some("disabled")) if safe => {
            let plan = json!({"owner":a.actor,"generation":generation,"base":subject,"hypothesis":"Index lookups reduce median p95 work by at least 5% in four of five pairs","arms":ARMS,"runner":"local-work-model-v1","evaluator":"paired-ac3-v1","seed":7,"requests":100,"warmup":10,"criterion":"AC3","budget":3000000,"seconds":900,"parallel":1});
            r = json!({"state":"proposed","digest":hash(plan.to_string()),"plan":plan,"samples":[],"spent":0});
        }
        ("approve", Some("proposed")) if current && room && r["plan"]["owner"] != a.actor => {
            r["state"] = json!("running");
            r["reviewer"] = json!(a.actor);
        }
        ("advance", Some("running")) if current => {
            let n = r["samples"].as_array().ok_or(Error::Internal)?.len();
            let mut arms = ARMS;
            arms.rotate_left(n % 3);
            let timer = std::time::Instant::now();
            let pair: Vec<_> = arms.iter().map(|arm| sample(n, arm)).collect();
            r["samples"].as_array_mut().unwrap().push(json!(pair));
            r["elapsed_ns"] =
                json!(r["elapsed_ns"].as_u64().unwrap_or(0) + timer.elapsed().as_nanos() as u64);
            r["spent"] = json!((n + 1) * 600000);
            if n == 4 {
                let decision = compare(r["samples"].as_array().unwrap());
                r.as_object_mut()
                    .unwrap()
                    .extend(decision.as_object().unwrap().clone());
                r["state"] = json!("complete");
            }
        }
        ("stop", Some("running" | "proposed")) | ("advance", Some("running")) => {
            r["state"] = json!("stopped");
            r["choice"] = json!("baseline");
            r["reason"] = json!("Incomplete samples or expired authorization");
        }
        _ => return Err(Error::Conflict),
    }
    r["version"] = json!(b.version + 1);
    sqlx::query("INSERT INTO trials(tenant,project,id,report) VALUES($1,$2,$3,$4)
 ON CONFLICT(tenant,project,id) DO UPDATE SET report=excluded.report,started=CASE WHEN $5 THEN now() ELSE trials.started END,deadline=CASE WHEN $5 THEN now()+interval '900 seconds' ELSE trials.deadline END")
 .bind(&a.tenant).bind(&p).bind(&id).bind(&r).bind(action=="approve").execute(&mut *a.tx).await?;
    a.audit("experiment.changed",json!({"run":id,"action":action,"state":r["state"],"digest":r["digest"],"spent":r["spent"],"choice":r["choice"]})).await?;
    a.finish(&b.key, req, r).await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn noisy_or_missing_keeps_baseline() {
        let mut rows: Vec<Value> = (0..5).map(|i| json!(ARMS.map(|a| sample(i, a)))).collect();
        assert_eq!(compare(&rows[..4])["choice"], "baseline");
        rows[0][0]["p95"] = json!(999);
        assert_eq!(compare(&rows)["choice"], "baseline");
        rows[0][0] = sample(0, "baseline");
        rows[2][1]["samples"] = json!([]);
        assert_eq!(compare(&rows)["choice"], "baseline");
    }
}
