use super::*;

fn folder() -> PathBuf {
    std::env::temp_dir().join(format!("factorium-sandbox-{}", nonce()))
}

#[test]
fn interrupted_charge_survives_restart_and_cannot_overspend() {
    let dir = folder();
    let mut ledger = Ledger::open(&dir).unwrap();
    assert!(Ledger::open(&dir).is_err());
    ledger.limit(10_000).unwrap();
    assert!(ledger.hold(10_001, "review", CLAUDE).is_err());
    ledger.hold(8_000, "review", CLAUDE).unwrap();
    drop(ledger);
    let mut ledger = Ledger::open(&dir).unwrap();
    assert_eq!(ledger.data.held, 8000);
    assert!(ledger.hold(10, "review", CLAUDE).is_err());
    let mut reply = factorium_pilot::provider::sandbox::SandboxReply {
        usage: Some(factorium_pilot::provider::sandbox::Meter {
            input: 100,
            output: 100,
            micros: 9000,
        }),
        ..Default::default()
    };
    assert!(ledger.record_reply(&reply).is_err());
    ledger.count_maximum().unwrap();
    assert!(ledger.hold(2001, "review", CLAUDE).is_err());
    ledger.hold(2000, "review", CLAUDE).unwrap();
    reply.usage.as_mut().unwrap().micros = 1000;
    ledger.record_reply(&reply).unwrap();
    assert_eq!(ledger.data.spent, 9000);
}

#[tokio::test]
async fn approval_consumed_before_io_and_stale_quotes_do_not_send() {
    let mut session = Session::new(Ledger::open(&folder()).unwrap());
    let preview = || Command::Preview {
        role: "frontend".into(),
        note: "Count items".into(),
        source: String::new(),
    };
    assert!(session.act(preview()).await.is_err());
    session
        .act(Command::Connect {
            model: OPENAI.into(),
            key: "sk-fictional-sandbox-key".into(),
            limit: 100_000,
        })
        .await
        .unwrap();
    let first = session.act(preview()).await.unwrap();
    let second = session.act(preview()).await.unwrap();
    assert_ne!(first["id"], second["id"]);
    assert!(!first.to_string().contains("sk-fictional"));
    assert!(session.claim(first["id"].as_str().unwrap()).is_err());
    let id = second["id"].as_str().unwrap();
    let reserved = session.claim(id).unwrap();
    assert_eq!(reserved.body, second["body"]);
    assert!(session.claim(id).is_err());
    assert!(session.act(preview()).await.is_err());
}

#[test]
fn cloud_endpoint_is_explicit_and_narrow() {
    assert!(worker_allowed("ssh://builder@machine.example"));
    for input in [
        "ssh://-o",
        "ssh://user@host/path",
        "tcp://host",
        "ssh://x:y@host",
        "ssh://user@-host",
        "ssh://user@other host",
    ] {
        assert!(!worker_allowed(input));
    }
}

#[cfg(debug_assertions)]
#[tokio::test]
async fn uncertain_reply_blocks_spend_until_matching_hold_is_counted() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let rate = tariff(CLAUDE).unwrap();
    let maximum = rate.maximum().unwrap();
    let provider = Provider::loopback(rate.clone(), listener.local_addr().unwrap().port()).unwrap();
    let dir = folder();
    let mut session = Session::new(Ledger::open(&dir).unwrap());
    session.connection = Some((Arc::new(provider), rate));
    let q = session
        .quote("intake".into(), "Count cups".into(), String::new())
        .unwrap();
    let id = q["id"].as_str().unwrap().to_owned();
    let server = Router::new().route("/v1/messages", post(|| async { StatusCode::BAD_GATEWAY }));
    let handle = tokio::spawn(async move { axum::serve(listener, server).await.unwrap() });
    let app = Arc::new(App {
        origin: String::new(),
        token: nonce(),
        worker: LOCAL.into(),
        session: Mutex::new(session),
    });
    let guard = app.session.lock().await;
    let command = || Command::Approve { id: id.clone() };
    assert_eq!(
        dispatch(app.clone(), command()).await.unwrap_err().0,
        StatusCode::CONFLICT
    );
    drop(guard);
    let Json(failed) = dispatch(app.clone(), command()).await.unwrap();
    assert_eq!(failed["http"], 502);
    assert_eq!(failed["problem"], "http");
    handle.abort();
    drop(app);

    let mut session = Session::new(Ledger::open(&dir).unwrap());
    assert_eq!(session.ledger.data.held, maximum);
    let status = session.status();
    let entry = &status["balance"]["history"][0];
    assert_eq!(entry["problem"], "http");
    assert_eq!(entry["http"], 502);
    assert_eq!(entry["resolution"], "held");
    let hold_id = session.ledger.data.hold_id.clone();
    assert!(
        session
            .act(Command::CountMaximum { hold_id: nonce() })
            .await
            .is_err()
    );
    session
        .act(Command::CountMaximum {
            hold_id: hold_id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(session.ledger.data.spent, maximum);
    let status = session.status();
    assert_eq!(status["balance"]["history"][0]["problem"], "http");
    assert_eq!(status["balance"]["history"][0]["resolution"], "maximum");
    assert!(
        session
            .act(Command::CountMaximum { hold_id })
            .await
            .is_err()
    );
}

#[cfg(debug_assertions)]
#[tokio::test]
async fn approved_request_reaches_each_local_adapter_once_and_settles() {
    for model in [OPENAI, CLAUDE] {
        let openai = model == OPENAI;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let mut session = Session::new(Ledger::open(&folder()).unwrap());
        let rate = tariff(model).unwrap();
        session.connection = Some((
            Arc::new(Provider::loopback(rate.clone(), port).unwrap()),
            rate.clone(),
        ));
        let preview = session
            .act(Command::Preview {
                role: "frontend".into(),
                note: "Show the total".into(),
                source: String::new(),
            })
            .await
            .unwrap();
        let id = preview["id"].as_str().unwrap().to_string();
        let request = preview["body"].clone();
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = calls.clone();
        let url = if openai {
            "/v1/responses"
        } else {
            "/v1/messages"
        };
        let handler = move |Json(body): Json<Value>| async move {
            assert_eq!(body, request);
            count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let text = r#"{"summary":"New module","next":"export const n=1;"}"#;
            let usage = json!({"input_tokens":50,"output_tokens":20});
            assert_eq!(body["stream"], false);
            let schema = if openai {
                &body["text"]["format"]["schema"]
            } else {
                &body["output_config"]["format"]["schema"]
            };
            assert_eq!(schema["additionalProperties"], false);
            assert_eq!(schema["required"], json!(["summary", "next"]));
            Json(if openai {
                json!({"object":"response","id":"resp_fake","status":"completed","model":model,"usage":usage,
                    "output":[{"type":"message","status":"completed","role":"assistant","content":[{"type":"output_text","text":text}]}]})
            } else {
                json!({"type":"message","id":"msg_fake","role":"assistant","model":model,"usage":usage,"stop_reason":"end_turn","content":[{"type":"text","text":text}]})
            })
        };
        let server = Router::new().route(url, post(handler));
        let handle = tokio::spawn(async move { axum::serve(listener, server).await.unwrap() });
        let result = session
            .act(Command::Approve { id: id.clone() })
            .await
            .unwrap();
        assert_eq!(result["result"]["next"], "export const n=1;");
        let saved = &result["revisions"]["rows"][0];
        assert_eq!(saved["source"], result["result"]["next"]);
        assert_eq!(saved["model"], model);
        assert_eq!(saved["micros"], rate.charge(50, 20).unwrap());
        assert_eq!(saved["outcome"]["state"], "untested");
        assert_eq!(
            session.revisions(revisions::Action::List).await.unwrap(),
            result["revisions"]
        );
        assert_eq!(session.ledger.data.spent, rate.charge(50, 20).unwrap());
        assert_eq!(session.ledger.data.held, 0);
        assert!(session.act(Command::Approve { id }).await.is_err());
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
        handle.abort();
    }
}

#[tokio::test]
async fn expire_or_replace_a_connection_before_approval() {
    let mut session = Session::new(Ledger::open(&folder()).unwrap());
    let connect = || Command::Connect {
        model: CLAUDE.into(),
        key: "sk-ant-fictional-credential".into(),
        limit: 500_000,
    };
    session.act(connect()).await.unwrap();
    for agent in ["intake", "frontend", "review"] {
        let q = session
            .act(Command::Preview {
                role: agent.into(),
                note: "A tracker".into(),
                source: if agent == "intake" {
                    String::new()
                } else {
                    "export const x=1;".into()
                },
            })
            .await
            .unwrap();
        let id = q["id"].as_str().unwrap();
        if agent == "intake" {
            session.pending.as_mut().unwrap().created -= Duration::from_secs(305);
        } else {
            session.act(connect()).await.unwrap();
        }
        assert!(session.claim(id).is_err());
        assert_eq!(session.ledger.data.held, 0);
    }
    assert!(
        session
            .act(Command::Preview {
                role: "intake".into(),
                note: "sk-secret".into(),
                source: String::new()
            })
            .await
            .is_err()
    );
    assert!(
        session
            .act(Command::Connect {
                model: OPENAI.into(),
                key: "sk-ant-other-provider".into(),
                limit: 500000
            })
            .await
            .is_err()
    );
}

#[cfg(debug_assertions)]
async fn approved_fixture(model: &str, response: Value) -> (Session, Value) {
    let rate = tariff(model).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let provider = Provider::loopback(rate.clone(), listener.local_addr().unwrap().port()).unwrap();
    let mut session = Session::new(Ledger::open(&folder()).unwrap());
    session.connection = Some((Arc::new(provider), rate));
    let preview = session
        .quote(
            "review".into(),
            "Check replay".into(),
            "export const n=1".into(),
        )
        .unwrap();
    let id = preview["id"].as_str().unwrap().to_owned();
    let server = Router::new()
        .fallback(move || async move { ([("request-id", "req_test")], Json(response)) });
    let handle = tokio::spawn(async move { axum::serve(listener, server).await.unwrap() });
    let result = session.act(Command::Approve { id: id.clone() }).await;
    handle.abort();
    assert!(session.act(Command::Approve { id }).await.is_err());
    (session, result.unwrap_or_default())
}

#[cfg(debug_assertions)]
fn message(reply: &str) -> Value {
    json!({"model":CLAUDE,"id":"msg_test","type":"message","role":"assistant","stop_reason":"end_turn",
    "usage":{"input_tokens":500,"output_tokens":200}, "content":[{"type":"text","text":reply}]})
}

#[cfg(debug_assertions)]
#[tokio::test]
async fn bad_json_still_charged_once_and_recoverable_offline() {
    let (mut session, res) = approved_fixture(CLAUDE, message("broken")).await;
    assert_eq!(session.ledger.data.spent, 4500);
    assert_eq!(session.ledger.data.held, 0);
    assert_eq!(res["problem"], "invalid_json");
    assert_eq!(res["request_id"], "req_test");
    let status = session.status();
    let entry = &status["balance"]["history"][0];
    assert_eq!(entry["problem"], "invalid_json");
    assert_eq!(entry["model"], CLAUDE);
    assert_eq!(entry["role"], "review");
    assert_eq!(entry["stop"], "end_turn");
    assert_eq!(entry["resolution"], "verified");
    assert_eq!(entry["micros"], 4500);
    assert_eq!(entry["input"], 500);
    assert_eq!(entry["output"], 200);
    for private in ["req_test", "broken", "Check replay", "export const n=1"] {
        assert!(!status["balance"].to_string().contains(private));
    }
    assert!(!session.status().to_string().contains("broken"));
    let local = |action: &str, answer: &str| {
        serde_json::from_value::<Command>(json!({"action":action,"id":res["id"],"answer":answer}))
            .unwrap()
    };
    let inspect =
        || serde_json::from_value::<Command>(json!({"action":"inspect","id":res["id"]})).unwrap();
    assert_eq!(session.act(inspect()).await.unwrap()["answer"], "broken");
    let invalid = session.act(local("recheck", "broken")).await.unwrap();
    assert_eq!(invalid["problem"], "invalid_json");
    let fixed = session
        .act(local(
            "recheck",
            r#"{"summary":"looks ok","next":"test replay"}"#,
        ))
        .await
        .unwrap();
    assert_eq!(fixed["edited"], true);
    assert_eq!(fixed["result"]["next"], "test replay");
    assert_eq!(session.ledger.data.spent, 4500);
    assert_eq!(session.act(inspect()).await.unwrap()["answer"], "broken");
    session.act(Command::Disconnect).await.unwrap();
    assert!(session.act(inspect()).await.is_err());
}

#[cfg(debug_assertions)]
#[tokio::test]
async fn usage_requires_identity_and_known_pricing() {
    for (field, value, problem) in [
        ("model", json!("unrelated"), "identity"),
        (
            "usage",
            json!({"input_tokens":10,"output_tokens":20,"cache_read_input_tokens":8}),
            "unpriced_usage",
        ),
        ("usage", json!({"input_tokens":10}), "usage"),
        (
            "usage",
            json!({"input_tokens":10,"output_tokens":769}),
            "usage",
        ),
    ] {
        let mut reply = message("not JSON");
        reply[field] = value;
        let (s, r) = approved_fixture(CLAUDE, reply).await;
        assert_eq!(s.ledger.data.held, 60672);
        assert_eq!(s.ledger.data.spent, 0);
        assert_eq!(r["problem"], problem);
    }
}

#[cfg(debug_assertions)]
#[tokio::test]
async fn truncation_and_sensitive_replies_never_become_proposals() {
    let mut truncated = message("partial answer");
    truncated["stop_reason"] = json!("max_tokens");
    for (reply, issue) in [
        (truncated, "truncated"),
        (message("sk-ant-test-secret"), "unsafe_text"),
        (
            message(r#"{"summary":"x","next":"y","extra":true}"#),
            "fields",
        ),
    ] {
        let (s, r) = approved_fixture(CLAUDE, reply).await;
        assert_eq!(s.ledger.data.spent, 4500);
        assert_eq!(r["problem"], issue);
        assert!(r["result"].is_null());
        if issue == "unsafe_text" {
            assert_eq!(r["inspectable"], false);
        }
    }
}

#[tokio::test]
async fn reported_usage_must_match_the_active_legacy_reservation() {
    let dir = folder();
    let mut ledger = Ledger::open(&dir).unwrap();
    ledger.hold(60672, "review", CLAUDE).unwrap();
    ledger.data.current_format = false;
    let id = ledger.data.hold_id.clone();
    let mut session = Session::new(ledger);
    let reported = |hold: &str, model: &str, input: u64, output: u64| {
        serde_json::from_value::<Command>(
        json!({"action":"record_usage","hold_id":hold,"model":model,"input":input,"output":output})).ok()
    };
    assert!(reported(&id, CLAUDE, 500, 200).is_some());
    for wrong in [
        reported("stale", CLAUDE, 500, 200),
        reported(&id, OPENAI, 500, 200),
        reported(&id, CLAUDE, 0, 100),
        reported(&id, CLAUDE, 10, 900),
    ] {
        assert!(session.act(wrong.unwrap()).await.is_err());
        assert_eq!(session.ledger.data.held, 60672);
    }
    session
        .act(reported(&id, CLAUDE, 500, 200).unwrap())
        .await
        .unwrap();
    assert!(
        session
            .act(reported(&id, CLAUDE, 500, 200).unwrap())
            .await
            .is_err()
    );
    drop(session);
    let balance = Ledger::open(&dir).unwrap().data;
    assert_eq!(balance.spent, 4500);
    assert_eq!(balance.reported, 4500);
    assert_eq!(balance.held, 0);
}

#[cfg(debug_assertions)]
#[tokio::test]
async fn do_not_accept_discounted_or_ambiguous_pricing() {
    for usage in [
        json!({"input_tokens":5,"output_tokens":10,"service_tier":"priority"}),
        json!({"input_tokens":5,"output_tokens":10,"input_tokens_details":"invalid"}),
    ] {
        let mut body = message("bad");
        body["service_tier"] = json!("standard");
        body["usage"] = usage;
        let (s, r) = approved_fixture(CLAUDE, body).await;
        assert_eq!(s.ledger.data.held, 60672);
        assert_eq!(r["problem"], "unpriced_usage");
    }
}

#[cfg(debug_assertions)]
#[tokio::test]
async fn allow_inspection_of_truncated_text_but_never_apply_it() {
    let mut body = message("incomplete");
    body["stop_reason"] = json!("max_tokens");
    let (mut session, r) = approved_fixture(CLAUDE, body).await;
    assert_eq!(r["inspectable"], true);
    let inspect =
        || serde_json::from_value::<Command>(json!({"action":"inspect","id":r["id"]})).unwrap();
    assert_eq!(
        session.act(inspect()).await.unwrap()["answer"],
        "incomplete"
    );
    let discard =
        serde_json::from_value::<Command>(json!({"action":"discard","id":r["id"]})).unwrap();
    session.act(discard).await.unwrap();
    assert!(session.act(inspect()).await.is_err());
    assert_eq!(session.ledger.data.spent, 4500);
}

#[cfg(debug_assertions)]
#[tokio::test]
async fn malformed_openai_answer_still_records_verified_usage() {
    let reply = json!({"object":"response","id":"resp_bad","status":"completed","model":OPENAI,
        "usage":{"input_tokens":400,"output_tokens":100},
        "output":[{"type":"message","role":"assistant","status":"completed","content":[{"type":"output_text","text":"no json"}]}]});
    let (mut s, r) = approved_fixture(OPENAI, reply).await;
    assert_eq!(r["problem"], "invalid_json");
    assert_eq!(s.ledger.data.spent, 750);
    assert_eq!(s.ledger.data.held, 0);
    assert!(
        s.act(Command::Recheck {
            id: nonce(),
            answer: "no json".into()
        })
        .await
        .is_err()
    );
    assert!(s.act(Command::Discard { id: nonce() }).await.is_err());
    s.act(Command::Disconnect).await.unwrap();
    let balance = serde_json::to_string(&s.ledger.data).unwrap();
    assert!(!balance.contains("no json") && !balance.contains("resp_bad"));
}

#[cfg(debug_assertions)]
#[tokio::test]
async fn new_holds_cannot_be_lowered_by_reporting_usage() {
    let (mut s, _) = approved_fixture(CLAUDE, json!({})).await;
    let hold_id = s.ledger.data.hold_id.clone();
    assert!(
        s.act(Command::RecordUsage {
            hold_id,
            model: CLAUDE.into(),
            input: 20,
            output: 20
        })
        .await
        .is_err()
    );
    assert_eq!(s.ledger.data.held, 60672);
    assert_eq!(s.ledger.data.spent, 0);
}

#[cfg(debug_assertions)]
#[tokio::test]
async fn limits_report_the_specific_field_and_preserve_original() {
    for (field, len, issue) in [
        ("summary", 2049, "summary_limit"),
        ("next", 1025, "next_limit"),
    ] {
        let mut answer = json!({"summary":"ok","next":"ok"});
        answer[field] = json!("x".repeat(len));
        let (mut s, r) = approved_fixture(CLAUDE, message(&answer.to_string())).await;
        assert_eq!(r["problem"], issue);
        assert_eq!(s.ledger.data.held, 0);
        let id = r["id"].as_str().unwrap().to_owned();
        assert_eq!(
            s.act(Command::Inspect { id }).await.unwrap()["answer"],
            answer.to_string()
        );
    }
}

#[test]
fn history_rollover_does_not_reset_spend_or_lose_uncertainty() {
    let dir = folder();
    let mut ledger = Ledger::open(&dir).unwrap();
    for _ in 0..21 {
        ledger.hold(1000, "intake", CLAUDE).unwrap();
        ledger.count_maximum().unwrap();
    }
    ledger.hold(2000, "review", CLAUDE).unwrap();
    drop(ledger);
    let session = Session::new(Ledger::open(&dir).unwrap());
    let status = session.status();
    let history = status["balance"]["history"].as_array().unwrap();
    assert_eq!(history.len(), 20);
    assert_eq!(history[19]["role"], "review");
    assert_eq!(history[19]["problem"], "unconfirmed");
    assert_eq!(history[19]["resolution"], "held");
    assert_eq!(session.ledger.data.spent, 21000);
    assert_eq!(session.ledger.data.held, 2000);
}

#[tokio::test]
async fn connect_with_hold_preserves_balance_and_cannot_dispatch() {
    let dir = folder();
    let mut ledger = Ledger::open(&dir).unwrap();
    ledger.hold(60672, "review", CLAUDE).unwrap();
    let hold_id = ledger.data.hold_id.clone();
    let path = dir.join("balance.json");
    let before = fs::read(&path).unwrap();
    let mut session = Session::new(ledger);
    let connect = |limit| Command::Connect {
        model: CLAUDE.into(),
        key: "sk-ant-fictional-connection".into(),
        limit,
    };
    assert!(session.act(connect(2_000_000)).await.is_err());
    let status = session.act(connect(1_000_000)).await.unwrap();
    assert_eq!(status["model"], CLAUDE);
    assert_eq!(status["balance"]["held"], 60672);
    assert!(
        session
            .quote("intake".into(), "Check totals".into(), String::new())
            .is_err()
    );
    assert!(session.claim(&hold_id).is_err());
    session.act(Command::Disconnect).await.unwrap();
    assert_eq!(fs::read(&path).unwrap(), before);
    session.act(connect(1_000_000)).await.unwrap();
    session
        .act(Command::CountMaximum { hold_id })
        .await
        .unwrap();
    assert!(
        session
            .quote("intake".into(), "Check totals".into(), String::new())
            .is_ok()
    );
    assert_eq!(session.ledger.data.spent, 60672);
}

use factorium_domain::agent_workflow::{Artifacts, Checks, Role};
use factorium_pilot::provider::sandbox::{Meter, SandboxReply};

fn workflow_answer(value: Value) -> SandboxReply {
    SandboxReply {
        http: Some(200),
        stop: Some("end_turn"),
        answer: Some(value.to_string()),
        usage: Some(Meter {
            input: 100,
            output: 50,
            micros: 1050,
        }),
        ..Default::default()
    }
}

fn brief() -> Value {
    json!({"profile":"buttons","outcome":"ready","intent":"Count taps","assumptions":[],"exclusions":[],
       "examples":[{"presses":["Add"],"field":"body","comparison":"contains","expected":"1"}]})
}

fn review(fix: &str) -> Value {
    json!({"verdict":"revise","resolved":[],"findings":[{
        "criterion":"AC1","severity":"blocker","category":"state","location":"update",
        "actions":["Add"],"expected":"1","observed":"2","evidence":"AC1","fix":fix,
        "test":"Add once and check total"}]})
}

fn reviewed_base() -> Artifacts {
    let mut run = Artifacts::new(nonce(), "Count taps".into(), None).unwrap();
    let rate = tariff(CLAUDE).unwrap();
    for (role, answer) in [
        (Role::Intake, brief()),
        (
            Role::Frontend,
            json!({
                "source":"export function update(s){return {n:2}}","addressed":[]
            }),
        ),
    ] {
        rate.workflow_body(&run, role)
            .unwrap()
            .capture(&mut run, &workflow_answer(answer))
            .unwrap();
    }
    let subject = run.candidate_subject().unwrap();
    run.record_checks(Checks {
        trace_digest: nonce(),
        subject,
        observations: vec!["2".into()],
        failed: vec!["AC1".into()],
    })
    .unwrap();
    rate.workflow_body(&run, Role::Automation)
        .unwrap()
        .capture(
            &mut run,
            &workflow_answer(json!({"verdict":"pass","resolved":[],"findings":[]})),
        )
        .unwrap();
    run
}

#[test]
fn workflow_reply_binding() {
    let rate = tariff(CLAUDE).unwrap();
    let mut a = reviewed_base();
    let mut b = a.clone();
    let mut other = reviewed_base();
    let parent = a.candidate_subject().unwrap();
    let turn = || rate.workflow_body(&a, Role::Review).unwrap();
    let reply = || workflow_answer(review("Increment"));
    assert!(turn().capture(&mut other, &reply()).is_err());
    let mut partial = reply();
    partial.stop = Some("max_tokens");
    assert!(turn().capture(&mut b, &partial).is_err());
    partial.answer = None;
    partial.stop = Some("end_turn");
    assert!(turn().capture(&mut b, &partial).is_err());
    assert!(rate.workflow_body(&b, Role::Frontend).is_err());
    for field in ["role", "subject", "budget"] {
        let mut bad = review("Increment");
        bad[field] = json!("overwrite");
        assert!(turn().capture(&mut b, &workflow_answer(bad)).is_err());
    }
    let mut bad = review("Increment");
    bad["findings"][0].as_object_mut().unwrap().remove("test");
    assert!(turn().capture(&mut b, &workflow_answer(bad)).is_err());
    assert!(turn().capture(&mut b, &workflow_answer(brief())).is_err());
    turn()
        .capture(&mut b, &workflow_answer(review("Use previous count")))
        .unwrap();
    let stale = turn();
    turn().capture(&mut a, &reply()).unwrap();
    assert!(stale.capture(&mut a, &reply()).is_err());
    let first = a.repair_input(&parent).unwrap();
    assert_eq!(first.parent, parent);
    assert_eq!(first.review.findings[0].fix, "Increment");
    assert!(a.repair_input(&other.candidate_subject().unwrap()).is_err());
    assert_ne!(
        rate.workflow_body(&a, Role::Frontend).unwrap().body(),
        rate.workflow_body(&b, Role::Frontend).unwrap().body()
    );
}

#[test]
fn workflow_limits_and_prompt_versions() {
    use factorium_pilot::provider::sandbox::workflow_templates;
    let t = workflow_templates().unwrap();
    assert_eq!(t.as_object().unwrap().len(), 7);
    for role_id in [
        "intake",
        "market",
        "research",
        "feasibility",
        "frontend",
        "automation",
        "review",
    ] {
        let agent = role(role_id).unwrap();
        let system = t[role_id]["system"].as_str().unwrap();
        assert!(system.contains(&format!("Role {role_id} v{}", agent["version"])));
        if matches!(role_id, "frontend" | "automation" | "review") {
            assert!(system.contains(agent["system_prompt"].as_str().unwrap()));
        }
        let mut changed = t[role_id].clone();
        changed["system"] = json!(format!("{system} revised"));
        assert_ne!(
            factorium_domain::catalog::hash(t[role_id].to_string()),
            factorium_domain::catalog::hash(changed.to_string())
        );
    }
    for model in [CLAUDE, OPENAI] {
        let rate = tariff(model).unwrap();
        let run = Artifacts::new(nonce(), "é".repeat(750), None).unwrap();
        assert!(rate.workflow_body(&run, Role::Intake).is_ok());
        assert!(Artifacts::new(nonce(), "é".repeat(751), None).is_err());
        let escaped = Artifacts::new(nonce(), "\\".repeat(1500), Some("\\".repeat(8192))).unwrap();
        let mut escaped = escaped;
        let mut answer = workflow_answer(brief());
        answer.usage.as_mut().unwrap().micros = rate.charge(100, 50).unwrap();
        if model == OPENAI {
            answer.stop = Some("completed");
        }
        let turn = rate.workflow_body(&escaped, Role::Intake).unwrap();
        let mut bad = workflow_answer(json!({"junk":"DO NOT FORWARD"}));
        bad.usage.as_mut().unwrap().micros = rate.charge(100, 50).unwrap();
        bad.stop = answer.stop;
        let err = turn.capture(&mut escaped, &bad).unwrap_err();
        let problem = err
            .downcast_ref::<factorium_domain::agent_workflow::OutputProblem>()
            .unwrap();
        let corrected = rate
            .workflow_attempt(&escaped, Role::Intake, Some(problem.clone()))
            .unwrap();
        let request = corrected.body().to_string();
        assert!(request.contains("workflow_shape"));
        assert!(!request.contains("DO NOT FORWARD"));
        let mut labels = brief();
        labels["examples"][0]["field"] = json!("actions");
        labels["examples"][0]["comparison"] = json!("equals");
        labels["examples"][0]["expected"] = json!("invalid");
        bad.answer = Some(labels.to_string());
        let issue = rate
            .workflow_body(&escaped, Role::Intake)
            .unwrap()
            .capture(&mut escaped, &bad)
            .unwrap_err()
            .downcast::<factorium_domain::agent_workflow::OutputProblem>()
            .unwrap();
        assert_eq!(issue.code(), "brief_labels");
        rate.workflow_attempt(&escaped, Role::Intake, Some(issue))
            .unwrap();
        assert!(escaped.receipts().is_empty());
        rate.workflow_body(&escaped, Role::Intake)
            .unwrap()
            .capture(&mut escaped, &answer)
            .unwrap();
        assert!(rate.workflow_body(&escaped, Role::Frontend).is_err());
    }
}

#[cfg(debug_assertions)]
#[tokio::test]
async fn workflow_adapter_meter_and_content_are_independent() {
    for model in [OPENAI, CLAUDE] {
        for valid in [true, false] {
            let rate = tariff(model).unwrap();
            let mut run = Artifacts::new(nonce(), "Count taps".into(), None).unwrap();
            let turn = rate.workflow_body(&run, Role::Intake).unwrap();
            let request = turn.body().clone();
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let provider =
                Provider::loopback(rate.clone(), listener.local_addr().unwrap().port()).unwrap();
            let handler = move |Json(body): Json<Value>| async move {
                assert_eq!(body, request);
                assert_eq!(body["stream"], false);
                let schema = if model == OPENAI {
                    &body["text"]["format"]["schema"]
                } else {
                    &body["output_config"]["format"]["schema"]
                };
                assert_eq!(schema["additionalProperties"], false);
                let cases = schema["properties"]["examples"]["items"]["anyOf"]
                    .as_array()
                    .unwrap();
                assert_eq!(cases.len(), 2);
                for case in cases {
                    assert_eq!(case["additionalProperties"], false);
                    assert_eq!(case["properties"]["presses"]["items"]["type"], "string");
                }
                assert_eq!(cases[0]["properties"]["buttons"]["items"]["type"], "string");
                assert_eq!(
                    cases[1]["properties"]["field"]["enum"],
                    json!(["title", "body"])
                );
                assert_eq!(
                    cases[1]["properties"]["comparison"]["enum"],
                    json!(["equals", "contains"])
                );
                let input = if model == OPENAI {
                    &body["input"]
                } else {
                    &body["messages"][0]["content"]
                };
                assert_eq!(input, "Count taps");
                let text = if valid {
                    brief().to_string()
                } else {
                    json!({"summary":"legacy","next":"legacy"}).to_string()
                };
                Json(if model == OPENAI {
                    json!({"object":"response","id":"resp_fake","status":"completed","model":model,"usage":{"input_tokens":500,"output_tokens":200},
                    "output":[{"type":"message","status":"completed","role":"assistant","content":[{"type":"output_text","text":text}]}]})
                } else {
                    message(&text)
                })
            };
            let server = Router::new().fallback(handler);
            let handle = tokio::spawn(async move { axum::serve(listener, server).await.unwrap() });
            let mut ledger = Ledger::open(&folder()).unwrap();
            ledger
                .hold(rate.maximum().unwrap(), "intake", model)
                .unwrap();
            let reply = provider.sandbox_turn(turn.body().clone()).await;
            ledger.record_reply(&reply).unwrap();
            assert_eq!(ledger.data.spent, rate.charge(500, 200).unwrap());
            assert_eq!(turn.capture(&mut run, &reply).is_ok(), valid);
            assert_eq!(run.receipts().len(), usize::from(valid));
            assert!(
                !serde_json::to_string(&ledger.data)
                    .unwrap()
                    .contains("Count taps")
            );
            handle.abort();
        }
    }
}

#[cfg(debug_assertions)]
mod grants {
    use super::*;
    use driver::Control;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::sync::Notify;

    async fn fixture(limit: i64) -> (Arc<App>, Arc<Notify>, Arc<Notify>, Arc<AtomicUsize>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut session = Session::new(Ledger::open(&folder()).unwrap());
        session.ledger.limit(limit).unwrap();
        let rate = tariff(CLAUDE).unwrap();
        let provider =
            Provider::loopback(rate.clone(), listener.local_addr().unwrap().port()).unwrap();
        session.connection = Some((provider.into(), rate));
        let arrived = Arc::new(Notify::new());
        let release = Arc::new(Notify::new());
        let calls = Arc::new(AtomicUsize::new(0));
        let (seen, gate, count) = (arrived.clone(), release.clone(), calls.clone());
        let server = Router::new().fallback(move || async move {
            count.fetch_add(1, Ordering::SeqCst);
            seen.notify_one();
            gate.notified().await;
            Json(message(&json!({"profile":"unknown","outcome":"question","intent":"Which total should be shown?","assumptions":[],"exclusions":[],"examples":[]}).to_string()))
        });
        tokio::spawn(async move { axum::serve(listener, server).await.unwrap() });
        (
            Arc::new(App {
                origin: "http://localhost".into(),
                worker: LOCAL.into(),
                token: nonce(),
                session: Mutex::new(session),
            }),
            arrived,
            release,
            calls,
        )
    }
    fn preview() -> Control {
        Control::Preview {
            discovery: false,
            source_limit: MAX_SOURCE,
            note: "Count taps".into(),
            base: None,
            limit: 1_000_000,
            seconds: 600,
            repairs: 3,
            correct: false,
        }
    }
    async fn issue(app: &Arc<App>, cmd: Control) -> Result<Value> {
        driver::control(app.clone(), cmd, || Ok(None)).await
    }
    fn start(q: &Value) -> Control {
        Control::Start {
            id: q["id"].as_str().unwrap().into(),
        }
    }
    fn cancel(q: &Value) -> Control {
        Control::Cancel {
            run: q["run"].as_str().unwrap().into(),
        }
    }
    async fn wait(n: &Notify) {
        tokio::time::timeout(Duration::from_secs(2), n.notified())
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn workflow_grant_race() {
        let (low, _, _, _) = fixture(277_247).await;
        assert!(issue(&low, preview()).await.is_err());
        let (app, arrived, release, calls) = fixture(277_248).await;
        let q = issue(&app, preview()).await.unwrap();
        assert_eq!(q["maximum"], 277_248);
        assert_eq!(q["calls"], 4);
        let one = tokio::spawn(driver::control(app.clone(), start(&q), || Ok(None)));
        let two = tokio::spawn(driver::control(app.clone(), start(&q), || Ok(None)));
        wait(&arrived).await;
        let snapshot = issue(&app, Control::Snapshot).await.unwrap();
        assert_eq!(snapshot["held"], 60_672);
        assert!(
            dispatch(
                app.clone(),
                Command::Preview {
                    role: "intake".into(),
                    note: "Other".into(),
                    source: String::new()
                }
            )
            .await
            .is_err()
        );
        release.notify_one();
        assert_ne!(one.await.unwrap().is_ok(), two.await.unwrap().is_ok());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let s = issue(&app, Control::Snapshot).await.unwrap();
        assert_eq!(s["artifacts"], 1);
        assert_eq!(s["spent"], 4500);
        assert!(issue(&app, start(&q)).await.is_err());
    }

    #[tokio::test]
    async fn workflow_late_meter() {
        let (app, arrived, release, calls) = fixture(1_000_000).await;
        let q = issue(&app, preview()).await.unwrap();
        assert_eq!(q["maximum"], 926_976);
        let job = tokio::spawn(driver::control(app.clone(), start(&q), || Ok(None)));
        wait(&arrived).await;
        issue(&app, cancel(&q)).await.unwrap();
        assert!(issue(&app, preview()).await.is_err());
        release.notify_one();
        job.await.unwrap().unwrap();
        let s = issue(&app, Control::Snapshot).await.unwrap();
        assert_eq!(s["state"], "cancelled");
        assert_eq!(s["seconds_left"], 0);
        assert_eq!(s["spent"], 4500);
        assert_eq!(s["held"], 0);
        assert_eq!(s["artifacts"], 0);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn workflow_revocation_deadline_and_clear() {
        for end in ["disconnect", "clear", "deleted", "deadline", "reconciled"] {
            let (app, arrived, release, calls) = fixture(1_000_000).await;
            let q = issue(&app, preview()).await.unwrap();
            let job = tokio::spawn(driver::control(app.clone(), start(&q), || Ok(None)));
            wait(&arrived).await;
            match end {
                "disconnect" => {
                    let _ = dispatch(app.clone(), Command::Disconnect).await.unwrap();
                }
                "deleted" => {
                    let run = q["run"].as_str().unwrap().to_owned();
                    assert!(
                        history::api(&app, history::Action::Delete { run: run.clone() })
                            .await
                            .is_err()
                    );
                    let _ = dispatch(app.clone(), Command::Disconnect).await.unwrap();
                    history::api(&app, history::Action::Delete { run })
                        .await
                        .unwrap();
                }
                "clear" => {
                    issue(
                        &app,
                        Control::Clear {
                            run: q["run"].as_str().unwrap().into(),
                        },
                    )
                    .await
                    .unwrap();
                }
                "deadline" => app.session.lock().await.workflow.offset = Duration::from_secs(601),
                _ => {
                    issue(&app, cancel(&q)).await.unwrap();
                    let hold_id = app.session.lock().await.ledger.data.hold_id.clone();
                    let _ = dispatch(app.clone(), Command::CountMaximum { hold_id })
                        .await
                        .unwrap();
                }
            }
            release.notify_one();
            job.await.unwrap().unwrap();
            let s = issue(&app, Control::Snapshot).await.unwrap();
            assert_eq!(s["held"], 0);
            assert_eq!(s["spent"], if end == "reconciled" { 60672 } else { 4500 });
            assert!(s["artifacts"].as_u64().unwrap_or(0) == 0);
            if end == "deadline" {
                assert_eq!(s["state"], "expired");
            }
            let record = app
                .session
                .lock()
                .await
                .ledger
                .history
                .get(q["run"].as_str().unwrap());
            if end == "deleted" {
                assert!(record.is_err())
            } else if matches!(end, "clear" | "disconnect") {
                let v = record.unwrap();
                assert_eq!(v["run_spent"], 4500);
                assert_eq!(v["transitions"][0]["late"], true);
                assert!(v["brief"].is_null());
                assert!(!v.to_string().contains("Which total"));
            }
            app.session.lock().await.workflow.offset = Duration::from_secs(1600);
            assert_eq!(
                issue(&app, Control::Snapshot).await.unwrap()["state"],
                "idle"
            );
            assert_eq!(calls.load(Ordering::SeqCst), 1);
        }
    }

    #[tokio::test]
    async fn workflow_stale_preview_and_remote_api() {
        let (mut app, _, _, calls) = fixture(1_000_000).await;
        let q = issue(&app, preview()).await.unwrap();
        app.session.lock().await.workflow.offset = Duration::from_secs(300);
        assert!(issue(&app, start(&q)).await.is_err());
        let q = issue(&app, preview()).await.unwrap();
        app.session.lock().await.generation = nonce();
        assert!(issue(&app, start(&q)).await.is_err());
        let q = issue(&app, preview()).await.unwrap();
        issue(&app, cancel(&q)).await.unwrap();
        assert!(issue(&app, start(&q)).await.is_err());
        let q = issue(&app, preview()).await.unwrap();
        let old = app.session.lock().await.ledger.data.spent;
        let s = app.session.lock().await;
        let mut replacement = Session::new(Ledger::open(&folder()).unwrap());
        replacement.connection = s.connection.clone();
        drop(s);
        app = Arc::new(App {
            origin: String::new(),
            token: nonce(),
            worker: "ssh://runner@cloud.example".into(),
            session: Mutex::new(replacement),
        });
        assert_eq!(
            dispatch(app.clone(), Command::Workflow { control: start(&q) })
                .await
                .unwrap_err()
                .0,
            StatusCode::FORBIDDEN
        );
        assert!(
            dispatch(app.clone(), Command::Status)
                .await
                .unwrap()
                .0
                .get("workflow")
                .is_none()
        );
        assert!(issue(&app, preview()).await.is_err());
        assert!(issue(&app, start(&q)).await.is_err());
        assert_eq!(app.session.lock().await.ledger.data.spent, old);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn workflow_restart_and_single_settlement() {
        let dir = folder();
        let mut ledger = Ledger::open(&dir).unwrap();
        let effect = nonce();
        let hold = ledger
            .hold_workflow(60672, Role::Automation, CLAUDE, effect.clone())
            .unwrap();
        drop(ledger);
        let mut ledger = Ledger::open(&dir).unwrap();
        assert_eq!(ledger.data.held, 60672);
        assert!(
            ledger
                .hold_workflow(60672, Role::Review, CLAUDE, nonce())
                .is_err()
        );
        let mut reply = SandboxReply {
            problem: Some("timeout"),
            ..Default::default()
        };
        assert!(ledger.finish_workflow(&hold, Some(&reply), None).unwrap());
        assert_eq!(ledger.data.held, 60672);
        reply.usage = Some(Meter {
            input: 100,
            output: 50,
            micros: 1050,
        });
        assert!(ledger.finish_workflow(&hold, Some(&reply), None).unwrap());
        assert!(
            ledger
                .hold_workflow(60672, Role::Automation, CLAUDE, effect)
                .is_err()
        );
        ledger
            .hold_workflow(60672, Role::Review, CLAUDE, nonce())
            .unwrap();
        assert!(!ledger.finish_workflow(&hold, Some(&reply), None).unwrap());
        assert_eq!(ledger.data.spent, 1050);
        assert_eq!(ledger.data.held, 60672);
        let dir = folder();
        let mut broken = Ledger::open(&dir).unwrap();
        fs::create_dir(dir.join("balance.json")).unwrap();
        assert!(
            broken
                .hold_workflow(60672, Role::Review, CLAUDE, nonce())
                .is_err()
        );
        assert_eq!(broken.data.held, 0);
    }

    #[tokio::test]
    async fn workflow_can_stop_during_worker_probe() {
        let (app, _, _, calls) = fixture(1_000_000).await;
        let q = issue(&app, preview()).await.unwrap();
        let job = tokio::spawn(driver::control(app.clone(), start(&q), || {
            Ok(Some(
                Process::new("cat")
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .spawn()?,
            ))
        }));
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                let status = issue(&app, Control::Snapshot).await.unwrap();
                if status["state"] == "checking_worker" {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        issue(&app, cancel(&q)).await.unwrap();
        assert!(
            tokio::time::timeout(Duration::from_secs(2), job)
                .await
                .unwrap()
                .unwrap()
                .is_err()
        );
        assert_eq!(issue(&app, Control::Snapshot).await.unwrap()["held"], 0);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn workflow_probe_failure_prevents_reservation() {
        let (app, _, _, calls) = fixture(1_000_000).await;
        assert!(
            driver::control(app.clone(), preview(), || anyhow::bail!("offline"))
                .await
                .is_err()
        );
        let q = issue(&app, preview()).await.unwrap();
        assert!(
            driver::control(app.clone(), start(&q), || anyhow::bail!("offline"))
                .await
                .is_err()
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let s = issue(&app, Control::Snapshot).await.unwrap();
        assert_eq!(s["held"], 0);
        assert_eq!(s["calls"], 0);
    }

    #[tokio::test]
    async fn workflow_purges_after_delayed_expiry() {
        let (app, arrived, release, _) = fixture(1_000_000).await;
        let q = issue(&app, preview()).await.unwrap();
        let job = tokio::spawn(driver::control(app.clone(), start(&q), || Ok(None)));
        wait(&arrived).await;
        release.notify_one();
        job.await.unwrap().unwrap();
        app.session.lock().await.workflow.offset = Duration::from_secs(1501);
        assert_eq!(
            issue(&app, Control::Snapshot).await.unwrap()["state"],
            "idle"
        );
    }
}

#[tokio::test]
async fn workflow_check_evidence() {
    let mut run = Artifacts::new(nonce(), "Count taps".into(), None).unwrap();
    let rate = tariff(CLAUDE).unwrap();
    for (role, value) in [
        (Role::Intake, brief()),
        (
            Role::Frontend,
            json!({
                "source":"export function view(s){return {title:'Taps',body:String(s.n||0),actions:['Add']}} export function update(s){return {n:1,t:Date.now()}}","addressed":[]
            }),
        ),
    ] {
        rate.workflow_body(&run, role)
            .unwrap()
            .capture(&mut run, &workflow_answer(value))
            .unwrap();
    }
    let (stop, signal) = tokio::sync::oneshot::channel();
    stop.send(()).unwrap();
    assert!(
        checks::check(&run, Instant::now() + Duration::from_secs(20), signal)
            .await
            .is_err()
    );
    let (_stop, signal) = tokio::sync::oneshot::channel();
    assert!(checks::check(&run, Instant::now(), signal).await.is_err());
    if env::var_os("SANDBOX_DOCKER_TEST").is_some() {
        let (_stop, signal) = tokio::sync::oneshot::channel();
        let report = checks::check(&run, Instant::now() + Duration::from_secs(20), signal)
            .await
            .unwrap();
        assert_eq!(report.failed, ["replay"]);
        assert!(report.observations[0].contains("step 1"));
        run.record_checks(report).unwrap();
    }
}

#[cfg(debug_assertions)]
#[path = "workflow_tests.rs"]
mod journey;

#[test]
fn workflow_feedback_discovery_instead_of_ticket_triage() {
    let run = Artifacts::new(nonce(), "Make a journal".into(), None).unwrap();
    for model in [CLAUDE, OPENAI] {
        let turn = tariff(model)
            .unwrap()
            .workflow_body(&run, Role::Intake)
            .unwrap();
        let packet = turn.body().to_string();
        assert!(!packet.contains("reproduction steps"));
        assert!(packet.contains("product discovery"));
    }
}

#[test]
fn workflow_feedback_correction_names_only_trusted_fields() {
    for model in [CLAUDE, OPENAI] {
        let mut run = Artifacts::new(nonce(), "Make a journal".into(), None).unwrap();
        let rate = tariff(model).unwrap();
        for (field, value, rule) in [
            (
                "assumptions",
                json!((0..9).map(|n| format!("PRIVATE {n}")).collect::<Vec<_>>()),
                "at most 8",
            ),
            ("exclusions", json!(["PRIVATE", "é".repeat(161)]), "320"),
            ("intent", json!("PRIVATE".repeat(147)), "1024"),
            ("intent", json!(" "), "blank"),
            (
                "examples",
                json!([{"field":"body","actions":["PRIVATE"],"expected":false,"comparison":"equals"}]),
                "expected",
            ),
        ] {
            let mut b = brief();
            b[field] = value;
            let mut reply = workflow_answer(b);
            reply.usage.as_mut().unwrap().micros = rate.charge(100, 50).unwrap();
            if model == OPENAI {
                reply.stop = Some("completed");
            }
            let turn = rate.workflow_body(&run, Role::Intake).unwrap();
            let original = turn.body().clone();
            let err = turn.capture(&mut run, &reply).unwrap_err();
            let problem = err
                .downcast_ref::<factorium_domain::agent_workflow::OutputProblem>()
                .unwrap();
            let fix = rate
                .workflow_attempt(&run, Role::Intake, Some(problem.clone()))
                .unwrap();
            let key = if model == OPENAI {
                "instructions"
            } else {
                "system"
            };
            let extra = fix.body()[key]
                .as_str()
                .unwrap()
                .strip_prefix(original[key].as_str().unwrap())
                .unwrap();
            assert!(extra.contains(field) && extra.contains(rule), "{extra}");
            assert!(!fix.body().to_string().contains("PRIVATE"));
            for key in ["messages", "input"] {
                assert_eq!(original[key], fix.body()[key]);
            }
            assert!(run.receipts().is_empty());
        }
    }
}

#[cfg(debug_assertions)]
#[tokio::test]
async fn manual_checks_bound_to_one_approval_and_local_worker() -> Result<()> {
    let dir = folder();
    let mut session = Session::new(Ledger::open(&dir)?);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let rate = tariff(CLAUDE)?;
    let provider = Provider::loopback(rate.clone(), listener.local_addr()?.port())?;
    session.connection = Some((Arc::new(provider), rate));
    let preview = |version: &str| -> Result<Command> {
        Ok(serde_json::from_value(json!({
            "action":"preview_build","note":"Make a counter","source":"",
            "options":{"version":version,"automatic":true,"parent":null,"cases":[
            {"presses":[],"field":"body","comparison":"equals","expected":"private check"}]}
        }))?)
    };
    let quote = session.act(preview("")?).await?;
    assert_eq!(quote["local"]["automatic"], true);
    assert!(!quote["body"].to_string().contains("private check"));
    let server = Router::new().fallback(|| async {
        Json(message(
            r#"{"summary":"incomplete","next":"export function view("}"#,
        ))
    });
    let task = tokio::spawn(async move { axum::serve(listener, server).await.unwrap() });
    let id = quote["id"].as_str().unwrap().to_owned();
    let result = session.act(Command::Approve { id: id.clone() }).await?;
    task.abort();
    assert!(session.act(Command::Approve { id }).await.is_err());
    let book = &result["revisions"];
    assert_eq!(book["rows"][0]["outcome"]["state"], "rejected");
    assert_eq!(book["rows"][0]["cases"], quote["local"]["cases"]);
    let version = book["version"].as_str().unwrap();
    let quote = session.act(preview(version)?).await?;
    session
        .revisions(revisions::Action::Restore {
            version: version.into(),
            id: book["selected"].as_str().unwrap().into(),
        })
        .await?;
    assert!(session.claim(quote["id"].as_str().unwrap()).is_err());
    assert_eq!(session.ledger.data.spent, 4500);
    assert_eq!(session.ledger.data.held, 0);
    let cloud = Arc::new(App {
        worker: "ssh://builder@cloud.example".into(),
        session: Mutex::new(session),
        origin: String::new(),
        token: nonce(),
    });
    assert_eq!(
        dispatch(cloud, preview(version)?).await.unwrap_err().0,
        StatusCode::FORBIDDEN
    );
    fs::remove_dir_all(dir)?;
    Ok(())
}

#[cfg(debug_assertions)]
#[tokio::test]
async fn personal_app_one_approval_builds_and_reopens_without_another_call() -> Result<()> {
    if env::var("PERSONAL_DOCKER_TEST").as_deref() != Ok("1") {
        return Ok(());
    }
    let dir = folder();
    let mut session = Session::new(Ledger::open(&dir)?);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let rate = tariff(CLAUDE)?;
    session.connection = Some((
        Arc::new(Provider::loopback(
            rate.clone(),
            listener.local_addr()?.port(),
        )?),
        rate.clone(),
    ));
    let app = Arc::new(App {
        worker: LOCAL.into(),
        session: Mutex::new(session),
        origin: String::new(),
        token: nonce(),
    });
    let preview = json!({"action":"personal_preview","note":"I want a reading log for books and their status."});
    let cmd =
        |v: Value| serde_json::from_value::<Command>(v).expect("personal app action unavailable");
    let q = dispatch(app.clone(), cmd(preview)).await.unwrap().0;
    assert_eq!(q["maximum"], 60672);
    let approve = json!({"action":"personal_approve","id":q["id"]});
    assert!(
        dispatch(app.clone(), cmd(json!({"action":"approve","id":q["id"]})))
            .await
            .is_err()
    );
    let handler = move |Json(body): Json<Value>| async move {
        assert_eq!(body, q["body"]);
        let spec = json!({"supported":true,"title":"Paper Trail","description":"Keep your reading list in one place.","item":"Book","collection":"Library","accent":"iris","layout":"list","fields":[
          {"label":"Book title","kind":"text","required":true,"options":[]},
          {"label":"Status","kind":"choice","required":true,"options":["Reading","Finished"]},
          {"label":"Pages","kind":"number","required":false,"options":[]}
        ]});
        Json(
            json!({"type":"message","id":"msg_sample","model":CLAUDE,"role":"assistant","stop_reason":"end_turn","usage":{"input_tokens":100,"output_tokens":200},"content":[{"type":"text","text":spec.to_string()}]}),
        )
    };
    let server = Router::new().route("/v1/messages", post(handler));
    let handle = tokio::spawn(async move { axum::serve(listener, server).await.unwrap() });
    let built = dispatch(app.clone(), cmd(approve.clone())).await.unwrap().0;
    handle.abort();
    assert!(dispatch(app.clone(), cmd(approve)).await.is_err());
    let id = built["id"].as_str().context("no project")?.to_string();
    for restart in [false, true] {
        if restart {
            let _ = dispatch(app.clone(), cmd(json!({"action":"personal_open","id":id})))
                .await
                .unwrap();
        }
        for _ in 0..315 {
            let status = dispatch(app.clone(), Command::Status).await.unwrap().0;
            assert_eq!(status["balance"]["spent"], 3300);
            assert_eq!(status["balance"]["held"], 0);
            let state = &status["personal"];
            if state["state"] == "ready" {
                let mut child = Process::new("node")
                    .current_dir(checks::ROOT)
                    .arg("apps/console/personal-test.mjs")
                    .stdin(Stdio::piped())
                    .spawn()?;
                child.stdin.take().unwrap().write_all(
                    json!({"url":state["url"],"restart":restart})
                        .to_string()
                        .as_bytes(),
                )?;
                ensure!(child.wait()?.success());
                break;
            }
            ensure!(
                state["state"] == "building",
                "build stopped: {}",
                state["stage"]
            );
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        assert_eq!(
            dispatch(app.clone(), Command::Status).await.unwrap().0["personal"]["state"],
            "ready"
        );
        let _ = dispatch(app.clone(), cmd(json!({"action":"personal_stop","id":id})))
            .await
            .unwrap();
        for _ in 0..40 {
            if dispatch(app.clone(), Command::Status).await.unwrap().0["personal"]["state"]
                == "idle"
            {
                break;
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        let result = dispatch(app.clone(), Command::Status).await.unwrap().0;
        assert_eq!(result["personal"]["state"], "idle");
        assert!(result["personal"]["failure"].is_null());
    }
    drop(app);
    fs::remove_dir_all(dir)?;
    Ok(())
}
