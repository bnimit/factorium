//! Private planning revisions. These never grant legacy build or discovery permissions.
use super::*;
use factorium_domain::creation::{IntentV1, QuoteV1};

pub(super) fn enabled(app: &App) -> bool {
    cfg!(debug_assertions) && app.policy.products.as_ref().is_some_and(|p| p.creator)
}
pub(super) fn simulated(app: &App) -> bool {
    enabled(app)
        && app
            .policy
            .products
            .as_ref()
            .and_then(|p| p.agents.as_ref())
            .is_some_and(|a| !a.live)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    id: String,
    revision: i64,
    permission: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Start {
    note: String,
    source: Option<Source>,
    action: String,
    command_id: String,
    expected_revision: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    action: String,
    command_id: String,
    expected_revision: i64,
    #[serde(rename = "payload")]
    _payload: Edit,
}

pub(super) fn validate(raw: &[u8], op: &str) -> Api<()> {
    // Parse typed commands directly from the wire to reject duplicate fields.
    if op == "start_product" {
        serde_json::from_slice::<Start>(raw).map_err(|_| BAD)?;
    } else {
        let request: Change = serde_json::from_slice(raw).map_err(|_| BAD)?;
        check(request.action == op && uuid(&request.command_id) && request.expected_revision > 0)?;
    }
    Ok(())
}
pub(super) async fn start(s: &mut Session<'_>, a: &Value) -> Api<Value> {
    let Start {
        note,
        source,
        action,
        command_id,
        expected_revision,
    } = serde_json::from_value(a.clone()).map_err(|_| BAD)?;
    check(action == "start_product" && uuid(&command_id) && expected_revision == 0)?;
    if !discovery::permitted(&note) {
        return Err(BAD);
    }
    let origin = if let Some(source) = source {
        check(source.permission)?;
        let prior = s.snapshot(&source.id).await?;
        check(
            prior["note"] == note
                && prior["revision"] == source.revision
                && prior["expired"] != true
                && prior["creator"].is_null(),
        )?;
        "import"
    } else {
        "manual"
    };
    let plan = json!({"schema":"intent.v1","phase":"draft","origin":origin,"intent":IntentV1::draft(&note),"answers":[]});
    book::create_draft(s.app, &mut s.tx, &json!({"note":note}), Some(plan)).await
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Suggestion {
    summary: String,
    question: String,
    why: String,
    conflict: String,
    quotes: Vec<QuoteV1>,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Edit {
    ProposeChange {
        parent: String,
        note: String,
        confirmed: bool,
    },
    RejectChange {
        parent: String,
    },
    AdjustSource {
        digest: String,
        confirmed: bool,
        patch: Box<factorium_domain::creation::PatchV1>,
    },
    BuildWork {
        digest: String,
        confirmed: bool,
    },
    PlanWork {
        tasks: Vec<factorium_domain::task_graph::WorkTask>,
    },
    ApproveWork {
        digest: String,
        confirmed: bool,
    },
    Design {
        plan: Box<factorium_domain::product_design::WalkthroughV1>,
    },
    ChooseDesign {
        digest: String,
        confirmed: bool,
    },
    Supply {
        evidence: Box<research::Excerpt>,
    },
    Withdraw {},
    Release {
        scope: Box<factorium_domain::creation::ScopeV1>,
    },
    Decide {
        subject: String,
        choice: String,
        acknowledge: bool,
    },
    Pause {},
    Resume {},
    Delete {},
    UseTurn {
        run: String,
    },
    Respond {
        answer: String,
    },
    Intent {
        intent: Box<IntentV1>,
        confirm: bool,
        resolve: bool,
    },
}
pub(super) fn safe(v: &str) -> bool {
    text(v, 512) && discovery::permitted(v)
}

// A prompt rollback gets a new epoch. Even an identical-looking prompt
// cannot restore a decision made from a prior review chain.
pub(super) async fn refresh(s: &mut Session<'_>, d: &mut Value) -> Api<()> {
    if d["creator"]["phase"] == "paused" {
        return Ok(());
    }
    let c = &mut d["creator"];
    if let Some(advice) = c["advice"].as_object() {
        for (role, entry) in advice {
            if entry["generation"] != s.generation
                || entry["prompt"] != prompts::turn(s, role, true).await?.0
            {
                c["advice"] = Value::Null;
                c["release"] = Value::Null;
                c["stale_advice"] = json!(true);
                break;
            }
        }
    }
    if let Some(parts) = c["components"].as_object() {
        for (role, entry) in parts {
            if entry["generation"] != s.generation
                || entry["prompt"] != prompts::turn(s, role, true).await?.0
            {
                c["components"] = Value::Null;
                c["walkthrough"] = Value::Null;
                break;
            }
        }
    }
    if c["release"]["decision"] != "approved" {
        c["components"] = Value::Null;
        c["walkthrough"] = Value::Null;
    } else if c["walkthrough"].is_object() && !architecture::current(s, d) {
        d["creator"]["walkthrough"]["state"] = json!("stale");
    }
    tasks::refresh_plan(s, d).await
}

async fn apply_turn(s: &mut Session<'_>, d: &mut Value, run: &str) -> Api<()> {
    let r = agents::load(s, field(d, "id")?, run).await?;
    check(
        simulated(s.app)
            && r.state == "accepted"
            && r.origin == "simulated_model"
            && r.grant.scope == "creator.v1"
            && agents::current(s, &r).await?,
    )?;
    if r.grant.selection["source_task"].is_string() {
        let answer = agents::artifact(s, &r).await?;
        return authoring::adopt(s.app, d, &r, field(&answer, "next")?);
    }
    memory::creator_context(d, &r.grant.agent)?;
    let answer = agents::artifact(s, &r).await?;
    let raw = field(&answer, "next")?;
    if r.grant.agent == "lead" && d["creator"]["walkthrough"]["state"] == "approved" {
        let nodes = serde_json::from_str(raw).map_err(|_| BAD)?;
        return tasks::plan(s, d, nodes, run).await;
    }
    if matches!(r.grant.agent.as_str(), "design" | "lead" | "qa") {
        definition::design_release(d, s.generation)?;
        architecture::propose(&mut d["creator"], &r.grant.agent, raw)?;
        let part = &mut d["creator"]["components"][&r.grant.agent];
        part["run"] = json!(run);
        part["prompt"] = json!(r.grant.prompt);
        part["generation"] = json!(s.generation);
        return Ok(());
    }
    if r.grant.agent != "intake" {
        research::advise(&mut d["creator"], &r.grant.agent, run, raw)?;
        d["creator"]["advice"][&r.grant.agent]["prompt"] = json!(r.grant.prompt);
        d["creator"]["advice"][&r.grant.agent]["generation"] = json!(s.generation);
        return Ok(());
    }
    let q: Suggestion = serde_json::from_str(raw).map_err(|_| BAD)?;
    let note = field(d, "note")?;
    if !safe(&q.summary)
        || !safe(&q.why)
        || !safe(&q.question)
        || q.question.matches('?').count() != 1
        || !q.question.ends_with('?')
        || (!q.conflict.is_empty() && !safe(&q.conflict))
        || !(1..=4).contains(&q.quotes.len())
        || !q.quotes.iter().all(|span| span.matches(note))
        || d["creator"]["answers"]
            .as_array()
            .ok_or(BAD)?
            .iter()
            .any(|a| a["question"] == q.question)
    {
        return Err(BAD);
    }
    let c = &mut d["creator"];
    if !q.conflict.is_empty() {
        c["conflict"] = json!(q.conflict);
    }
    c["suggestion"] = json!(q);
    c["suggestion"]["run"] = json!(run);
    c["suggestion"]["prompt"] = json!(r.grant.prompt);
    c["suggestion"]["generation"] = json!(s.generation);
    Ok(())
}
pub(super) async fn edit(s: &mut Session<'_>, mut d: Value, a: &Value) -> Api<Value> {
    let id = field(&d, "id")?.to_owned();
    let edit: Edit = serde_json::from_value(a["payload"].clone()).map_err(|_| BAD)?;
    if matches!(edit, Edit::Delete {} | Edit::Withdraw {}) {
        creator_preview::erase(s, &id).await?;
    }
    if matches!(edit, Edit::Delete {}) {
        trials::erase(&mut s.tx, s.app, &id).await?;
        erase(s, &id).await?;
        sqlx::query("UPDATE discovery_versions SET content=NULL WHERE id=$1 AND owner=$2")
            .bind(&id)
            .bind(&s.app.policy.operator)
            .execute(&mut *s.tx)
            .await
            .map_err(offline)?;
        return Ok(json!({"id":id,"revision":d["revision"].as_i64().ok_or(BAD)?+1}));
    }
    if matches!(
        edit,
        Edit::Withdraw {}
            | Edit::Release { .. }
            | Edit::Intent { .. }
            | Edit::Design { .. }
            | Edit::Supply { .. }
    ) {
        d["creator"]["work"] = Value::Null;
        d["creator"]["predecessor"] = Value::Null;
        d["creator"]["change"] = Value::Null;
    }
    if matches!(edit, Edit::Withdraw {}) {
        let c = &mut d["creator"];
        check(c["evidence"].is_object() || c["expired_evidence"] == true)?;
        erase(s, &id).await?;
        c["evidence"] = Value::Null;
        c["expired_evidence"] = Value::Null;
        c["stale_advice"] = Value::Null;
        c["advice"] = Value::Null;
        c["release"] = Value::Null;
        c["components"] = Value::Null;
        c["walkthrough"] = Value::Null;
        return book::replace_research(s.app, &mut s.tx, d, "withdraw_sources").await;
    }
    check(d["revision"].as_u64().is_some_and(|v| v < 100))?;
    let c = &mut d["creator"];
    check(
        c["expired_evidence"] != true
            && (c["phase"] != "paused" || matches!(edit, Edit::Resume {})),
    )?;
    if matches!(
        edit,
        Edit::Supply { .. } | Edit::Release { .. } | Edit::Intent { .. }
    ) {
        c["components"] = Value::Null;
        c["walkthrough"] = Value::Null;
    }
    if matches!(edit, Edit::Pause {} | Edit::Resume {}) && c["work"].is_object() {
        c["work"]["at"] = json!(a["expected_revision"].as_i64().ok_or(BAD)? + 1);
        // An interrupted local lease cannot finish on a new draft revision.
        // Requeue only disposable local checks under fresh leases on resume.
        if matches!(edit, Edit::Pause {}) {
            let w = &mut c["work"];
            if w["build"]["state"] == "building" {
                w["build"] = json!({"state":"queued","digest":w["inventory"]["digest"]});
            }
            if w["evaluation"]["state"] == "checking" {
                w["evaluation"] = json!({"state":"queued","verified":false,"critique":w["evaluation"]["critique"]});
            }
        }
        creator_preview::suspend(s, &id).await?;
    }
    let event = field(&a["payload"], "op")?.to_owned();
    match edit {
        Edit::ProposeChange {
            parent,
            note,
            confirmed,
        } => {
            check(confirmed)?;
            creator_preview::branch(s, &mut d, &parent, &note).await?;
        }
        Edit::RejectChange { parent } => creator_preview::reject(s, &mut d, &parent).await?,
        Edit::AdjustSource {
            digest,
            confirmed,
            patch,
        } => authoring::adjust(s.app, &mut d, &digest, confirmed, *patch)?,
        Edit::BuildWork { digest, confirmed } => {
            authoring::submit(s.app, &mut d, &digest, confirmed)?
        }
        Edit::PlanWork { tasks } => tasks::plan(s, &mut d, tasks, "manual").await?,
        Edit::ApproveWork { digest, confirmed } => {
            tasks::approve_work(s, &mut d, &digest, confirmed)?
        }
        Edit::Design { plan } => architecture::draft(s, &mut d, *plan)?,
        Edit::ChooseDesign { digest, confirmed } => {
            architecture::choose(s, &mut d, &digest, confirmed)?
        }
        Edit::Supply { evidence } => {
            check(c["phase"] == "confirmed")?;
            research::supply(c, *evidence)?;
        }
        Edit::Release { scope } => definition::draft_release(&mut d, *scope, s.generation)?,
        Edit::Decide {
            subject,
            choice,
            acknowledge,
        } => definition::decide(
            &mut d,
            &subject,
            &choice,
            acknowledge,
            s.generation,
            &s.app.policy.operator,
        )?,
        Edit::Withdraw {} => unreachable!(),
        Edit::Pause {} => {
            if c["release"]["decision"] == "proposed" {
                c["release"]["decision"] = json!("stale");
            }
            c["before_pause"] = c["phase"].take();
            c["phase"] = json!("paused");
        }
        Edit::Resume {} => {
            check(c["phase"] == "paused")?;
            c["phase"] = c["before_pause"].take();
        }
        Edit::UseTurn { run } => apply_turn(s, &mut d, &run).await?,
        Edit::Respond { answer } => {
            check(c["phase"] == "draft" && c["suggestion"].is_object())?;
            if !safe(&answer) {
                return Err(BAD);
            }
            let mut entry = c["suggestion"].take();
            entry["answer"] = json!(answer);
            let list = c["answers"].as_array_mut().ok_or(BAD)?;
            check(list.len() < 10)?;
            list.push(entry);
            if list
                .iter()
                .filter(|x| matches!(x["answer"].as_str(), Some("unsure" | "skip")))
                .count()
                >= 3
                || list.len() == 10
            {
                c["phase"] = json!("provisional");
            }
        }
        Edit::Intent {
            intent,
            confirm,
            resolve,
        } => {
            let note = field(&d, "note")?;
            if intent.fields().iter().any(|v| !v.is_empty() && !safe(v))
                || intent.quotes.len() != 1
                || intent.quotes[0].text != note
                || !intent.quotes[0].matches(note)
            {
                return Err(BAD);
            }
            let c = &mut d["creator"];
            check(c["suggestion"].is_null())?;
            if confirm {
                check(
                    intent.fields()[..6].iter().all(|v| safe(v))
                        && (c["conflict"].is_null() || resolve),
                )?;
                c["conflict"] = Value::Null;
                let fit = intent.fit();
                let supported = fit["eligible"]
                    .as_array()
                    .is_some_and(|ps| ps.iter().any(|p| p["planning_only"].is_null()));
                c["phase"] = json!(if supported {
                    "confirmed"
                } else {
                    "planning_only"
                });
                c["fit"] = fit;
            } else {
                c["phase"] = json!("draft");
                c["fit"] = Value::Null;
            }
            c["intent"] = json!(intent);
            c["stale_advice"] = Value::Null;
            c["advice"] = Value::Null;
            c["release"] = Value::Null;
        }
        Edit::Delete {} => unreachable!(),
    }
    if event != "use_turn" {
        let role = match event.as_str() {
            "plan_work" | "approve_work" => "lead",
            "propose_change" | "reject_change" => "uat",
            "design" | "choose_design" => "design",
            "build_work" => "integration",
            _ => "product",
        };
        tasks::iteration::event(s, &id, 0, role, &event, None).await?;
    }
    book::save_definition(s.app, &mut s.tx, d).await
}

async fn erase(s: &mut Session<'_>, id: &str) -> Api<()> {
    sqlx::query("UPDATE agent_runs SET payload=NULL,result=NULL WHERE product=$1 AND snapshot->'grant'->>'scope'='creator.v1'")
        .bind(id).execute(&mut *s.tx).await.map_err(offline)?;
    Ok(())
}
