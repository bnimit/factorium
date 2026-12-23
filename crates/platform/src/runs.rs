use super::*;
use axum::{
    extract::Query,
    response::sse::{Event, Sse},
};
use factorium_domain::PROFILE;
use factorium_experiment::{QUEUE, state::Run, workflow::PilotWorkflow};
use intake::{PROJECT, TENANT};
use std::{convert::Infallible, time::Duration};
use temporalio_client::{Client, WorkflowIdReusePolicy, WorkflowStartOptions};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Start {
    key: String,
    expected: i64,
    reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    evidence: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    profile: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    risk: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cohort: Option<String>,
}

pub async fn start(
    State(app): State<App>,
    Path(project): Path<String>,
    headers: HeaderMap,
    Json(body): Json<Start>,
) -> Api<impl IntoResponse> {
    csrf(&headers)?;
    let mut a = access(&app, &headers, &project, &["operator"]).await?;
    if body.reason.trim().is_empty() || body.reason.len() > 512 {
        return Err(Error::Invalid);
    }
    let evidence = body.evidence.as_deref().unwrap_or("complete");
    if !matches!(evidence, "complete" | "missing" | "disputed") {
        return Err(Error::Invalid);
    }
    let request = json!({"start":body});
    if let Some(result) = a.previous(&body.key, &request).await? {
        return Ok((StatusCode::ACCEPTED, Json(result)));
    }
    let profile: Value = serde_json::from_str(PROFILE).map_err(|_| Error::Internal)?;
    sqlx::query("SELECT open FROM projects FOR UPDATE")
        .execute(&mut *a.tx)
        .await?;
    let snapshot: Option<Value> = sqlx::query_scalar(
        "SELECT snapshot FROM projects JOIN work_items USING(tenant,project)
        JOIN revisions USING(tenant,project,issue,revision) WHERE open AND revision=$1",
    )
    .bind(body.expected)
    .fetch_optional(&mut *a.tx)
    .await?;
    if a.tenant != TENANT || project != PROJECT || snapshot.as_ref() != Some(&profile["issue"]) {
        return Err(Error::Conflict);
    }
    let policy = policy::active(&mut a.tx).await?;
    let route = body.profile.as_deref().unwrap_or("feature");
    let risk = body.risk.as_deref().unwrap_or("isolated_fixture");
    let pins: Value = sqlx::query_scalar("SELECT jsonb_object_agg(role,active) FROM agent_heads")
        .fetch_one(&mut *a.tx)
        .await?;
    let skill: Option<Value> =
        sqlx::query_scalar("SELECT certificate FROM skills WHERE state='active' AND $1='feature'")
            .bind(route)
            .fetch_optional(&mut *a.tx)
            .await?;
    let mut inputs = json!({"policy":policy["digest"],"cap":policy["cap"],"issue":body.expected,"evidence":evidence,"roles":pins,"skill":skill});
    if let Some(pin) = improvements::select(&mut a.tx, route, body.cohort.as_deref()).await? {
        inputs["correction"] = json!(pin);
        if body.cohort.is_some() {
            inputs["cohort"] = json!("internal");
        }
    }
    let Ok(plan) =
        factorium_domain::catalog::plan(&factorium_domain::catalog::GRAPH, route, risk, inputs)
    else {
        a.audit("rule.denied",json!({"rule":"C1","owner":"project_admin","reason":"unapproved route, risk or budget","policy":policy["digest"]})).await?;
        a.tx.commit().await?;
        return Err(Error::Invalid);
    };
    let id:String=sqlx::query_scalar("INSERT INTO runs(tenant,project,issue,revision,owner,pins,evidence_case,policy,cap,skill,plan)
        SELECT tenant,project,issue,revision,$1,$2,$3,$4,$5,$6,$7 FROM work_items RETURNING id")
        .bind(&a.actor).bind(&pins).bind(evidence).bind(&policy).bind(policy["cap"].as_i64()).bind(&skill).bind(&plan)
        .fetch_one(&mut *a.tx).await?;
    let result = json!({"id":id,"url":format!("/v1/projects/{project}/runs/{id}")});
    a.audit(
        "run.requested",
        json!({"id":id,"command":body,"plan":plan["digest"],"policy":policy["digest"]}),
    )
    .await?;
    a.emit("run.requested", result.clone()).await?;
    Ok((
        StatusCode::ACCEPTED,
        a.finish(&body.key, request, result).await?,
    ))
}

pub async fn scoped(db: &PgPool) -> Api<Tx> {
    let mut tx = db.begin().await?;
    auth::scope(&mut tx, TENANT, PROJECT).await?;
    Ok(tx)
}

async fn poll_once(db: &PgPool, client: &Client) -> Api<()> {
    let mut tx = scoped(db).await?;
    let pending:Vec<(String,i64,String)>=sqlx::query_as("SELECT id,seq,CASE WHEN id LIKE 'factory-%' THEN CASE WHEN seq=0 THEN 'factory/'||jsonb_build_object('brief',(SELECT v.snapshot FROM revisions v WHERE v.issue=runs.issue AND v.revision=runs.revision),'issue',issue,'plan',plan)::text ELSE '' END WHEN plan IS NULL THEN 'repair/'||evidence_case ELSE 'plan/'||(plan->>'profile')||'/'||(plan->>'digest')||'/'||evidence_case END FROM runs WHERE (seq>0 OR EXISTS(SELECT 1 FROM projects WHERE open)) AND snapshot->>'phase' NOT IN ('completed','blocked','cancelled') ORDER BY observed NULLS FIRST")
        .fetch_all(&mut *tx).await?;
    tx.commit().await?;
    for (id, seq, evidence) in pending {
        // The stable ID reconciles an uncertain start against the same Temporal history.
        if seq == 0 {
            let _ = tokio::time::timeout(
                Duration::from_secs(3),
                client.start_workflow(
                    PilotWorkflow::run,
                    (PROFILE.to_owned(), evidence),
                    WorkflowStartOptions::new(QUEUE, id.clone())
                        .id_reuse_policy(WorkflowIdReusePolicy::RejectDuplicate)
                        .build(),
                ),
            )
            .await;
        }
        let handle = client.get_workflow_handle::<PilotWorkflow>(id.clone());
        let Ok(Ok(view)) = tokio::time::timeout(
            Duration::from_secs(3),
            handle.query(PilotWorkflow::snapshot, (), Default::default()),
        )
        .await
        else {
            continue;
        };
        if view.id == id && view.project == PROJECT && view.simulation && view.revision == 1 {
            project_run(db, &view).await?;
            if view.phase == "waiting"
                && let Some(subject) = &view.subject
            {
                control::dispatch(db, client, &id, subject).await?;
            }
        }
    }
    Ok(())
}

async fn project_run(db: &PgPool, run: &Run) -> Api<()> {
    let mut tx = scoped(db).await?;
    let (seq, old): (i64, Value) =
        sqlx::query_as("SELECT seq,snapshot FROM runs WHERE id=$1 FOR UPDATE")
            .bind(&run.id)
            .fetch_one(&mut *tx)
            .await?;
    let events = &run.events;
    if !events.starts_with(old["events"].as_array().ok_or(Error::Internal)?) || events.is_empty() {
        return Err(Error::Conflict);
    }
    for (i, e) in events.iter().enumerate().skip(seq as usize) {
        if e["seq"] != i + 1 || e["run"] != run.id {
            return Err(Error::Conflict);
        }
        sqlx::query("INSERT INTO events VALUES($1,$2,$3,$4,$5)")
            .bind(TENANT)
            .bind(PROJECT)
            .bind(&run.id)
            .bind((i + 1) as i64)
            .bind(e)
            .execute(&mut *tx)
            .await?;
    }
    if seq == 0 {
        sqlx::query(
            "UPDATE outbox SET delivered=now() WHERE topic='run.requested' AND payload->>'id'=$1",
        )
        .bind(&run.id)
        .execute(&mut *tx)
        .await?;
    }
    if events.len() as i64 > seq
        && matches!(run.phase.as_str(), "completed" | "cancelled" | "blocked")
    {
        if let Some(brief) = run
            .discovery
            .last()
            .filter(|v| v["role"] == "product" && v["status"] == "blocked")
        {
            sqlx::query("INSERT INTO audit(tenant,project,actor,action,detail) VALUES($1,$2,'product','discovery.escalated',$3)")
             .bind(TENANT).bind(PROJECT).bind(json!({"run":run.id,"owner":brief["owner"],"questions":brief["questions"],"refs":brief["evidence_refs"]})).execute(&mut *tx).await?;
        }
        let action = if run.receipt.is_some() {
            "receipt.confirmed"
        } else {
            "run.closed"
        };
        sqlx::query(
            "INSERT INTO audit(tenant,project,actor,action,detail) VALUES($1,$2,'relay',$3,$4)",
        )
        .bind(TENANT)
        .bind(PROJECT)
        .bind(action)
        .bind(json!({"run":run.id,"receipt":run.receipt,"phase":run.phase,"seq":events.len()}))
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE outbox SET delivered=now() WHERE topic='control.changed' AND payload->>'id'=$1",
        )
        .bind(&run.id)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query("UPDATE runs SET version=version+CASE WHEN seq<>$2 THEN 1 ELSE 0 END,
        expires=CASE WHEN $3::jsonb->>'phase'='waiting' THEN CASE WHEN snapshot->>'subject' IS DISTINCT FROM $3::jsonb->>'subject' THEN now()+interval '15 minutes' ELSE coalesce(expires,now()+interval '15 minutes') END ELSE expires END,
        changed=CASE WHEN seq<>$2 THEN now() ELSE changed END, seq=$2,snapshot=$3,observed=now() WHERE id=$1")
        .bind(&run.id).bind(events.len() as i64).bind(json!(run)).execute(&mut *tx).await?;
    if run.phase == "waiting" && run.manifest.is_some() {
        documents::prepare(&mut tx, run).await?;
    }
    tx.commit().await?;
    Ok(())
}

pub async fn relay(db: PgPool) {
    loop {
        if let Ok(client) = factorium_experiment::client().await {
            loop {
                if poll_once(&db, &client).await.is_err()
                    || improvements::monitor(&db).await.is_err()
                {
                    eprintln!("projection deferred")
                }
                tokio::time::sleep(Duration::from_millis(400)).await;
            }
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

async fn read(app: &App, h: &HeaderMap, p: &str, id: &str) -> Api<Value> {
    let mut a = access(app, h, p, &[]).await?;
    let mut view:Value=sqlx::query_scalar("SELECT snapshot || jsonb_build_object( 'id',id,'brief',(SELECT v.snapshot FROM revisions v JOIN factory_projects USING(tenant,project,issue,revision) WHERE v.issue=r.issue),'reviews',(SELECT coalesce(jsonb_agg(jsonb_build_object('gate',gate,'subject',subject,'actor',actor,'action',action,'reason',reason,'created',created) ORDER BY created),'[]') FROM factory_reviews WHERE id=r.id),'pins',pins,'plan',r.plan,'policy',r.policy,'skill',r.skill,'checks',(SELECT coalesce(jsonb_agg(verdict ORDER BY operation),'[]') FROM calls WHERE id=r.id AND verdict IS NOT NULL),'contexts',(SELECT coalesce(jsonb_agg(context ORDER BY operation),'[]') FROM calls WHERE id=r.id AND context IS NOT NULL),'cost',(SELECT jsonb_build_object('settled',coalesce(sum(billed),0)+coalesce((SELECT spent FROM trials WHERE id=r.id),0),'reserved',coalesce(sum(maximum) FILTER(WHERE billed IS NULL),0)+coalesce((SELECT committed-spent FROM trials WHERE id=r.id),0),'cap',r.cap) FROM calls c WHERE c.id=r.id),'seq',seq,'changed',changed,'version',r.version,'control',control,'reason',reason,'acted_by',acted_by,'expires',expires,'owner',owner,
      'documents',(SELECT report->>'digest' FROM documents WHERE id=r.id ORDER BY version DESC LIMIT 1),'open',p.open,'generation',p.version,'eligible',expires>clock_timestamp() AND verified_candidate(r) AND EXISTS(SELECT 1 FROM work_items w WHERE w.issue=r.issue AND w.revision=r.revision),
      'fresh',coalesce(observed>now()-interval '30 seconds',false) OR snapshot->>'phase' IN ('completed','blocked','cancelled'))
       FROM runs r JOIN projects p USING(tenant,project) WHERE id=$1")
        .bind(id).fetch_optional(&mut *a.tx).await?.ok_or(Error::NotFound)?;
    if !view["brief"].is_null() && a.role == "viewer" {
        return Err(Error::Forbidden);
    }
    view["role"] = json!(a.role);
    Ok(view)
}

pub async fn snapshot(
    State(app): State<App>,
    Path((project, id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Api<Json<Value>> {
    Ok(Json(read(&app, &headers, &project, &id).await?))
}

#[derive(Deserialize)]
pub struct Cursor {
    after: Option<usize>,
}

pub async fn events(
    State(app): State<App>,
    Path((project, id)): Path<(String, String)>,
    Query(query): Query<Cursor>,
    headers: HeaderMap,
) -> Api<impl IntoResponse> {
    let mut cursor = match headers.get("last-event-id") {
        Some(v) => v
            .to_str()
            .ok()
            .and_then(|s| s.parse().ok())
            .ok_or(Error::Invalid)?,
        None => query.after.unwrap_or(0),
    };
    let mut view = read(&app, &headers, &project, &id).await?;
    if cursor > view["seq"].as_u64().unwrap_or(0) as usize {
        return Err(Error::Conflict);
    }
    let stream = async_stream::stream! {
        while let Some(events)=view["events"].as_array(){
            for e in events.iter().skip(cursor){
                cursor+=1;
                yield Ok::<_,Infallible>(Event::default().id(cursor.to_string()).data(e.to_string()));
            }
            yield Ok(Event::default().event("sync").data(view.to_string()));
            tokio::time::sleep(Duration::from_secs(1)).await;
            match read(&app,&headers,&project,&id).await{
                Ok(v)=>view=v,
                Err(Error::Forbidden|Error::Unauthorized)=>{yield Ok(Event::default().event("revoked").data("{}"));break},
                Err(_)=>break
            }
        }
    };
    Ok(Sse::new(stream))
}
