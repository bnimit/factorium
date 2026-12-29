//! Ordered source activity and disposable, owner-controlled preview branches.
use super::*;
#[path = "trial_repair.rs"]
pub(in crate::pilot::products) mod repair;
use factorium_domain::catalog::{CATALOG, GRAPH};

// Branch only a clean, approved tree. The new job carries no user rows.
pub(in crate::pilot::products) fn local_branch(l: &mut Value, operation: &str) -> Api<()> {
    let base = &l["accepted"];
    let old = &base["source"];
    let mut job = l["build"]["job"].clone();
    check(
        job["contract"] == old["contract"]
            && old["recipe"]["exercise"].is_null()
            && old["catalog"] == job["catalog"]
            && base["data"] == hash(l["records"]["accepted"].to_string()),
    )?;
    let mut recipe = old["recipe"].clone();
    if operation == "request_tags" {
        check(
            l["recovery"].is_null()
                && recipe["kind"] == "journal"
                && recipe.get("tags").is_none()
                && job["files"] == old["files"],
        )?;
        recipe["tags"] = json!(true);
    }
    let bundle = factorium_pilot::provider::local_source::render(&recipe).map_err(|_| BAD)?;
    let mut files = old["files"].clone();
    if recipe["tags"] == true {
        files["backend"]["server/migrations/002.sql"] = Value::Null;
    }
    for paths in files.as_object_mut().ok_or(BAD)?.values_mut() {
        for (path, digest) in paths.as_object_mut().ok_or(BAD)? {
            *digest = json!(hash(field(&bundle["files"], path)?));
        }
    }
    if operation == "reopen_local" {
        check(files == old["files"])?;
    }
    job["interface"] = json!(hash(json!([job["interface"], recipe["tags"]]).to_string()));
    job["files"] = files;
    job["recipe"] = recipe;
    job["operation"] = json!(operation);
    job["base"] = base["version"].clone();
    job["parent"] = base["seal"].clone();
    job.as_object_mut().ok_or(BAD)?.remove("id");
    job["id"] = json!(hash(job.to_string()));
    l["build"]["job"] = job;
    Ok(())
}

// All writes, including agent dispatch, hold the workspace control lock.
pub(in crate::pilot::products) async fn event(
    s: &mut Session<'_>,
    id: &str,
    revision: i64,
    role: &str,
    state: &str,
    task: Option<&str>,
) -> Api<()> {
    let p = &s.app.policy;
    let record = json!({"at":now(),"role":role,"status":state,"task":task});
    sqlx::query(
        "INSERT INTO source_events SELECT $1,$2,$3,$4,$5,COALESCE(MAX(seq),0)+1,$6
        FROM source_events WHERE product=$4 AND revision=$5",
    )
    .bind(&p.tenant)
    .bind(&p.project)
    .bind(&p.operator)
    .bind(id)
    .bind(revision)
    .bind(record)
    .execute(&mut *s.tx)
    .await
    .map_err(offline)?;
    Ok(())
}

fn live(w: &Value) -> bool {
    w["until"].as_u64().is_some_and(|n| n > now())
        && matches!(
            w["state"].as_str(),
            Some("ready" | "pending" | "working" | "paused" | "blocked")
        )
}

impl Review {
    async fn verified(&self, s: &mut Session<'_>, d: &Value) -> Api<Value> {
        Ok(self.verified_build(s, d).await?.0)
    }

    pub(in crate::pilot::products) async fn accepted_build(
        &self,
        s: &mut Session<'_>,
        d: &Value,
    ) -> Api<Value> {
        let (target, mut manifest) = self.verified_build(s, d).await?;
        let accepted = &self.log.iteration["accepted"];
        check(
            accepted["tree"] == target["tree"]
                && accepted["receipt"] == target["receipt"]
                && target["receipt"].is_string()
                && manifest["tree"] == target["tree"]
                && manifest["dist"] == target["dist"],
        )?;
        manifest["receipt"] = target["receipt"].clone();
        manifest["accepted_at"] = accepted["at"].clone();
        Ok(manifest)
    }

    async fn verified_build(&self, s: &mut Session<'_>, d: &Value) -> Api<(Value, Value)> {
        check(cfg!(debug_assertions) && s.app.policy.products.as_ref().is_some_and(|p| p.preview))?;
        let result = &self.log.batch.as_ref().ok_or(S::CONFLICT)?.result;
        let target = &result["target"];
        check(
            result["verified"] == true
                && result["outcome"] == "pass"
                && target["run"].is_string()
                && target["run"].as_str() == self.log.run.as_deref(),
        )?;
        self.verify_sources(s, d).await?;
        let digest = hash(self.work()?.to_string());
        let row:Value=sqlx::query_scalar("SELECT jsonb_build_object('run',run,'manifest',manifest,'artifact',artifact) FROM product_builds
            WHERE parent=$1::uuid AND run=$2::uuid AND state='created' AND generation=$3 AND input_hash=$4 AND artifact IS NOT NULL")
            .bind(&self.parent).bind(&self.log.run).bind(s.generation).bind(&digest).fetch_optional(&mut *s.tx).await.map_err(offline)?.ok_or(S::CONFLICT)?;
        verify_bundle(s.app, &row)?;
        let source = &row["manifest"]["source"];
        check(
            target["input"] == digest
                && target["tree"] == source["tree"]
                && target["manifest"] == hash(source.to_string())
                && target["distribution"] == source["distribution"],
        )?;
        let harness =
            self.log.batch.as_ref().ok_or(BAD)?.view()["protection"]["contract"]["harness"].clone();
        Ok((
            json!({"harness":harness,"tree":target["tree"],"run":target["run"],"receipt":result["receipt"],"dist":target["distribution"],"digest":digest}),
            row["manifest"]["result"].clone(),
        ))
    }

    fn projection(&self, eligible: bool) -> Value {
        let w = &self.log.iteration;
        let active = eligible && live(w);
        let ready = active && w["state"] == "ready";
        let state = if !eligible {
            "unavailable"
        } else if w.is_null() {
            "closed"
        } else if active || w["state"] == "revoked" || w["state"] == "stopped" {
            w["state"].as_str().unwrap_or("closed")
        } else {
            "expired"
        };
        json!({"state":state,"until":if active{w["until"].clone()}else{Value::Null},
            "screen":if ready{w["screen"].clone()}else{Value::Null},
            "job":if active{w["job"]["id"].clone()}else{Value::Null},
            "branch":w["branch"],"decision":w["accepted"],"delta":if active{w["delta"].clone()}else{Value::Null},
            "recovery":active && w["backup"].is_object(),"has_main":active && w["main"].is_object()})
    }

    pub(super) async fn trial(&mut self, s: &mut Session<'_>, d: &Value, a: &Request) -> Api<()> {
        check(a.consent == Some(true) && a.selection.is_none())?;
        let op = a.operation.as_ref().ok_or(BAD)?;
        let target = self.verified(s, d).await?;
        check(op["receipt"] == target["receipt"])?;
        let w = &mut self.log.iteration;
        let action = a.action.as_str();
        check(w["state"] != "revoked")?;
        if action == "trial_revoke" || action == "trial_stop" {
            *w = json!({"state":if action=="trial_stop"{"stopped"}else{"revoked"},"accepted":w["accepted"]});
            return Ok(());
        }
        if action == "trial_open" {
            let secs = op["seconds"].as_u64().unwrap_or(300);
            check(!live(w) && (2..=300).contains(&secs))?;
            *w = json!({"target":target,"until":(now()+secs).min(d["admission"]["subject"]["until"].as_u64().ok_or(BAD)?),
                "branch":"main","state":"ready","saved":{},"accepted":w["accepted"],"actions":0});
        }
        check(live(w) && w["target"] == target)?;
        if action == "trial_pause" {
            check(w["state"] != "paused")?;
            w["job"] = Value::Null;
            w["state"] = json!("paused");
            return Ok(());
        }
        if action == "trial_resume" {
            check(w["state"] == "paused")?;
        } else if action != "trial_restore" {
            check(w["state"] == "ready")?;
        }
        match action {
            "trial_accept" => {
                check(w["screen"].is_object() && w["branch"] == "main" && w["accepted"].is_null())?;
                w["accepted"] =
                    json!({"receipt":target["receipt"],"tree":target["tree"],"at":now()});
                return Ok(());
            }
            "trial_plan" => {
                let note = field(op, "note")?.trim();
                let mode = field(op, "data")?;
                check(
                    w["branch"] == "main"
                        && w["screen"].is_object()
                        && (8..=320).contains(&note.len())
                        && discovery::permitted(note)
                        && matches!(mode, "preserve" | "reset" | "irreversible"),
                )?;
                let task = self.log.graph["nodes"]
                    .as_array()
                    .ok_or(BAD)?
                    .iter()
                    .find(|n| n["id"] == op["task"])
                    .ok_or(BAD)?;
                let mut delta = json!({"scope":note,"task":task["id"],"requirements":task["requirements"],"files":task["write"],
                    "checks":protected_ids(self.log.batch.as_ref().ok_or(BAD)?),"data":mode,"maximum_micros":0,
                    "backup":hash(json!([target,w["saved"]]).to_string()),"parent":target["tree"]});
                delta["digest"] = json!(hash(delta.to_string()));
                w["backup"] = json!({"target":target,"saved":w["saved"],"screen":w["screen"]});
                w["delta"] = delta;
                w["main"] = Value::Null;
                return Ok(());
            }
            "trial_restore" | "trial_migrate" => {
                check(
                    w["state"] != "paused"
                        && w["backup"]["target"] == target
                        && w["delta"]["digest"] == op["delta"]
                        && w["delta"]["backup"]
                            == hash(json!([target, w["backup"]["saved"]]).to_string()),
                )?;
                if w["branch"] == "main" && w["screen"].is_object() {
                    w["main"] = json!({"saved":w["saved"],"screen":w["screen"]});
                }
            }
            "trial_main" => check(w["main"].is_object() && w["branch"] != "main")?,
            "trial_open" | "trial_press" | "trial_resume" => {}
            _ => return Err(BAD),
        }
        let n = w["actions"].as_u64().ok_or(BAD)?;
        check(n < 40)?;
        w["actions"] = json!(n + 1);
        w["state"] = json!("pending");
        w["job"] = json!({"id":a.command_id,"kind":action});
        Ok(())
    }
}

fn protected_ids(batch: &parallel::Batch) -> Vec<String> {
    batch.result["checks"]
        .as_object()
        .map(|v| v.keys().cloned().collect())
        .unwrap_or_default()
}

pub(in crate::pilot::products) async fn view(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path(id): Path<String>,
    RawQuery(q): RawQuery,
) -> Api<Json<Value>> {
    let mut s = Session::begin(&app, &h).await?;
    check(cfg!(debug_assertions))?;
    let after = match q {
        None => 0,
        Some(q) => q
            .strip_prefix("after=")
            .and_then(|n| n.parse::<i64>().ok())
            .filter(|n| *n >= 0)
            .ok_or(BAD)?,
    };
    let d = s.snapshot(&id).await?;
    let creator = d["creator"].is_object();
    let rev = if creator {
        0
    } else {
        d["revision"].as_i64().ok_or(BAD)?
    };
    let cursor: i64 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(seq),0) FROM source_events WHERE product=$1 AND revision=$2",
    )
    .bind(&id)
    .bind(rev)
    .fetch_one(&mut *s.tx)
    .await
    .map_err(offline)?;
    let reset = after == 0 || after > cursor || cursor - after > 64;
    let events:Vec<Value>=sqlx::query_scalar("SELECT event || jsonb_build_object('seq',seq) FROM source_events WHERE product=$1 AND revision=$2 AND seq>$3 ORDER BY seq")
        .bind(&id).bind(rev).bind(if reset{(cursor-64).max(0)}else{after}).fetch_all(&mut *s.tx).await.map_err(offline)?;
    let turns:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('id',run,'task',snapshot#>>'{grant,selection,source_task}',
      'role',snapshot#>>'{grant,agent}','state',snapshot->>'state','model',snapshot#>>'{grant,model}','provider',snapshot#>>'{grant,provider}',
      'origin',snapshot->>'origin','spent',snapshot->'spent','held',snapshot->'held','started',snapshot->'started',
      'elapsed_ms',(SELECT event->'elapsed_ms' FROM agent_events e WHERE e.run=a.run ORDER BY seq DESC LIMIT 1))
      FROM agent_runs a WHERE product=$1 AND (($2=0 AND snapshot#>>'{grant,scope}'='creator.v1') OR
      (revision=$2 AND snapshot#>>'{grant,scope}'='offline-source.v1')) ORDER BY (snapshot->>'started')::bigint,run")
        .bind(&id).bind(rev).fetch_all(&mut *s.tx).await.map_err(offline)?;
    let roles = CATALOG["agents"]
        .as_array()
        .ok_or(BAD)?
        .iter()
        .map(|n| json!({"id":n["id"],"team":n["team"],"name":n["name"]}))
        .collect::<Vec<_>>();
    if creator {
        check(creator::enabled(&app))?;
        let (version, preview) = creator_preview::projection(&mut s, &d).await?;
        let w = &d["creator"]["work"];
        return s.finish(json!({"creator":true,"id":id,"revision":d["revision"],"cursor":cursor,"events":events,
            "reset":reset,"roles":roles,"steps":GRAPH["steps"],"turns":turns,"version":version,"preview":preview,
            "design":d["creator"]["walkthrough"]["state"],"plan":w["state"],"build":w["build"]["state"],
            "verification":w["evaluation"]["state"]})).await;
    }
    let r = Review::load(&mut s, &d).await?;
    let files: Vec<_> = r
        .log
        .generated
        .values()
        .flat_map(|v| v["files"].as_object().into_iter().flat_map(|m| m.keys()))
        .collect();
    let batch = r
        .log
        .batch
        .as_ref()
        .map(|b| b.view())
        .unwrap_or(Value::Null);
    let eligible = if batch["result"]["verified"] == true
        && app.policy.products.as_ref().is_some_and(|p| p.preview)
    {
        r.verified(&mut s, &d).await?;
        true
    } else {
        false
    };
    let phase: Option<String> = sqlx::query_scalar(
        "SELECT state FROM product_builds WHERE run=$1::uuid AND parent=$2::uuid",
    )
    .bind(&r.log.run)
    .bind(&r.parent)
    .fetch_optional(&mut *s.tx)
    .await
    .map_err(offline)?;
    let delivery = &r.log.workspace["delivery"];
    let draft = std::iter::once(delivery)
        .chain(
            r.log.workspace["deliveries"]
                .as_array()
                .into_iter()
                .flatten()
                .rev(),
        )
        .find(|entry| entry["state"] == "complete" && entry["receipt"]["draft"] == true)
        .map(|entry| &entry["receipt"]["number"]);
    let state = if matches!(delivery["state"].as_str(), Some("granted" | "pending"))
        && delivery["until"].as_u64().is_some_and(|t| t <= now())
    {
        json!("expired")
    } else {
        delivery["state"].clone()
    };
    s.finish(json!({"delivery":{"state":state,"draft":draft},"id":id,"revision":rev,"base":r.base,"version":r.version(),"cursor":cursor,"reset":reset,"events":events,
        "roles":roles,"steps":GRAPH["steps"],"tasks":r.log.graph["nodes"],"turns":turns,"files":files,"build":phase,
        "batch":batch,"preview":r.projection(eligible)})).await
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(in crate::pilot::products) enum Render {
    Claim {
        job: String,
    },
    Complete {
        job: String,
        token: String,
        saved: BTreeMap<String, String>,
        value: i64,
        label: String,
    },
    Fail {
        job: String,
        token: String,
    },
}

pub(in crate::pilot::products) async fn render(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path(id): Path<String>,
    Json(a): Json<Render>,
) -> Api<Json<Value>> {
    let mut s = Session::authenticate(&app, &h, Access::Evaluator).await?;
    let d = s.snapshot(&id).await?;
    let mut r = Review::load(&mut s, &d).await?;
    let target = r.verified(&mut s, &d).await?;
    let input = r.work()?;
    let w = &mut r.log.iteration;
    let job = match &a {
        Render::Claim { job } | Render::Complete { job, .. } | Render::Fail { job, .. } => job,
    };
    check(live(w) && w["target"] == target && w["job"]["id"] == *job)?;
    let kind = field(&w["job"], "kind")?.to_owned();
    let recovery = matches!(kind.as_str(), "trial_restore" | "trial_migrate");
    let saved = match kind.as_str() {
        "trial_restore" | "trial_migrate" => w["backup"]["saved"].clone(),
        "trial_main" => w["main"]["saved"].clone(),
        _ => w["saved"].clone(),
    };
    let reset = kind == "trial_migrate" && w["delta"]["data"] != "preserve";
    let out = if matches!(a, Render::Claim { .. }) {
        check(w["state"] == "pending")?;
        let token: String = sqlx::query_scalar("SELECT gen_random_uuid()::text")
            .fetch_one(&mut *s.tx)
            .await
            .map_err(offline)?;
        w["state"] = json!("working");
        w["job"]["token"] = json!(token);
        w["job"]["until"] = json!(now() + 60);
        json!({"input":input,"harness":target["harness"],"digest":target["digest"],"tree":target["tree"],"dist":target["dist"],"saved":saved,
            "token":token,"press":kind=="trial_press","reset":reset})
    } else {
        let token = match &a {
            Render::Complete { token, .. } | Render::Fail { token, .. } => token,
            _ => return Err(BAD),
        };
        check(
            w["state"] == "working"
                && w["job"]["token"] == *token
                && w["job"]["until"].as_u64().is_some_and(|t| t > now()),
        )?;
        if let Render::Complete {
            saved: next,
            value,
            label,
            ..
        } = &a
        {
            check(
                next.len() <= 1
                    && next.iter().all(|(k, v)| {
                        k.len() <= 64 && !k.is_empty() && v.parse::<i64>() == Ok(*value)
                    })
                    && (0..=120).contains(&label.len())
                    && !label.trim().is_empty()
                    && discovery::permitted(label),
            )?;
            if kind == "trial_press" {
                check(!next.is_empty())?;
            } else if reset {
                check(next.is_empty() && *value == 0)?;
            } else {
                check(saved == json!(next))?;
            }
            if recovery {
                w["branch"] = json!(job);
            }
            if kind == "trial_main" {
                w["branch"] = json!("main");
            }
            w["saved"] = json!(next);
            w["screen"] = json!({"value":value,"label":label});
            w["state"] = json!("ready");
        } else {
            w["state"] = json!("blocked");
        }
        w["job"] = Value::Null;
        json!({"state":w["state"]})
    };
    let state = field(w, "state")?.to_string();
    r.save(&mut s).await?;
    event(
        &mut s,
        &id,
        d["revision"].as_i64().ok_or(BAD)?,
        "uat",
        &state,
        None,
    )
    .await?;
    audit(&mut s.tx, &app.assertion(&h)?.sub, "source.render", job).await?;
    s.finish(out).await
}
