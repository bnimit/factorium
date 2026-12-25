//! The public ledger contains opaque references only. The outbox holds sealed projections.
use super::*;
pub(super) mod book;
use factorium_domain::discovery::{Candidate, text as safe, uuid};
use std::time::Duration;

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
enum Action {
    Book {
        command: Value,
    },
    List,
    Preview {
        key: String,
        provider: String,
        text: String,
    },
    Submit {
        key: String,
        provider: String,
        text: String,
        digest: String,
        consent: bool,
    },
    Approve {
        digest: String,
    },
    Reject {
        digest: String,
    },
    Withdraw {
        digest: String,
    },
    Settle {
        digest: String,
        charged: i64,
        evidence: String,
    },
}
fn seal(app: &App, label: &str, v: &Value) -> Api<Value> {
    Ok(json!(app.vault.seal(label, &v.to_string())?))
}
fn open(app: &App, label: &str, v: &Value) -> Api<Value> {
    let sealed = serde_json::from_value(v.clone()).map_err(offline)?;
    serde_json::from_str(&app.vault.open(label, &sealed)?).map_err(offline)
}
pub(super) fn permitted(note: &str) -> bool {
    safe(note, 4096)
        && !note.contains('@')
        && !note
            .split_whitespace()
            .any(|s| s.chars().filter(char::is_ascii_digit).count() >= 7)
        && ![
            "password",
            "private key",
            "api_key",
            "access_token",
            "authorization:",
            "https://",
            "http://",
        ]
        .iter()
        .any(|s| note.to_ascii_lowercase().contains(s))
}
struct Plan {
    digest: String,
    subject: Value,
    envelope: Value,
    evidence: String,
    transport: Provider,
    maximum: i64,
}
fn plan(
    app: &App,
    settings: &Settings,
    generation: i64,
    key: &str,
    provider: &str,
    note: &str,
) -> Api<Plan> {
    if !uuid(key) || !permitted(note) {
        return Err(S::UNPROCESSABLE_ENTITY);
    }
    let src = json!({"evidence":note});
    let (tariff, transport, selection) = settings.route(app, "intake", provider, None, &src)?;
    let evidence = json!({"untrusted_note":note}).to_string();
    let envelope = transport
        .discovery_envelope(&evidence)
        .map_err(|_| S::UNPROCESSABLE_ENTITY)?;
    let maximum = tariff.maximum().map_err(offline)?;
    let subject = json!({"policy":app.pin,"generation":generation,"agent":"intake","purpose":"discovery.v1","key":key,
 "selection":selection,"tariff":tariff,"maximum":maximum,"request":hash(envelope.to_string())});
    Ok(Plan {
        digest: hash(subject.to_string()),
        subject,
        envelope,
        evidence,
        transport,
        maximum,
    })
}
pub(super) async fn scoped_lock(app: &App) -> Api<(Tx<'_>, bool, i64)> {
    let (mut tx, on, generation) = app.lock().await?;
    sqlx::query("SELECT set_config('factorium.discovery_tenant',$1,true),set_config('factorium.discovery_project',$2,true)")
        .bind(&app.policy.tenant).bind(&app.policy.project).execute(&mut *tx).await.map_err(offline)?;
    Ok((tx, on, generation))
}

async fn amounts(conn: &mut PgConnection) -> Api<(i64, i64)> {
    sqlx::query_as(
        "SELECT coalesce(sum(charged),0)::bigint,
        coalesce(sum(maximum) FILTER(WHERE state IN ('sending','uncertain')),0)::bigint
        FROM pilot_jobs WHERE kind='discovery'",
    )
    .fetch_one(conn)
    .await
    .map_err(offline)
}
async fn available(
    conn: &mut PgConnection,
    app: &App,
    settings: &Settings,
    agent: &str,
    max: i64,
) -> Api<bool> {
    let (charged, held) = amounts(conn).await?;
    let used = charged + held;
    Ok(app
        .policy
        .discovery
        .as_ref()
        .is_some_and(|d| used + max <= d.cap_micros && (cfg!(debug_assertions) || d.live))
        && settings.allows(&app.policy, &settings::spend(conn).await?, agent, max)
        && max <= crate::comparison::allowance(conn, app).await?.left)
}
const ROWS:&str="SELECT jsonb_build_object('digest',digest,'state',phase,'ledger',j.state,'maximum',maximum,'charged',charged,
 'subject',subject,'owner',requested_by,'reviewer',reviewer,'expires',least(expires,to_timestamp(owner_until)),
 'fresh',expires>clock_timestamp() AND owner_until>extract(epoch from clock_timestamp()),
 'authorized',reviewer_until>extract(epoch from clock_timestamp()),
 'retained',purge_at>clock_timestamp(),'payload',payload,'candidate',candidate)
 FROM pilot_discovery d JOIN pilot_jobs j USING(digest) WHERE j.kind='discovery' AND ($1::text IS NULL OR digest=$1) ORDER BY created DESC LIMIT 100";
async fn row(conn: &mut PgConnection, digest: &str) -> Api<Value> {
    sqlx::query_scalar(ROWS)
        .bind(digest)
        .fetch_optional(conn)
        .await
        .map_err(offline)?
        .ok_or(S::NOT_FOUND)
}
fn current(app: &App, item: &Value, on: bool, generation: i64) -> bool {
    on && item["subject"]["generation"] == generation
        && item["subject"]["policy"] == app.pin
        && item["owner"] == app.policy.operator
        && item["fresh"] == true
}
async fn close(conn: &mut PgConnection, digest: &str, phase: &str) -> Api<()> {
    sqlx::query("UPDATE pilot_discovery SET phase=$2,payload=NULL,candidate=NULL WHERE digest=$1")
        .bind(digest)
        .bind(phase)
        .execute(&mut *conn)
        .await
        .map_err(offline)?;
    sqlx::query("UPDATE pilot_jobs SET state='rejected' WHERE digest=$1 AND kind='discovery' AND state='review'").bind(digest).execute(conn).await.map_err(offline)?;
    Ok(())
}
async fn list(
    app: &App,
    conn: &mut PgConnection,
    role: &str,
    on: bool,
    generation: i64,
    until: u64,
) -> Api<Value> {
    let rows: Vec<Value> = sqlx::query_scalar(ROWS)
        .bind(None::<&str>)
        .fetch_all(&mut *conn)
        .await
        .map_err(offline)?;
    let mut items = vec![];
    for r in rows {
        let digest = field(&r, "digest")?;
        let bound = book::bound(app, conn, &r).await?;
        let active = bound && current(app, &r, on, generation);
        let same = r["subject"]["policy"] == app.pin && r["subject"]["generation"] == generation;
        let pending = matches!(r["state"].as_str(), Some("review" | "queued"));
        if role == "reviewer" && (!active || r["state"] != "review") {
            continue;
        }
        if role == "operator" && r["owner"] != app.policy.operator {
            continue;
        }
        let mut item = json!({"digest":digest,"state":r["state"],"expires":r["expires"],"maximum":r["maximum"],"charged":r["charged"],
 "tariff":r["subject"]["tariff"],"selection":r["subject"]["selection"]});
        for k in [
            "scope", "book", "revision", "agent", "mode", "grant", "purpose",
        ] {
            item[k] = r["subject"][k].clone();
        }
        if pending && !active
            || r["state"] == "complete" && (!bound || !same || !on || r["retained"] != true)
        {
            item["state"] = json!("stale")
        }
        if role != "admin" && pending && active {
            let payload = open(app, digest, &r["payload"])?;
            item["envelope"] = payload["envelope"].clone();
        }
        if role == "operator" && item["state"] == "complete" {
            item["candidate"] = open(app, &format!("candidate/{digest}"), &r["candidate"])?;
        }
        items.push(item);
    }
    let spend = settings::spend(conn).await?;
    let (charged, held) = amounts(conn).await?;
    let settings = Settings::load(conn).await?;
    Ok(
        json!({"items":items,"role":role,"project":app.policy.project,"enabled":on,"simulation":cfg!(debug_assertions),
 "sessions":app.policy.discovery.as_ref().is_some_and(|d|d.sessions),"held":held,"charged":charged,"discovery_cap":app.policy.discovery.as_ref().map(|d|d.cap_micros),"cap":settings.cap(&app.policy),"committed":spend.values().sum::<i64>(),"valid_for":until.saturating_sub(now()),
 "providers":app.policy.tariffs.iter().map(|t|&t.provider).collect::<std::collections::BTreeSet<_>>()}),
    )
}

pub async fn handle(
    State(app): State<Arc<App>>,
    headers: HeaderMap,
    body: Bytes,
) -> Api<Json<Value>> {
    let Some(policy) = &app.policy.discovery else {
        return Err(S::NOT_FOUND);
    };
    let (actor, role) = app.auth(&headers)?;
    if headers
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(';').next())
        != Some("application/json")
    {
        return Err(S::UNSUPPORTED_MEDIA_TYPE);
    }
    let action: Action = serde_json::from_slice(&body).map_err(|_| S::BAD_REQUEST)?;
    let until = actor.exp.min(actor.auth_time + 300);
    let (mut tx, on, generation) = scoped_lock(&app).await?;
    if until <= now() {
        return Err(S::UNAUTHORIZED);
    }
    let who = &actor.sub;
    let enabled = on && (cfg!(debug_assertions) || policy.live);
    let wake = matches!(action, Action::Approve { .. } | Action::Book { .. });
    let out = match action {
        Action::Book { command } => {
            let mut response =
                book::handle(&app, &mut tx, role, enabled, generation, until, &command).await?;
            if response.get("creator").is_some() {
                return Err(S::NOT_FOUND);
            }
            products::admission::redact(&mut response);
            response
        }
        Action::List => list(&app, &mut tx, role, enabled, generation, until).await?,
        Action::Preview {
            ref key,
            ref provider,
            ref text,
        }
        | Action::Submit {
            ref key,
            ref provider,
            ref text,
            ..
        } if role == "operator" => {
            if !enabled {
                return Err(S::CONFLICT);
            }
            let settings = Settings::load(&mut tx).await?;
            let p = plan(&app, &settings, generation, key, provider, text)?;
            if let Action::Submit {
                ref digest,
                consent,
                ..
            } = action
            {
                if !consent || *digest != p.digest {
                    return Err(S::CONFLICT);
                }
                let prior: Option<String> =
                    sqlx::query_scalar("SELECT digest FROM pilot_discovery WHERE command_id=$1")
                        .bind(key)
                        .fetch_optional(&mut *tx)
                        .await
                        .map_err(offline)?;
                if let Some(old) = prior {
                    if old != *digest {
                        return Err(S::CONFLICT);
                    }
                } else {
                    if !available(
                        &mut tx,
                        &app,
                        &settings,
                        field(&p.subject, "agent")?,
                        p.maximum,
                    )
                    .await?
                    {
                        return Err(S::CONFLICT);
                    }
                    let payload = seal(&app, digest, &json!({"text":text,"envelope":p.envelope}))?;
                    sqlx::query("INSERT INTO pilot_jobs(kind,digest,subject,requested_by,maximum) VALUES('discovery',$1,$2,$3,$4)").bind(digest).bind(&p.subject).bind(who).bind(p.maximum).execute(&mut *tx).await.map_err(offline)?;
                    sqlx::query("INSERT INTO pilot_discovery(digest,command_id,payload,owner_until,tenant,project)
                        VALUES($1,$2,$3,$4,$5,$6)").bind(digest).bind(key).bind(payload).bind(until as i64)
                        .bind(&app.policy.tenant).bind(&app.policy.project).execute(&mut *tx).await.map_err(offline)?;
                    audit(&mut tx, who, "discovery.consent", digest).await?;
                }
                json!({"digest":digest})
            } else {
                if !available(
                    &mut tx,
                    &app,
                    &settings,
                    field(&p.subject, "agent")?,
                    p.maximum,
                )
                .await?
                {
                    return Err(S::CONFLICT);
                }
                let mut result = json!({"digest":p.digest,"maximum":p.maximum,"envelope":p.envelope,"tariff":p.subject["tariff"],"selection":p.subject["selection"]});
                if let Some(report) =
                    crate::comparison::observe(&mut tx, &app, &settings, &p.subject).await?
                {
                    result["comparison"] = report;
                }
                result
            }
        }
        Action::Approve { ref digest } | Action::Reject { ref digest } if role == "reviewer" => {
            let item = row(&mut tx, digest).await?;
            if item["reviewer"] == *who && matches!(action, Action::Approve { .. }) {
                return Ok(Json(json!({"digest":digest})));
            }
            if !book::bound(&app, &mut tx, &item).await?
                || item["state"] != "review"
                || !current(&app, &item, enabled, generation)
                || item["owner"] == *who
            {
                return Err(S::CONFLICT);
            }
            if matches!(action, Action::Approve { .. }) {
                sqlx::query(
                    "UPDATE pilot_jobs SET reviewer=$2 WHERE digest=$1 AND kind='discovery'",
                )
                .bind(digest)
                .bind(who)
                .execute(&mut *tx)
                .await
                .map_err(offline)?;
                sqlx::query(
                    "UPDATE pilot_discovery SET phase='queued',reviewer_until=$2 WHERE digest=$1",
                )
                .bind(digest)
                .bind(until as i64)
                .execute(&mut *tx)
                .await
                .map_err(offline)?;
                audit(&mut tx, who, "discovery.approve", digest).await?;
            } else {
                close(&mut tx, digest, "rejected").await?;
                audit(&mut tx, who, "discovery.reject", digest).await?;
            }
            json!({"digest":digest})
        }
        Action::Withdraw { digest } if role == "operator" => {
            let item = row(&mut tx, &digest).await?;
            if item["owner"] != *who {
                return Err(S::NOT_FOUND);
            }
            if !matches!(
                item["state"].as_str(),
                Some("queued" | "review" | "sending" | "complete")
            ) {
                return Err(S::CONFLICT);
            }
            close(&mut tx, &digest, "withdrawn").await?;
            audit(&mut tx, who, "discovery.withdraw", &digest).await?;
            json!({"digest":digest})
        }
        Action::Settle {
            digest,
            charged,
            evidence,
        } if role == "admin" => {
            if evidence.len() != 64 || !evidence.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(S::UNPROCESSABLE_ENTITY);
            }
            let r=sqlx::query("UPDATE pilot_jobs SET state='complete',charged=$2,result=jsonb_build_object('proof',$3::text)
 WHERE digest=$1 AND kind='discovery' AND state='uncertain' AND $2 BETWEEN 0 AND maximum").bind(&digest).bind(charged).bind(&evidence).execute(&mut *tx).await.map_err(offline)?;
            if r.rows_affected() != 1 {
                return Err(S::CONFLICT);
            }
            close(&mut tx, &digest, "reconciled").await?;
            audit(&mut tx, who, "discovery.reconcile", &digest).await?;
            json!({"digest":digest})
        }
        _ => return Err(S::FORBIDDEN),
    };
    tx.commit().await.map_err(offline)?;
    if wake {
        app.discovery_work.notify_one()
    }
    Ok(Json(out))
}

// Each dispatch claims one row. The control lock serializes claims with legacy spending.
async fn dispatch(app: &App) -> Api<bool> {
    let (mut tx, on, generation) = scoped_lock(app).await?;
    let id: Option<String> = sqlx::query_scalar(
        "SELECT digest FROM pilot_discovery WHERE phase='queued' ORDER BY owner_until LIMIT 1",
    )
    .fetch_optional(&mut *tx)
    .await
    .map_err(offline)?;
    let Some(digest) = id else { return Ok(false) };
    let item = row(&mut tx, &digest).await?;
    let settings = Settings::load(&mut tx).await?;
    let bound = book::bound(app, &mut tx, &item).await?;
    let prepared = || -> Api<Plan> {
        if !bound
            || !current(app, &item, on, generation)
            || item["ledger"] != "review"
            || item["authorized"] != true
            || item["reviewer"] != app.policy.reviewer
        {
            return Err(S::CONFLICT);
        }
        let payload = open(app, &digest, &item["payload"])?;
        let subject = &item["subject"];
        let p = if subject["book"].is_string() {
            book::rebuild(app, &settings, generation, subject, &payload)?
        } else {
            plan(
                app,
                &settings,
                generation,
                field(subject, "key")?,
                field(&subject["tariff"], "provider")?,
                field(&payload, "text")?,
            )?
        };
        if p.digest != digest || p.envelope != payload["envelope"] || item["maximum"] != p.maximum {
            return Err(S::CONFLICT);
        }
        Ok(p)
    };
    let p = match prepared() {
        Ok(p)
            if available(
                &mut tx,
                app,
                &settings,
                field(&p.subject, "agent")?,
                p.maximum,
            )
            .await? =>
        {
            p
        }
        _ => {
            close(&mut tx, &digest, "stale").await?;
            audit(&mut tx, "worker", "discovery.blocked", &digest).await?;
            tx.commit().await.map_err(offline)?;
            return Ok(true);
        }
    };
    reserve(&mut tx, &digest, Some(&app.policy.reviewer)).await?;
    sqlx::query("UPDATE pilot_discovery SET phase='sending',sent=clock_timestamp(),payload=NULL WHERE digest=$1").bind(&digest).execute(&mut *tx).await.map_err(offline)?;
    audit(&mut tx, "worker", "discovery.sending", &digest).await?;
    tx.commit().await.map_err(offline)?;
    let result = p
        .transport
        .invoke(
            p.subject["adapter"].as_str().unwrap_or("discovery_intake"),
            &p.evidence,
            field(&p.subject, "request")?,
        )
        .await;
    let (mut tx, on, current_gen) = scoped_lock(app).await?;
    let item = row(&mut tx, &digest).await?;
    if item["ledger"] != "sending" {
        return Ok(true);
    }
    let mut candidate = None;
    let (phase, state, charged, receipt) = match result {
        Ok(mut r) => {
            let valid = if p.subject["book"].is_string() {
                book::validate(&p, &mut r.answer)
            } else {
                serde_json::from_value::<Candidate>(r.answer.clone())
                    .is_ok_and(|c| safe(&c.understanding, 2048) && safe(&c.question, 500))
            };
            let phase = if !book::bound(app, &mut tx, &item).await?
                || !current(app, &item, on, current_gen)
                || item["state"] != "sending"
                || item["authorized"] != true
            {
                "stale"
            } else if !valid {
                "failed"
            } else {
                candidate = Some(seal(app, &format!("candidate/{digest}"), &r.answer)?);
                "complete"
            };
            (
                phase,
                "complete",
                Some(r.micros),
                Some(
                    json!({"receipt":hash(r.message_id),"input":r.input_tokens,"output":r.output_tokens}),
                ),
            )
        }
        Err(_) => ("uncertain", "uncertain", None, None),
    };
    sqlx::query(
        "UPDATE pilot_jobs SET state=$2,charged=$3,result=$4 WHERE digest=$1 AND kind='discovery'",
    )
    .bind(&digest)
    .bind(state)
    .bind(charged)
    .bind(receipt)
    .execute(&mut *tx)
    .await
    .map_err(offline)?;
    sqlx::query("UPDATE pilot_discovery SET settled=clock_timestamp(),phase=$2,candidate=$3 WHERE digest=$1")
        .bind(&digest)
        .bind(phase)
        .bind(candidate)
        .execute(&mut *tx)
        .await
        .map_err(offline)?;
    audit(&mut tx, "worker", &format!("discovery.{phase}"), &digest).await?;
    tx.commit().await.map_err(offline)?;
    Ok(true)
}
async fn sweep(app: &App) -> Api<()> {
    if products::agents::sweep(app).await.is_err() {
        eprintln!("Agent recovery unavailable");
    }
    let (mut tx, _, _) = scoped_lock(app).await?;
    super::connections::expire(&mut tx).await?;
    sqlx::query("UPDATE discovery_versions v SET content=NULL WHERE content IS NOT NULL AND NOT EXISTS (SELECT 1 FROM discovery_versions n WHERE n.id=v.id AND n.saved>now()-interval '30 days')").execute(&mut *tx).await.map_err(offline)?;
    products::build::sweep(&mut tx, app).await?;
    let expired:Vec<String>=sqlx::query_scalar("SELECT digest FROM pilot_discovery WHERE phase IN ('review','queued') AND owner_until<=extract(epoch from now())")
        .fetch_all(&mut *tx).await.map_err(offline)?;
    for digest in expired {
        close(&mut tx, &digest, "stale").await?;
        audit(&mut tx, "worker", "discovery.expired", &digest).await?;
    }
    let timed:Vec<String>=sqlx::query_scalar("UPDATE pilot_jobs j SET state='uncertain' FROM pilot_discovery d WHERE j.digest=d.digest AND j.kind='discovery' AND j.state='sending' AND d.sent<now()-interval '45 seconds' RETURNING j.digest").fetch_all(&mut *tx).await.map_err(offline)?;
    for digest in timed {
        close(&mut tx, &digest, "uncertain").await?;
        audit(&mut tx, "worker", "discovery.interrupted", &digest).await?;
    }
    sqlx::query("UPDATE pilot_discovery SET payload=NULL,candidate=NULL WHERE purge_at<=now() AND (payload IS NOT NULL OR candidate IS NOT NULL)").execute(&mut *tx).await.map_err(offline)?;
    tx.commit().await.map_err(offline)
}
pub async fn worker(app: Arc<App>) {
    // The local pilot can evaluate three branches independently. A release
    // deployment keeps one lane per replica and its existing resource limits.
    if cfg!(debug_assertions) && app.policy.discovery.is_some() {
        for _ in 0..2 {
            tokio::spawn(lane(app.clone(), false));
        }
    }
    lane(app, true).await
}
async fn lane(app: Arc<App>, clean: bool) {
    let mut cleanup = tokio::time::interval(Duration::from_secs(15));
    loop {
        tokio::select! {
            _=cleanup.tick(), if clean=>{
                if sweep(&app).await.is_err(){eprintln!("Discovery recovery unavailable")}
            }
            _=app.discovery_work.notified()=>{},
            _=tokio::time::sleep(Duration::from_secs(5)), if app.policy.discovery.is_some()=>{}
        }
        if app.policy.discovery.is_some() {
            match dispatch(&app).await {
                Ok(true) => app.discovery_work.notify_one(),
                Ok(false) => {}
                Err(_) => eprintln!("Discovery dispatch unavailable"),
            }
        }
    }
}

// Exercise the optimized handler and production assertion verifier against an
// isolated socket fixture. No worker or provider transport runs in this test.
#[cfg(all(test, not(debug_assertions)))]
#[tokio::test]
#[ignore = "requires the temporary gateway created by tools/discovery_pilot.py --release"]
async fn release_gateway() {
    use std::{env, fs, path::PathBuf};
    let dir = PathBuf::from(env::var("DISCOVERY_TEST_DIR").unwrap());
    let raw = fs::read(dir.join("policy.json")).unwrap();
    let policy: crate::Policy = serde_json::from_slice(&raw).unwrap();
    policy.validate().unwrap();
    assert!(!policy.discovery.as_ref().unwrap().live);
    let public = fs::read(dir.join("identity.pub")).unwrap();
    let identity = jsonwebtoken::DecodingKey::from_rsa_pem(&public).unwrap();
    let pin = hash([serde_json::to_vec(&policy).unwrap(), public.clone()].concat());
    let runtime =
        crate::runtime::Runtime::open(&dir, false, &hash([raw, public].concat())).unwrap();
    let db = sqlx::PgPool::connect_with(
        sqlx::postgres::PgConnectOptions::new()
            .socket(&dir)
            .database("postgres")
            .username("pilot_api"),
    )
    .await
    .unwrap();
    let vault = settings::Vault::load(&dir, &policy).unwrap();
    let app = Arc::new(App {
        db,
        catalog: crate::Catalog::direct(&policy.tenant, &policy.project, &policy.tariffs).unwrap(),
        policy,
        pin,
        identity,
        github: None,
        runtime,
        vault,
        enrollment: None,
        reads: tokio::sync::Semaphore::new(1),
        discovery_work: tokio::sync::Notify::new(),
    });
    let mut headers = HeaderMap::new();
    headers.insert("x-factorium", "pilot".parse().unwrap());
    headers.insert("content-type", "application/json".parse().unwrap());
    let request =
        |h: HeaderMap, v: Value| handle(State(app.clone()), h, Bytes::from(v.to_string()));
    for (file, status) in [
        ("demo.token", S::UNAUTHORIZED),
        ("expired.token", S::UNAUTHORIZED),
        ("foreign.token", S::FORBIDDEN),
    ] {
        headers.insert(
            "authorization",
            format!("Bearer {}", fs::read_to_string(dir.join(file)).unwrap())
                .parse()
                .unwrap(),
        );
        assert_eq!(
            request(headers.clone(), json!({"action":"list"}))
                .await
                .unwrap_err(),
            status
        );
    }
    headers.insert(
        "authorization",
        format!(
            "Bearer {}",
            fs::read_to_string(dir.join("gateway.token")).unwrap()
        )
        .parse()
        .unwrap(),
    );
    let result = request(headers.clone(), json!({"action":"list"}))
        .await
        .unwrap();
    assert_eq!(result["simulation"], false);
    assert_eq!(result["enabled"], false);
    assert_eq!(result["role"], "operator");
    assert_eq!(request(headers,json!({"action":"preview","text":"Store books","provider":"openai","key":"a3101470-a27e-4d5c-9f23-16ede2137848"})).await.unwrap_err(),S::CONFLICT);
}
