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
    assert!(ledger.hold(10_001).is_err());
    ledger.hold(8_000).unwrap();
    drop(ledger);
    let mut ledger = Ledger::open(&dir).unwrap();
    assert_eq!(ledger.data.held, 8000);
    assert!(ledger.hold(10).is_err());
    assert!(ledger.settle(9000).is_err());
    ledger.settle(8000).unwrap();
    assert!(ledger.hold(2001).is_err());
    ledger.hold(2000).unwrap();
    ledger.settle(1000).unwrap();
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
    session.connection = Some((provider, rate));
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
    assert!(dispatch(app.clone(), command()).await.is_err());
    handle.abort();
    drop(app);

    let mut session = Session::new(Ledger::open(&dir).unwrap());
    assert_eq!(session.ledger.data.held, maximum);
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
            Provider::loopback(rate.clone(), port).unwrap(),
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
            let events = if openai {
                vec![
                    json!({"type":"response.created","response":{"id":"resp_fake"}}),
                    json!({"type":"response.output_text.delta","delta":text}),
                    json!({"type":"response.completed","response":{"id":"resp_fake","status":"completed","model":model,"usage":usage,
                      "output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":text}]}]}}),
                ]
            } else {
                vec![
                    json!({"type":"message_start","message":{"id":"msg_fake","model":model,"usage":usage}}),
                    json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
                    json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":text}}),
                    json!({"type":"content_block_stop","index":0}),
                    json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":usage}),
                    json!({"type":"message_stop"}),
                ]
            };
            (
                [("content-type", "text/event-stream")],
                events
                    .iter()
                    .map(|e| format!("data: {e}\n\n"))
                    .collect::<String>(),
            )
        };
        let server = Router::new().route(url, post(handler));
        let handle = tokio::spawn(async move { axum::serve(listener, server).await.unwrap() });
        let result = session
            .act(Command::Approve { id: id.clone() })
            .await
            .unwrap();
        assert_eq!(result["result"]["next"], "export const n=1;");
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
