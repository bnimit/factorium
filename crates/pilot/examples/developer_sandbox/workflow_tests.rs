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
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let rate = tariff(CLAUDE).unwrap();
    let provider = Provider::loopback(rate.clone(), listener.local_addr().unwrap().port()).unwrap();
    let mut session = Session::new(Ledger::open(&folder()).unwrap());
    session.connection = Some((provider.into(), rate));
    if !real {
        session.workflow.test_check = Some(record);
    }
    let app = Arc::new(App {
        token: nonce(),
        origin: String::new(),
        worker: LOCAL.into(),
        session: Mutex::new(session),
    });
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
        let input = serde_json::from_str(body["messages"][0]["content"].as_str().unwrap()).unwrap();
        seen.lock().await.push((role, input));
        let reply = replies
            .lock()
            .await
            .pop_front()
            .expect("unexpected provider request");
        Json(message(&reply.to_string()))
    });
    let server = tokio::spawn(async move { axum::serve(listener, server).await.unwrap() });
    let q = driver::control(
        app.clone(),
        Control::Preview {
            note: "Count taps".into(),
            base: None,
            repairs,
            seconds: 600,
            limit: 1_000_000,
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
        1,
        true,
    )
    .await;
    assert_eq!(end["state"], "inconclusive_checks");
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
