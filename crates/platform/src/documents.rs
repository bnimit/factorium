//! Append-only fixture pages. Observation commands never call a publishing service.
use super::*;
use factorium_domain::catalog::hash;
const GUIDE: &str = "In the synthetic editor, fix Feature 3 and choose Retry. Focus returns to the control. A failed import leaves no layer. Retrying creates exactly one.";
fn manifest(rev: i64, parent: &Value, patch: &Value) -> Value {
    let guide = if rev == 3 {
        format!("{GUIDE} If the error persists, check the input before retrying again.")
    } else {
        GUIDE.into()
    };
    json!({"id":"retry","revision":rev,"parent":parent,"project":intake::PROJECT,"locale":"en","visibility":"internal",
 "release":"fixture-5","candidate":5,"patch":patch["digest"],"checks":patch["tests"],"criteria":["AC3"],"owner":"docs",
 "impact":"Retry behavior affects editors and support. English fixture only.","channel":"preview",
 "pages":[
 {"path":"decision.md","audience":"product","text":"AC3 requires atomic import instead of incremental layer creation. Human usability remains unassessed."},
 {"path":"guide.md","audience":"editor","text":guide},
 {"path":"reference.md","audience":"engineering","text":"import(layers, 7, false) leaves zero layers. Repeating import(layers, 7, true) leaves one. Editor access required. No schema or configuration change."},
 {"path":"release.md","audience":"support","text":"Fixture 5 preview only. Retry restores focus. Availability and customer impact remain unknown."},
 {"path":"runbook.md","audience":"on-call","text":"On duplicate layers stop retries, inspect AC3 proof and escalate to QA. After rollback flag the guide and verify the previous release."}]})
}
async fn append(tx: &mut Tx, id: &str, actor: &str, r: &Value) -> Api<()> {
    let v = r["version"].as_i64().ok_or(Error::Internal)?;
    sqlx::query("INSERT INTO documents(tenant,project,id,version,report) VALUES($1,$2,$3,$4,$5)")
        .bind(intake::TENANT)
        .bind(intake::PROJECT)
        .bind(id)
        .bind(v)
        .bind(r)
        .execute(&mut **tx)
        .await?;
    sqlx::query("INSERT INTO audit(tenant,project,actor,action,detail) VALUES($1,$2,$3,'document.changed',$4)")
 .bind(intake::TENANT).bind(intake::PROJECT).bind(actor).bind(json!({"run":id,"state":r["state"],"digest":r["digest"],"version":v,"candidate":r["manifest"]["candidate"],"receipt":match r["state"].as_str(){Some("published")=>&r["published"]["receipt"],Some("deployed")=>&r["deployment"]["receipt"],_=>&Value::Null}})).execute(&mut **tx).await?;
    Ok(())
}
pub async fn prepare(tx: &mut Tx, run: &factorium_experiment::state::Run) -> Api<()> {
    let ready:bool=sqlx::query_scalar("SELECT verified_base(r) AND NOT EXISTS(SELECT 1 FROM documents WHERE id=r.id) FROM runs r WHERE id=$1").bind(&run.id).fetch_one(&mut **tx).await?;
    if !ready {
        return Ok(());
    }
    let old = json!({"id":"retry","revision":1,"candidate":4,"release":"fixture-4","evidence":"proof_17","impact":"Failed AC3 example. Guide requires retest."});
    let prior = hash(old.to_string());
    append(
        tx,
        &run.id,
        "docs",
        &json!({"version":1,"state":"stale","manifest":old,"digest":prior}),
    )
    .await?;
    // Fixed text uses exactly the two examples exercised by the independent F14 job.
    let patch = run.manifest.as_ref().ok_or(Error::Internal)?;
    if patch["tests"] != factorium_experiment::evaluator() {
        return Err(Error::Conflict);
    }
    let m = manifest(2, &json!(prior), patch);
    append(tx,&run.id,"automation",&json!({"version":2,"state":"verified","manifest":m,"digest":hash(m.to_string()),"reviewer":"automation","published":null})).await
}
async fn latest(tx: &mut Tx, id: &str) -> Api<Value> {
    sqlx::query_scalar("SELECT report FROM documents WHERE id=$1 ORDER BY version DESC LIMIT 1")
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(Error::NotFound)
}
async fn history(tx: &mut Tx, id: &str, r: &mut Value) -> Api<()> {
    let rows:Vec<Value>=sqlx::query_scalar("SELECT report||jsonb_build_object('candidate',report->'manifest'->'candidate','at',created) FROM documents WHERE id=$1 ORDER BY version").bind(id).fetch_all(&mut **tx).await?;
    r["history"] = json!(rows);
    Ok(())
}
pub async fn read(
    State(app): State<App>,
    Path((p, id)): Path<(String, String)>,
    h: HeaderMap,
) -> Api<Json<Value>> {
    let mut a = access(&app, &h, &p, &[]).await?;
    let mut r = latest(&mut a.tx, &id).await?;
    history(&mut a.tx, &id, &mut r).await?;
    Ok(Json(r))
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    action: String,
    key: String,
    version: i64,
    digest: Option<String>,
    candidate: Option<String>,
    release: Option<String>,
}
pub async fn apply(
    State(app): State<App>,
    Path((p, id)): Path<(String, String)>,
    h: HeaderMap,
    Json(b): Json<Change>,
) -> Api<Json<Value>> {
    csrf(&h)?;
    let role = match b.action.as_str() {
        "revise" => "editor",
        "verify" => "approver",
        "deploy" | "rollback" => "operator",
        "publish" => "admin",
        _ => return Err(Error::Invalid),
    };
    let mut a = access(&app, &h, &p, &[role]).await?;
    let req = json!({"document":id,"change":b});
    if let Some(v) = a.previous(&b.key, &req).await? {
        return Ok(Json(v));
    }
    sqlx::query("SELECT 1 FROM projects WHERE open FOR SHARE")
        .fetch_optional(&mut *a.tx)
        .await?
        .ok_or(Error::Conflict)?;
    let (snapshot, control, valid): (Value, String, bool) = sqlx::query_as(
        "SELECT snapshot,control,verified_base(r) FROM runs r WHERE id=$1 FOR UPDATE",
    )
    .bind(&id)
    .fetch_optional(&mut *a.tx)
    .await?
    .ok_or(Error::NotFound)?;
    let mut r = latest(&mut a.tx, &id).await?;
    if r["version"] != b.version {
        return Err(Error::Conflict);
    }
    let waiting = valid && control == "running" && snapshot["phase"] == "waiting";
    let patch = &snapshot["manifest"];
    let receipt = snapshot["phase"] == "completed"
        && snapshot["receipt"]["id"].is_string()
        && r["digest"] == json!(b.digest)
        && r["manifest"]["patch"] == json!(b.candidate)
        && r["manifest"]["release"] == json!(b.release)
        && patch["digest"] == json!(b.candidate);
    match b.action.as_str() {
        "revise" if waiting && b.version == 2 => {
            let m = manifest(3, &r["digest"], patch);
            r = json!({"state":"stale","manifest":m,"digest":hash(m.to_string()),"author":a.actor,"published":null});
        }
        "verify" if waiting && b.version == 3 && r["author"] != a.actor => {
            let patches = serde_json::from_value::<Vec<factorium_experiment::state::Patch>>(
                snapshot["patches"].clone(),
            )
            .map_err(|_| Error::Conflict)?;
            let rid = id.clone();
            let proof =
                tokio::task::spawn_blocking(move || factorium_experiment::verify(&rid, &patches))
                    .await
                    .map_err(|_| Error::Internal)?
                    .map_err(|_| Error::Conflict)?;
            if proof != *patch
                || manifest(3, &r["manifest"]["parent"], &proof) != r["manifest"]
                || hash(r["manifest"].to_string()) != r["digest"]
            {
                return Err(Error::Conflict);
            }
            r["reviewer"] = json!(a.actor);
            r["state"] = json!("verified");
        }
        "deploy" if receipt && valid && r["state"] == "verified" => {
            r["state"] = json!("deployed");
            r["deployment"] = json!({"receipt":format!("simulation-deploy-{id}"),"actor":a.actor,"candidate":b.candidate,"release":b.release,"environment":"fixture","digest":b.digest});
        }
        "publish"
            if receipt
                && valid
                && r["state"] == "deployed"
                && r["deployment"]["digest"] == r["digest"] =>
        {
            r["state"] = json!("published");
            r["published"] = json!({"receipt":format!("simulation-preview-{id}"),"actor":a.actor,"channel":"preview","revision":r["manifest"]["revision"],"digest":r["digest"],"release":b.release});
        }
        "rollback" if receipt && matches!(r["state"].as_str(), Some("deployed" | "published")) => {
            r["state"] = json!("stale");
            r["correction"] = json!("docs");
            r["deployment"] = Value::Null;
        }
        _ => return Err(Error::Conflict),
    }
    r["version"] = json!(b.version + 1);
    append(&mut a.tx, &id, &a.actor, &r).await?;
    sqlx::query("UPDATE runs SET version=version+1 WHERE id=$1")
        .bind(&id)
        .execute(&mut *a.tx)
        .await?;
    history(&mut a.tx, &id, &mut r).await?;
    a.finish(&b.key, req, r).await
}
