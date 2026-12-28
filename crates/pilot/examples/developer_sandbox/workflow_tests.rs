use super::*;
use driver::Control;
use std::collections::VecDeque;

const BAD: &str = "export function view(s){return {title:'Taps',body:String(s.n||0),actions:['Add']}} export function update(s){return {n:2}}";
const GOOD: &str = "export function view(s){return {title:'Taps',body:String(s.n||0),actions:['Add']}} export function update(s){return {n:(s.n||0)+1}}";
fn candidate(source: &str, ids: &[&str]) -> Value {
    json!({"source":source,"addressed":ids})
}
fn pass(ids: &[&str]) -> Value {
    json!({"verdict":"pass","resolved":ids,"findings":[]})
}
fn record(run: &Artifacts) -> Result<Checks> {
    let subject = run.candidate_subject()?;
    let (src, plan) = run.check_plan()?;
    let failed = if src == BAD {
        vec!["AC1".into()]
    } else {
        vec![]
    };
    Ok(Checks {
        trace_digest: nonce(),
        subject,
        observations: vec![if src == BAD { "2".into() } else { "1".into() }; plan.len()],
        failed,
    })
}

async fn journey(script: Vec<Value>, repairs: u8, real: bool) -> (Value, Vec<(String, Value)>) {
    budget_journey(script, repairs, real, 1_000_000).await
}
async fn budget_journey(
    script: Vec<Value>,
    repairs: u8,
    real: bool,
    limit: i64,
) -> (Value, Vec<(String, Value)>) {
    let (app, log, server) = scripted(script, real, String::new()).await;
    let q = driver::control(
        app.clone(),
        Control::Preview {
            discovery: false,
            source_limit: MAX_SOURCE,
            note: "Count taps".into(),
            base: None,
            repairs,
            correct: true,
            seconds: 600,
            limit,
        },
        || Ok(None),
    )
    .await
    .unwrap();
    let end = driver::control(
        app.clone(),
        Control::Start {
            id: q["id"].as_str().unwrap().into(),
        },
        if real { driver::preflight } else { || Ok(None) },
    )
    .await
    .unwrap();
    if end["checks"].as_u64().unwrap_or_default() > 1 {
        let inspect = |run: String, revision| {
            driver::control(app.clone(), Control::Inspect { run, revision }, || Ok(None))
        };
        let run = q["run"].as_str().unwrap();
        assert!(inspect(nonce(), 1).await.is_err());
        assert!(inspect(run.into(), 0).await.is_err());
        let first = inspect(run.into(), 1).await.unwrap();
        let second = inspect(run.into(), 2).await.unwrap();
        assert_eq!(first["digest"], second["parent"]);
        assert_ne!(first["source"], second["source"]);
        driver::control(app.clone(), Control::Clear { run: run.into() }, || Ok(None))
            .await
            .unwrap();
        assert!(inspect(run.into(), 1).await.is_err());
    }
    server.abort();
    let turns = log.lock().await.clone();
    (end, turns)
}

#[tokio::test]
async fn workflow_repairs_exact_parent() {
    let (end, turns) = journey(
        vec![
            brief(),
            candidate(BAD, &[]),
            review("Use increments"),
            review("Use previous count"),
            candidate(GOOD, &["qa-1", "review-1"]),
            pass(&["qa-1"]),
            pass(&["review-1"]),
        ],
        3,
        false,
    )
    .await;
    assert_eq!(
        turns.iter().map(|t| t.0.as_str()).collect::<Vec<_>>(),
        [
            "intake",
            "frontend",
            "automation",
            "review",
            "frontend",
            "automation",
            "review"
        ]
    );
    assert_eq!(turns[2].1, turns[3].1);
    let repair = &turns[4].1;
    assert_eq!(
        repair["parent"]["source_digest"],
        factorium_domain::catalog::hash(BAD)
    );
    assert_eq!(repair["source"], BAD);
    assert_eq!(repair["finding_ids"], json!(["qa-1", "review-1"]));
    assert_eq!(repair["review"]["findings"][0]["fix"], "Use previous count");
    assert_eq!(turns[5].1["candidate"], GOOD);
    assert!(!turns[6].1.to_string().contains("Use increments"));
    assert_eq!(end["state"], "verified");
    assert_eq!(
        end["verified"]["source_digest"],
        factorium_domain::catalog::hash(GOOD)
    );
    assert_eq!(end["checks"], 2);
    assert_eq!(end["spent"], 7 * 4500);
    assert_eq!(end["held"], 0);
}

#[tokio::test]
async fn workflow_rechecks_real_clock_failure_even_after_two_passes() {
    if env::var_os("SANDBOX_DOCKER_TEST").is_none() {
        return;
    }
    let timestamp = GOOD.replace("{n:(s.n", "{stamp:Date.now(),n:(s.n");
    let (end, turns) = journey(
        vec![
            brief(),
            candidate(&timestamp, &[]),
            pass(&[]),
            pass(&[]),
            candidate(GOOD, &[]),
            pass(&[]),
            pass(&[]),
        ],
        1,
        true,
    )
    .await;
    assert_eq!(turns[4].1["checks"]["failed"], json!(["replay"]));
    assert_eq!(turns[5].1["checks"]["failed"], json!([]));
    assert_eq!(end["state"], "verified");
    assert_eq!(end["checks"], 2);
    assert_eq!(end["transitions"].as_array().unwrap().len(), 9);
    let (end, turns) = journey(
        vec![brief(), candidate("import './other.mjs'", &[])],
        0,
        true,
    )
    .await;
    assert_eq!(end["state"], "repair_limit");
    assert_eq!(end["transitions"][2]["problem"], "exports");
    assert_eq!(turns.len(), 2);
}

#[tokio::test]
async fn workflow_required_stops_and_clean_first_pass() {
    let mut suggestion = review("Prefer short text");
    suggestion["findings"][0]["severity"] = json!("suggestion");
    suggestion["verdict"] = json!("pass");
    let (end, turns) = journey(
        vec![brief(), candidate(GOOD, &[]), pass(&[]), suggestion],
        3,
        false,
    )
    .await;
    assert_eq!(end["state"], "verified");
    assert_eq!(turns.len(), 4);
    let mut conflict = review("Change the total");
    conflict["findings"][0]["expected"] = json!("9");
    let mut blocked = review("Ask the owner");
    blocked["verdict"] = json!("blocked");
    for (last, reason, repairs) in [
        (conflict, "needs_decision", 3),
        (blocked, "blocked", 3),
        (review("Fix"), "repair_limit", 0),
    ] {
        let (end, turns) = journey(
            vec![brief(), candidate(GOOD, &[]), pass(&[]), last],
            repairs,
            false,
        )
        .await;
        assert_eq!(end["state"], reason);
        assert_eq!(turns.len(), 4);
        assert!(end["verified"].is_null());
    }
    for (next, assessment, reason) in [
        (GOOD, None, "repeated_source"),
        (BAD, Some(pass(&[])), "unresolved"),
        (BAD, Some(review("Paraphrased fix")), "no_progress"),
    ] {
        let mut script = vec![
            brief(),
            candidate(GOOD, &[]),
            pass(&[]),
            review("First finding"),
            candidate(next, &["review-1"]),
        ];
        if let Some(a) = assessment {
            script.extend([pass(&[]), a]);
        }
        let (end, turns) = journey(script, 3, false).await;
        assert_eq!(end["state"], reason);
        assert_eq!(end["checks"], if next == GOOD { 1 } else { 2 });
        assert_eq!(turns[4].1["finding_ids"], json!(["review-1"]));
        assert!(end["verified"].is_null());
    }
}

fn regression(labels: usize) -> Value {
    let mut item = review("Check replay");
    let f = &mut item["findings"][0];
    f["criterion"] = json!("replay");
    f["evidence"] = json!("inferred");
    f["actions"] = json!(vec!["Add"; labels]);
    f["expected"] = json!("deterministic");
    item
}

#[tokio::test]
async fn workflow_freezes_regressions_and_stops_at_capacity() {
    let mut script = vec![brief()];
    for i in 0..3 {
        let mut finding = regression(i + 2);
        if i > 0 {
            finding["resolved"] = json!(["review-1"]);
        }
        script.push(candidate(
            &format!("{GOOD} //{i}"),
            if i == 0 { &[] } else { &["review-1"] },
        ));
        script.extend([pass(&[]), finding]);
    }
    let (end, turns) = journey(script, 3, false).await;
    assert_eq!(end["state"], "needs_decision");
    assert_eq!(turns.len(), 10);
    for (i, pos) in [4, 7].iter().enumerate() {
        assert_eq!(
            turns[*pos].1["regressions"].as_array().unwrap().len(),
            i + 1
        );
        assert_eq!(turns[*pos].1["brief"], brief());
        assert_eq!(
            turns[*pos + 1].1["checks"]["observations"]
                .as_array()
                .unwrap()
                .len(),
            i + 2
        );
    }
}

#[tokio::test]
async fn workflow_intake_stops_before_build() {
    for (outcome, reason) in [
        ("question", "Which total do you want?"),
        ("unsupported", "Voice capture needs a native app"),
    ] {
        let reply = json!({"profile":"unknown","outcome":outcome,"intent":reason,"assumptions":[],"exclusions":[],"examples":[]});
        let (end, turns) = journey(vec![reply], 3, false).await;
        assert_eq!(end["state"], outcome);
        assert_eq!(end["clarification"], reason);
        assert_eq!(turns.len(), 1);
    }
}

#[tokio::test]
async fn workflow_preserves_scope_and_rejects_conflicting_examples() {
    let mut native = brief();
    native["profile"] = json!("native");
    let (end, turns) = journey(vec![native], 3, false).await;
    assert_eq!(turns.len(), 1);
    assert_eq!(end["state"], "unsupported");
    let mut conflict = brief();
    let mut case = conflict["examples"][0].clone();
    case["comparison"] = json!("equals");
    case["expected"] = json!("0");
    conflict["examples"].as_array_mut().unwrap().push(case);
    let (end, turns) = journey(vec![conflict], 3, false).await;
    assert_eq!(end["state"], "needs_decision");
    assert_eq!(turns.len(), 1);
}

#[tokio::test]
async fn workflow_three_repairs_at_most() {
    let mut script = vec![brief()];
    for i in 0..4 {
        let mut item = regression(i);
        if i > 0 {
            item["resolved"] = json!(["review-1"]);
        }
        script.extend([
            candidate(
                &format!("{GOOD} //{i}"),
                if i == 0 { &[] } else { &["review-1"] },
            ),
            pass(&[]),
            item,
        ]);
    }
    let (end, turns) = journey(script, 3, false).await;
    assert_eq!(turns.len(), 13);
    assert_eq!(end["checks"], 4);
    assert_eq!(end["state"], "repair_limit");
    assert!(end["verified"].is_null());
}

type Turns = Arc<Mutex<Vec<(String, Value)>>>;
async fn scripted(
    script: Vec<Value>,
    real: bool,
    origin: String,
) -> (Arc<App>, Turns, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let rate = tariff(CLAUDE).unwrap();
    let provider = Provider::loopback(rate.clone(), listener.local_addr().unwrap().port()).unwrap();
    let log = Arc::new(Mutex::new(vec![]));
    let seen = log.clone();
    let replies = Arc::new(Mutex::new(VecDeque::from(script)));
    let server = Router::new().fallback(move |Json(body): Json<Value>| async move {
        let role = body["system"]
            .as_str()
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap()
            .to_owned();
        let message_text = &body["messages"][0]["content"];
        let input = if role == "intake" {
            message_text.clone()
        } else {
            serde_json::from_str(message_text.as_str().unwrap()).unwrap()
        };
        seen.lock().await.push((role, input));
        let reply = replies
            .lock()
            .await
            .pop_front()
            .expect("unexpected provider request");
        Json(message(&reply.to_string()))
    });
    let server = tokio::spawn(async move { axum::serve(listener, server).await.unwrap() });
    let mut session = Session::new(Ledger::open(&folder()).unwrap());
    session.connection = Some((provider.into(), rate));
    if !real {
        session.workflow.test_check = Some(record);
    }
    let app = Arc::new(App {
        token: nonce(),
        origin,
        worker: LOCAL.into(),
        session: Mutex::new(session),
    });
    (app, log, server)
}

fn insight(stage: &str) -> Value {
    json!({"stage":stage,"finding":format!("Hypothesis from {stage}"),"recommendation":"Use simple labels","decision":"continue"})
}

#[tokio::test]
async fn workflow_journal_journey() -> Result<()> {
    if env::var_os("SANDBOX_DOCKER_TEST").is_none() {
        return Ok(());
    }
    let note = "I want to journal my mood and see how I have been feeling lately.";
    let mut plan = brief();
    plan["intent"] = json!(note);
    plan["examples"] = json!([
        {"presses":[],"buttons":["Happy","Neutral","Sad"]},
        {"presses":["Happy","Sad","Neutral","Happy","Happy","Sad"],"field":"body","comparison":"equals",
        "expected":"Happy 3, Neutral 1, Sad 2. Recent Sad, Happy, Happy, Neutral, Sad"},
        {"presses":vec!["Happy";32],"field":"body","comparison":"equals","expected":"Happy 32, Neutral 0, Sad 0. Recent Happy, Happy, Happy, Happy, Happy"}
    ]);
    let mut rejected = plan.clone();
    rejected["examples"][0]["buttons"] = json!([]);
    let source = "export function view(s){const e=s.list||[];const labels=['Happy','Neutral','Sad'];return {title:'Journal',body:labels.map(m=>m+' '+e.filter(x=>x===m).length).join(', ')+(e.length?'. Recent '+e.slice(-5).reverse().join(', '):''),actions:labels}} export function update(s,a){return {list:[...(s.list||[]),a]}}";
    let invalid = source.replace("title:'Journal'", "title:JSON.stringify(s)");
    let hidden = source.replace("{list:", "{stamp:Date.now(),list:");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let host = listener.local_addr()?.to_string();
    let (app, log, provider) = scripted(
        vec![
            rejected,
            plan,
            insight("market"),
            insight("research"),
            insight("feasibility"),
            candidate(&invalid, &[]),
            candidate(&hidden, &["validation"]),
            pass(&[]),
            pass(&[]),
            candidate(source, &[]),
            pass(&[]),
            pass(&[]),
        ],
        true,
        format!("http://{host}"),
    )
    .await;
    let console = PathBuf::from(checks::ROOT).join("apps/console");
    let router = sandbox_router(
        app.clone(),
        host,
        fs::read_to_string(console.join("dist/sandbox.js"))?,
        fs::read_to_string(console.join("dist/sandbox.css"))?,
    );
    let http = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let input = json!({"url":format!("{}#{}",app.origin,app.token),"note":note});
    let result = tokio::task::spawn_blocking(move || -> Result<bool> {
        let mut child = Process::new("node")
            .current_dir(console)
            .arg("workflow-journey.mjs")
            .env_clear()
            .env("PATH", env::var_os("PATH").context("PATH")?)
            .env("HOME", env::var_os("HOME").context("HOME")?)
            .stdin(Stdio::piped())
            .spawn()?;
        writeln!(child.stdin.take().context("browser")?, "{input}")?;
        Ok(child.wait()?.success())
    })
    .await??;
    http.abort();
    provider.abort();
    let end = driver::control(app, Control::Snapshot, || Ok(None)).await?;
    let timings: Vec<_> = end["transitions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|e| (&e["stage"], &e["duration_ms"]))
        .collect();
    eprintln!(
        "journal stage durations in ms {} total {} state {}",
        json!(timings),
        end["elapsed_ms"],
        end["state"]
    );
    assert!(result);
    let turns = log.lock().await;
    assert_eq!(turns.len(), 12);
    assert_eq!(turns[0], turns[1]);
    assert_eq!(turns[0].1, note);
    assert_eq!(
        turns[5].1["brief"]["examples"][0]["buttons"],
        json!(["Happy", "Neutral", "Sad"])
    );
    assert_eq!(turns[9].1["checks"]["failed"], json!(["replay"]));
    assert_eq!(turns[6].1["source"], invalid);
    assert_eq!(turns[6].1["validation"]["rule"], "json_stringify");
    assert_eq!(turns[9].1["source"], hidden);
    assert_eq!(turns[10].1["checks"]["failed"], json!([]));
    assert_eq!(turns[10].1, turns[11].1);
    assert_eq!(end["state"], "verified");
    assert_eq!(end["corrections"], 1);
    assert_eq!(end["checks"], 2);
    assert_eq!(end["versions"], 3);
    assert_eq!(end["spent"], 54000);
    assert_eq!(end["held"], 0);
    assert_eq!(timings.len(), 15);
    assert!(timings.iter().all(|(_, ms)| ms.is_u64()));
    assert_eq!(
        turns[5].1["discovery"],
        json!([
            insight("market"),
            insight("research"),
            insight("feasibility")
        ])
    );
    assert_eq!(turns[3].1["hypotheses"][0], insight("market"));
    assert_eq!(turns[4].1["hypotheses"][1], insight("research"));
    Ok(())
}

#[tokio::test]
async fn workflow_review_only_repair_obeys_quoted_rounds() {
    let mut finding = regression(2);
    finding["findings"][0]["fix"] = json!("Preserve the count on the second Add");
    finding["findings"][0]["observed"] = json!("Two Adds leave the count at one");
    let stuck = GOOD.replace("(s.n||0)+1", "1");
    let mut script = vec![brief(), candidate(&stuck, &[]), pass(&[]), finding];
    // Six calls cannot fund both assessors a second time, even when
    // cheaper completions leave enough money for another revision.
    let (stop, turns) = budget_journey(script.clone(), 3, false, 459_264 - 1).await;
    assert_eq!(stop["state"], "repair_limit");
    assert_eq!(stop["call_limit"], 6);
    assert_eq!(stop["repair_limit"], 2);
    assert_eq!(turns.len(), 4);
    assert_eq!(stop["held"], 0);
    assert_eq!(stop["spent"], 18000);
    script.extend([
        candidate(GOOD, &["review-1"]),
        pass(&[]),
        pass(&["review-1"]),
    ]);
    let (end, turns) = budget_journey(
        script,
        3,
        env::var_os("SANDBOX_DOCKER_TEST").is_some(),
        459_264,
    )
    .await;
    assert_eq!(turns.len(), 7);
    assert_eq!(turns[4].1["checks"]["failed"], json!([]));
    assert_eq!(turns[4].1["automation"]["verdict"], "pass");
    assert_eq!(
        turns[4].1["review"]["findings"][0]["fix"],
        "Preserve the count on the second Add"
    );
    assert_eq!(turns[4].1["finding_ids"], json!(["review-1"]));
    assert_eq!(
        turns[4].1["regressions"][0]["presses"],
        json!(["Add", "Add"])
    );
    assert_eq!(turns[5].1["checks"]["failed"], json!([]));
    assert_eq!(end["state"], "verified");
    assert_eq!(end["held"], 0);
    assert_eq!(end["spent"], 31500);
}

fn malformed_brief() -> Value {
    let mut value = brief();
    value["examples"][0]["comparison"] = json!("not-a-comparison");
    value
}

#[tokio::test]
async fn workflow_correction_per_role() {
    let mut wrong = pass(&[]);
    // A malformed verdict may be corrected. An explicit revise must be preserved.
    wrong["verdict"] = json!("unknown");
    let (end, turns) = journey(
        vec![
            malformed_brief(),
            brief(),
            candidate("", &[]),
            candidate(GOOD, &[]),
            wrong.clone(),
            pass(&[]),
            wrong,
            pass(&[]),
        ],
        3,
        false,
    )
    .await;
    assert_eq!(end["state"], "verified");
    assert_eq!(turns.len(), 8);
    for pair in turns.chunks_exact(2) {
        assert_eq!(pair[0], pair[1]);
    }
    assert_eq!(end["checks"], 1);
    assert_eq!(end["versions"], 1);
    assert_eq!(end["corrections"], 4);
    assert_eq!(end["spent"], 36000);
    assert_eq!(end["held"], 0);
    assert_eq!(end["transitions"][0]["problem"], "brief_comparison");
    assert_eq!(end["transitions"][1]["correction"], true);
    assert!(!end.to_string().contains("not-a-comparison"));
}

#[tokio::test]
async fn workflow_correction_caps() {
    for (budget, attempts) in [(277_248, 1), (337_920, 2)] {
        let (end, turns) =
            budget_journey(vec![malformed_brief(), malformed_brief()], 0, false, budget).await;
        assert_eq!(end["state"], "correction_limit");
        assert_eq!(turns.len(), attempts);
        assert_eq!(end["spent"], attempts * 4500);
        assert_eq!(end["held"], 0);
    }
    let (end, turns) = journey(
        vec![
            json!({}),
            brief(),
            json!({}),
            candidate(BAD, &[]),
            json!({}),
            pass(&[]),
            json!({}),
            review("fix"),
            json!({}),
        ],
        3,
        false,
    )
    .await;
    assert_eq!(turns.len(), 9);
    assert_eq!(end["corrections"], 4);
    assert_eq!(end["state"], "correction_limit");
}

#[tokio::test]
async fn workflow_correction_during_repair() {
    let (end, turns) = journey(
        vec![
            brief(),
            candidate(BAD, &[]),
            pass(&[]),
            review("increment"),
            json!({}),
            candidate(GOOD, &["review-1"]),
            pass(&[]),
            pass(&["review-1"]),
        ],
        1,
        false,
    )
    .await;
    assert_eq!(turns.len(), 8);
    assert_eq!(turns[4], turns[5]);
    assert_eq!(end["state"], "verified");
    assert_eq!(end["versions"], 2);
    assert_eq!(end["corrections"], 1);
    assert_eq!(end["repair_limit"], 1);
}

#[tokio::test]
async fn workflow_feedback_inspection_is_explicit_and_run_bound() {
    let mut qa = review("PRIVATE");
    qa["findings"][0]["observed"] = json!(" ");
    let mut rev = review(" ");
    rev["findings"][0]["test"] = json!("PRIVATE");
    for item in [&mut qa, &mut rev] {
        item["verdict"] = json!("pass");
        item["findings"][0]["severity"] = json!("suggestion");
    }
    let mut idea = brief();
    idea["exclusions"] = json!((0..9).map(|i| format!("PRIVATE {i}")).collect::<Vec<_>>());
    let (app, _, server) = scripted(
        vec![
            idea,
            brief(),
            candidate("PRIVATE", &["fake"]),
            candidate(GOOD, &[]),
            qa,
            pass(&[]),
            rev,
            pass(&[]),
        ],
        false,
        String::new(),
    )
    .await;
    let control = |cmd| driver::control(app.clone(), cmd, || Ok(None));
    let q = control(Control::Preview {
        discovery: false,
        source_limit: MAX_SOURCE,
        note: "Count taps".into(),
        base: None,
        repairs: 3,
        correct: true,
        seconds: 600,
        limit: 1_000_000,
    })
    .await
    .unwrap();
    let end = control(Control::Start {
        id: q["id"].as_str().unwrap().into(),
    })
    .await
    .unwrap();
    assert_eq!(end["state"], "verified");
    assert!(!end.to_string().contains("PRIVATE"));
    let run = q["run"].as_str().unwrap();
    let inspect = |id: &str, sequence: usize| {
        control(
            serde_json::from_value(json!({"kind":"inspect_rejected","run":id,"sequence":sequence}))
                .unwrap(),
        )
    };
    for (i, field) in ["exclusions", "addressed", "observed", "fix"]
        .iter()
        .enumerate()
    {
        let e = &end["transitions"][i * 2 + usize::from(i >= 2)];
        assert!(
            e["guidance"].as_str().unwrap_or_default().contains(field),
            "{field}"
        );
        assert_eq!(e["inspectable"], true);
        let n = e["sequence"].as_u64().unwrap() as usize;
        assert!(
            inspect(run, n).await.unwrap()["answer"]
                .as_str()
                .unwrap()
                .contains("PRIVATE")
        );
        assert!(inspect(run, n + 1).await.is_err());
        assert!(inspect(&nonce(), n).await.is_err());
    }
    let balance = serde_json::to_string(&app.session.lock().await.ledger.data).unwrap();
    assert!(!balance.contains("PRIVATE"));
    assert!(balance.contains("exclusions"));
    control(Control::Clear { run: run.into() }).await.unwrap();
    assert!(inspect(run, 1).await.is_err());
    server.abort();
}

#[tokio::test]
async fn workflow_static_repair_uses_one_grant() {
    if env::var_os("SANDBOX_DOCKER_TEST").is_none() {
        return;
    }
    let invalid = GOOD.replace("String(s.n||0)", "JSON.stringify(s)");
    for (budget, repairs) in [(337_919, 3), (926_976, 0)] {
        let (end, turns) = budget_journey(
            vec![brief(), candidate(&invalid, &[])],
            repairs,
            true,
            budget,
        )
        .await;
        assert_eq!(end["state"], "repair_limit");
        assert_eq!(turns.len(), 2);
        assert_eq!(end["held"], 0);
        assert_eq!(end["checks"], 0);
        assert_eq!(end["transitions"][2]["problem"], "json_stringify");
    }
    let (end, turns) = journey(
        vec![
            brief(),
            candidate(&invalid, &[]),
            candidate(GOOD, &["validation"]),
            pass(&[]),
            pass(&[]),
        ],
        1,
        true,
    )
    .await;
    assert_eq!(end["state"], "verified");
    assert_eq!(end["verified"]["revision"], 2);
    assert_eq!(end["checks"], 1);
    assert_eq!(end["corrections"], 0);
    assert_eq!(end["spent"], 5 * 4500);
    assert_eq!(end["held"], 0);
    assert_eq!(
        turns.iter().map(|t| t.0.as_str()).collect::<Vec<_>>(),
        ["intake", "frontend", "frontend", "automation", "review"]
    );
    let input = &turns[2].1;
    assert_eq!(input["source"], invalid);
    assert_eq!(
        input["parent"]["source_digest"],
        factorium_domain::catalog::hash(&invalid)
    );
    assert_eq!(input["brief"], brief());
    assert!(
        input["validation"]["guidance"]
            .as_str()
            .unwrap()
            .contains("JSON.stringify")
    );
    assert_eq!(input["finding_ids"], json!(["validation"]));
    assert!(input.get("checks").is_none());
    assert_eq!(turns[3].1, turns[4].1);
    assert_eq!(turns[3].1["candidate"], GOOD);
}

#[tokio::test]
async fn workflow_static_repair_preserves_prior_review() {
    if env::var_os("SANDBOX_DOCKER_TEST").is_none() {
        return;
    }
    let bad = GOOD.replace("String(s.n||0)", "JSON.stringify(s)");
    let (end, turns) = journey(
        vec![
            brief(),
            candidate(BAD, &[]),
            pass(&[]),
            regression(2),
            candidate(&bad, &["review-1"]),
            candidate(GOOD, &["review-1", "validation"]),
            pass(&[]),
            pass(&["review-1"]),
        ],
        2,
        true,
    )
    .await;
    assert_eq!(end["state"], "verified");
    assert_eq!(turns[5].1["finding_ids"], json!(["review-1", "validation"]));
    assert_eq!(turns[5].1["regressions"], turns[4].1["regressions"]);
    assert_eq!(
        turns[7].1["regressions"][0]["presses"],
        json!(["Add", "Add"])
    );
    assert_eq!(
        turns[7].1["prior_blockers"]["review-1"]["criterion"],
        "replay"
    );
    assert_eq!(end["checks"], 2);
    assert_eq!(end["versions"], 3);
}

#[test]
fn workflow_static_contract_for_both_providers() {
    for model in [OPENAI, CLAUDE] {
        let rate = tariff(model).unwrap();
        let mut run = Artifacts::new(nonce(), "Count taps".into(), None).unwrap();
        let mut reply = workflow_answer(brief());
        reply.usage.as_mut().unwrap().micros = rate.charge(100, 50).unwrap();
        if model == OPENAI {
            reply.stop = Some("completed");
        }
        rate.workflow_body(&run, Role::Intake)
            .unwrap()
            .capture(&mut run, &reply)
            .unwrap();
        let turn = rate.workflow_body(&run, Role::Frontend).unwrap();
        let system = turn.body()[if model == OPENAI {
            "instructions"
        } else {
            "system"
        }]
        .as_str()
        .unwrap();
        for required in [
            "JSON.stringify",
            "join",
            "Math.floor",
            "numeric",
            "8192",
            "startsWith",
        ] {
            assert!(system.contains(required), "{required}");
        }
    }
}

#[tokio::test]
async fn workflow_static_repeated_invalid_code_stops() {
    if env::var_os("SANDBOX_DOCKER_TEST").is_none() {
        return;
    }
    let invalid = GOOD.replace("String(s.n||0)", "JSON.stringify(s)");
    let (end, turns) = journey(
        vec![
            brief(),
            candidate(&invalid, &[]),
            candidate(&invalid, &["validation"]),
        ],
        3,
        true,
    )
    .await;
    assert_eq!(end["state"], "repeated_source");
    assert_eq!(end["checks"], 0);
    assert_eq!(end["held"], 0);
    assert_eq!(turns.len(), 3);
}

#[tokio::test]
async fn workflow_static_worker_failure_never_orders_repair() {
    let (app, log, server) =
        scripted(vec![brief(), candidate(GOOD, &[])], false, String::new()).await;
    app.session.lock().await.workflow.test_check = Some(|_| anyhow::bail!("worker unavailable"));
    let control = |cmd| driver::control(app.clone(), cmd, || Ok(None));
    let q = control(Control::Preview {
        discovery: false,
        source_limit: MAX_SOURCE,
        note: "Count taps".into(),
        base: None,
        repairs: 3,
        correct: true,
        seconds: 600,
        limit: 1_000_000,
    })
    .await
    .unwrap();
    let end = control(Control::Start {
        id: q["id"].as_str().unwrap().into(),
    })
    .await
    .unwrap();
    server.abort();
    assert_eq!(end["state"], "inconclusive_checks");
    assert_eq!(end["held"], 0);
    assert_eq!(end["versions"], 1);
    assert!(end["transitions"][2].get("validation").is_none());
    assert_eq!(log.lock().await.len(), 2);
}

#[test]
fn workflow_static_rejection_is_bound_to_pending_check() -> Result<()> {
    use factorium_domain::agent_workflow::{Artifacts, Event, NextEffect, Receipt, Role, advance};
    let mut run = Artifacts::new("run".into(), "Count taps".into(), None)?;
    for (role, reply) in [
        (Role::Intake, brief()),
        (Role::Frontend, candidate(GOOD, &[])),
    ] {
        let receipt = Receipt {
            role,
            input_digest: run.input_digest(role)?,
            prompt_digest: "prompt".into(),
            model: CLAUDE.into(),
            request_digest: "request".into(),
            micros: 4500,
        };
        run.validate_output(receipt, &reply.to_string())?;
    }
    let issue = serde_json::from_value(json!({"rule":"syntax","line":1,"column":3}))?;
    let subject = run.candidate_subject()?;
    let mut stale = subject.clone();
    stale.revision += 1;
    assert!(advance(run.clone(), Event::Rejected(stale, issue)).is_err());
    let (run, next) = advance(run, Event::Rejected(subject.clone(), issue))?;
    assert_eq!(next, NextEffect::Send(Role::Frontend));
    assert!(run.input(Role::Automation).is_err());
    assert!(advance(run, Event::Rejected(subject, issue)).is_err());
    Ok(())
}

#[tokio::test]
async fn workflow_static_rejections_exhaust_repairs_even_with_unused_calls() {
    if env::var_os("SANDBOX_DOCKER_TEST").is_none() {
        return;
    }
    let (end, turns) = journey(
        vec![
            brief(),
            candidate("invalid1", &[]),
            candidate("missing addressed", &[]),
            candidate("invalid2", &["validation"]),
            candidate("invalid3", &["validation"]),
            candidate("invalid4", &["validation"]),
        ],
        3,
        true,
    )
    .await;
    assert_eq!(end["state"], "repair_limit");
    assert_eq!(end["versions"], 4);
    assert_eq!(end["corrections"], 1);
    assert_eq!(end["checks"], 0);
    assert_eq!(turns.len(), 6);
    assert_eq!(turns[2], turns[3]);
    assert_eq!(turns[5].1["source"], "invalid3");
    assert_eq!(turns[5].1["finding_ids"], json!(["validation"]));
    assert_eq!(end["spent"], 6 * 4500);
    assert_eq!(end["held"], 0);
}

fn screen(examples: Value) -> Value {
    let mut b = brief();
    b["examples"] = examples;
    b
}

#[tokio::test]
async fn workflow_buttons_frozen_across_real_replay_and_reviews() {
    if env::var_os("SANDBOX_DOCKER_TEST").is_none() {
        return;
    }
    let plan = screen(json!([
        {"presses":[],"buttons":["Start"]},
        {"presses":["Start","Add","Add"],"buttons":["Add","Clear"]},
        {"presses":["Start","Add","Add"],"field":"body","comparison":"equals","expected":"2"}
    ]));
    let src = "export function view(s){return {title:'Total',body:String(s.n||0),actions:s.started?['Add','Clear']:['Start']}} export function update(s,a){return {started:true,n:a==='Add'?(s.n||0)+1:0}}";
    let (end, turns) = journey(
        vec![plan.clone(), candidate(src, &[]), pass(&[]), pass(&[])],
        1,
        true,
    )
    .await;
    assert_eq!(end["state"], "verified");
    assert_eq!(end["corrections"], 0);
    assert_eq!(turns.len(), 4);
    for (_, data) in &turns[1..] {
        assert_eq!(data["brief"], plan);
    }
    assert_eq!(turns[2].1["checks"]["failed"], json!([]));
}

#[tokio::test]
async fn workflow_buttons_legacy_format_only_costs_one_intake_call() {
    let legacy = screen(json!([
        {"actions":[],"field":"actions","comparison":"equals","expected":r#" [ "Ä", "Clear" ] "#},
        {"actions":["Ä","Ä"],"field":" Body ","comparison":" EQUALS ","expected":" 2 "}
    ]));
    let (end, turns) = journey(
        vec![legacy, candidate(GOOD, &[]), pass(&[]), pass(&[])],
        1,
        false,
    )
    .await;
    assert_eq!(end["state"], "verified");
    assert_eq!(
        turns[1].1["brief"]["examples"],
        json!([
            {"presses":[],"buttons":["Ä","Clear"]},
            {"presses":["Ä","Ä"],"field":"body","comparison":"equals","expected":" 2 "}
        ])
    );
    assert_eq!(end["corrections"], 0);
    assert_eq!(end["calls"], 4);
    assert_eq!(end["spent"], 4 * 4500);
}

#[tokio::test]
async fn workflow_buttons_faults_are_distinct_and_stop_after_one_correction() {
    let empty = screen(json!([{"presses":[],"buttons":[]}]));
    let duplicate =
        screen(json!([{"presses":["PRIVATE","PRIVATE"],"buttons":["PRIVATE","PRIVATE"]}]));
    let (end, turns) = journey(vec![empty, duplicate], 3, false).await;
    assert_eq!(end["state"], "correction_limit");
    assert_eq!(turns.len(), 2);
    assert_eq!(turns[0], turns[1]);
    assert_eq!(end["held"], 0);
    assert_eq!(end["spent"], 9000);
    assert_eq!(end["transitions"][0]["problem"], "brief_buttons_empty");
    assert_eq!(end["transitions"][1]["problem"], "brief_buttons_duplicate");
    let hint = end["transitions"][1]["guidance"].as_str().unwrap();
    assert!(hint.contains("buttons[1]") && hint.contains("buttons[0]"));
    assert!(!end.to_string().contains("PRIVATE"));
}

#[tokio::test]
async fn workflow_buttons_conflicting_order_needs_a_decision() {
    let conflict = screen(json!([
        {"presses":[],"buttons":["Next","Reset"]},
        {"presses":[],"buttons":["Reset","Next"]}
    ]));
    let (end, turns) = journey(vec![conflict], 3, false).await;
    assert_eq!(end["state"], "needs_decision");
    assert_eq!(turns.len(), 1);
}

#[tokio::test]
async fn workflow_buttons_blocker_keeps_the_ordered_expectation() {
    let plan = screen(json!([{"presses":["Add"],"buttons":["Add","Reset"]}]));
    let mut finding = review("Show the reset button");
    finding["findings"][0]["expected"] = json!(["Add", "Reset"]);
    let (end, turns) = journey(
        vec![
            plan,
            candidate(BAD, &[]),
            pass(&[]),
            finding,
            candidate(GOOD, &["review-1"]),
            pass(&[]),
            pass(&["review-1"]),
        ],
        1,
        false,
    )
    .await;
    assert_eq!(end["state"], "verified");
    assert_eq!(
        turns[4].1["review"]["findings"][0]["expected"],
        json!(["Add", "Reset"])
    );
}

#[test]
fn workflow_buttons_generic_provider_contract_and_rejections() {
    for model in [CLAUDE, OPENAI] {
        let rate = tariff(model).unwrap();
        let mut run = Artifacts::new(nonce(), "A timer".into(), None).unwrap();
        let turn = rate.workflow_body(&run, Role::Intake).unwrap();
        let body = turn.body();
        let format = if model == OPENAI {
            &body["text"]["format"]
        } else {
            &body["output_config"]["format"]
        };
        let choices = &format["schema"]["properties"]["examples"]["items"]["anyOf"];
        assert!(
            choices
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v["properties"]["buttons"]["type"] == "array"
                    && v["properties"]["presses"]["type"] == "array")
        );
        for (example, code) in [
            (json!({"presses":[],"buttons":[" "]}), "brief_labels"),
            (
                json!({"presses":[],"buttons":["é".repeat(33)]}),
                "brief_labels",
            ),
            (json!({"presses":[],"buttons":vec!["A";9]}), "brief_labels"),
            (
                json!({"presses":vec!["A";33],"buttons":["B"]}),
                "brief_actions",
            ),
            (json!({"presses":[],"buttons":false}), "workflow_shape"),
            (json!([[], ["Go"]]), "workflow_shape"),
            (json!({"presses":[]}), "workflow_shape"),
            (json!({"buttons":["Next"]}), "workflow_shape"),
            (
                json!({"presses":[],"actions":[],"buttons":["A"]}),
                "workflow_shape",
            ),
            (
                json!({"presses":[],"buttons":["A"],"expected":"A"}),
                "workflow_shape",
            ),
            (
                json!({"actions":[],"field":"actions","comparison":"equals","expected":"[]"}),
                "brief_buttons_empty",
            ),
            (
                json!({"presses":[],"buttons":["A"],"PRIVATE":true}),
                "workflow_shape",
            ),
        ] {
            let mut reply = workflow_answer(screen(json!([example])));
            reply.usage.as_mut().unwrap().micros = rate.charge(100, 50).unwrap();
            if model == OPENAI {
                reply.stop = Some("completed");
            }
            let err = rate
                .workflow_body(&run, Role::Intake)
                .unwrap()
                .capture(&mut run, &reply)
                .unwrap_err();
            let problem = err
                .downcast::<factorium_domain::agent_workflow::OutputProblem>()
                .unwrap();
            assert_eq!(problem.code(), code);
            assert!(!problem.guidance().contains("PRIVATE"));
            assert!(run.receipts().is_empty());
        }
    }
}

#[test]
fn workflow_buttons_duplicate_fields_rejected_before_normalization() {
    let rate = tariff(CLAUDE).unwrap();
    let mut run = Artifacts::new(nonce(), "A timer".into(), None).unwrap();
    let mut reply = workflow_answer(screen(json!([{"presses":[],"buttons":["Start"]}])));
    reply.answer = Some(
        reply
            .answer
            .unwrap()
            .replace(r#""buttons":"#, r#""buttons":[],"buttons":"#),
    );
    let err = rate
        .workflow_body(&run, Role::Intake)
        .unwrap()
        .capture(&mut run, &reply)
        .unwrap_err();
    assert_eq!(
        err.downcast::<factorium_domain::agent_workflow::OutputProblem>()
            .unwrap()
            .code(),
        "workflow_shape"
    );
    assert!(run.receipts().is_empty());
}

#[tokio::test]
async fn workflow_buttons_order_is_checked_in_replay() {
    if env::var_os("SANDBOX_DOCKER_TEST").is_none() {
        return;
    }
    let plan = screen(json!([{"presses":[],"buttons":["Left","Right"]}]));
    let src = GOOD.replace("['Add']", "['Right','Left']");
    let (end, turns) = journey(
        vec![plan, candidate(&src, &[]), pass(&[]), pass(&[])],
        0,
        true,
    )
    .await;
    assert_eq!(end["state"], "repair_limit");
    assert_eq!(turns[2].1["checks"]["failed"], json!(["AC1"]));
    assert_eq!(turns[2].1, turns[3].1);
}

#[tokio::test]
async fn workflow_buttons_assumed_label_allows_a_behavior_only_check() {
    if env::var_os("SANDBOX_DOCKER_TEST").is_none() {
        return;
    }
    let mut plan = screen(
        json!([{"presses":["Add","Add"],"field":"body","comparison":"contains","expected":"2"}]),
    );
    plan["assumptions"] = json!(["Use Add as the increment label."]);
    let (end, turns) = journey(
        vec![plan.clone(), candidate(GOOD, &[]), pass(&[]), pass(&[])],
        0,
        true,
    )
    .await;
    assert_eq!(end["state"], "verified");
    assert_eq!(end["corrections"], 0);
    assert_eq!(turns[2].1["checks"]["observations"], json!(["2"]));
    for (_, input) in &turns[1..] {
        assert_eq!(input["brief"], plan);
    }
}

#[test]
fn workflow_buttons_object_required_even_for_valid_positional_values() {
    let rate = tariff(CLAUDE).unwrap();
    let mut run = Artifacts::new(nonce(), "A timer".into(), None).unwrap();
    let reply = workflow_answer(
        json!(["buttons","ready","A timer",[],[],[{"presses":[],"buttons":["Go"]}]]),
    );
    let result = rate
        .workflow_body(&run, Role::Intake)
        .unwrap()
        .capture(&mut run, &reply);
    assert!(result.is_err());
    assert!(run.receipts().is_empty());
}

async fn size_journey(
    script: Vec<Value>,
    limit: usize,
    correct: bool,
) -> (Value, Value, Vec<(String, Value)>) {
    let (app, log, server) = scripted(script, false, String::new()).await;
    let control = |cmd| driver::control(app.clone(), cmd, || Ok(None));
    let preview=serde_json::from_value(json!({"kind":"preview","note":"Count taps","source_limit":limit,"seconds":600,"limit":838432,"repairs":3,"correct":correct})).unwrap();
    let q = control(preview).await.unwrap();
    let end = control(Control::Start {
        id: q["id"].as_str().unwrap().to_owned(),
    })
    .await
    .unwrap();
    let mut inspected = if end["versions"] != 0 {
        control(Control::Inspect {
            run: q["run"].as_str().unwrap().to_string(),
            revision: 1,
        })
        .await
        .unwrap()
    } else {
        json!({})
    };
    inspected["quote"] = q;
    server.abort();
    let turns = log.lock().await.clone();
    (end, inspected, turns)
}

#[tokio::test]
async fn workflow_size_default_full_module_reaches_real_docker_and_review() {
    if env::var_os("SANDBOX_DOCKER_TEST").is_none() {
        return;
    }
    let code = format!("{}{}", GOOD, " ".repeat(8192 - GOOD.len()));
    let (end, turns) = journey(
        vec![brief(), candidate(&code, &[]), pass(&[]), pass(&[])],
        3,
        true,
    )
    .await;
    assert_eq!(end["state"], "verified");
    assert_eq!(end["source_limit"], 8192);
    assert_eq!(end["corrections"], 0);
    assert_eq!(turns[2].1["candidate"], code);
    assert_eq!(turns[2].1, turns[3].1);
    assert_eq!(run(LOCAL, &code, &[0]).unwrap()["body"], "1");
    assert!(run(LOCAL, &format!("{code} "), &[]).is_err());
}

#[tokio::test]
async fn workflow_size_compaction_preserves_literals_and_identity() {
    let code = GOOD
        .replace("Taps", "A   naïve   counter")
        .replace("return {", "return     {");
    let original = code.replace(
        "export function",
        &format!("{}export function", " ".repeat(535)),
    );
    let (end, v, turns) = size_journey(
        vec![brief(), candidate(&original, &[]), pass(&[]), pass(&[])],
        1024,
        true,
    )
    .await;
    assert_eq!(end["state"], "verified");
    assert_eq!(end["spent"], 18000);
    assert_eq!(v["generated_bytes"], original.len());
    let accepted = v["source"].as_str().unwrap();
    assert!(accepted.contains("A   naïve   counter"));
    assert!(accepted.len() <= 1024);
    assert_eq!(turns[2].1["candidate"], accepted);
    assert_eq!(
        end["verified"]["source_digest"],
        factorium_domain::catalog::hash(accepted)
    );
    assert_eq!(v["quote"]["source_limit"], 1024);
    assert_eq!(v["quote"]["full_repairs"], 2);
    assert_eq!(v["quote"]["repairs"], 3);
    assert_eq!(v["quote"]["maximum"], 838432);
    assert_eq!(v["quote"]["calls"], 12);
    assert_eq!(v["quote"]["scope"]["frontend_output_tokens"], 3072);
    assert!(
        v["quote"]["scope"]["templates"]["frontend"]["system"]
            .as_str()
            .unwrap()
            .contains("max 1024 UTF-8 bytes")
    );
}

#[tokio::test]
async fn workflow_size_rewrite_has_numeric_guidance_and_separate_limit() {
    let code = "é".repeat(513);
    let (end, _, turns) = size_journey(
        vec![
            brief(),
            candidate(&code, &[]),
            candidate(GOOD, &[]),
            pass(&[]),
            pass(&[]),
        ],
        1024,
        true,
    )
    .await;
    assert_eq!(end["state"], "verified");
    assert_eq!(end["size_retries"], 1);
    assert_eq!(end["corrections"], 0);
    assert_eq!(end["versions"], 1);
    assert_eq!(end["spent"], 22500);
    assert_eq!(turns[1], turns[2]);
    let e = &end["transitions"][1];
    assert_eq!(e["problem"], "candidate_size");
    let hint = e["guidance"].as_str().unwrap();
    assert!(hint.contains("1026") && hint.contains("1024") && hint.contains("2 bytes"));
    assert!(!end.to_string().contains("éé"));
    for enabled in [false, true] {
        let (end, _, turns) = size_journey(
            vec![brief(), candidate(&code, &[]), candidate(&code, &[])],
            1024,
            enabled,
        )
        .await;
        assert_eq!(end["state"], "source_limit");
        assert_eq!(end["held"], 0);
        assert_eq!(turns.len(), if enabled { 3 } else { 2 });
        assert_eq!(end["versions"], 0);
    }
}

#[test]
fn workflow_size_frontend_output_and_followup_envelopes() {
    for model in [CLAUDE, OPENAI] {
        let rate = tariff(model).unwrap();
        let mut run = Artifacts::new(nonce(), "Count taps".into(), Some("x".repeat(8192))).unwrap();
        let mut reply = workflow_answer(brief());
        reply.usage.as_mut().unwrap().micros = rate.charge(100, 50).unwrap();
        if model == OPENAI {
            reply.stop = Some("completed");
        }
        rate.workflow_body(&run, Role::Intake)
            .unwrap()
            .capture(&mut run, &reply)
            .unwrap();
        let fe = rate.workflow_body(&run, Role::Frontend).unwrap();
        assert_eq!(
            fe.body()[if model == OPENAI {
                "max_output_tokens"
            } else {
                "max_tokens"
            }],
            3072
        );
        let unsafe_base = Artifacts::new(nonce(), "Count taps".into(), Some("x".repeat(8193)));
        assert!(unsafe_base.is_err());
    }
}

#[tokio::test]
async fn workflow_size_meter_is_scoped_to_the_frontend_turn() {
    let rate = tariff(CLAUDE).unwrap();
    let mut run = Artifacts::new(nonce(), "Count taps".into(), None).unwrap();
    let intake = rate.workflow_body(&run, Role::Intake).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let provider = Provider::loopback(rate.clone(), listener.local_addr().unwrap().port()).unwrap();
    let server = tokio::spawn(async move {
        let router = Router::new().fallback(|| async {
            let mut body = message(&candidate(GOOD, &[]).to_string());
            body["usage"]["output_tokens"] = json!(3072);
            Json(body)
        });
        axum::serve(listener, router).await.unwrap()
    });
    assert!(provider.workflow_turn(&intake).await.usage.is_none());
    intake.capture(&mut run, &workflow_answer(brief())).unwrap();
    let turn = rate.workflow_body(&run, Role::Frontend).unwrap();
    let reply = provider.workflow_turn(&turn).await;
    assert_eq!(reply.usage.as_ref().unwrap().micros, 47_580);
    turn.capture(&mut run, &reply).unwrap();
    assert!(rate.charge(500, 3072).is_err());
    server.abort();
}

#[test]
fn workflow_size_base_and_limit_are_bounded() {
    for limit in [0, 1023, 8193] {
        assert!(Artifacts::with_source_limit(nonce(), "Timer".into(), None, limit).is_err());
    }
    assert!(
        Artifacts::with_source_limit(nonce(), "Timer".into(), Some("é".repeat(513)), 1024).is_err()
    );
}

fn discovery_preview(limit: i64) -> Control {
    Control::Preview {
        discovery: true,
        source_limit: 8192,
        note: "Fictional seed not retained".into(),
        base: None,
        repairs: 3,
        correct: true,
        seconds: 600,
        limit,
    }
}

#[tokio::test]
async fn workflow_discovery_budget_block_and_history() -> Result<()> {
    let mut block = insight("feasibility");
    block["decision"] = json!("blocked");
    let (app, log, server) = scripted(
        vec![
            brief(),
            insight("research"),
            insight("market"),
            insight("research"),
            block,
        ],
        false,
        "http://localhost".into(),
    )
    .await;
    let call = |cmd| driver::control(app.clone(), cmd, || Ok(None));
    assert!(call(discovery_preview(459_263)).await.is_err());
    let minimum = call(discovery_preview(459_264)).await?;
    assert_eq!(minimum["calls"], 7);
    assert_eq!(minimum["repairs"], 0);
    let quote = call(discovery_preview(802_102)).await?;
    assert_eq!(quote["calls"], 12);
    assert_eq!(quote["maximum"], 802_102);
    assert_eq!(quote["full_repairs"], 1);
    assert_eq!(quote["repairs"], 3);
    assert!(
        call(Control::Start {
            id: minimum["id"].as_str().unwrap().into()
        })
        .await
        .is_err()
    );
    let run = quote["run"].as_str().unwrap().to_owned();
    let end = call(Control::Start {
        id: quote["id"].as_str().unwrap().into(),
    })
    .await?;
    assert_eq!(end["state"], "infeasible");
    assert_eq!(end["corrections"], 1);
    assert_eq!(end["held"], 0);
    let turns = log.lock().await;
    assert_eq!(
        turns.iter().map(|v| v.0.as_str()).collect::<Vec<_>>(),
        ["intake", "market", "market", "research", "feasibility"]
    );
    assert_eq!(turns[1], turns[2]);
    assert_eq!(end["insights"].as_array().unwrap().len(), 3);
    assert!(matches!(
        api(
            State(app.clone()),
            HeaderMap::new(),
            Json(Command::History {
                query: history::Action::List
            })
        )
        .await,
        Err((StatusCode::FORBIDDEN, _))
    ));
    let h = |q| history::api(&app, q);
    let row = h(history::Action::Report { run: run.clone() }).await?;
    assert_eq!(row["diagnosis"]["issues"][0]["stage"], "market");
    assert_eq!(row["transitions"][2]["correction"], true);
    assert!(!row.to_string().contains("Hypothesis"));
    let saved = h(history::Action::Show { run: run.clone() }).await?;
    assert_eq!(saved["insights"], end["insights"]);
    for secret in [
        app.token.as_str(),
        quote["id"].as_str().unwrap(),
        "Fictional seed not retained",
        "inspectable",
        "effect",
    ] {
        assert!(!saved.to_string().contains(secret));
    }
    assert!(
        h(history::Action::Replay {
            run: run.clone(),
            revision: 1
        })
        .await
        .is_err()
    );
    h(history::Action::Delete { run: run.clone() }).await?;
    assert!(h(history::Action::Show { run }).await.is_err());
    assert_eq!(app.session.lock().await.ledger.data.spent, 22500);
    server.abort();
    Ok(())
}

#[tokio::test]
async fn workflow_history_repeated_local_rule_and_restart() -> Result<()> {
    if env::var_os("SANDBOX_DOCKER_TEST").is_none() {
        return Ok(());
    }
    let invalid = GOOD.replace("String(s.n||0)", "JSON.stringify(s)");
    let (app, log, server) = scripted(
        vec![
            brief(),
            candidate(&invalid, &[]),
            candidate(&(invalid.clone() + " "), &["validation"]),
        ],
        true,
        String::new(),
    )
    .await;
    let mut q = discovery_preview(1_000_000);
    if let Control::Preview {
        discovery, repairs, ..
    } = &mut q
    {
        *discovery = false;
        *repairs = 1;
    }
    let quote = driver::control(app.clone(), q, || Ok(None)).await?;
    let end = driver::control(
        app.clone(),
        Control::Start {
            id: quote["id"].as_str().unwrap().into(),
        },
        driver::preflight,
    )
    .await?;
    assert_eq!(end["state"], "repair_limit");
    let run = quote["run"].as_str().unwrap();
    let store = app.session.lock().await.ledger.history.clone();
    let v = store.get(run)?;
    assert_eq!(v["diagnosis"]["issues"][1]["repeated"], true);
    assert_eq!(v["revisions"][1]["validation"]["line"], 1);
    assert_eq!(v["revisions"][1]["validation"]["rule"], "json_stringify");
    assert_eq!(
        v["transitions"][4]["guidance"],
        v["revisions"][1]["validation"]["guidance"]
    );
    assert_eq!(
        history::replay(&v, 2).await?["validation"],
        v["revisions"][1]["validation"]
    );
    assert_eq!(store.get(run)?, v);
    assert_eq!(log.lock().await.len(), 3);
    server.abort();
    Ok(())
}

async fn validation_run(
    script: Vec<Value>,
    limit: i64,
    correct: bool,
) -> Result<(Value, Value, Vec<(String, Value)>)> {
    let (app, log, server) = scripted(script, false, String::new()).await;
    let mut preview = discovery_preview(limit);
    if let Control::Preview {
        correct: enabled, ..
    } = &mut preview
    {
        *enabled = correct;
    }
    let q = driver::control(app.clone(), preview, || Ok(None)).await?;
    let end = driver::control(
        app.clone(),
        Control::Start {
            id: q["id"].as_str().unwrap().into(),
        },
        || Ok(None),
    )
    .await?;
    let saved = app
        .session
        .lock()
        .await
        .ledger
        .history
        .get(q["run"].as_str().unwrap())?;
    server.abort();
    let turns = log.lock().await.clone();
    Ok((end, saved, turns))
}

#[tokio::test]
async fn workflow_validation_preserves_descriptions_across_roles() -> Result<()> {
    let mut plan = brief();
    plan["intent"] = json!("i".repeat(620));
    plan["assumptions"] = json!(["A", "B", " C ", "D", "E", "A"]);
    plan["exclusions"] = json!(["É".repeat(150), "X", "X"]);
    plan["examples"].as_array_mut().unwrap().push(
        json!({"presses":["Add","Add"],"field":"body","comparison":"equals","expected":" 2 "}),
    );
    let mut script = vec![plan];
    for stage in ["market", "research", "feasibility"] {
        let mut advice = insight(stage);
        advice["finding"] = json!(format!("{}Useful  detail  ", " ".repeat(1100)));
        advice["recommendation"] = json!("ä".repeat(190));
        script.push(advice);
    }
    let mut feedback = review(&"x".repeat(470));
    feedback["findings"][0]["test"] = json!("y".repeat(430));
    feedback["findings"][0]["observed"] = json!("z".repeat(400));
    feedback["findings"][0]["category"] = json!("c".repeat(80));
    script.extend([
        candidate(BAD, &[]),
        feedback.clone(),
        feedback,
        candidate(GOOD, &["qa-1", "review-1"]),
        pass(&["qa-1"]),
        pass(&["review-1"]),
    ]);
    let (end, saved, turns) = validation_run(script, 777958, false).await?;
    assert_eq!(end["state"], "verified");
    assert_eq!(end["corrections"], 0);
    assert_eq!(end["calls"], 10);
    assert_eq!(
        end["brief"]["assumptions"],
        json!(["A", "B", "C", "D", "E"])
    );
    assert_eq!(end["brief"]["exclusions"], json!(["É".repeat(150), "X"]));
    assert_eq!(
        turns[4].1["brief"]["examples"][1]["presses"],
        json!(["Add", "Add"])
    );
    assert_eq!(turns[4].1["brief"]["examples"][1]["expected"], " 2 ");
    assert_eq!(turns[4].1["discovery"][2]["finding"], "Useful  detail");
    assert_eq!(
        turns[7].1["review"]["findings"][0]["observed"],
        "z".repeat(400)
    );
    assert_eq!(saved["transitions"][0]["normalized"], true);
    assert_eq!(saved["transitions"][1]["normalized"], true);
    Ok(())
}

#[tokio::test]
async fn workflow_validation_repeat_recovers_and_keeps_reserves() -> Result<()> {
    let mut long = insight("market");
    long["finding"] = json!("é".repeat(530));
    let mut blocked = insight("feasibility");
    blocked["decision"] = json!("blocked");
    let script = vec![
        brief(),
        long.clone(),
        long.clone(),
        insight("market"),
        insight("research"),
        blocked,
    ];
    let (end, saved, turns) = validation_run(script.clone(), 777958, true).await?;
    assert_eq!(end["state"], "infeasible");
    assert_eq!(turns.len(), 6);
    assert_eq!(turns[1], turns[2]);
    assert_eq!(turns[2], turns[3]);
    assert_eq!(end["corrections"], 2);
    assert_eq!(end["held"], 0);
    assert_eq!(end["run_spent"], 27000);
    assert_eq!(saved["transitions"][3]["correction_attempt"], 2);
    assert_eq!(saved["transitions"][2]["category"], "format");
    assert_eq!(saved["diagnosis"]["issues"][1]["repeated"], true);
    let hint = saved["transitions"][1]["guidance"].as_str().unwrap();
    for token in ["finding", "1060", "1024", "36"] {
        assert!(hint.contains(token), "{hint}");
    }
    assert!(!saved.to_string().contains("éé"));
    for (limit, correct, count) in [(459264, true, 2), (519936, true, 3), (777958, false, 2)] {
        let (end, _, turns) = validation_run(script.clone(), limit, correct).await?;
        assert_eq!(turns.len(), count);
        assert_eq!(end["held"], 0);
        assert_eq!(end["run_spent"], count * 4500);
    }
    let (end, _, turns) = validation_run(
        vec![brief(), long.clone(), long.clone(), long],
        777958,
        true,
    )
    .await?;
    assert_eq!(end["state"], "correction_limit");
    assert_eq!(turns.len(), 4);
    Ok(())
}

#[tokio::test]
async fn workflow_validation_second_correction_only_for_repeated_format() {
    let mut too_many = brief();
    too_many["assumptions"] = json!((0..11).map(|n| format!("Distinct {n}")).collect::<Vec<_>>());
    let (end, turns) = journey(
        vec![
            too_many.clone(),
            too_many,
            brief(),
            json!({}),
            json!({}),
            candidate(GOOD, &[]),
            pass(&[]),
            pass(&[]),
        ],
        1,
        false,
    )
    .await;
    assert_eq!(end["state"], "verified");
    assert_eq!(end["corrections"], 4);
    assert_eq!(turns.len(), 8);
    let hint = end["transitions"][0]["guidance"].as_str().unwrap();
    for token in ["11", "8", "3"] {
        assert!(hint.contains(token), "{hint}");
    }
    assert_eq!(end["transitions"][5]["correction_attempt"], 2);
    let (end, turns) = journey(vec![malformed_brief(), malformed_brief()], 3, false).await;
    assert_eq!(end["state"], "correction_limit");
    assert_eq!(turns.len(), 2);
    assert_eq!(end["transitions"][0]["category"], "contract");
}

#[tokio::test]
async fn workflow_validation_context_guard_stops_before_charge() -> Result<()> {
    let (app, log, server) = scripted(vec![brief()], false, String::new()).await;
    let mut control = discovery_preview(777958);
    if let Control::Preview {
        base, discovery, ..
    } = &mut control
    {
        *base = Some("\\".repeat(8192));
        *discovery = false;
    }
    let q = driver::control(app.clone(), control, || Ok(None)).await?;
    let _ = driver::control(
        app.clone(),
        Control::Start {
            id: q["id"].as_str().unwrap().into(),
        },
        || Ok(None),
    )
    .await;
    let v = app
        .session
        .lock()
        .await
        .ledger
        .history
        .get(q["run"].as_str().unwrap())?;
    assert_eq!(v["state"], "context_limit");
    assert_eq!(v["transitions"][1]["unsent"], true);
    assert!(
        v["transitions"][1]["guidance"]
            .as_str()
            .unwrap()
            .contains("15360")
    );
    assert_eq!(log.lock().await.len(), 1);
    assert_eq!(v["calls"], 1);
    assert_eq!(app.session.lock().await.ledger.data.held, 0);
    server.abort();
    Ok(())
}

#[tokio::test]
async fn workflow_validation_tolerates_five_assumptions_and_long_market_finding() -> Result<()> {
    let mut b = brief();
    b["assumptions"] = json!(["A", "B", "C", "D", "E"]);
    let mut m = insight("market");
    m["finding"] = json!("é".repeat(260));
    let (end, _, turns) = validation_run(
        vec![
            b,
            m.clone(),
            insight("research"),
            insight("feasibility"),
            candidate(GOOD, &[]),
            pass(&[]),
            pass(&[]),
        ],
        777958,
        true,
    )
    .await?;
    assert_eq!(end["state"], "verified");
    assert_eq!(end["corrections"], 0);
    assert_eq!(turns[4].1["discovery"][0], m);
    assert_eq!(turns.len(), 7);
    Ok(())
}

#[tokio::test]
async fn workflow_validation_format_cannot_reverse_blocked_feasibility() -> Result<()> {
    let mut blocked = insight("feasibility");
    blocked["decision"] = json!("blocked");
    let mut too_long = blocked.clone();
    too_long["finding"] = json!("a".repeat(1025));
    for (replacement, expected) in [
        (blocked, "infeasible"),
        (insight("feasibility"), "decision_changed"),
    ] {
        let (end, saved, turns) = validation_run(
            vec![
                brief(),
                insight("market"),
                insight("research"),
                too_long.clone(),
                replacement,
                candidate(GOOD, &[]),
                pass(&[]),
                pass(&[]),
            ],
            777958,
            true,
        )
        .await?;
        assert_eq!(end["state"], expected);
        assert_eq!(turns.len(), 5);
        assert_eq!(saved["versions"], 0);
        assert_eq!(end["held"], 0);
    }
    Ok(())
}

#[tokio::test]
async fn workflow_validation_repeated_assessment_format_stays_with_the_same_reviewer() {
    for stage in ["automation", "review"] {
        let mut bad = review("Observe two taps");
        bad["findings"][0]["test"] = json!("a".repeat(513));
        let mut script = vec![brief(), candidate(BAD, &[])];
        if stage == "review" {
            script.push(pass(&[]));
        }
        let i = script.len();
        script.extend([bad.clone(), bad, review("Update the total")]);
        if stage == "automation" {
            script.push(pass(&[]));
        }
        let (end, turns) = journey(script, 0, false).await;
        assert_eq!(end["state"], "repair_limit");
        assert_eq!(end["corrections"], 2);
        assert_eq!(turns[i], turns[i + 1]);
        assert_eq!(turns[i], turns[i + 2]);
        assert_eq!(turns[i].0, stage);
        assert!(
            end["transitions"][i + 1]["guidance"]
                .as_str()
                .unwrap()
                .contains("513 UTF-8 bytes")
        );
        assert_eq!(end["versions"], 1);
    }
}

#[tokio::test]
async fn workflow_validation_corrections_preserve_questions_and_review_blockers() {
    let mut ask = brief();
    ask["outcome"] = json!("question");
    ask["examples"] = json!([]);
    ask["intent"] = json!("x".repeat(1025));
    let (end, turns) = journey(
        vec![ask, brief(), candidate(GOOD, &[]), pass(&[]), pass(&[])],
        1,
        false,
    )
    .await;
    assert_eq!(end["state"], "decision_changed");
    assert_eq!(turns.len(), 2);
    for stage in ["automation", "review"] {
        let issue = review(&"x".repeat(769));
        let mut script = vec![brief(), candidate(GOOD, &[])];
        if stage == "review" {
            script.push(pass(&[]));
        }
        script.extend([issue, pass(&[]), pass(&[])]);
        let (end, turns) = journey(script, 1, false).await;
        assert_eq!(end["state"], "decision_changed");
        assert_eq!(turns.last().unwrap().0, stage);
        assert_eq!(end["held"], 0);
        assert!(end.get("verified").is_none());
    }
}

#[tokio::test]
async fn workflow_targeted_repair_after_repeated_string_error() -> Result<()> {
    if env::var_os("SANDBOX_DOCKER_TEST").is_none() {
        return Ok(());
    }
    let invalid = GOOD.replace("String(s.n||0)", "['🎈','x'].join(\"\n\")");
    let again = invalid.replace("🎈", "🍎");
    let (app, log, server) = scripted(
        vec![
            brief(),
            insight("market"),
            insight("research"),
            insight("feasibility"),
            candidate(GOOD, &["unexpected"]),
            candidate(&invalid, &[]),
            candidate(&again, &["validation"]),
            candidate(GOOD, &["validation"]),
            pass(&[]),
            pass(&[]),
        ],
        true,
        String::new(),
    )
    .await;
    let q = driver::control(app.clone(), discovery_preview(725_000), || Ok(None)).await?;
    let end = driver::control(
        app.clone(),
        Control::Start {
            id: q["id"].as_str().unwrap().into(),
        },
        driver::preflight,
    )
    .await?;
    server.abort();
    let turns = log.lock().await;
    assert_eq!(end["state"], "verified");
    assert_eq!(q["full_repairs"], 1);
    assert_eq!(q["repairs"], 3);
    assert_eq!(end["calls"], 10);
    assert_eq!(end["held"], 0);
    assert_eq!(end["spent"], 45000);
    assert_eq!(end["checks"], 1);
    assert_eq!(end["corrections"], 1);
    assert_eq!(end["verified"]["revision"], 3);
    for (index, source) in [(6, invalid), (7, again)] {
        let payload = &turns[index].1;
        let detail = &payload["validation"];
        assert_eq!(payload["source"], source);
        assert_eq!(payload["finding_ids"], json!(["validation"]));
        assert_eq!(detail["rule"], "string_line_break");
        assert_eq!(
            detail["column"],
            source.split('\n').next().unwrap().encode_utf16().count() + 1
        );
        let excerpt = detail["excerpt"].as_str().unwrap();
        assert!(excerpt.contains(".join(\"\n\")") && excerpt.chars().count() <= 96);
        assert!(source.contains(excerpt));
        assert_eq!(detail["occurrence"], index - 5);
    }
    assert_ne!(
        turns[6].1["validation"]["strategy"],
        turns[7].1["validation"]["strategy"]
    );
    assert!(
        turns[7].1["validation"]["strategy"]
            .as_str()
            .unwrap()
            .contains("separator")
    );
    assert_eq!(turns[8].1, turns[9].1);
    assert_eq!(turns[8].1["candidate"], GOOD);
    let session = app.session.lock().await;
    let saved = session.ledger.history.get(q["run"].as_str().unwrap())?;
    assert_eq!(saved["diagnosis"]["issues"][2]["repeated"], true);
    assert_eq!(
        saved["transitions"][9]["repair_strategy"],
        turns[7].1["validation"]["strategy"]
    );
    assert!(!saved["transitions"].to_string().contains("🍎"));
    assert!(!serde_json::to_string(&session.ledger.data)?.contains("🍎"));
    Ok(())
}

#[tokio::test]
async fn workflow_targeted_repair_capacity_requires_spare_calls() -> Result<()> {
    let (app, _, server) = scripted(vec![], false, String::new()).await;
    for correct in [true, false] {
        for (limit, expected) in [
            (459_264, 0),
            (519_935, 0),
            (519_936, 1),
            (580_608, 2),
            (641_280, 3),
        ] {
            let mut control = discovery_preview(limit);
            if let Control::Preview { correct: c, .. } = &mut control {
                *c = correct;
            }
            let q = driver::control(app.clone(), control, || Ok(None)).await?;
            assert_eq!(q["repairs"], expected);
            assert_eq!(q["full_repairs"], 0);
            assert_eq!(q["calls"], 7 + expected);
            assert!(q["maximum"].as_i64().unwrap() <= limit);
            if !correct {
                assert_eq!(q["correction_limit"], 0);
            }
        }
    }
    assert_eq!(app.session.lock().await.ledger.data.held, 0);
    server.abort();
    Ok(())
}

fn suggestion(location: &str, evidence: &str) -> Value {
    let mut item = review("Make the count easier to read");
    item["verdict"] = json!("pass");
    let f = &mut item["findings"][0];
    f["severity"] = json!("suggestion");
    f["location"] = json!(location);
    f["evidence"] = json!(evidence);
    item
}

#[test]
fn workflow_assessor_wire_choices_follow_the_revision() -> Result<()> {
    for model in [CLAUDE, OPENAI] {
        let rate = tariff(model)?;
        let mut a = Artifacts::new(nonce(), "Count".into(), None)?;
        let answer = |value| {
            let mut r = workflow_answer(value);
            r.usage.as_mut().unwrap().micros = rate.charge(100, 50).unwrap();
            if model == OPENAI {
                r.stop = Some("completed");
            }
            r
        };
        for (role, value) in [
            (Role::Intake, brief()),
            (Role::Frontend, candidate(GOOD, &[])),
        ] {
            rate.workflow_body(&a, role)?
                .capture(&mut a, &answer(value))?;
        }
        a.record_checks(Checks {
            subject: a.candidate_subject()?,
            trace_digest: nonce(),
            observations: vec!["mismatch".into()],
            failed: vec!["replay".into()],
        })?;
        for role in [Role::Automation, Role::Review] {
            let turn = rate.workflow_body(&a, role)?;
            let b = turn.body();
            let (format, input) = if model == OPENAI {
                (&b["text"]["format"], &b["input"])
            } else {
                (&b["output_config"]["format"], &b["messages"][0]["content"])
            };
            let input: Value = serde_json::from_str(input.as_str().unwrap())?;
            let fields = &format["schema"]["properties"]["findings"]["items"]["properties"];
            assert_eq!(
                fields["location"]["enum"],
                json!(["view", "update", "app.mjs:1"])
            );
            assert_eq!(
                fields["criterion"]["enum"],
                json!(["AC1", "interface", "replay"])
            );
            assert_eq!(
                fields["evidence"]["enum"],
                json!(["AC1", "replay", "inferred"])
            );
            assert_eq!(input["evidence_ids"], fields["evidence"]["enum"]);
            assert!(input.get("automation").is_none());
            turn.capture(&mut a, &answer(pass(&[])))?;
        }
    }
    Ok(())
}

#[tokio::test]
async fn workflow_assessor_recovers_location_then_evidence_on_both_roles() -> Result<()> {
    let mut script = vec![brief(), candidate(GOOD, &[])];
    for _ in 0..2 {
        script.extend([
            suggestion("PRIVATE.bad", "AC1"),
            suggestion("view", "PRIVATE.citation"),
            suggestion("view", "AC1"),
        ]);
    }
    let (app, log, server) = scripted(script, false, String::new()).await;
    let mut preview = discovery_preview(1_000_000);
    if let Control::Preview { discovery, .. } = &mut preview {
        *discovery = false;
    }
    let quote = driver::control(app.clone(), preview, || Ok(None)).await?;
    let end = driver::control(
        app.clone(),
        Control::Start {
            id: quote["id"].as_str().unwrap().into(),
        },
        || Ok(None),
    )
    .await?;
    server.abort();
    assert_eq!(end["state"], "verified");
    let saved = app
        .session
        .lock()
        .await
        .ledger
        .history
        .get(quote["run"].as_str().unwrap())?;
    let turns = log.lock().await;
    assert_eq!(turns.len(), 8);
    for i in [2, 5] {
        assert_eq!(turns[i], turns[i + 1]);
        assert_eq!(turns[i], turns[i + 2]);
        assert_eq!(turns[i].1["evidence_ids"], json!(["AC1", "inferred"]));
        assert_eq!(
            saved["transitions"][i + 1]["problem"],
            "assessment_location"
        );
        assert_eq!(
            saved["transitions"][i + 2]["problem"],
            "assessment_evidence"
        );
        assert_eq!(saved["transitions"][i + 3]["correction_attempt"], 2);
    }
    assert!(!saved.to_string().contains("PRIVATE"));
    assert_eq!(end["corrections"], 4);
    assert_eq!(end["held"], 0);
    Ok(())
}

#[tokio::test]
async fn workflow_assessor_normalizes_only_clear_locations() {
    let mut qa = review("Increment");
    qa["findings"][0]["location"] = json!(" update(state, action) ");
    let mut rev = review("Increment");
    rev["findings"][0]["location"] = json!("app.mjs:L1");
    let (end, turns) = journey(
        vec![
            brief(),
            candidate(BAD, &[]),
            qa,
            rev,
            candidate(GOOD, &["qa-1", "review-1"]),
            pass(&["qa-1"]),
            pass(&["review-1"]),
        ],
        1,
        false,
    )
    .await;
    assert_eq!(end["state"], "verified");
    assert_eq!(end["corrections"], 0);
    assert_eq!(
        turns[4].1["automation"]["findings"][0]["location"],
        "update"
    );
    assert_eq!(turns[4].1["review"]["findings"][0]["location"], "app.mjs:1");
    for i in [3, 4] {
        assert_eq!(end["transitions"][i]["normalized"], true);
    }
    let a = reviewed_base();
    for loc in ["view()", "app.mjs:line 1", "app.mjs#L1", "Line 1"] {
        let mut copy = a.clone();
        tariff(CLAUDE)
            .unwrap()
            .workflow_body(&a, Role::Review)
            .unwrap()
            .capture(&mut copy, &workflow_answer(suggestion(loc, "AC1")))
            .unwrap();
        assert!(copy.normalized());
    }
    for loc in [
        "app.mjs#LL1",
        "app.mjs:0",
        "app.mjs:2",
        "app.mjs:+1",
        "app.mjs:1-2",
        "else.js:1",
        "view and update",
        "view(other())",
    ] {
        let mut copy = a.clone();
        assert!(
            tariff(CLAUDE)
                .unwrap()
                .workflow_body(&a, Role::Review)
                .unwrap()
                .capture(&mut copy, &workflow_answer(suggestion(loc, "AC1")))
                .is_err(),
            "{loc}"
        );
    }
}

#[tokio::test]
async fn workflow_assessor_retries_never_erase_or_replace_a_blocker() {
    for is_qa in [true, false] {
        let mut first = review("Increment");
        first["findings"][0]["location"] = json!("other.file");
        let mut swapped = review("Increment");
        swapped["findings"][0]["actions"] = json!(["Add", "Add"]);
        let mut doubled = first.clone();
        doubled["findings"] = json!([first["findings"][0], first["findings"][0]]);
        let mut wrong = first.clone();
        wrong["verdict"] = json!("pass");
        let mut second = review("Increment");
        second["findings"][0]["evidence"] = json!("wrong");
        for (bad, correction) in [
            (first.clone(), pass(&[])),
            (first.clone(), swapped),
            (doubled, review("Increment")),
            (wrong, pass(&[])),
            (second.clone(), pass(&[])),
        ] {
            let mut script = vec![brief(), candidate(GOOD, &[])];
            if !is_qa {
                script.push(pass(&[]));
            }
            script.extend([bad, correction, pass(&[]), pass(&[])]);
            let (end, turns) = journey(script, 0, false).await;
            assert_eq!(end["state"], "decision_changed");
            assert_eq!(turns.len(), if is_qa { 4 } else { 5 });
            assert_eq!(end["held"], 0);
        }
    }
}

#[tokio::test]
async fn workflow_assessor_second_attempt_preserves_budget_and_verification() -> Result<()> {
    for (budget, enabled, expected) in [(580_608, false, 6), (519_936, true, 7), (580_608, true, 9)]
    {
        let (end, _, turns) = validation_run(
            vec![
                brief(),
                insight("market"),
                insight("research"),
                insight("feasibility"),
                candidate(GOOD, &[]),
                suggestion("other.file", "AC1"),
                suggestion("view", "interface"),
                suggestion("view", "inferred"),
                pass(&[]),
            ],
            budget,
            enabled,
        )
        .await?;
        assert_eq!(turns.len(), expected);
        assert_eq!(end["held"], 0);
        assert_eq!(
            end["state"],
            if expected == 9 {
                "verified"
            } else if enabled {
                "correction_limit"
            } else {
                "invalid_reply"
            }
        );
    }
    Ok(())
}

#[tokio::test]
async fn workflow_assessor_preserves_obligations_through_final_correction() {
    let mut first = review("Increment");
    first["findings"][0]["location"] = json!("other.file");
    let mut second = review("Increment");
    second["findings"][0]["evidence"] = json!("wrong");
    let mut changed = review("Increment");
    changed["findings"][0]["expected"] = json!("new target");
    for last in [changed, pass(&[])] {
        let (end, turns) = journey(
            vec![
                brief(),
                candidate(BAD, &[]),
                first.clone(),
                second.clone(),
                last,
                pass(&[]),
            ],
            0,
            false,
        )
        .await;
        assert_eq!(end["state"], "decision_changed");
        assert_eq!(end["corrections"], 2);
        assert_eq!(turns.len(), 5);
    }
    let (end, turns) = journey(
        vec![
            brief(),
            candidate(BAD, &[]),
            first,
            second,
            review("Increment"),
            pass(&[]),
            candidate(GOOD, &["qa-1"]),
            pass(&["qa-1"]),
            pass(&[]),
        ],
        1,
        false,
    )
    .await;
    assert_eq!(end["state"], "verified");
    assert_eq!(turns[6].1["finding_ids"], json!(["qa-1"]));
    assert_eq!(turns[6].1["automation"]["findings"][0]["evidence"], "AC1");
    assert_eq!(turns[6].1["automation"]["findings"][0]["expected"], "1");
    assert!(turns[7].1["prior_blockers"]["qa-1"].is_object());
    assert_eq!(turns[8].1["prior_blockers"], json!({}));
}

#[tokio::test]
async fn workflow_assessor_negative_and_ambiguous_verdicts_fail_closed() {
    for verdict in ["revise", "blocked"] {
        let mut invalid = pass(&[]);
        invalid["verdict"] = json!(verdict);
        let (end, turns) = journey(
            vec![brief(), candidate(GOOD, &[]), invalid, pass(&[]), pass(&[])],
            0,
            false,
        )
        .await;
        assert_eq!(end["state"], "decision_changed");
        assert_eq!(turns.len(), 4);
    }
    let mut run = reviewed_base();
    let mut ambiguous = workflow_answer(review("Increment"));
    ambiguous.answer = ambiguous.answer.map(|s| {
        s.replace(
            r#""severity":"blocker""#,
            r#""severity":"blocker","severity":"suggestion""#,
        )
    });
    let err = tariff(CLAUDE)
        .unwrap()
        .workflow_body(&run, Role::Review)
        .unwrap()
        .capture(&mut run, &ambiguous)
        .unwrap_err();
    assert_eq!(
        err.downcast::<factorium_domain::agent_workflow::OutputProblem>()
            .unwrap()
            .code(),
        "ambiguous_assessment"
    );
}

#[test]
fn workflow_assessor_provider_turn_enforces_blockers_without_driver() -> Result<()> {
    let mut run = reviewed_base();
    let rate = tariff(CLAUDE)?;
    let mut bad = review("Increment");
    bad["findings"][0]["location"] = json!("else.js:1");
    let issue = rate
        .workflow_body(&run, Role::Review)?
        .capture(&mut run, &workflow_answer(bad))
        .unwrap_err()
        .downcast::<factorium_domain::agent_workflow::OutputProblem>()?;
    let before = run.receipts().len();
    let correction = rate.workflow_attempt(&run, Role::Review, Some(issue))?;
    assert!(
        correction
            .capture(&mut run, &workflow_answer(pass(&[])))
            .is_err()
    );
    assert_eq!(run.receipts().len(), before);
    assert!(run.input(Role::Review).is_ok());
    Ok(())
}
