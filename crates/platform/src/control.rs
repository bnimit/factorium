use super::*;
use factorium_experiment::{
    state::{Choice, Decision},
    workflow::PilotWorkflow,
};
use temporalio_client::Client;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Command {
    key: String,
    expected: i64,
    subject: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    documents: Option<String>,
    action: String,
    reason: String,
}
type Reply = Api<(StatusCode, Json<Value>)>;

pub async fn command(
    State(app): State<App>,
    Path((project, id)): Path<(String, String)>,
    h: HeaderMap,
    Json(body): Json<Command>,
) -> Reply {
    if !matches!(body.action.as_str(), "pause" | "resume" | "cancel") {
        return Err(Error::Invalid);
    }
    apply(&app, &h, &project, &id, body, &["operator", "admin"]).await
}
pub async fn decision(
    State(app): State<App>,
    Path((project, id)): Path<(String, String)>,
    h: HeaderMap,
    Json(body): Json<Command>,
) -> Reply {
    if !matches!(body.action.as_str(), "approve" | "reject") {
        return Err(Error::Invalid);
    }
    apply(&app, &h, &project, &id, body, &["approver"]).await
}

async fn apply(
    app: &App,
    h: &HeaderMap,
    p: &str,
    id: &str,
    body: Command,
    roles: &[&str],
) -> Reply {
    csrf(h)?;
    let mut a = access(app, h, p, roles).await?;
    if id.starts_with("factory-") {
        return Err(Error::Invalid);
    }
    if body.reason.trim().is_empty()
        || body.reason.len() > 512
        || !body
            .key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err(Error::Invalid);
    }
    let action = body.action.as_str();
    let (control, status) = match action {
        "pause" => ("paused", StatusCode::OK),
        "resume" => ("running", StatusCode::OK),
        _ => (action, StatusCode::ACCEPTED),
    };
    let request = json!({"run":id,"command":body});
    if let Some(result) = a.previous(&body.key, &request).await? {
        return Ok((status, Json(result)));
    }
    let (open, generation): (bool, i64) =
        sqlx::query_as("SELECT open,version FROM projects FOR SHARE")
            .fetch_one(&mut *a.tx)
            .await?;
    let current:Option<Value>=sqlx::query_scalar("SELECT jsonb_build_object('owner',owner,'version',version,
        'documents',(SELECT report->>'digest' FROM documents WHERE id=r.id ORDER BY version DESC LIMIT 1),'subject',snapshot->>'subject','control',control,'phase',snapshot->>'phase',
        'eligible',expires>clock_timestamp() AND verified_candidate(r) AND observed>now()-interval '30 seconds'
        AND EXISTS(SELECT 1 FROM work_items w WHERE w.issue=r.issue AND w.revision=r.revision))
        FROM runs r WHERE id=$1 FOR UPDATE")
        .bind(id).fetch_optional(&mut *a.tx).await?;
    let r = current.ok_or(Error::NotFound)?;
    let independent = roles != ["approver"] || r["owner"] != a.actor;
    let allowed = r["phase"] == "waiting"
        && r["subject"] == body.subject
        && r["version"] == body.expected
        && (action != "approve"
            || (body.documents.is_some() && r["documents"] == json!(body.documents)))
        && match action {
            "cancel" => r["control"] == "running" || r["control"] == "paused",
            "pause" => r["control"] == "running",
            "resume" => r["control"] == "paused" && open && r["eligible"] == true,
            _ => r["control"] == "running" && open && r["eligible"] == true,
        };
    let audit = json!({"run":id,"command":{"key":body.key,"action":body.action,"expected":body.expected,"subject":if allowed&&independent{Some(&body.subject)}else{None},"documents":if allowed&&independent{body.documents.as_ref()}else{None}},"rule":"fixture.review.v1","project_version":generation,
                     "actor":a.actor,"outcome":if allowed&&independent{"accepted"}else{"denied"}});
    if !allowed || !independent {
        a.audit("control.denied", audit).await?;
        a.tx.commit().await?;
        return Err(if independent {
            Error::Conflict
        } else {
            Error::Forbidden
        });
    }
    let version: i64 = sqlx::query_scalar(
        "UPDATE runs SET control=$1,version=version+1,reason=$2,acted_by=$4 WHERE id=$3 RETURNING version",
    )
    .bind(control)
    .bind(&body.reason)
    .bind(id).bind(&a.actor).fetch_one(&mut *a.tx)
    .await?;
    if action == "approve" {
        sqlx::query("INSERT INTO grants(tenant,project,id,subject,actor,key,project_version,expires,documents)
            SELECT tenant,project,id,$1,$2,$3,$4,least(expires,clock_timestamp()+interval '60 seconds'),$6
            FROM runs WHERE id=$5")
            .bind(&body.subject).bind(&a.actor).bind(&body.key).bind(generation).bind(id).bind(&body.documents)
            .execute(&mut *a.tx).await?;
    }
    let result = json!({"id":id,"key":body.key,"version":version,"control":control,
        "url":format!("/v1/projects/{p}/commands/{}",body.key)});
    a.audit(action, audit).await?;
    a.emit("control.changed", result.clone()).await?;
    Ok((status, a.finish(&body.key, request, result).await?))
}

pub async fn status(
    State(app): State<App>,
    Path((p, key)): Path<(String, String)>,
    h: HeaderMap,
) -> Api<Json<Value>> {
    let mut a = access(&app, &h, &p, &[]).await?;
    let value: Value = sqlx::query_scalar(
        "SELECT c.result || jsonb_build_object('status',
        CASE WHEN c.result->>'control' IN ('paused','running') THEN 'confirmed'
             WHEN snapshot->>'phase' IN ('completed','blocked','cancelled') THEN snapshot->>'phase'
             ELSE 'pending' END,'receipt',snapshot->'receipt')
        FROM commands c JOIN runs r USING(tenant,project)
        WHERE c.actor=$1 AND c.key=$2 AND r.id=c.result->>'id'",
    )
    .bind(a.actor)
    .bind(key)
    .fetch_optional(&mut *a.tx)
    .await?
    .ok_or(Error::NotFound)?;
    Ok(Json(value))
}

// A stored decision survives a lost Update response. The workflow's own
// subject check and the worker's one-use grant are independent backstops.
pub async fn dispatch(db: &PgPool, client: &Client, id: &str, subject: &str) -> Api<()> {
    let mut tx = runs::scoped(db).await?;
    let action: Option<(String, String, bool)> = if id.starts_with("factory-") {
        sqlx::query_as("SELECT f.action, f.actor, coalesce(p.open AND p.version=f.generation AND m.role='approver' AND r.owner<>f.actor AND r.expires>clock_timestamp(),false)
    FROM factory_reviews f JOIN runs r USING(tenant,project,id) JOIN projects p USING(tenant,project)
    LEFT JOIN memberships m ON m.tenant=f.tenant AND m.project=f.project AND m.actor=f.actor
    WHERE f.id=$1 AND f.subject=$2 AND r.snapshot->>'subject'=f.subject")
    .bind(id).bind(subject).fetch_optional(&mut *tx).await?
    } else {
        sqlx::query_as(
            "SELECT control,acted_by,EXISTS(
        SELECT 1 FROM grants g JOIN projects p USING(tenant,project)
        JOIN memberships m USING(tenant,project,actor)
        JOIN work_items w USING(tenant,project)
        WHERE g.id=r.id AND g.subject=$2 AND g.expires>clock_timestamp()
        AND g.project_version=p.version AND p.open AND m.role='approver'
        AND w.issue=r.issue AND w.revision=r.revision AND verified_candidate(r))
        FROM runs r WHERE id=$1 AND control IN ('approve','cancel','reject')",
        )
        .bind(id)
        .bind(subject)
        .fetch_optional(&mut *tx)
        .await?
    };
    tx.commit().await?;
    let Some((action, actor, valid)) = action else {
        return Ok(());
    };
    let choice = if action == "approve" && valid {
        Choice::Approve
    } else {
        Choice::Cancel
    };
    let cmd = Decision {
        tenant: intake::TENANT.into(),
        actor: if id.starts_with("factory-") {
            if action == "approve" && valid {
                "fixture_maintainer".into()
            } else {
                "fixture_relay".into()
            }
        } else if action == "approve" && !valid {
            "fixture_relay".into()
        } else {
            // Registered operators can cancel only after the database role check.
            if actor.starts_with("user-") && action == "cancel" {
                "fixture_operator".into()
            } else {
                format!("fixture_{actor}")
            }
        },
        subject: subject.into(),
        choice,
    };
    let handle = client.get_workflow_handle::<PilotWorkflow>(id.to_owned());
    let _ = tokio::time::timeout(
        std::time::Duration::from_secs(4),
        handle.execute_update(PilotWorkflow::decide, cmd, Default::default()),
    )
    .await;
    Ok(())
}
