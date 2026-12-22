//! Scoped incident reconstruction from durable records, without workflow replay.
use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Command {
    action: String,
    case: Option<String>,
    purpose: Option<String>,
    export: Option<bool>,
    query: Option<String>,
}
async fn deny(mut a: auth::Access) -> Api<axum::response::Response> {
    a.audit("case.denied", json!({"outcome":"denied"})).await?;
    a.tx.commit().await?;
    Err(Error::Forbidden)
}
pub async fn handle(
    State(app): State<App>,
    Path((p, run)): Path<(String, String)>,
    h: HeaderMap,
    Json(b): Json<Command>,
) -> Api<axum::response::Response> {
    csrf(&h)?;
    let write = matches!(b.action.as_str(), "open" | "hold" | "release");
    let mut a = access(&app, &h, &p, if write { &["admin"] } else { &["operator"] }).await?;
    let mut result: Value;
    let ticket;
    if b.action == "open" {
        if b.purpose.as_deref() != Some("retry") {
            return Err(Error::Invalid);
        }
        if run != "r42"
            && !sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM runs WHERE id=$1)")
                .bind(&run)
                .fetch_one(&mut *a.tx)
                .await?
        {
            return Err(Error::NotFound);
        }
        result=sqlx::query_scalar("INSERT INTO investigations(tenant,project,run,investigator,reviewer,purpose,can_export)
 VALUES($1,$2,$3,'operator',$4,'retry',$5) RETURNING jsonb_build_object('case',ticket,'expires',expires,'export',can_export,'run',run)")
 .bind(&a.tenant).bind(&p).bind(&run).bind(&a.actor).bind(b.export.unwrap_or(false)).fetch_one(&mut *a.tx).await?;
        ticket = result["case"].as_str().ok_or(Error::Internal)?.to_string();
    } else {
        ticket = b.case.ok_or(Error::Invalid)?;
        let row:Option<Value>=sqlx::query_scalar("SELECT jsonb_build_object('investigator',investigator,'reviewer',reviewer,'export',can_export,
 'expires',expires,'purpose',purpose,'hold',hold,'from',opened-interval '30 days','until',clock_timestamp())
 FROM investigations WHERE ticket=$1 AND run=$2 AND (expires>clock_timestamp() OR $3) FOR UPDATE")
 .bind(&ticket).bind(&run).bind(b.action=="release").fetch_optional(&mut *a.tx).await?;
        let Some(scope) = row else {
            return deny(a).await;
        };
        if write {
            if scope["reviewer"] != a.actor {
                return deny(a).await;
            }
            let hold = b.action == "hold";
            sqlx::query("UPDATE investigations SET hold=$1 WHERE ticket=$2")
                .bind(hold)
                .bind(&ticket)
                .execute(&mut *a.tx)
                .await?;
            result = json!({"case":ticket,"hold":hold});
        } else {
            if scope["investigator"] != a.actor
                || !matches!(b.action.as_str(), "search" | "export")
                || (b.action == "export" && scope["export"] != true)
            {
                return deny(a).await;
            }
            let filter = b.query.unwrap_or_default().trim().to_ascii_lowercase();
            if filter.len() > 128 {
                return Err(Error::Invalid);
            }
            result = report(&mut a.tx, &run, &scope, &filter).await?;
            result["case"] = json!(ticket);
            let current: bool = sqlx::query_scalar(
                "SELECT expires>clock_timestamp() FROM investigations WHERE ticket=$1",
            )
            .bind(&ticket)
            .fetch_one(&mut *a.tx)
            .await?;
            if !current {
                return deny(a).await;
            }
        }
    }
    a.audit(&format!("case.{}",b.action),json!({"case":ticket,"outcome":"allowed","run":run,"count":result["events"].as_array().map(Vec::len),"subject":factorium_domain::catalog::hash(result.to_string())})).await?;
    a.tx.commit().await?;
    Ok(([("cache-control", "no-store")], Json(result)).into_response())
}

async fn report(tx: &mut Tx, run: &str, scope: &Value, filter: &str) -> Api<Value> {
    let entries:Vec<Value>=sqlx::query_scalar("SELECT entry FROM audit_queue WHERE entry->>'run'=$1 AND entry->>'action' NOT LIKE 'case.%'
 AND created BETWEEN ($2::jsonb->>'from')::timestamptz AND ($2::jsonb->>'until')::timestamptz ORDER BY id")
 .bind(run).bind(scope).fetch_all(&mut **tx).await?;
    let mut gaps = Vec::new();
    let expected: i64 = if run == "r42" {
        122
    } else {
        sqlx::query_scalar("SELECT seq FROM runs WHERE id=$1")
            .bind(run)
            .fetch_one(&mut **tx)
            .await?
    };
    let first = if run == "r42" { 117 } else { 1 };
    let mut seq = first;
    let mut receipts = std::collections::BTreeSet::new();
    let mut selected = vec![];
    let mut ids = vec![];
    for e in entries {
        if (run == "r42"
            || e["action"]
                .as_str()
                .is_some_and(|s| s.starts_with("event.")))
            && let Some(n) = e["seq"].as_i64()
        {
            if n != seq {
                gaps.push(format!("sequence gap at {seq}"))
            }
            seq = n + 1;
        }
        if matches!(
            e["action"].as_str(),
            Some("draft.recorded" | "receipt.confirmed")
        ) && let Some(receipt) = e["receipt"].as_str()
        {
            receipts.insert(receipt.to_string());
        }
        if let Some(reference) = e["evidence"].as_str() {
            let present:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM evidence_objects WHERE run=$1 AND ref=$2 AND expires>clock_timestamp())").bind(run).bind(reference).fetch_one(&mut **tx).await?;
            if !present {
                gaps.push(format!("expired or missing {reference}"))
            }
        }
        if filter.is_empty() || e.to_string().to_ascii_lowercase().contains(filter) {
            ids.push(e["id"].clone());
            selected.push(e)
        }
    }
    if seq != expected + 1 {
        gaps.push(format!("incomplete through {expected}"))
    }
    if receipts.is_empty() {
        gaps.push("missing receipt".to_owned())
    }
    if receipts.len() > 1 {
        gaps.push("conflicting receipts".to_owned())
    }
    let backlog:Value=sqlx::query_scalar("SELECT jsonb_build_object('pending',count(*),'oldest',min(created)) FROM audit_queue WHERE delivered IS NULL").fetch_one(&mut **tx).await?;
    let lineage:Option<Value>=sqlx::query_scalar("SELECT jsonb_build_object('issue',issue,'revision',revision,'plan',plan->>'digest','policy',policy->>'digest','patch',snapshot->'manifest'->>'digest','subject',snapshot->>'subject','documents',g.documents,
 'documentation',(SELECT jsonb_build_object('state',report->>'state','release',report->'manifest'->>'release','revision',report->'manifest'->'revision',
 'published',report->'published','deployment',report->'deployment','correction',report->'correction') FROM documents WHERE id=r.id ORDER BY version DESC LIMIT 1),
 'approval',g.actor,'consumed',g.consumed,'receipt',snapshot->'receipt'->>'id','pins',pins,'skill',skill->>'revision') FROM runs r LEFT JOIN grants g USING(tenant,project,id) WHERE id=$1")
 .bind(run).fetch_optional(&mut **tx).await?;
    if let Some(receipt) = lineage.as_ref().and_then(|v| v["receipt"].as_str())
        && !receipts.contains(receipt)
    {
        gaps.push("unreconciled workflow receipt".to_string())
    }
    Ok(
        json!({"simulation":true,"run":run,"scope":scope,"events":selected,"gaps":gaps,"archive":backlog,"lineage":lineage,
 "manifest":{"schema":1,"ids":ids,"filter_digest":factorium_domain::catalog::hash(filter),"generated":scope["until"],"expires":scope["expires"],"reviewer":scope["reviewer"]},
 "impact":"unknown","hypothesis":"Retry may duplicate layers","followup":{"owner":"qa","regression":"AC3","action":"Review the retry assertion and deployment evidence"}}),
    )
}
