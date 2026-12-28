//! Consent, leases and sealed local starter receipts. The pilot never executes a project.
use super::*;
use axum::extract::State;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::sync::LazyLock;
const PINS: &str = include_str!("../../../../config/product-starters.json");
static CATALOG: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(PINS).expect("starter pins"));

pub(super) fn pin(app: &App, d: &Value) -> Value {
    let profile = &d["architecture"]["profile"];
    // Keep rehearsal inputs out of the ordinary build broker.
    if profile["id"] == factorium_domain::profiles::LOCAL_WEB || profile["scope"] == "offline-demo"
    {
        return Value::Null;
    }
    if app.policy.products.as_ref().is_some_and(|p| p.generation)
        && profile["planning_only"].is_null()
        && matches!(profile["id"].as_str(), Some("compact" | "workspace"))
        && profile["toolchain"] == json!([CATALOG["image"]])
    {
        json!(hash(PINS))
    } else {
        Value::Null
    }
}

pub(super) fn input(app: &App, d: &Value) -> Api<Value> {
    let r = &d["admission"];
    let pin = pin(app, d);
    check(pin.is_string() && r["subject"]["starter"] == pin && r["state"] == "granted")?;
    let spec = &d["definition"]["spec"];
    let design = &d["design"];
    // No raw notes, evidence, evaluator cases or identities in the generated tree.
    let mut project = json!({
        "title":design["options"]["title"],"screens":design["screens"],
        "entities":spec["entities"],"rules":spec["rules"],
        "store":format!("private-{}",field(r,"digest")?),
        "requirements":spec["items"].as_array().ok_or(BAD)?.iter().filter(|v|v["priority"]=="first")
            .map(|v|json!({"id":v["id"],"action":v["action"],"depends":v["depends"]})).collect::<Vec<_>>()
    });
    if spec["record"].is_object() {
        project["record"] = spec["record"].clone();
    }
    Ok(json!({
        "starter":pin,"profile":d["architecture"]["profile"]["id"],"project":project,
        "command":CATALOG["command"],"image":CATALOG["image"],"network":"none","isolation":"disposable-v1"
    }))
}

pub(in crate::pilot) async fn sweep(c: &mut PgConnection, app: &App) -> Api<()> {
    sqlx::query("SELECT set_config('factorium.product_owner',$1,true)")
        .bind(&app.policy.operator)
        .execute(&mut *c)
        .await
        .map_err(offline)?;
    sqlx::query("UPDATE product_builds b SET preview=NULL,preview_job=NULL,preview_until=NULL,next_render=NULL
        WHERE preview IS NOT NULL AND (preview_until<=clock_timestamp() OR generation<>(SELECT generation FROM pilot_control)
        OR revision IS DISTINCT FROM (SELECT max(revision) FROM discovery_versions v WHERE v.id=b.product AND v.owner=b.owner AND content IS NOT NULL))")
        .execute(&mut *c).await.map_err(offline)?;
    // Source withdrawal and expiry must also purge derived bundles.
    sqlx::query("UPDATE product_builds b SET artifact=NULL,edits=NULL WHERE artifact IS NOT NULL AND NOT EXISTS
      (SELECT 1 FROM discovery_versions v WHERE v.id=b.product AND v.owner=b.owner AND v.revision=b.revision
        AND content IS NOT NULL AND saved>now()-interval '30 days')")
      .execute(&mut *c).await.map_err(offline)?;
    let closed:Vec<String>=sqlx::query_scalar("UPDATE product_builds b SET state='blocked',finished=clock_timestamp(),lease=NULL
        WHERE state IN ('queued','building') AND (deadline<=clock_timestamp()
        OR generation<>(SELECT generation FROM pilot_control)
        OR (attempt>=3 AND heartbeat<=clock_timestamp())
        OR revision IS DISTINCT FROM (SELECT max(revision) FROM discovery_versions v WHERE v.id=b.product AND v.owner=b.owner AND content IS NOT NULL))
        RETURNING run::text").fetch_all(&mut *c).await.map_err(offline)?;
    for run in closed {
        audit(c, "supervisor", "project.fenced", &run).await?;
    }
    Ok(())
}

pub(super) async fn status(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path(id): Path<String>,
) -> Api<Json<Value>> {
    let mut s = Session::begin(&app, &h).await?;
    let d = s.snapshot(&id).await?;
    input(&app, &d)?;
    sweep(&mut s.tx, &app).await?;
    let status:Option<Value>=sqlx::query_scalar("SELECT jsonb_build_object('state',state,'run',run,'attempt',attempt,
        'input',input_hash,'manifest',manifest,'started',received,'finished',finished,'micros',0,'deadline',deadline)
        FROM product_builds WHERE subject=$1 AND product=$2 AND revision=$3")
        .bind(field(&d["admission"],"digest")?).bind(id).bind(d["revision"].as_i64().ok_or(BAD)?)
        .fetch_optional(&mut *s.tx).await.map_err(offline)?;
    s.finish(status.unwrap_or(json!({"state":"ready"}))).await
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    action: String,
    command_id: String,
    expected_revision: i64,
    digest: String,
    run: Option<String>,
}
pub(super) async fn request(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path(id): Path<String>,
    Json(a): Json<Request>,
) -> Api<(S, Json<Value>)> {
    let mut s = Session::begin(&app, &h).await?;
    let d = s.snapshot(&id).await?;
    let work = input(&app, &d)?;
    check(d["revision"] == a.expected_revision && d["admission"]["digest"] == a.digest)?;
    if !uuid(&a.command_id) {
        return Err(BAD);
    }
    sweep(&mut s.tx, &app).await?;
    let owner = &app.policy.operator;
    // The same command namespace covers editing, creation and cancellation.
    let fingerprint = hash(json!(["project-build", id, a]).to_string());
    let inserted=sqlx::query("INSERT INTO product_commands(tenant,project,owner,command_id,fingerprint,product,revision,action)
        VALUES($1,$2,$3,$4::uuid,$5,$6,$7,$8) ON CONFLICT DO NOTHING")
        .bind(&app.policy.tenant).bind(&app.policy.project).bind(owner)
        .bind(&a.command_id).bind(&fingerprint).bind(&id).bind(a.expected_revision).bind(&a.action)
        .execute(&mut *s.tx).await.map_err(offline)?;
    if inserted.rows_affected() == 0 {
        let run: String = sqlx::query_scalar(
            "SELECT b.run::text FROM product_commands c JOIN product_builds b
            ON c.product=b.product AND c.revision=b.revision
            WHERE c.command_id=$1::uuid AND c.fingerprint=$2 AND b.subject=$3",
        )
        .bind(&a.command_id)
        .bind(&fingerprint)
        .bind(&a.digest)
        .fetch_optional(&mut *s.tx)
        .await
        .map_err(offline)?
        .ok_or(S::CONFLICT)?;
        return Ok((
            S::ACCEPTED,
            s.finish(json!({"run":run,"action":a.action,"revision":a.expected_revision}))
                .await?,
        ));
    }
    let run: String = match (a.action.as_str(), a.run) {
        ("create_project", None) => {
            let until = d["admission"]["subject"]["until"].as_i64().ok_or(BAD)?;
            let run:String=sqlx::query_scalar("INSERT INTO product_builds(tenant,project,owner,product,revision,generation,subject,command,input_hash,deadline)
                  SELECT $1,$2,$3,$4,$5,$6,$7,$8::uuid,$9,least(to_timestamp($10),clock_timestamp()+interval '10 minutes')
                  WHERE (SELECT count(*) FROM product_builds WHERE state IN ('queued','building'))<2
                  ON CONFLICT DO NOTHING RETURNING run::text")
                .bind(&app.policy.tenant).bind(&app.policy.project).bind(owner).bind(&id).bind(a.expected_revision)
                .bind(s.generation).bind(&a.digest).bind(&a.command_id).bind(hash(work.to_string())).bind(until as f64)
                .fetch_optional(&mut *s.tx).await.map_err(offline)?.ok_or(S::CONFLICT)?;
            audit(&mut s.tx, owner, "project.queued", &run).await?;
            run
        }
        ("cancel", Some(run)) if uuid(&run) => {
            let result=sqlx::query("UPDATE product_builds SET state='cancelled',finished=clock_timestamp(),lease=NULL,cancellation=$1::uuid
                WHERE subject=$2 AND run=$3::uuid AND state IN ('queued','building')")
                .bind(&a.command_id).bind(&a.digest).bind(&run).execute(&mut *s.tx).await.map_err(offline)?;
            check(result.rows_affected() == 1)?;
            audit(&mut s.tx, owner, "project.cancelled", &run).await?;
            run
        }
        _ => return Err(BAD),
    };
    Ok((
        S::ACCEPTED,
        s.finish(json!({"run":run,"action":a.action,"revision":a.expected_revision}))
            .await?,
    ))
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Operation {
    Next,
    Claim {
        run: String,
    },
    Heartbeat {
        run: String,
        lease: String,
    },
    Fail {
        run: String,
        lease: String,
    },
    Complete {
        run: String,
        lease: String,
        output: Box<Output>,
        bundle: String,
    },
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Output {
    input: String,
    files: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sizes: Option<BTreeMap<String, u64>>,
    commit: String,
    tree: String,
    dist: String,
    bundle: String,
    repeat: String,
    persistence: bool,
}
fn receipt(work: &Value, out: &Output, bundle: &str) -> Api<Value> {
    let mut expected: BTreeMap<String, String> =
        serde_json::from_value(CATALOG["web"].clone()).map_err(offline)?;
    let profile = field(work, "profile")?;
    expected.extend(
        serde_json::from_value::<BTreeMap<String, String>>(CATALOG[profile].clone())
            .map_err(offline)?,
    );
    expected.insert("src/project.json".into(), hash(work["project"].to_string()));
    if let Some(files) = work["patch"]["files"].as_object() {
        for (path, src) in files {
            expected.insert(path.clone(), hash(src.as_str().ok_or(BAD)?));
        }
    }
    let bytes = STANDARD.decode(bundle).map_err(|_| BAD)?;
    check(
        out.input == hash(work.to_string())
            && out.files == expected
            && out.persistence
            && out.repeat == out.dist
            && out.bundle == hash(&bytes)
            && bytes.starts_with(b"# v3 git bundle\n")
            && [&out.dist, &out.tree, &out.commit]
                .iter()
                .all(|v| v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit())),
    )?;
    let source = if work["patch"]["schema"] == "factorium.source.v1" {
        let sizes = out.sizes.as_ref().ok_or(BAD)?;
        check(sizes.keys().eq(out.files.keys()))?;
        let mut files = json!({});
        for (path, digest) in &out.files {
            let trace = &work["patch"]["trace"][path];
            if trace.is_object() {
                check(
                    sizes[path] == work["patch"]["files"][path].as_str().ok_or(BAD)?.len() as u64,
                )?;
            }
            files[path] = json!({"sha256":digest,"bytes":sizes[path],"mode":"100644","origin":if trace.is_object(){"generated"}else{"scaffold"},"provenance":trace});
        }
        json!({"schema":"CandidateV2","profile":profile,"parent":work["patch"]["base"],"tree":out.tree,"files":files,"graph":work["patch"]["graph"]["digest"],"lockfile":out.files["package-lock.json"],"recipe":work["command"],"image":work["image"],"migration":out.files["migrations/001.mjs"],"distribution":out.dist,"verified":false})
    } else {
        Value::Null
    };
    let mut manifest = json!({"schema":"factorium.build.v1","profile":profile,"image":work["image"],"starter":work["starter"],"result":out,"bytes":bytes.len()});
    if source.is_object() {
        manifest["source"] = source;
    } else {
        check(out.sizes.is_none())?
    }
    Ok(manifest)
}

pub(super) async fn broker(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Json(op): Json<Operation>,
) -> Api<Json<Value>> {
    let mut s = Session::authenticate(&app, &h, Access::Builder).await?;
    let policy = app.policy.products.as_ref().ok_or(BAD)?;
    check(policy.generation)?;
    let actor = policy.build_broker.as_deref().ok_or(BAD)?;
    let run = match &op {
        Operation::Next => {
            sweep(&mut s.tx, &app).await?;
            let next:Option<(String,String)>=sqlx::query_as("SELECT run::text,product::text FROM product_builds
                WHERE state='queued' OR (state='building' AND heartbeat<=clock_timestamp() AND attempt<3)
                ORDER BY received LIMIT 1").fetch_optional(&mut *s.tx).await.map_err(offline)?;
            if let Some((run, id)) = next {
                let d = s.snapshot(&id).await?;
                if d["admission"]["checks"]["graph"].is_object() {
                    return s.finish(json!({"run":run,"workflow":"graph-v1"})).await;
                }
                return s.finish(json!({"run":run})).await;
            }
            return s.finish(json!({"run":null})).await;
        }
        Operation::Claim { run }
        | Operation::Heartbeat { run, .. }
        | Operation::Complete { run, .. }
        | Operation::Fail { run, .. } => run.clone(),
    };
    if !uuid(&run) {
        return Err(BAD);
    }
    let row:Value=sqlx::query_scalar("SELECT jsonb_build_object('id',product,'parent',parent,'revision',revision,'digest',subject,'state',state,'input',input_hash,'lease',lease,'live',heartbeat>clock_timestamp()) FROM product_builds
       WHERE run=$1::uuid AND generation=$2 AND (deadline>clock_timestamp() OR state='created')")
       .bind(&run).bind(s.generation).fetch_optional(&mut *s.tx).await.map_err(offline)?.ok_or(S::CONFLICT)?;
    let d = s.snapshot(field(&row, "id")?).await?;
    let work = if row["parent"].is_string() {
        tasks::candidate(&mut s, &d, &run).await?
    } else {
        check(row["digest"] == d["admission"]["digest"])?;
        input(&app, &d)?
    };
    check(row["revision"] == d["revision"] && row["input"] == hash(work.to_string()))?;
    if row["state"] == "created" && matches!(op, Operation::Claim { .. }) {
        return s.finish(json!({"state":"created"})).await;
    }
    if matches!(op, Operation::Claim { .. }) {
        tasks::parallel::capacity(&mut s, Some(&run)).await?;
        let lease:String=sqlx::query_scalar("UPDATE product_builds SET state='building',attempt=attempt+1,
          lease=gen_random_uuid(),heartbeat=clock_timestamp()+interval '10 seconds'
          WHERE run=$1::uuid AND attempt<3 AND (state='queued' OR (state='building' AND heartbeat<=clock_timestamp()))
          RETURNING lease::text").bind(&run).fetch_optional(&mut *s.tx).await.map_err(offline)?.ok_or(S::CONFLICT)?;
        if work["patch"]["schema"] == "factorium.source.v1" {
            tasks::iteration::event(
                &mut s,
                field(&row, "id")?,
                row["revision"].as_i64().ok_or(BAD)?,
                "integration",
                "building",
                None,
            )
            .await?;
        }
        audit(&mut s.tx, actor, "project.claim", &run).await?;
        return s
            .finish(json!({"state":"building","lease":lease,"input":work,"digest":row["input"]}))
            .await;
    }
    check(row["state"] == "building" && row["live"] == true)?;
    let (lease, state, manifest, artifact) = match op {
        Operation::Heartbeat { lease, .. } => (lease, "building", None, None),
        Operation::Fail { lease, .. } => (lease, "blocked", None, None),
        Operation::Complete {
            lease,
            output,
            bundle,
            ..
        } => {
            let manifest = receipt(&work, &output, &bundle)?;
            let sealed = app.vault.seal(&format!("starter/{run}"), &bundle)?;
            (lease, "created", Some(manifest), Some(json!(sealed)))
        }
        _ => return Err(BAD),
    };
    check(row["lease"] == lease)?;
    let result = sqlx::query(
        "UPDATE product_builds SET state=$1,manifest=$2,artifact=$3,
        heartbeat=clock_timestamp()+interval '10 seconds',
        finished=CASE WHEN $1='building' THEN NULL ELSE clock_timestamp() END
        WHERE run=$4::uuid AND heartbeat>clock_timestamp() AND deadline>clock_timestamp()",
    )
    .bind(state)
    .bind(manifest)
    .bind(artifact)
    .bind(&run)
    .execute(&mut *s.tx)
    .await
    .map_err(offline)?;
    check(result.rows_affected() == 1)?;
    if state != "building" {
        if work["patch"]["schema"] == "factorium.source.v1" {
            tasks::iteration::event(
                &mut s,
                field(&row, "id")?,
                row["revision"].as_i64().ok_or(BAD)?,
                "integration",
                state,
                None,
            )
            .await?;
        }
        audit(&mut s.tx, actor, &format!("project.{state}"), &run).await?;
    }
    let mut result = json!({"state":state});
    if state == "created"
        && row["parent"].is_string()
        && policy.evaluator.is_some()
        && work["patch"]["schema"] != "factorium.source.v1"
    {
        result["evaluate"] = row["id"].clone();
    }
    s.finish(result).await
}
pub(super) fn main_digest() -> Value {
    CATALOG["web"]["src/main.tsx"].clone()
}

pub(super) const RUNTIME: &str = "browser-local-v1";
pub(super) fn shell() -> Api<Value> {
    let profiles: Value =
        serde_json::from_str(factorium_domain::profiles::CATALOG).map_err(offline)?;
    check(
        profiles["creator_runtime"]["id"] == RUNTIME
            && profiles["creator_runtime"]["starter"] == hash(PINS)
            && CATALOG[RUNTIME].is_object(),
    )?;
    Ok(CATALOG[RUNTIME].clone())
}
pub(super) fn shell_image() -> Value {
    CATALOG["image"].clone()
}

/// Fixed sandbox operations. A proposal cannot select an image or command.
pub(super) const RECORDS: &str = "browser-records-v2";
const PROFILE: &str = include_str!("../../../../config/product-records.json");
pub(super) fn trial_shell(profile: &Value) -> Api<Value> {
    if profile.is_null() || profile == RUNTIME {
        return shell();
    }
    let p: Value = serde_json::from_str(PROFILE).map_err(offline)?;
    check(
        profile == RECORDS
            && p["id"] == RECORDS
            && p["base"] == hash(PINS)
            && p["files"]["src/records.mjs"]
                == hash(include_bytes!(
                    "../../../../fixtures/product-starters/browser-records-v2/src/records.mjs"
                )),
    )?;
    Ok(p["files"].clone())
}
pub(super) fn trial_recipe(profile: &Value) -> Value {
    if profile == RECORDS {
        return json!({"schema":"source.tools.v2","runtime":RECORDS,"starter":hash(PROFILE),"image":shell_image(),"network":"none","test":"domain","build":"browser"});
    }
    json!({"schema":"source.tools.v2","runtime":RUNTIME,"starter":hash(PINS),
        "image":shell_image(),"network":"none","test":"domain","build":"browser"})
}
