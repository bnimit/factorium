use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::sync::Notify;

struct Fixture {
    dir: PathBuf,
    app: Arc<App>,
    calls: Arc<AtomicUsize>,
    requests: Arc<Mutex<Vec<Value>>>,
    release: Arc<Notify>,
    overrides: Arc<Mutex<Value>>,
    port: u16,
    server: tokio::task::JoinHandle<()>,
}
fn setup(dir: &std::path::Path, port: u16) -> Result<Arc<App>> {
    let mut s = Session::new(Ledger::open(dir)?);
    s.enable_app_fixture(port)?;
    Ok(Arc::new(App {
        session: Mutex::new(s),
        token: nonce(),
        worker: LOCAL.into(),
        origin: String::new(),
    }))
}
impl Fixture {
    async fn new() -> Result<Self> {
        let dir = env::temp_dir().join(nonce());
        let calls = Arc::new(AtomicUsize::new(0));
        let release = Arc::new(Notify::new());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        let count = calls.clone();
        let wait = release.clone();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let observed = requests.clone();
        let overrides = Arc::new(Mutex::new(json!({})));
        let replies = overrides.clone();
        let endpoint = move |Json(body): Json<Value>| {
            let replies = replies.clone();
            let observed = observed.clone();
            let count = count.clone();
            let wait = wait.clone();
            async move {
                let index = count.fetch_add(1, Ordering::SeqCst);
                assert_eq!(body["model"], CLAUDE);
                let input: Value =
                    serde_json::from_str(body["messages"][0]["content"].as_str().unwrap()).unwrap();
                let role = input["role"].as_str().unwrap();
                let replacement =
                    body["output_config"]["format"]["schema"]["required"] == json!(["value"]);
                observed.lock().await.push(body);
                if index == 0 {
                    wait.notified().await;
                }
                let value = replies.lock().await.get(role).cloned().unwrap_or_else(|| {
                    let fixture = fixture_input(&input);
                    if !replacement {
                        return fixture;
                    }
                    // Simulate the restricted wire schema, independently of
                    // the host's pointer traversal and merge.
                    match role {
                        "feasibility" => json!({"value":fixture["fit"]}),
                        "backend" => json!({"value":fixture["rules"][0]["kind"]}),
                        "automation" | "review" => json!({"value":fixture["examples"]}),
                        _ => fixture,
                    }
                });
                let mut value = value;
                if replies.lock().await["invalid_once"] == role
                    && index == ROLES.iter().position(|r| *r == role).unwrap()
                {
                    value = match role {
                        "backend" => {
                            value["rules"][0]["kind"] = json!("number");
                            value
                        }
                        "automation" | "review" => {
                            value["examples"] = json!([]);
                            value
                        }
                        _ => json!({}),
                    }
                }
                // Both routes start with f2. The same turn number can refer
                // to an initial review or to the review after a repair.
                if role == "review"
                    && input["frontend"]["filter"] == "f2"
                    && replies.lock().await["repair"] == true
                {
                    value["location"] = json!("filter");
                    value["expected"] = json!("f1");
                }
                fixture_response(value)
            }
        };
        let router = Router::new().route("/v1/messages", post(endpoint));
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        Ok(Self {
            app: setup(&dir, port)?,
            dir,
            port,
            calls,
            requests,
            release,
            overrides,
            server,
        })
    }
    async fn restart(&mut self) -> Result<()> {
        for _ in 0..100 {
            if Arc::strong_count(&self.app) == 1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let old = Arc::get_mut(&mut self.app).context("worker still active")?;
        let temp = env::temp_dir().join(nonce());
        old.session = Mutex::new(Session::new(Ledger::open(&temp)?));
        self.app = setup(&self.dir, self.port)?;
        fs::remove_dir_all(temp)?;
        Ok(())
    }
    async fn send(&self, mut control: Value) -> Result<Value> {
        if control.get("operation").is_none() {
            control["operation"] = json!(nonce());
        }
        let command = serde_json::from_value(json!({"action":"app_run","control":control}))?;
        dispatch(self.app.clone(), command)
            .await
            .map(|r| r.0)
            .map_err(|(_status, e)| anyhow::anyhow!(e))
    }
    async fn status(&self) -> Value {
        dispatch(self.app.clone(), Command::Status).await.unwrap().0["app_run"].clone()
    }
    async fn wait_for(&self, state: &str) -> Value {
        for _ in 0..350 {
            let v = self.status().await;
            if v["state"] == state {
                return v;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("wanted {state}, saw {}", self.status().await["state"])
    }
    async fn preview(&self, scope: &str) -> Result<Value> {
        self.send(json!({"op":"preview","note":"Keep a fictional garden diary","scope":scope,"limit":1000000})).await
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        self.server.abort();
        let _ = fs::remove_dir_all(&self.dir);
    }
}
fn start(q: &Value) -> Value {
    json!({"op":"start","quote":q["id"],"run":q["run"],"revision":q["revision"],"operation":nonce()})
}

#[tokio::test]
async fn app_run_admission() -> Result<()> {
    let f = Fixture::new().await?;
    f.app.session.lock().await.ledger.limit(606719)?;
    let denied = f.preview("full").await?;
    assert_eq!(denied["shortfall"], 1);
    assert!(denied["id"].is_null());
    let q = f.preview("discovery").await?;
    assert_eq!(q["maximum"], 303360);
    assert_eq!(q["autonomy"], "collaborative");
    assert_eq!(f.calls.load(Ordering::SeqCst), 0);
    assert!(
        dispatch(
            f.app.clone(),
            Command::Approve {
                id: q["id"].as_str().unwrap().into()
            }
        )
        .await
        .is_err()
    );
    let q = f.preview("discovery").await?;
    let s = start(&q);
    f.send(s.clone()).await?;
    assert!(f.send(s).await.is_err());
    f.release.notify_one();
    let result = f.wait_for("paused").await;
    assert_eq!(result["reason"], "segment_complete");
    assert_eq!(result["calls"], 5);
    assert_eq!(result["spent"], 16500);
    assert_eq!(f.calls.load(Ordering::SeqCst), 5);
    Ok(())
}

#[tokio::test]
async fn app_run_recovery() -> Result<()> {
    let mut f = Fixture::new().await?;
    let q = f.preview("full").await?;
    f.send(start(&q)).await?;
    f.release.notify_one();
    let before = f.wait_for("awaiting_approval").await;
    assert_eq!(before["calls"], 6);
    f.restart().await?;
    let after = f.status().await;
    assert_eq!(after["state"], "paused");
    assert_eq!(after["run"], before["run"]);
    assert_eq!(after["calls"], 6);
    assert!(after["cursor"].as_u64() > before["cursor"].as_u64());
    assert_eq!(after["deadline"], before["deadline"]);
    assert!(f.send(start(&q)).await.is_err());
    assert_eq!(f.calls.load(Ordering::SeqCst), 6);
    Ok(())
}

impl Fixture {
    async fn claim(&self, sent: bool) -> Result<(String, Dispatch)> {
        let q = self.preview("full").await?;
        let grant = q["id"].as_str().unwrap().to_owned();
        let mut s = self.app.session.lock().await;
        s.app_command(serde_json::from_value(start(&q))?)?;
        let job = s.reserve_app(&grant)?;
        if sent {
            s.mark_sent(&grant, &job)?;
        }
        Ok((grant, job))
    }
    async fn pending(&self, target: bool) -> Result<Value> {
        for _ in 0..300 {
            let v = self.status().await;
            if v["in_flight"] == target && self.calls.load(Ordering::SeqCst) > 0 {
                return Ok(v);
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        anyhow::bail!("unexpected dispatch count or hold")
    }
}

fn command(v: &Value, op: &str) -> Value {
    json!({"op":op,"run":v["run"],"revision":v["revision"],"operation":nonce()})
}
fn approve(v: &Value) -> Value {
    let mut a = command(v, "decide");
    a["decision"] = v["decision"].clone();
    a["choice"] = json!("approve");
    a
}
fn continuation(v: &Value) -> Value {
    let mut a = command(v, "requote");
    a["scope"] = json!("full");
    a
}
fn resume(q: &Value) -> Value {
    let mut a = start(q);
    a["op"] = json!("resume");
    a
}
fn reply() -> SandboxReply {
    SandboxReply {
        request_id: Some("req_same".into()),
        http: Some(200),
        answer: Some(fixture_artifact("intake").to_string()),
        usage: Some(factorium_pilot::provider::sandbox::Meter {
            input: 100,
            output: 200,
            micros: 3300,
        }),
        ..Default::default()
    }
}
#[tokio::test]
async fn app_run_cross_profile_and_concurrent_tabs() -> Result<()> {
    let f = Fixture::new().await?;
    let legacy = || Command::Preview {
        role: "intake".into(),
        note: "Grow flowers".into(),
        source: String::new(),
    };
    let old = dispatch(f.app.clone(), legacy()).await.unwrap().0;
    let q = f.preview("full").await?;
    assert!(
        dispatch(
            f.app.clone(),
            Command::Approve {
                id: old["id"].as_str().unwrap().into()
            }
        )
        .await
        .is_err()
    );
    let mut incompatible = start(&q);
    incompatible["quote"] = old["id"].clone();
    assert!(f.send(incompatible).await.is_err());
    let q = f.preview("full").await?;
    let _ = dispatch(f.app.clone(), legacy()).await.unwrap();
    assert!(f.send(start(&q)).await.is_err());
    let q = f.preview("full").await?;
    let (a, b) = tokio::join!(f.send(start(&q)), f.send(start(&q)));
    assert_ne!(a.is_ok(), b.is_ok());
    f.pending(true).await?;
    assert!(dispatch(f.app.clone(), legacy()).await.is_err());
    assert!(
        dispatch(
            f.app.clone(),
            Command::PersonalPreview {
                note: "Other".into()
            }
        )
        .await
        .is_err()
    );
    let stop = command(&q, "stop");
    f.send(stop.clone()).await?;
    assert!(f.send(stop).await.is_err());
    f.release.notify_one();
    let ended = f.pending(false).await?;
    assert_eq!(ended["state"], "stopped");
    assert_eq!(ended["spent"], 3300);
    assert_eq!(f.calls.load(Ordering::SeqCst), 1);
    let s = f.app.session.lock().await;
    let c = s.apps.current.as_ref().unwrap();
    assert!(c.artifacts.is_empty() && c.receipts[0].late);
    Ok(())
}

#[tokio::test]
async fn app_run_expiry_key_rotation_and_binding() -> Result<()> {
    let f = Fixture::new().await?;
    let q = f.preview("full").await?;
    f.app.session.lock().await.apps.offset = 300;
    assert!(f.send(start(&q)).await.is_err());
    let q = f.preview("full").await?;
    f.send(json!({"op":"reconnect"})).await?;
    assert!(f.send(start(&q)).await.is_err());
    let q = f.preview("full").await?;
    f.app
        .session
        .lock()
        .await
        .apps
        .quote
        .as_mut()
        .unwrap()
        .run
        .note
        .push('!');
    assert!(f.send(start(&q)).await.is_err());
    assert!(f.send(json!({"op":"preview","note":"Tiny app","limit":1000000,"scope":"full","skip_review":true})).await.is_err());
    let mut q = f.preview("full").await?;
    f.app.session.lock().await.ledger.limit(606719)?;
    assert!(f.send(start(&q)).await.is_err());
    assert_eq!(f.calls.load(Ordering::SeqCst), 0);
    q = f.preview("discovery").await?;
    f.send(start(&q)).await?;
    f.release.notify_one();
    let stopped = f.wait_for("paused").await;
    let quote = f.send(continuation(&stopped)).await?;
    f.app.session.lock().await.apps.offset += 601;
    assert!(f.send(resume(&quote)).await.is_err());
    assert_eq!(f.status().await["reason"], "deadline");
    assert_eq!(f.calls.load(Ordering::SeqCst), 5);
    Ok(())
}

#[tokio::test]
async fn app_run_segment_and_decision_fencing() -> Result<()> {
    let f = Fixture::new().await?;
    let q=f.send(json!({"op":"preview","note":"Fictional diary","scope":"discovery","limit":404659,"autonomy":"supervised"})).await?;
    f.send(start(&q)).await?;
    f.release.notify_one();
    let v = f.wait_for("paused").await;
    assert!(v["decision"].is_null());
    let q = f.send(continuation(&v)).await?;
    assert_eq!(q["maximum"], 303360);
    assert!(
        q["body"]["system"]
            .as_str()
            .unwrap()
            .contains("design agent")
    );
    assert!(f.send(start(&q)).await.is_err());
    let q = f.send(continuation(&v)).await?;
    let ready = f.send(resume(&q)).await?;
    assert_eq!(ready["deadline"], v["deadline"]);
    assert_eq!(ready["gate"], "requirements");
    assert_eq!(ready["spent"], 16500);
    let mut wrong = approve(&ready);
    wrong["decision"] = json!(nonce());
    assert!(f.send(wrong).await.is_err());
    let decision = approve(&ready);
    f.send(decision.clone()).await?;
    assert!(f.send(decision.clone()).await.is_err());
    let design = f.wait_for("awaiting_approval").await;
    assert_eq!(design["gate"], "sketch");
    assert_eq!(f.requests.lock().await[5], q["body"]);
    let mut stale = decision;
    stale["revision"] = design["revision"].clone();
    stale["operation"] = json!(nonce());
    assert!(f.send(stale).await.is_err());
    let paused = f.send(command(&design, "pause")).await?;
    assert_eq!(paused["can_switch"], true);
    assert_eq!(paused["call_ceiling"], 60672);
    let mut switch = command(&paused, "switch");
    switch["autonomy"] = json!("collaborative");
    let switched = f.send(switch).await?;
    let q = f.send(continuation(&switched)).await?;
    let combined = f.send(resume(&q)).await?;
    assert_eq!(combined["gate"], "proposal");
    let done = f.send(approve(&combined)).await?;
    assert_eq!(done["reason"], "rehearsal_complete");
    assert_eq!(f.calls.load(Ordering::SeqCst), 6);
    Ok(())
}

#[tokio::test]
async fn app_run_crash_boundaries_and_legacy_migration() -> Result<()> {
    for sent in [false, true] {
        let mut f = Fixture::new().await?;
        f.app.session.lock().await.ledger.limit(900000)?;
        assert!(!fs::read_to_string(f.dir.join("balance.json"))?.contains("app_runs"));
        f.restart().await?;
        let (_, job) = f.claim(sent).await?;
        let bytes = fs::read_to_string(f.dir.join("balance.json"))?;
        assert!(!bytes.contains("fictional garden") && !bytes.contains("intake agent"));
        f.restart().await?;
        let v = f.status().await;
        assert_eq!(v["run"], job.run);
        assert_eq!(v["calls"], usize::from(sent));
        assert_eq!(v["state"], if sent { "failed" } else { "paused" });
        assert_eq!(
            f.app.session.lock().await.ledger.data.held,
            if sent { 60672 } else { 0 }
        );
        assert!(f.send(continuation(&v)).await.is_err());
        f.send(json!({"op":"reconnect"})).await?;
        if sent {
            assert!(f.send(continuation(&v)).await.is_err());
            assert!(f.preview("full").await.is_err());
            assert_eq!(f.calls.load(Ordering::SeqCst), 0);
        } else {
            let q = f.send(continuation(&v)).await?;
            f.send(resume(&q)).await?;
            f.release.notify_one();
            f.wait_for("awaiting_approval").await;
            assert_eq!(f.calls.load(Ordering::SeqCst), 6);
        }
    }
    Ok(())
}

#[tokio::test]
async fn app_run_stale_worker_and_duplicate_receipt() -> Result<()> {
    let f = Fixture::new().await?;
    let (grant, old) = f.claim(true).await?;
    let mut s = f.app.session.lock().await;
    s.settle_app(&old, Some(reply()))?;
    let new = s.reserve_app(&grant)?;
    s.mark_sent(&grant, &new)?;
    assert!(s.mark_sent(&grant, &new).is_err());
    assert!(s.settle_app(&old, Some(reply())).is_err());
    assert_eq!(s.ledger.data.hold_id, new.hold);
    s.settle_app(&new, Some(reply()))?;
    assert!(s.reserve_app(&grant).is_err());
    assert_eq!(s.ledger.data.spent, 3300);
    assert_eq!(s.ledger.data.held, 60672);
    let c = s.apps.current.as_ref().unwrap();
    assert_eq!(c.artifacts.len(), 1);
    assert_eq!(c.reason, "unconfirmed_dispatch");
    Ok(())
}

#[tokio::test]
async fn app_run_new_billing_conflict_blocks_next_send() -> Result<()> {
    let f = Fixture::new().await?;
    let (grant, job) = f.claim(true).await?;
    let mut s = f.app.session.lock().await;
    s.settle_app(&job, Some(reply()))?;
    let time = s.status()["balance"]["history"][0]["time"].clone();
    fs::write(
        f.dir.join("billing-report.json"),
        json!([{"request_id":"req_same","time":time,"model":CLAUDE,"input":100,"output":201}])
            .to_string(),
    )?;
    assert!(s.reserve_app(&grant).is_err());
    assert_eq!(s.apps.current.as_ref().unwrap().reason, "billing_conflict");
    assert!(s.ledger.billing_blocked());
    assert_eq!(s.ledger.data.held, 0);
    Ok(())
}

#[tokio::test]
async fn app_run_disconnect_retention_and_deletion() -> Result<()> {
    let mut f = Fixture::new().await?;
    let q = f.preview("full").await?;
    f.send(start(&q)).await?;
    f.pending(true).await?;
    let _ = dispatch(f.app.clone(), Command::Disconnect).await.unwrap();
    assert!(f.send(json!({"op":"reconnect"})).await.is_err());
    f.release.notify_one();
    let v = f.pending(false).await?;
    assert_eq!(v["reason"], "late_result");
    f.send(json!({"op":"reconnect"})).await?;
    let q2 = f.preview("full").await?;
    assert_ne!(q2["run"], q["run"]);
    f.send(start(&q2)).await?;
    let current = f.wait_for("awaiting_approval").await;
    assert_ne!(current["project"], v["project"]);
    f.send(command(&v, "delete")).await?;
    f.restart().await?;
    let restored = f.status().await;
    assert_eq!(restored["run"], q2["run"]);
    assert_eq!(restored["history"].as_array().unwrap().len(), 1);
    f.app.session.lock().await.apps.offset = 7 * 86400;
    assert_eq!(f.status().await["state"], "idle");
    let s = f.app.session.lock().await;
    assert!(s.ledger.data.app_runs.is_empty());
    assert_eq!(s.ledger.data.spent, 23100);
    Ok(())
}

#[tokio::test]
async fn app_run_restart_rejects_clock_rollback() -> Result<()> {
    let mut f = Fixture::new().await?;
    f.app.session.lock().await.apps.offset = 500;
    let (_, job) = f.claim(false).await?;
    f.restart().await?;
    let v = f.status().await;
    assert_eq!(v["run"], job.run);
    assert_eq!(v["reason"], "deadline");
    assert_eq!(f.app.session.lock().await.ledger.data.held, 0);
    Ok(())
}

#[tokio::test]
async fn app_run_maximum_and_checkpoint_settle_together() -> Result<()> {
    let mut f = Fixture::new().await?;
    let (_, job) = f.claim(true).await?;
    f.restart().await?;
    let count = || Command::CountMaximum {
        hold_id: job.hold.clone(),
    };
    let _ = dispatch(f.app.clone(), count()).await.unwrap();
    assert!(dispatch(f.app.clone(), count()).await.is_err());
    f.restart().await?;
    let v = f.status().await;
    assert_eq!(v["spent"], 60672);
    assert_eq!(v["history"][0]["spent"], 60672);
    let s = f.app.session.lock().await;
    assert_eq!(s.ledger.data.spent, 60672);
    assert_eq!(s.ledger.data.held, 0);
    assert_eq!(f.calls.load(Ordering::SeqCst), 0);
    Ok(())
}

#[tokio::test]
async fn app_run_stop_before_dispatch_refunds_only_unsent_intent() -> Result<()> {
    let f = Fixture::new().await?;
    let (grant, job) = f.claim(false).await?;
    let v = f.status().await;
    f.send(command(&v, "stop")).await?;
    let mut s = f.app.session.lock().await;
    assert!(s.mark_sent(&grant, &job).is_err());
    s.settle_app(&job, None)?;
    assert_eq!(s.ledger.data.held, 0);
    assert_eq!(s.ledger.data.spent, 0);
    assert_eq!(f.calls.load(Ordering::SeqCst), 0);
    Ok(())
}

#[tokio::test]
async fn app_run_pause_completes_active_call_and_preserves_cursor() -> Result<()> {
    let mut f = Fixture::new().await?;
    let q = f.preview("full").await?;
    f.send(start(&q)).await?;
    let pending = f.pending(true).await?;
    f.send(command(&pending, "pause")).await?;
    f.release.notify_one();
    let v = f.pending(false).await?;
    assert_eq!(v["state"], "paused");
    assert_eq!(v["spent"], 3300);
    assert_eq!(v["calls"], 1);
    assert_eq!(f.calls.load(Ordering::SeqCst), 1);
    f.restart().await?;
    let after = f.status().await;
    assert!(after["cursor"].as_u64() > v["cursor"].as_u64());
    f.send(json!({"op":"reconnect"})).await?;
    let quote = f.send(continuation(&after)).await?;
    assert_eq!(quote["calls"], 9);
    assert!(
        quote["body"]["system"]
            .as_str()
            .unwrap()
            .contains("market agent")
    );
    Ok(())
}

#[tokio::test]
async fn app_run_autonomous_rehearsal_is_terminal() -> Result<()> {
    let f = Fixture::new().await?;
    let q=f.send(json!({"op":"preview","note":"Fictional diary","scope":"full","repairs":1,"limit":1000000,"autonomy":"fully_autonomous"})).await?;
    assert_eq!(q["maximum"], 788736);
    assert_eq!(q["calls"], 13);
    f.send(start(&q)).await?;
    f.release.notify_one();
    let v = f.wait_for("blocked").await;
    assert_eq!(v["reason"], "rehearsal_complete");
    assert!(v["role"].is_null());
    assert_eq!(v["next_action"], "inspect");
    assert_eq!(f.calls.load(Ordering::SeqCst), 6);
    Ok(())
}

#[tokio::test]
async fn app_run_retention_limit_and_corrupt_checkpoint() -> Result<()> {
    let f = Fixture::new().await?;
    let mut s = f.app.session.lock().await;
    s.ledger.history.days = 1;
    for i in 0..=KEEP {
        let mut c = Checkpoint::fresh("Fictional diary".into(), 1_000_000, Autonomy::Collaborative);
        c.started = s.apps.now();
        c.deadline = c.started + 600;
        c.expires = c.started + 7 * 86400;
        c.phase(Phase::Stopped, "creator");
        s.save_app(c)?;
        s.apps.offset = i as u64 + 1;
    }
    assert_eq!(s.ledger.data.app_runs.len(), KEEP);
    let head = s.ledger.data.app_head.clone().unwrap();
    let sealed = s.ledger.data.app_runs.get_mut(&head).unwrap();
    sealed[0] ^= 1;
    assert!(read(&s.ledger, &head).is_err());
    s.ledger.data.app_runs.get_mut(&head).unwrap()[0] ^= 1;
    s.apps.offset += 86400;
    s.expire_app()?;
    assert!(s.ledger.data.app_runs.is_empty());
    assert!(s.apps.current.is_none());
    Ok(())
}

#[tokio::test]
async fn app_run_rejects_disabled_profile_and_real_keys() -> Result<()> {
    let f = Fixture::new().await?;
    let connect = Command::Connect {
        model: CLAUDE.into(),
        key: "sk-ant-fake-key-for-sandbox".into(),
        limit: 1_000_000,
    };
    assert!(dispatch(f.app.clone(), connect).await.is_err());
    f.app.session.lock().await.apps = Engine::default();
    assert!(f.preview("full").await.is_err());
    assert_eq!(f.calls.load(Ordering::SeqCst), 0);
    Ok(())
}

#[tokio::test]
async fn app_run_discovery_handoffs() -> Result<()> {
    let f = Fixture::new().await?;
    let q = f.preview("full").await?;
    f.send(start(&q)).await?;
    f.release.notify_one();
    let v = f.wait_for("awaiting_approval").await;
    assert_eq!(v["brief"]["examples"][0]["id"], "AC1");
    assert_eq!(v["sketch"]["action"], "Add visit");
    let calls = f.requests.lock().await;
    for (index, body) in calls.iter().enumerate() {
        let input: Value = serde_json::from_str(body["messages"][0]["content"].as_str().unwrap())?;
        assert_eq!(input["role"], ROLES[index]);
        assert_eq!(input["idea"], "Keep a fictional garden diary");
        if index > 0 {
            assert!(input["prior"][ROLES[index - 1]].is_object());
        }
    }
    Ok(())
}

fn question() -> Value {
    json!({"topic":"frequency","question":"How often can you visit?",
    "recommendation":"Multiple visits","consequence":"Keep every visit.",
    "alternative":"Once a day","tradeoff":"Replace the daily visit."})
}
async fn scenario(mode: &str, note: &str, changes: Value) -> Result<Fixture> {
    let f = Fixture::new().await?;
    *f.overrides.lock().await = changes;
    let q = f
        .send(
            json!({"op":"preview","scope":"proposal","limit":1000000,"autonomy":mode,"note":note}),
        )
        .await?;
    assert_eq!(q["calls"], 6);
    f.send(start(&q)).await?;
    f.release.notify_one();
    Ok(f)
}

#[tokio::test]
async fn app_run_discovery_different_replies_and_explicit_rules() -> Result<()> {
    let mut product = fixture_artifact("product");
    product["questions"] = json!([question(), question()]);
    let note = "Track every visit. Multiple visits per day.";
    let f = scenario("collaborative", note, json!({"product":product})).await?;
    let v = f.wait_for("awaiting_input").await;
    assert_eq!(v["brief"]["questions"].as_array().unwrap().len(), 1);
    assert_eq!(v["calls"], 5);
    let mut intake = fixture_artifact("intake");
    intake["facts"] = json!([{"topic":"frequency","quote":"Multiple visits per day."}]);
    product["scope"] = json!("Allow multiple visits per day.");
    let g = scenario(
        "collaborative",
        note,
        json!({"product":product,"intake":intake}),
    )
    .await?;
    let v = g.wait_for("awaiting_approval").await;
    assert_eq!(v["brief"]["scope"], product["scope"]);
    assert_eq!(v["brief"]["questions"], json!([]));
    let request = g.requests.lock().await[5].clone();
    let input: Value = serde_json::from_str(request["messages"][0]["content"].as_str().unwrap())?;
    assert_eq!(input["prior"]["intake"]["facts"], intake["facts"]);
    assert_eq!(input["prior"]["product"], v["brief"]);
    Ok(())
}

#[tokio::test]
async fn app_run_discovery_refinement_is_quoted_and_fenced() -> Result<()> {
    let mut product = fixture_artifact("product");
    product["questions"] = json!([question()]);
    let f = scenario(
        "collaborative",
        "Track garden visits",
        json!({"product":product}),
    )
    .await?;
    let v = f.wait_for("awaiting_input").await;
    let mut choose = approve(&v);
    assert!(f.send(choose.clone()).await.is_err());
    choose["choice"] = json!({"answer":json!(["Once a day"]).to_string()});
    f.send(choose.clone()).await?;
    assert!(f.send(choose).await.is_err());
    let ready = f.wait_for("awaiting_approval").await;
    assert_eq!(ready["answer"]["frequency"], "Once a day");
    let old = approve(&ready);
    let mut change = command(&ready, "revise");
    change["decision"] = ready["decision"].clone();
    change["answers"] = json!(["Keep the last two"]);
    let paused = f.send(change).await?;
    assert!(paused["sketch"].is_null());
    assert!(f.send(old.clone()).await.is_err());
    assert_eq!(f.calls.load(Ordering::SeqCst), 6);
    let mut cont = continuation(&paused);
    cont["scope"] = json!("proposal");
    let q = f.send(cont).await?;
    assert_eq!(q["maximum"], 60672);
    let input: Value = serde_json::from_str(q["body"]["messages"][0]["content"].as_str().unwrap())?;
    assert!(input["decisions"].to_string().contains("Keep the last two"));
    f.send(resume(&q)).await?;
    let revised = f.wait_for("awaiting_approval").await;
    assert_ne!(revised["decision"], ready["decision"]);
    assert_eq!(revised["spent"], 23100);
    assert!(f.send(old).await.is_err());
    let mut reject = approve(&revised);
    reject["choice"] = json!("reject");
    assert_eq!(f.send(reject).await?["state"], "stopped");
    assert_eq!(f.calls.load(Ordering::SeqCst), 7);
    Ok(())
}

#[tokio::test]
async fn app_run_discovery_unsupported_essential_requires_consent() -> Result<()> {
    let note = "An Android app for voice only notes";
    let feasibility = json!({"fit":"unsupported","constraint":"No native audio","alternative":"A typed local diary","loss":"No voice capture or Android client"});
    for mode in ["fully_autonomous", "supervised", "collaborative"] {
        let f = scenario(mode, note, json!({"feasibility":feasibility})).await?;
        let v = f.wait_for("blocked").await;
        assert_eq!(v["calls"], 5);
        assert_eq!(v["note"], note);
        assert_eq!(v["reason"], "unsupported");
        assert!(v["sketch"].is_null());
        assert!(f.send(approve(&v)).await.is_err());
        let paused = f.send(command(&v, "narrow")).await?;
        assert_eq!(paused["note"], note);
        assert!(
            paused["feedback"][0]
                .as_str()
                .unwrap()
                .contains("No voice capture")
        );
        assert_eq!(f.calls.load(Ordering::SeqCst), 5);
        let mut cont = continuation(&paused);
        cont["scope"] = json!("proposal");
        let q = f.send(cont).await?;
        assert_eq!(q["calls"], 6);
        assert_eq!(f.calls.load(Ordering::SeqCst), 5);
    }
    Ok(())
}
#[tokio::test]
async fn app_run_discovery_automatic_and_conflicting() -> Result<()> {
    let mut product = fixture_artifact("product");
    product["questions"] = json!([question()]);
    let f = scenario("fully_autonomous", "Garden", json!({"product":product})).await?;
    let v = f.wait_for("blocked").await;
    assert_eq!(v["answer"]["frequency"], "Multiple visits");
    assert_eq!(v["decisions"][0]["by"], "policy");
    assert_eq!(v["decisions"][0]["reason"], "Keep every visit.");
    assert_eq!(v["calls"], 6);
    product["fit"] = json!("conflict");
    product["fallback"] =
        json!([{"constraint":"Competing rules","alternative":"Visits only","loss":"No calendar"}]);
    let f = scenario("fully_autonomous", "Garden", json!({"product":product})).await?;
    let v = f.wait_for("blocked").await;
    assert_eq!(v["reason"], "conflict");
    assert_eq!(v["calls"], 5);
    assert!(v["answer"].is_null());
    Ok(())
}
#[tokio::test]
async fn app_run_discovery_invalid_claim_and_wrong_acceptance_are_metered() -> Result<()> {
    let mut product = fixture_artifact("product");
    product["approved"] = json!(true);
    let f = scenario("collaborative", "Garden", json!({"product":product})).await?;
    let v = f.wait_for("failed").await;
    assert_eq!(v["spent"], 16500);
    assert!(v["brief"].is_null());
    let mut sketch = fixture_artifact("design");
    sketch["acceptance"] = json!(["AC9"]);
    let f = scenario("supervised", "Garden", json!({"design":sketch})).await?;
    let v = f.wait_for("awaiting_approval").await;
    assert_eq!(v["gate"], "requirements");
    f.send(approve(&v)).await?;
    let v = f.wait_for("failed").await;
    assert_eq!(v["spent"], 19800);
    assert!(v["sketch"].is_null());
    Ok(())
}

#[tokio::test]
async fn app_run_discovery_reopen_existing_sketch_is_free() -> Result<()> {
    let mut f = scenario("collaborative", "Track visits", json!({})).await?;
    let before = f.wait_for("awaiting_approval").await;
    f.restart().await?;
    let after = f.status().await;
    f.send(json!({"op":"reconnect"})).await?;
    let q=f.send(json!({"op":"requote","run":after["run"],"revision":after["revision"],"scope":"proposal"})).await?;
    assert_eq!(q["calls"], 0);
    assert_eq!(q["maximum"], 0);
    let v = f.send(resume(&q)).await?;
    assert_ne!(v["decision"], before["decision"]);
    assert!(f.send(approve(&before)).await.is_err());
    assert_eq!(v["sketch"], before["sketch"]);
    assert_eq!(f.send(approve(&v)).await?["reason"], "rehearsal_complete");
    assert_eq!(f.calls.load(Ordering::SeqCst), 6);
    Ok(())
}
#[tokio::test]
async fn app_run_discovery_scope_revision_retains_answer_once() -> Result<()> {
    let mut product = fixture_artifact("product");
    product["questions"] = json!([question()]);
    let f = scenario("collaborative", "Keep notes", json!({"product":product})).await?;
    let questions = f.wait_for("awaiting_input").await;
    let mut choice = approve(&questions);
    choice["choice"] = json!({"answer":json!(["Two visits daily"]).to_string()});
    f.send(choice).await?;
    let first = f.wait_for("awaiting_approval").await;
    let mut edit = command(&first, "revise");
    edit["decision"] = first["decision"].clone();
    edit["feedback"] = json!("Add a date");
    let paused = f.send(edit).await?;
    let mut cont = continuation(&paused);
    cont["scope"] = json!("proposal");
    let q = f.send(cont).await?;
    assert_eq!(q["maximum"], 121344);
    assert!(q["body"].to_string().contains("Two visits daily"));
    f.send(resume(&q)).await?;
    let updated = f.wait_for("awaiting_approval").await;
    assert_eq!(updated["calls"], 8);
    assert!(updated["brief"]["questions"].as_array().unwrap().is_empty());
    assert!(
        f.requests.lock().await[7]
            .to_string()
            .contains("Two visits daily")
    );
    Ok(())
}
#[tokio::test]
async fn app_run_discovery_direct_preview_only() -> Result<()> {
    let f = Fixture::new().await?;
    {
        let mut s = f.app.session.lock().await;
        s.connection = None;
        s.apps = Engine::default();
        s.restore_apps(true)?;
    }
    assert!(f.preview("proposal").await.is_err());
    let _ = dispatch(
        f.app.clone(),
        Command::Connect {
            model: CLAUDE.into(),
            key: "sk-ant-fake-key-for-sandbox".into(),
            limit: 1_000_000,
        },
    )
    .await
    .unwrap();
    assert!(f.preview("full").await.is_err());
    let q = f.preview("proposal").await?;
    assert_eq!(q["endpoint"], Adapter::Anthropic.direct_endpoint());
    assert_eq!(q["real_cost"], 364032);
    let build = f.preview("build").await?;
    assert_eq!(build["dispatch_calls"], 8);
    assert_eq!(build["dispatch_maximum"], 485376);
    assert_eq!(build["maximum"], 606720);
    assert!(!build.to_string().contains("fake-key"));
    assert!(!q.to_string().contains("fake-key"));
    assert!(f.send(json!({"op":"reconnect"})).await.is_err());
    assert_eq!(f.calls.load(Ordering::SeqCst), 0);
    Ok(())
}

#[tokio::test]
async fn app_run_discovery_legacy_summaries_are_inspect_only() -> Result<()> {
    let mut f = Fixture::new().await?;
    {
        let mut s = f.app.session.lock().await;
        let mut c = Checkpoint::fresh("Legacy diary".into(), 1_000_000, Autonomy::Collaborative);
        c.started = s.apps.now();
        c.deadline = c.started + 600;
        c.expires = c.started + 86400;
        c.prompt_version = "old".into();
        c.artifacts = vec![Artifact::Legacy("Prior summary".into()); 6];
        s.save_app(c)?;
    }
    f.restart().await?;
    let v = f.status().await;
    assert_eq!(v["reason"], "legacy_history");
    assert!(v["prior"]["intake"].is_null() && v["sketch"].is_null() && v["brief"].is_null());
    assert_eq!(v["note"], "Legacy diary");
    assert!(f.send(continuation(&v)).await.is_err());
    Ok(())
}

#[tokio::test]
async fn app_run_discovery_retention_in_standard_launcher() -> Result<()> {
    let f = scenario("collaborative", "Track visits", json!({})).await?;
    f.wait_for("awaiting_approval").await;
    let mut s = f.app.session.lock().await;
    s.apps = Engine::default();
    s.restore_apps(false)?;
    assert!(!s.apps.enabled());
    s.apps.offset += 7 * 86400;
    s.expire_app()?;
    assert!(s.ledger.data.app_runs.is_empty());
    assert_eq!(s.ledger.data.spent, 19800);
    Ok(())
}

#[tokio::test]
async fn app_run_discovery_sketch_only_edits() -> Result<()> {
    for level in ["supervised", "fully_autonomous"] {
        let f = scenario(level, "Garden", json!({})).await?;
        let v = if level == "supervised" {
            let requirements = f.wait_for("awaiting_approval").await;
            f.send(approve(&requirements)).await?;
            f.wait_for("awaiting_approval").await
        } else {
            f.wait_for("blocked").await
        };
        let mut edit = command(&v, "revise");
        edit["decision"] = v["edit_subject"].clone();
        edit["feedback"] = json!("Use a list");
        edit["design_only"] = json!(true);
        let paused = f.send(edit).await?;
        assert!(paused["sketch"].is_null());
        assert_eq!(paused["brief"], v["brief"]);
        let mut cont = continuation(&paused);
        cont["scope"] = json!("proposal");
        let q = f.send(cont).await?;
        assert_eq!(q["calls"], 1);
        f.send(resume(&q)).await?;
        let revised = f
            .wait_for(if level == "supervised" {
                "awaiting_approval"
            } else {
                "blocked"
            })
            .await;
        assert_eq!(revised["calls"], 7);
        assert_eq!(
            revised["decisions"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|d| d["gate"] == "requirements")
                .count(),
            1
        );
    }
    Ok(())
}
#[tokio::test]
async fn app_run_discovery_later_constraint_cannot_be_overruled() -> Result<()> {
    for role in ["product", "design"] {
        let mut reply = fixture_artifact(role);
        let alternative =
            json!({"constraint":"Audio unavailable","alternative":"Typed diary","loss":"No voice"});
        reply["fit"] = json!("unsupported");
        reply["fallback"] = json!([alternative]);
        let f = scenario("fully_autonomous", "Journal", json!({(role):reply})).await?;
        let v = f.wait_for("blocked").await;
        assert_eq!(v["alternative"], alternative);
        assert!(v["sketch"].is_null());
        let paused = f.send(command(&v, "narrow")).await?;
        assert_eq!(paused["state"], "paused");
        assert_eq!(
            f.calls.load(Ordering::SeqCst),
            if role == "design" { 6 } else { 5 }
        );
    }
    Ok(())
}

#[tokio::test]
async fn app_run_build() -> Result<()> {
    let f = Fixture::new().await?;
    let q = f.preview("build").await?;
    assert_eq!(q["calls"], 10);
    f.release.notify_one();
    f.send(start(&q)).await?;
    let proposal = f.wait_for("awaiting_approval").await;
    assert_eq!(proposal["gate"], "proposal");
    assert_eq!(f.calls.load(Ordering::SeqCst), 6);
    f.send(approve(&proposal)).await?;
    let v = f.wait_for("blocked").await;
    assert_eq!(v["reason"], "candidate_generated");
    assert_eq!(v["calls"], 8);
    let s = f.app.session.lock().await;
    let c = s.apps.current.as_ref().unwrap();
    let Next::Work(t) = c.policy.next() else {
        anyhow::bail!("expected local checks")
    };
    assert_eq!(t.work, Work::LocalChecks);
    let digest = t
        .candidate
        .unwrap()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    assert_eq!(v["engineering"]["source_digest"], digest);
    assert_eq!(v["engineering"]["folder"], hash(c.spec()?.to_string()));
    Ok(())
}

fn exercise(root: &std::path::Path, example: &str, restart: bool) -> Result<()> {
    use std::io::{BufRead, BufReader};
    let mut worker = personal::worker()
        .arg("run")
        .arg(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()?;
    let result = (|| -> Result<()> {
        for line in BufReader::new(worker.stdout.take().unwrap()).lines() {
            let url = line?;
            if url.starts_with("http://127.0.0.1:") {
                let mut scripts = vec!["apps/console/personal-test.mjs"];
                if !restart {
                    scripts.push("apps/console/collection-test.mjs");
                }
                for script in scripts {
                    let mut chrome = Process::new("node")
                        .current_dir(checks::ROOT)
                        .arg(script)
                        .stdin(Stdio::piped())
                        .spawn()?;
                    chrome.stdin.take().unwrap().write_all(
                        json!({"url":url,"example":example,"restart":restart})
                            .to_string()
                            .as_bytes(),
                    )?;
                    ensure!(chrome.wait()?.success(), "browser checks failed");
                }
                return Ok(());
            }
        }
        anyhow::bail!("worker stopped before ready")
    })();
    worker.stdin.take();
    worker.wait()?;
    result
}

fn collections() -> [(&'static str, &'static str, &'static str, Value); 2] {
    [
        (
            "books",
            "Reading log",
            "Add book",
            json!([{"label":"Book title","kind":"text","sample":"The Violet Garden"},{"label":"Status","kind":"text","sample":"Reading"},{"label":"Started","kind":"date","sample":"2026-01-20"}]),
        ),
        (
            "stock",
            "Supply room",
            "Add item",
            json!([{"label":"Item","kind":"text","sample":"Linen"},{"label":"Category","kind":"text","sample":"Cloth"},{"label":"Stock","kind":"number","sample":"13"}]),
        ),
    ]
}

fn collection_reply(example: &str, title: &str, action: &str, fields: Value) -> Value {
    let mut sketch = fixture_artifact("design");
    let mut brief = fixture_artifact("product");
    brief["title"] = json!(title);
    brief["scope"] = json!(if example == "stock" {
        "Filter stock by category and see stock totals"
    } else {
        "Track reading status and date started"
    });
    brief["examples"] = json!([{"id":"AC1","action":action,"expected":brief["scope"]}]);
    sketch["title"] = json!(title);
    sketch["action"] = json!(action);
    sketch["fields"] = fields;
    sketch["populated"] = json!(title);
    sketch["layout"] = json!(if example == "stock" { "grid" } else { "list" });
    json!({"product":brief,"design":sketch})
}

#[tokio::test]
async fn app_run_build_collections() -> Result<()> {
    for (example, title, action, fields) in collections() {
        let f = Fixture::new().await?;
        *f.overrides.lock().await = collection_reply(example, title, action, fields);
        let verify = example == "stock" && env::var("PERSONAL_DOCKER_TEST").as_deref() == Ok("1");
        let scope = if verify { "verify" } else { "build" };
        let q=f.send(json!({"op":"preview","scope":scope,"limit":1000000,"autonomy":"fully_autonomous","note":title})).await?;
        f.send(start(&q)).await?;
        f.release.notify_one();
        if verify {
            let mut done = false;
            for _ in 0..600 {
                let v = f.app.session.lock().await.apps.status();
                if v["state"] == "ready" {
                    assert_eq!(v["calls"], 10);
                    assert_eq!(v["calls_left"], 0);
                    assert_eq!(v["turns"].as_array().unwrap().len(), 10);
                    assert_eq!(v["checks"]["measurements"].as_array().unwrap().len(), 2);
                    done = true;
                    break;
                }
                ensure!(v["state"] == "running", "unexpected state {}", v["reason"]);
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            ensure!(done, "stock verification timeout");
        } else {
            let v = f.wait_for("blocked").await;
            assert_eq!(v["reason"], "candidate_generated");
        }
        let spec = f
            .app
            .session
            .lock()
            .await
            .apps
            .current
            .as_ref()
            .unwrap()
            .spec()?;
        let root = f.dir.join("candidates/apps").join(hash(spec.to_string()));
        let sql = fs::read_to_string(root.join("source/server/migrations/001.sql"))?;
        assert!(sql.contains(if example == "stock" {
            "f3_number"
        } else {
            "f3_date"
        }));
        assert!(!f.dir.join("apps").join(hash(spec.to_string())).exists());
        if env::var("PERSONAL_DOCKER_TEST").as_deref() == Ok("1") {
            for restart in [false, true] {
                exercise(&root, example, restart)?;
            }
        }
    }
    Ok(())
}

#[tokio::test]
async fn app_run_build_order_and_recovery() -> Result<()> {
    let f = Fixture::new().await?;
    let q = f.preview("build").await?;
    f.send(start(&q)).await?;
    f.release.notify_one();
    let proposal = f.wait_for("awaiting_approval").await;
    let mut c = f.app.session.lock().await.apps.current.clone().unwrap();
    let (_, decision) = c.decision().unwrap();
    c.apply(Event::Respond(decision, Choice::Approve))?;
    c.next();
    c.fork()?;
    let mut data = Vec::new();
    for id in ["frontend", "backend"] {
        let req = c.engineering.as_ref().unwrap().body(id)?;
        let input: Value = serde_json::from_str(req["messages"][0]["content"].as_str().unwrap())?;
        assert_eq!(input["contract"]["run"], proposal["run"]);
        data.push(fixture_input(&input));
    }
    let mut invalid = data[0].clone();
    for (field, value) in [
        ("binding", "stale"),
        ("command", "external"),
        ("headline", "f99"),
        ("total", "f1"),
    ] {
        invalid[field] = json!(value);
        assert!(
            c.clone()
                .finish_branch("frontend", &invalid.to_string())
                .is_err()
        );
        invalid = data[0].clone();
    }
    let mut wrong = data[1].clone();
    wrong["rules"][0]["kind"] = json!("number");
    assert!(
        c.clone()
            .finish_branch("backend", &wrong.to_string())
            .is_err()
    );
    let mut reverse = c.clone();
    for (i, id) in ["frontend", "backend"].iter().enumerate() {
        c.finish_branch(id, &data[i].to_string())?;
        reverse.finish_branch(["backend", "frontend"][i], &data[1 - i].to_string())?;
        if i == 0 {
            assert!(c.spec().is_err() && reverse.spec().is_err());
        }
    }
    let spec = c.spec()?;
    assert_eq!(spec, reverse.spec()?);
    reverse.project = nonce();
    assert!(reverse.spec().is_err());
    assert!(personal::verify_inputs(&f.dir).is_err());
    assert!(
        !Process::new("python3")
            .args(["-I", "-B"])
            .arg(PathBuf::from(checks::ROOT).join("tools/personal_build.py"))
            .current_dir(&f.dir)
            .arg("check")
            .stderr(Stdio::null())
            .status()?
            .success()
    );
    assert!(
        personal::stage_with(
            f.dir.clone(),
            spec.clone(),
            None,
            Process::new("/usr/bin/false")
        )
        .is_err()
    );
    assert!(personal::stage(f.dir.clone(), spec.clone(), Some("stale".into())).is_err());
    assert_eq!(fs::read_dir(f.dir.join("candidates/apps"))?.count(), 0);
    let staged = personal::stage(f.dir.clone(), spec.clone(), None)?;
    staged.commit()?;
    let repeated = personal::stage(f.dir.clone(), spec.clone(), None)?;
    assert_eq!(staged.digest, repeated.digest);
    repeated.commit()?;
    let file = f
        .dir
        .join("candidates/apps")
        .join(&staged.id)
        .join("source/src/View.tsx");
    fs::write(&file, "old source")?;
    assert!(
        personal::stage(f.dir.clone(), spec, None)?
            .commit()
            .is_err()
    );
    assert_eq!(fs::read_to_string(file)?, "old source");
    Ok(())
}

#[tokio::test]
async fn app_run_build_malformed_backend_is_charged_without_promotion() -> Result<()> {
    let f = Fixture::new().await?;
    *f.overrides.lock().await = json!({"backend":{"sql":"not accepted"}});
    let q=f.send(json!({"op":"preview","scope":"build","autonomy":"fully_autonomous","note":"Garden journal","limit":1000000})).await?;
    f.send(start(&q)).await?;
    f.release.notify_one();
    let v = f.wait_for("failed").await;
    assert_eq!(v["reason"], "invalid_reply");
    assert_eq!(v["spent"], 8 * 3300);
    assert!(v["engineering"]["frontend"].is_object());
    assert!(v["engineering"]["source_digest"].is_null());
    assert!(!f.dir.join("candidates").exists());
    Ok(())
}

#[tokio::test]
async fn app_run_build_supervised_gate_and_restart() -> Result<()> {
    let mut f = Fixture::new().await?;
    let q=f.send(json!({"op":"preview","scope":"build","autonomy":"supervised","note":"Garden journal","limit":1000000})).await?;
    f.send(start(&q)).await?;
    f.release.notify_one();
    for expected in ["requirements", "sketch"] {
        let d = f.wait_for("awaiting_approval").await;
        assert_eq!(d["gate"], expected);
        f.send(approve(&d)).await?;
    }
    let arch = f.wait_for("awaiting_approval").await;
    assert_eq!(arch["gate"], "architecture");
    assert_eq!(arch["calls"], 6);
    f.restart().await?;
    let paused = f.wait_for("paused").await;
    f.send(json!({"op":"reconnect"})).await?;
    assert!(f.send(continuation(&paused)).await.is_err());
    let mut cont = continuation(&paused);
    cont["scope"] = json!("build");
    let q = f.send(cont).await?;
    assert_eq!(q["calls"], 4);
    assert_eq!(q["dispatch_calls"], 2);
    assert!(
        q["body"]["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains("frontend")
    );
    f.send(resume(&q)).await?;
    let now = f.wait_for("awaiting_approval").await;
    assert!(f.send(approve(&arch)).await.is_err());
    f.send(approve(&now)).await?;
    let result = f.wait_for("blocked").await;
    assert_eq!(
        result["engineering"]["contract"],
        arch["engineering"]["contract"]
    );
    assert_eq!(result["calls"], 8);
    assert_eq!(result["reason"], "candidate_generated");
    Ok(())
}

#[tokio::test]
async fn app_run_repair() -> Result<()> {
    let f = Fixture::new().await?;
    let q=f.send(json!({"op":"preview","note":"Keep a garden diary","scope":"verify","limit":1000000,"repairs":1,"autonomy":"fully_autonomous"})).await?;
    assert_eq!(q["dispatch_calls"], 13);
    if env::var("PERSONAL_DOCKER_TEST").as_deref() != Ok("1") {
        return Ok(());
    }
    *f.overrides.lock().await = json!({"repair":true});
    f.send(start(&q)).await?;
    f.release.notify_one();
    for _ in 0..1100 {
        let v = f.status().await;
        if v["state"] != "running" {
            assert_eq!(
                v["state"], "ready",
                "stopped with {} after {} calls",
                v["reason"], v["calls"]
            );
            assert_eq!(v["calls"], 13);
            let requests = f.requests.lock().await;
            let inputs = requests
                .iter()
                .map(|r| {
                    serde_json::from_str::<Value>(r["messages"][0]["content"].as_str().unwrap())
                        .unwrap()
                })
                .collect::<Vec<_>>();
            assert_eq!(inputs[8]["candidate"], inputs[9]["candidate"]);
            assert_eq!(inputs[11]["candidate"], inputs[12]["candidate"]);
            assert_ne!(inputs[8]["candidate"], inputs[11]["candidate"]);
            assert_eq!(inputs[10]["role"], "frontend");
            assert_eq!(inputs[10]["repair"]["expected"], "f1");
            assert_eq!(inputs[9]["frontend"]["filter"], "f2");
            assert_eq!(inputs[12]["frontend"]["filter"], "f1");
            assert_eq!(v["engineering"]["frontend"]["filter"], "f1");
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    ensure!(false, "verification timed out");
    Ok(())
}

#[tokio::test]
async fn app_run_repair_supervised_and_negative_paths() -> Result<()> {
    let f = Fixture::new().await?;
    let mut q = f
        .send(json!({"op":"preview","scope":"verify","limit":788735,"repairs":1,"note":"Garden"}))
        .await?;
    assert_eq!(q["shortfall"], 1);
    assert!(q["id"].is_null());
    q=f.send(json!({"op":"preview","scope":"build","limit":1000000,"autonomy":"supervised","note":"Garden"})).await?;
    f.send(start(&q)).await?;
    f.release.notify_one();
    for gate in ["requirements", "sketch", "architecture"] {
        let v = f.wait_for("awaiting_approval").await;
        assert_eq!(v["gate"], gate);
        f.send(approve(&v)).await?;
    }
    let original = f.wait_for("blocked").await;
    assert!(f.send(command(&original, "open")).await.is_err());
    let mut c = f.app.session.lock().await.apps.current.clone().unwrap();
    // Drive the policy with test observations. The integrated Docker test obtains
    // its observations through the real worker and browser.
    c.scope = Scope::Verify;
    c.repairs = 1;
    let claim = |c: &mut Checkpoint| -> Result<Ticket> {
        let Next::Work(t) = c.policy.next() else {
            anyhow::bail!("missing task")
        };
        c.apply(Event::Claim(t.clone(), policy::Authority::Personal))?;
        Ok(t)
    };
    let local = claim(&mut c)?;
    let mut bad = c.clone();
    bad.apply(Event::Complete(local.clone(), Outcome::Failed))?;
    assert!(matches!(bad.policy.next(), Next::Failed));
    assert!(bad.assessment_body().is_err());
    c.ticket = None;
    c.apply(Event::Complete(local, Outcome::Passed([7; 32])))?;
    let mut stub = json!(c.checks);
    stub["measurements"] = json!([{"width":1280,"contrast":550},{"width":375,"contrast":520}]);
    c.checks = serde_json::from_value(stub)?;
    let mut pass = c.clone();
    for (state, defect) in [(&mut c, true), (&mut pass, false)] {
        for role in ["automation", "review"] {
            claim(state)?;
            let body = state.assessment_body()?;
            let input: Value =
                serde_json::from_str(body["messages"][0]["content"].as_str().unwrap())?;
            let mut a = fixture_input(&input);
            for (key, value) in [
                ("candidate", json!("old")),
                ("examples", json!([])),
                ("screenshot", json!("unsupported")),
            ] {
                let mut altered = a.clone();
                altered[key] = value;
                let error = state
                    .clone()
                    .assess(role, &altered.to_string())
                    .unwrap_err();
                if key != "screenshot" {
                    assert_eq!(
                        error
                            .downcast_ref::<discovery::ReplyIssue>()
                            .map(|issue| issue.field.as_str()),
                        Some(key)
                    );
                }
            }
            if defect && role == "review" {
                a["location"] = json!("filter");
                a["expected"] = json!("f1");
            }
            state.assess(role, &a.to_string())?;
        }
    }
    let Next::Work(host) = pass.policy.next() else {
        unreachable!()
    };
    pass.verdict(host)?;
    let (_, release) = pass.decision().unwrap();
    assert_eq!(release.gate, policy::Gate::Release);
    // A restart at the release decision must not reserve a repair that can no longer run.
    assert_eq!(f.app.session.lock().await.coverage(&pass)?, (0, 0));
    pass.apply(Event::Respond(release.clone(), Choice::Reject))?;
    pass.next();
    assert_eq!(pass.phase, Phase::Stopped);
    let Next::Work(host) = c.policy.next() else {
        unreachable!()
    };
    let mut exhausted = c.clone();
    exhausted.repairs = 0;
    exhausted.verdict(host.clone())?;
    assert_eq!(exhausted.reason, "repair_unfunded");
    c.verdict(host.clone())?;
    let (_, repair) = c.decision().unwrap();
    assert_eq!(repair.gate, policy::Gate::Repair);
    assert!(
        c.clone()
            .apply(Event::Respond(release, Choice::Approve))
            .is_err()
    );
    let mut denied = c.clone();
    denied.apply(Event::Respond(repair.clone(), Choice::Reject))?;
    assert_eq!(denied.policy.next(), Next::Stopped);
    c.apply(Event::Respond(repair, Choice::Approve))?;
    c.fork()?;
    assert!(c.branch_ticket(Work::Backend).is_err());
    let body = request(&c)?.unwrap();
    let input: Value = serde_json::from_str(body["messages"][0]["content"].as_str().unwrap())?;
    let prior = input["repair"]["previous"].to_string();
    assert!(c.finish_branch("frontend", &prior).is_err());
    c.finish_branch("frontend", &fixture_input(&input).to_string())?;
    assert_ne!(
        c.spec()?["frontend"]["filter"],
        original["engineering"]["frontend"]["filter"]
    );
    assert!(c.source().is_err());
    assert_eq!(f.calls.load(Ordering::SeqCst), 8);
    Ok(())
}

#[tokio::test]
async fn app_run_recovery_private_rejection_and_restart() -> Result<()> {
    let mut f = Fixture::new().await?;
    let mut bad = fixture_artifact("feasibility");
    bad["fit"] = json!("private-canary");
    *f.overrides.lock().await = json!({"feasibility":bad});
    let q = f.preview("discovery").await?;
    f.send(start(&q)).await?;
    f.release.notify_one();
    let v = f.wait_for("failed").await;
    assert_eq!(v["turns"][3]["issue"]["field"], "fit");
    assert_eq!(v["recoverable"], true);
    assert!(!v.to_string().contains("private-canary"));
    assert!(!fs::read_to_string(f.dir.join("balance.json"))?.contains("private-canary"));
    f.restart().await?;
    f.send(json!({"op":"reconnect"})).await?;
    let v = f.status().await;
    let mut inspect = command(&v, "inspect_rejection");
    inspect["turn"] = json!(3);
    assert!(
        f.send(inspect).await?["reply"]
            .as_str()
            .unwrap()
            .contains("private-canary")
    );
    *f.overrides.lock().await = json!({});
    let q = f.send(command(&v, "recover")).await?;
    assert_eq!(q["calls"], 2);
    assert_eq!(q["maximum"], 121344);
    assert!(!q.to_string().contains("private-canary"));
    f.send(resume(&q)).await?;
    assert!(f.send(resume(&q)).await.is_err());
    let done = f.wait_for("paused").await;
    assert_eq!(done["calls"], 6);
    assert_eq!(done["spent"], 19800);
    assert_eq!(done["turns"][4]["role"], "feasibility");
    assert_eq!(done["turns"][5]["role"], "product");
    Ok(())
}

#[tokio::test]
async fn app_run_recovery_one_optional_correction() -> Result<()> {
    let f = Fixture::new().await?;
    let offer = json!({"op":"preview","note":"Garden","scope":"discovery","limit":1000000,"correction":true});
    f.app.session.lock().await.ledger.limit(364031)?;
    assert_eq!(f.send(offer.clone()).await?["shortfall"], 1);
    f.app.session.lock().await.ledger.limit(1000000)?;
    let q = f.send(offer).await?;
    assert_eq!(q["maximum"], 364032);
    *f.overrides.lock().await = json!({"market":{"tradeoff":"private-canary"}});
    f.send(start(&q)).await?;
    f.release.notify_one();
    let v = f.wait_for("failed").await;
    assert_eq!(v["calls"], 3);
    assert_eq!(v["spent"], 9900);
    let requests = f.requests.lock().await;
    assert_eq!(requests[1]["messages"], requests[2]["messages"]);
    assert!(
        requests[2]["system"]
            .as_str()
            .unwrap()
            .contains("hypothesis")
    );
    assert!(!requests[2].to_string().contains("private-canary"));
    Ok(())
}

#[tokio::test]
async fn app_run_recovery_inactive_fallback_is_optional_text() -> Result<()> {
    let mut prior = Vec::new();
    for id in &ROLES[..3] {
        prior.push(discovery::decode(
            "Garden",
            &prior,
            &fixture_artifact(id).to_string(),
        )?);
    }
    let mut a = fixture_artifact("feasibility");
    a["loss"] = json!("");
    a["alternative"] = json!("");
    discovery::decode("Garden", &prior, &a.to_string())?;
    a["fit"] = json!("unsupported");
    assert!(discovery::decode("Garden", &prior, &a.to_string()).is_err());
    Ok(())
}

#[tokio::test]
async fn app_run_recovery_handoffs() -> Result<()> {
    for (i, id) in ROLES.iter().enumerate() {
        if i >= 8 && env::var("PERSONAL_DOCKER_TEST").as_deref() != Ok("1") {
            continue;
        }
        let f = Fixture::new().await?;
        *f.overrides.lock().await = json!({"invalid_once":id});
        let scope = if i < 5 {
            "discovery"
        } else if i < 8 {
            "build"
        } else {
            "verify"
        };
        let q=f.send(json!({"op":"preview","note":"Garden","scope":scope,"correction":true,"autonomy":"fully_autonomous","limit":1000000})).await?;
        f.send(start(&q)).await?;
        f.release.notify_one();
        let v = tokio::time::timeout(Duration::from_secs(300), async {
            loop {
                let v = f.status().await;
                if v["state"] != "running" {
                    break v;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await?;
        assert_eq!(
            v["state"],
            if i < 5 {
                "paused"
            } else if i < 8 {
                "blocked"
            } else {
                "ready"
            },
            "{id} {}",
            v["reason"]
        );
        assert_eq!(v["turns"][i]["valid"], false);
        assert_eq!(v["turns"][i + 1]["valid"], true);
        assert_eq!(v["turns"][i + 1]["role"], *id);
        assert_eq!(
            v["calls"],
            if i < 5 {
                6
            } else if i < 8 {
                9
            } else {
                11
            }
        );
        if i == 7 {
            assert_eq!(v["turns"][i]["issue"]["field"], "rules[0].kind");
        }
        if i >= 8 {
            assert_eq!(v["turns"][i]["issue"]["field"], "examples");
        }
        let requests = f.requests.lock().await;
        assert_eq!(requests[i]["messages"], requests[i + 1]["messages"]);
        if i >= 7 {
            assert_eq!(
                requests[i + 1]["output_config"]["format"]["schema"]["required"],
                json!(["value"])
            );
        } else {
            assert_eq!(
                requests[i]["output_config"],
                requests[i + 1]["output_config"]
            );
        }
    }
    Ok(())
}

#[tokio::test]
async fn app_run_recovery_legacy_settled_failure() -> Result<()> {
    let mut f = Fixture::new().await?;
    *f.overrides.lock().await = json!({"feasibility":{}});
    let q = f.preview("discovery").await?;
    f.send(start(&q)).await?;
    f.release.notify_one();
    f.wait_for("failed").await;
    {
        let mut s = f.app.session.lock().await;
        let mut c = s.apps.current.clone().unwrap();
        c.receipts.last_mut().unwrap().rejection = None;
        s.save_app(c)?;
    }
    f.restart().await?;
    f.send(json!({"op":"reconnect"})).await?;
    f.app.session.lock().await.apps.offset = 900;
    let v = f.status().await;
    assert_eq!(v["recoverable"], true);
    assert_eq!(v["turns"][3]["inspectable"], false);
    let q = f.send(command(&v, "recover")).await?;
    assert_eq!(q["seconds"], 600);
    assert_eq!(q["calls"], 2);
    assert_eq!(q["recover"], true);
    let mut recover = command(&v, "recover");
    recover["correction"] = json!(true);
    let fresh = f.send(recover).await?;
    assert_eq!(fresh["maximum"], 182016);
    assert!(f.send(resume(&q)).await.is_err());
    assert_eq!(f.calls.load(Ordering::SeqCst), 4);
    let fresh = f.send(command(&v, "recover")).await?;
    *f.overrides.lock().await = json!({});
    f.send(resume(&fresh)).await?;
    let done = f.wait_for("paused").await;
    assert_eq!(done["run"], v["run"]);
    assert_eq!(done["spent"], 19800);
    let mut verify = continuation(&done);
    verify["scope"] = json!("verify");
    assert_eq!(f.send(verify).await?["maximum"], 303360);
    Ok(())
}

#[tokio::test]
async fn app_run_recovery_never_retries_unsettled_or_stopped() -> Result<()> {
    for reason in ["refusal", "timeout", "pausing", "stop", "disconnect"] {
        let f = Fixture::new().await?;
        let q=f.send(json!({"op":"preview","note":"Garden","scope":"discovery","limit":1000000,"correction":true})).await?;
        let grant = q["id"].as_str().unwrap();
        let mut s = f.app.session.lock().await;
        s.app_command(serde_json::from_value(start(&q))?)?;
        let job = s.reserve_app(grant)?;
        s.mark_sent(grant, &job)?;
        let mut r = reply();
        r.answer = Some("{}".into());
        match reason {
            "refusal" => r.problem = Some("refusal"),
            "timeout" => {
                r.usage = None;
                r.request_id = None;
            }
            "disconnect" => s.revoke_app("disconnect")?,
            _ => {
                let cmd = command(
                    &s.apps.status(),
                    if reason == "pausing" { "pause" } else { "stop" },
                );
                s.app_command(serde_json::from_value(cmd)?)?;
            }
        }
        s.settle_app(&job, Some(r))?;
        assert!(s.reserve_app(grant).is_err(), "{reason}");
        let v = s.apps.status();
        if reason != "pausing" {
            assert_ne!(v["recoverable"], true);
            assert!(
                s.app_command(serde_json::from_value(command(&v, "recover"))?)
                    .is_err()
            );
        }
        assert_eq!(v["calls"], 1);
    }
    Ok(())
}

#[test]
fn app_run_recovery_unwraps_only_standalone_json() -> Result<()> {
    let raw = fixture_artifact("intake").to_string();
    let ticks = "`".repeat(3);
    for value in [
        format!("{ticks}json\n{raw}\n{ticks}"),
        format!("\u{feff}{raw}"),
    ] {
        discovery::decode("Garden", &[], recovery::payload(&value))?;
    }
    for value in [
        format!("Comment {raw}"),
        format!("{raw}{raw}"),
        r#"{"goal":"A","facts":[],"facts":[]}"#.into(),
    ] {
        assert!(discovery::decode("Garden", &[], recovery::payload(&value)).is_err());
    }
    Ok(())
}

#[tokio::test]
async fn app_run_recovery_never_exceeds_call_cap_with_repair() -> Result<()> {
    let f = Fixture::new().await?;
    *f.overrides.lock().await = json!({"intake":{}});
    let q = f
        .send(json!({"op":"preview","note":"Garden","scope":"verify","repairs":1,"limit":1000000}))
        .await?;
    f.send(start(&q)).await?;
    f.release.notify_one();
    let v = f.wait_for("failed").await;
    let mut req = command(&v, "recover");
    req["correction"] = json!(true);
    let offer = f.send(req).await?;
    assert_eq!(offer["calls"], 11);
    assert_eq!(offer["repairs"], 0);
    assert_eq!(offer["recover"], true);
    assert_eq!(offer["released_repair"], true);
    assert_eq!(f.calls.load(Ordering::SeqCst), 1);
    Ok(())
}

#[tokio::test]
async fn app_run_recovery_browser() -> Result<()> {
    if env::var_os("SANDBOX_DOCKER_TEST").is_none() {
        return Ok(());
    }
    let mut f = Fixture::new().await?;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let host = listener.local_addr()?.to_string();
    Arc::get_mut(&mut f.app).context("fixture in use")?.origin = format!("http://{host}");
    *f.overrides.lock().await = json!({"invalid_once":"feasibility"});
    let q = f.preview("discovery").await?;
    f.send(start(&q)).await?;
    f.release.notify_one();
    f.wait_for("failed").await;
    let dir = PathBuf::from(checks::ROOT).join("apps/console");
    let router = sandbox_router(
        f.app.clone(),
        host,
        fs::read_to_string(dir.join("dist/sandbox.js"))?,
        fs::read_to_string(dir.join("dist/sandbox.css"))?,
    );
    let http = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let url = format!("{}#{}", f.app.origin, f.app.token);
    let result = tokio::task::spawn_blocking(move || -> Result<bool> {
        let mut child = Process::new("node")
            .current_dir(dir)
            .args(["workflow-journey.mjs", "--recovery"])
            .env_clear()
            .env("PATH", env::var_os("PATH").context("PATH")?)
            .env("HOME", env::var_os("HOME").context("HOME")?)
            .stdin(Stdio::piped())
            .spawn()?;
        writeln!(child.stdin.take().context("browser")?, "{url}")?;
        Ok(child.wait()?.success())
    })
    .await??;
    http.abort();
    assert!(result);
    let v = f.status().await;
    assert_eq!(v["state"], "paused");
    assert_eq!(v["calls"], 6);
    assert_eq!(v["spent"], 19800);
    Ok(())
}

#[tokio::test]
async fn app_run_build_proposal_restart_and_limits() -> Result<()> {
    // Two invalid feasibility replies and one invalid product reply consume
    // three extra calls without exhausting any single field's retry limit.
    let f = Fixture::new().await?;
    *f.overrides.lock().await = json!({"feasibility":{}});
    let q = f.preview("proposal").await?;
    f.send(start(&q)).await?;
    f.release.notify_one();
    for attempt in 0..3 {
        let failed = f.wait_for("failed").await;
        assert!(f.send(command(&failed, "build_proposal")).await.is_err());
        if attempt == 1 {
            *f.overrides.lock().await = json!({"product":{}});
        } else if attempt == 2 {
            assert_eq!(failed["turns"][6]["role"], "product");
            *f.overrides.lock().await = json!({});
        }
        let recovery = f.send(command(&failed, "recover")).await?;
        f.send(resume(&recovery)).await?;
    }
    let mut f = f;
    let review = f.wait_for("awaiting_approval").await;
    assert!(f.send(command(&review, "build_proposal")).await.is_err());
    let before = f.send(approve(&review)).await?;
    assert_eq!(before["calls"], 9);
    f.restart().await?;
    f.app.session.lock().await.apps.offset = 900;
    let done = f.status().await;
    assert!(f.send(command(&before, "build_proposal")).await.is_err());
    assert!(f.send(command(&done, "build_proposal")).await.is_err());
    f.send(json!({"op":"reconnect"})).await?;
    assert_eq!(done["proposal_build"], json!({"calls":4,"capacity":4}));
    assert_eq!(done["next_action"], "build_proposal");
    let mut direct = f.app.session.lock().await.apps.current.clone().unwrap();
    direct.direct = true;
    direct.reason = "proposal_complete".into();
    assert!(direct.proposal_ticket().is_some());
    direct.artifacts.swap(0, 1);
    assert!(direct.proposal_ticket().is_none());
    let cancelled = f.send(command(&done, "build_proposal")).await?;
    f.send(json!({"op":"cancel_quote","quote":cancelled["id"]}))
        .await?;
    assert!(f.send(resume(&cancelled)).await.is_err());
    let mut stale = command(&done, "build_proposal");
    stale["revision"] = json!(0);
    assert!(f.send(stale).await.is_err());
    let offer = command(&done, "build_proposal");
    let q = f.send(offer.clone()).await?;
    assert_eq!(q["scope"], "verify");
    assert_eq!(q["from_proposal"], true);
    assert_eq!(q["calls"], 4);
    assert_eq!(q["maximum"], 242688);
    assert_eq!(q["seconds"], 600);
    assert_eq!(q["repairs"], 0);
    assert_eq!(q["correction"], false);
    let input: Value = serde_json::from_str(q["body"]["messages"][0]["content"].as_str().unwrap())?;
    assert_eq!(input["role"], "frontend");
    assert_eq!(input["contract"]["examples"], before["brief"]["examples"]);
    assert_eq!(input["contract"]["project"], before["project"]);
    assert_eq!(f.status().await["revision"], done["revision"]);
    assert_eq!(f.calls.load(Ordering::SeqCst), 9);
    assert!(f.send(start(&q)).await.is_err());
    let stale = f.send(command(&done, "build_proposal")).await?;
    f.send(json!({"op":"reconnect"})).await?;
    assert!(f.send(resume(&stale)).await.is_err());
    let stale = f.send(command(&done, "build_proposal")).await?;
    f.app.session.lock().await.apps.offset += 301;
    assert!(f.send(resume(&stale)).await.is_err());
    f.app.session.lock().await.ledger.limit(242687 + 9 * 3300)?;
    let denied = f.send(command(&done, "build_proposal")).await?;
    assert_eq!(denied["shortfall"], 1);
    assert!(denied["id"].is_null());
    assert_eq!(f.status().await["sketch"], before["sketch"]);
    assert_eq!(f.calls.load(Ordering::SeqCst), 9);
    let mut s = f.app.session.lock().await;
    s.ledger.limit(1_000_000)?;
    let q = s.app_command(serde_json::from_value(command(&done, "build_proposal"))?)?;
    s.app_command(serde_json::from_value(resume(&q))?)?;
    let c = s.apps.current.as_ref().unwrap();
    assert_eq!(c.expires, before["expires"].as_u64().unwrap());
    assert_eq!(c.calls(), 9);
    assert_eq!(c.spent, 9 * 3300);
    assert_eq!(c.phase, Phase::Running);
    assert!(s.app_command(serde_json::from_value(resume(&q))?).is_err());
    let job = s.reserve_app(q["id"].as_str().unwrap())?;
    assert_eq!(q["body"], job.body);
    s.settle_app(&job, None)?;
    Ok(())
}

#[tokio::test]
async fn app_run_build_proposal_supervised_and_expired() -> Result<()> {
    let f = scenario("supervised", "Garden diary", json!({})).await?;
    for gate in ["requirements", "sketch"] {
        let v = f.wait_for("awaiting_approval").await;
        assert_eq!(v["gate"], gate);
        f.send(approve(&v)).await?;
    }
    let done = f.wait_for("blocked").await;
    let first = f.send(command(&done, "build_proposal")).await?;
    let second = f.send(command(&done, "build_proposal")).await?;
    assert_ne!(first["id"], second["id"]);
    let review = f.send(resume(&second)).await?;
    assert_eq!(review["gate"], "architecture");
    assert_eq!(review["run"], done["run"]);
    assert_eq!(review["calls"], 6);
    assert_eq!(review["brief"], done["brief"]);
    assert_eq!(review["sketch"], done["sketch"]);
    assert!(f.send(resume(&first)).await.is_err());
    assert_eq!(f.calls.load(Ordering::SeqCst), 6);
    let f = scenario("fully_autonomous", "Garden diary", json!({})).await?;
    let done = f.wait_for("blocked").await;
    let q = f.send(command(&done, "build_proposal")).await?;
    assert_eq!(q["calls"], 4);
    f.app.session.lock().await.apps.offset = 8 * 86400;
    assert!(f.send(resume(&q)).await.is_err());
    assert!(f.send(command(&done, "build_proposal")).await.is_err());
    Ok(())
}

fn schedule_fixture() -> adaptive::Route {
    let mut c = Checkpoint::fresh("Garden".into(), 1000000, Autonomy::Collaborative);
    c.enable_route(Scope::Proposal, Default::default()).unwrap();
    c.route.unwrap()
}

#[test]
fn adaptive_budget() {
    use factorium_domain::adaptive::schedule::*;
    let r = schedule_fixture();
    let mut rate = Rates {
        call: 60672,
        funds: 364032,
        slots: 6,
        seconds: 180,
        extras: 0,
    };
    assert_eq!(forecast(&r.plan, &r.state, &rate).unwrap().maximum, 364032);
    rate.funds -= 1;
    assert_eq!(forecast(&r.plan, &r.state, &rate), Err(Shortfall::Funds(1)));
    rate.funds += 1;
    rate.slots = 5;
    assert_eq!(forecast(&r.plan, &r.state, &rate), Err(Shortfall::Calls(1)));
    rate.slots = 6;
    rate.seconds = 179;
    assert_eq!(forecast(&r.plan, &r.state, &rate), Err(Shortfall::Time(1)));
    rate.seconds = 180;
    rate.extras = 1;
    assert!(forecast(&r.plan, &r.state, &rate).is_err());
}
#[tokio::test]
async fn adaptive_restart() -> Result<()> {
    let mut f = Fixture::new().await?;
    f.app.session.lock().await.apps.adaptive = true;
    let mut c = Checkpoint::fresh("Garden".into(), 1000000, Autonomy::Collaborative);
    c.enable_route(Scope::Proposal, Default::default())?;
    let mut s = f.app.session.lock().await;
    let q = s.offer(c, Scope::Proposal, 0, false, nonce())?;
    s.app_command(serde_json::from_value(start(&q))?)?;
    let id = q["id"].as_str().unwrap();
    let job = s.reserve_app(id)?;
    assert!(s.reserve_app(id).is_err());
    assert!(s.mark_sent("other", &job).is_err());
    s.mark_sent(id, &job)?;
    assert!(s.mark_sent(id, &job).is_err());
    drop(s);
    f.restart().await?;
    let v = f.status().await;
    assert_eq!(v["schema"], "app_run.v2");
    assert_eq!(v["reason"], "unconfirmed_dispatch");
    assert_eq!(v["route"]["state"]["events"][0]["task"], "intake");
    assert_eq!(f.calls.load(Ordering::SeqCst), 0);
    Ok(())
}

async fn planned(f: &Fixture, opts: Value) -> Result<Value> {
    f.app.session.lock().await.apps.adaptive = true;
    f.send(json!({"op":"plan","note":"Keep a fictional garden diary","scope":"proposal","options":opts,"limit":1000000})).await
}
#[tokio::test]
async fn adaptive_clarification() -> Result<()> {
    let f = Fixture::new().await?;
    assert!(
        planned(&f, json!({"prompts":{"other":"bad"}}))
            .await
            .is_err()
    );
    let q = planned(&f, json!({"prompts":{"intake":"Confirm the user goal"}})).await?;
    assert_eq!(q["calls"], 6);
    assert!(
        q["body"]["system"]
            .as_str()
            .unwrap()
            .contains("Confirm the user goal")
    );
    f.send(start(&q)).await?;
    f.release.notify_one();
    let review = f.wait_for("awaiting_approval").await;
    assert_eq!(review["gate"], "proposal");
    let v = f.send(approve(&review)).await?;
    assert_eq!(v["route"]["state"]["done"].as_object().unwrap().len(), 6);
    assert_eq!(v["proposal_build"]["calls"], 9);
    Ok(())
}

async fn through_design(f: &Fixture, options: Value) -> Result<Value> {
    let q = planned(f, options).await?;
    f.send(start(&q)).await?;
    f.release.notify_one();
    let review = f.wait_for("awaiting_approval").await;
    let done = f.send(approve(&review)).await?;
    f.send(command(&done, "build_proposal")).await
}
#[tokio::test]
async fn adaptive_join() -> Result<()> {
    let f = Fixture::new().await?;
    let q = through_design(&f, json!({})).await?;
    let body: Value = serde_json::from_str(q["body"]["messages"][0]["content"].as_str().unwrap())?;
    assert_eq!(body["role"], "lead");
    assert_eq!(q["calls"], 9);
    *f.overrides.lock().await = json!({"integration":{}});
    f.send(resume(&q)).await?;
    let stopped = f.wait_for("failed").await;
    assert_eq!(stopped["reason"], "invalid_reply");
    assert_eq!(stopped["calls"], 11);
    assert!(stopped["engineering"]["source_digest"].is_null());
    assert_eq!(stopped["turns"][10]["role"], "integration");
    assert!(stopped["route"]["outputs"]["qa"]["steps"].is_array());
    assert_eq!(f.calls.load(Ordering::SeqCst), 11);
    Ok(())
}
#[test]
fn adaptive_parallel() {
    use factorium_domain::adaptive::{
        Change, Facts, Outcome as Goal, Risk, compile, schedule::Snapshot, schedule::ready,
    };
    let mut f = Facts::new("p", "rev", Goal::Verify);
    f.risk = Risk::Local;
    let p = compile(&f, None).unwrap();
    let mut s = Snapshot::default();
    for (id, node) in &p.nodes {
        if node.phase <= 6 {
            s.record(id, "complete", "approved", 1, 0);
        }
    }
    assert_eq!(ready(&p, &s), ["backend", "frontend"]);
    let mut t = s.clone();
    for (a, b, x) in [
        ("backend", "frontend", &mut s),
        ("frontend", "backend", &mut t),
    ] {
        x.record(a, "complete", a, 2, 0);
        assert_eq!(ready(&p, x), [b]);
        x.record(b, "complete", b, 3, 0);
        assert_eq!(ready(&p, x), ["integration"]);
    }
    assert_eq!(s.done, t.done);
    f.outcome = Goal::Change;
    f.accepted = true;
    f.change = Some(Change::Client);
    let p = compile(&f, None).unwrap();
    assert!(!p.nodes.contains_key("backend"));
}

#[test]
fn adaptive_invalid_assessment() {
    let d = recovery::admission(2, 12, 60, 60672, 121344);
    assert_eq!(d["calls_left"], 1);
    assert_eq!(d["calls_needed"], 2);
    assert_eq!(d["allowed"], false);
    assert_eq!(
        recovery::admission(2, 11, 59, 60672, 121343)["short_seconds"],
        1
    );
    assert_eq!(
        recovery::admission(2, 11, 60, 60672, 121343)["short_micros"],
        1
    );
    assert_eq!(
        recovery::admission(2, 11, 60, 60672, 121344)["allowed"],
        true
    );
}
#[tokio::test]
async fn adaptive_successor() -> Result<()> {
    let f = Fixture::new().await?;
    let q = through_design(&f, json!({})).await?;
    *f.overrides.lock().await = json!({"lead":{}});
    f.send(resume(&q)).await?;
    let v = f.wait_for("failed").await;
    assert_eq!(v["recoverable"], true);
    let q = f.send(command(&v, "recover")).await?;
    assert_eq!(q["calls"], 9);
    assert_eq!(q["plan"]["digest"], v["route"]["plan"]["digest"]);
    assert_eq!(f.calls.load(Ordering::SeqCst), 7);
    Ok(())
}
#[tokio::test]
async fn adaptive_defect() -> Result<()> {
    let f = Fixture::new().await?;
    let q = through_design(&f, json!({"repair":true})).await?;
    assert_eq!(q["calls"], 13);
    assert_eq!(q["repairs"], 1);
    if env::var("PERSONAL_DOCKER_TEST").as_deref() != Ok("1") {
        return Ok(());
    }
    *f.overrides.lock().await = json!({"repair":true});
    f.send(resume(&q)).await?;
    for _ in 0..1000 {
        let v = f.status().await;
        if v["state"] != "running" {
            assert_eq!(
                v["state"], "ready",
                "{} at {} calls",
                v["reason"], v["calls"]
            );
            assert_eq!(v["calls"], 19);
            assert_eq!(v["engineering"]["frontend"]["filter"], "f1");
            assert_eq!(v["delivery"]["source"], v["engineering"]["source_digest"]);
            let mut stale = f.app.session.lock().await.apps.current.clone().unwrap();
            assert!(app_delivery::prepare(&stale).is_ok());
            let r = stale.route.as_mut().unwrap();
            r.outputs.get_mut("docs").unwrap()["subject"] = json!("stale");
            assert!(app_delivery::prepare(&stale).is_err());
            stale.route.as_mut().unwrap().outputs.remove("uat");
            assert!(app_delivery::prepare(&stale).is_err());
            let events = v["route"]["state"]["events"].as_array().unwrap();
            for role in ["automation", "integration", "review", "tool.checks"] {
                assert_eq!(
                    events
                        .iter()
                        .filter(|e| e["task"] == role && e["state"] == "complete")
                        .count(),
                    2
                );
            }
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    anyhow::bail!("timed out")
}

#[tokio::test]
async fn adaptive_delivery() -> Result<()> {
    let f = Fixture::new().await?;
    let q = through_design(&f, json!({"copy":true})).await?;
    assert_eq!(q["calls"], 10);
    let c = f.app.session.lock().await.apps.current.clone().unwrap();
    assert!(app_delivery::prepare(&c).is_err());
    let mut follow = command(&f.status().await, "observe_version");
    follow["consent"] = json!(false);
    follow["note"] = json!("Fictional user requested sort.");
    follow["limit"] = json!(100000);
    assert!(f.send(follow).await.is_err());
    assert_eq!(f.calls.load(Ordering::SeqCst), 6);
    Ok(())
}

#[tokio::test]
async fn adaptive_cutover() -> Result<()> {
    let f = Fixture::new().await?;
    assert_ne!(f.status().await["adaptive_enabled"], true);
    let q = planned(&f, json!({})).await?;
    f.app.session.lock().await.apps.adaptive = false;
    assert!(f.send(start(&q)).await.is_err());
    f.app.session.lock().await.apps.adaptive = true;
    assert!(
        f.send(json!({"op":"preview","limit":1000000,"scope":"proposal","note":"Garden"}))
            .await
            .is_err()
    );
    assert_eq!(f.calls.load(Ordering::SeqCst), 0);
    Ok(())
}
#[tokio::test]
async fn adaptive_legacy() -> Result<()> {
    let mut f = Fixture::new().await?;
    *f.overrides.lock().await = json!({"intake":{}});
    let q = f
        .send(json!({"op":"preview","limit":1000000,"scope":"proposal","note":"Garden"}))
        .await?;
    f.send(start(&q)).await?;
    f.release.notify_one();
    let before = f.wait_for("failed").await;
    f.restart().await?;
    f.app.session.lock().await.apps.adaptive = true;
    let after = f.status().await;
    assert!(after["route"].is_null());
    assert_eq!(after["schema"], SCHEMA);
    assert_eq!(after["turns"], before["turns"]);
    assert_eq!(after["run"], before["run"]);
    assert_eq!(f.calls.load(Ordering::SeqCst), 1);
    Ok(())
}

#[tokio::test]
async fn adaptive_source_only() -> Result<()> {
    let f = Fixture::new().await?;
    let q = through_design(&f, json!({})).await?;
    let v = f.status().await;
    let mut op = command(&v, "build_proposal");
    op["source_only"] = json!(true);
    let source = f.send(op).await?;
    assert_eq!(source["dispatch_calls"], 5);
    assert_eq!(source["maximum"], 303360);
    assert!(f.send(resume(&q)).await.is_err());
    assert_eq!(f.calls.load(Ordering::SeqCst), 6);
    Ok(())
}

#[tokio::test]
async fn adaptive_specialist_evidence() -> Result<()> {
    let f = Fixture::new().await?;
    let q = through_design(&f, json!({"performance":true,"copy":true})).await?;
    assert_eq!(q["calls"], 12);
    if env::var("PERSONAL_DOCKER_TEST").as_deref() != Ok("1") {
        return Ok(());
    }
    f.send(resume(&q)).await?;
    for _ in 0..600 {
        let v = f.status().await;
        if v["state"] != "running" {
            assert_eq!(v["state"], "ready", "{} after {}", v["reason"], v["calls"]);
            assert_eq!(v["calls"], 18);
            assert!(v["route"]["outputs"]["performance.review"]["steps"].is_array());
            assert!(v["delivery"]["draft"]["steps"].is_array());
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    anyhow::bail!("no performance evidence")
}

#[tokio::test]
async fn adaptive_followup() -> Result<()> {
    let f = Fixture::new().await?;
    let mut s = f.app.session.lock().await;
    s.apps.adaptive = true;
    let p = app_versions::accepted_fixture(&mut s)?;
    drop(s);
    let mut ask = json!({"op":"observe_version","note":"A fictional gardener needed sorting","consent":false,"run":p.run,"revision":p.revision,"limit":100000});
    assert!(f.send(ask.clone()).await.is_err());
    ask["consent"] = json!(true);
    let q = f.send(ask).await?;
    assert_eq!(q["calls"], 1);
    f.send(start(&q)).await?;
    f.release.notify_one();
    let report = f.wait_for("report").await;
    assert_eq!(report["project"], p.project);
    assert_eq!(report["turns"][0]["role"], "insights");
    assert_eq!(f.calls.load(Ordering::SeqCst), 1);
    Ok(())
}

#[tokio::test]
async fn adaptive_migration() -> Result<()> {
    let f = Fixture::new().await?;
    let mut s = f.app.session.lock().await;
    s.apps.adaptive = true;
    let p = app_versions::accepted_fixture(&mut s)?;
    drop(s);
    let q=f.send(json!({"op":"change","note":"Try a different layout","run":p.run,"revision":p.revision,"limit":1000000})).await?;
    assert_eq!(q["calls"], 6);
    f.send(start(&q)).await?;
    f.release.notify_one();
    let review = f.wait_for("awaiting_approval").await;
    let done = f.send(approve(&review)).await?;
    let q = f.send(command(&done, "build_proposal")).await?;
    assert_eq!(q["calls"], 12);
    if env::var("PERSONAL_DOCKER_TEST").as_deref() != Ok("1") {
        return Ok(());
    }
    f.send(resume(&q)).await?;
    for _ in 0..600 {
        let v = f.status().await;
        if v["state"] != "running" {
            assert_eq!(v["state"], "ready", "{} after {}", v["reason"], v["calls"]);
            assert_eq!(v["checks"]["restore_proof"], v["delivery"]["source"]);
            for key in ["release", "security", "security.review"] {
                assert_eq!(v["route"]["outputs"][key]["decision"], "proceed");
            }
            assert_eq!(v["versions"][0]["source"], p.source);
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    anyhow::bail!("no migration proof")
}

#[tokio::test]
async fn adaptive_preferences_stay_private_and_pinned() -> Result<()> {
    let f = Fixture::new().await?;
    let q = planned(&f, json!({"prompts":{"qa":"Check field boundaries"}})).await?;
    f.send(start(&q)).await?;
    f.release.notify_one();
    let v = f.wait_for("awaiting_approval").await;
    assert!(!v.to_string().contains("Check field boundaries"));
    let done = f.send(approve(&v)).await?;
    let mut s = f.app.session.lock().await;
    s.apps
        .current
        .as_mut()
        .unwrap()
        .route
        .as_mut()
        .unwrap()
        .options
        .prompts
        .insert("qa".into(), "Changed since approval".into());
    drop(s);
    assert!(f.send(command(&done, "build_proposal")).await.is_err());
    assert_eq!(f.calls.load(Ordering::SeqCst), 6);
    Ok(())
}

#[tokio::test]
async fn adaptive_risk_and_repeat_reserve() -> Result<()> {
    let f = Fixture::new().await?;
    for data_class in ["unknown", "restricted"] {
        assert!(planned(&f, json!({"data_class":data_class})).await.is_err());
    }
    let q = through_design(&f, json!({"repair":true})).await?;
    assert_eq!(q["call_seconds"], 25);
    assert_eq!(q["required_seconds"], 565);
    let s = f.app.session.lock().await;
    let mut c = s.apps.quote.as_ref().unwrap().run.clone();
    c.deadline = s.apps.now() + 564;
    assert!(s.coverage(&c).is_err());
    Ok(())
}

#[tokio::test]
async fn adaptive_lead_order_and_authority() -> Result<()> {
    let f = Fixture::new().await?;
    let q = through_design(&f, json!({})).await?;
    let input: Value = serde_json::from_str(q["body"]["messages"][0]["content"].as_str().unwrap())?;
    let mut lead = fixture_input(&input);
    lead["decision"] = json!("frontend_first");
    *f.overrides.lock().await = json!({"lead":lead,"integration":{}});
    f.send(resume(&q)).await?;
    let v = f.wait_for("failed").await;
    assert_eq!(
        v["route"]["plan"]["nodes"]["backend"]["after"],
        json!(["frontend", "gate.build"])
    );
    assert_eq!(v["route"]["authorized"], q["plan"]["digest"]);
    assert_eq!(v["turns"][10]["role"], "integration");
    assert_ne!(v["route"]["plan"]["digest"], q["plan"]["digest"]);
    let mut c = f.app.session.lock().await.apps.current.clone().unwrap();
    c.phase(Phase::Paused, "creator");
    assert!(!c.can_switch());
    Ok(())
}

#[tokio::test]
async fn adaptive_policy_gates() -> Result<()> {
    for mode in ["supervised", "collaborative", "fully_autonomous"] {
        let mut products = Vec::new();
        for (example, title, action, fields) in collections() {
            let f = Fixture::new().await?;
            let note = if example == "stock" {
                "Help me track supplies in a storeroom"
            } else {
                "I want a reading journal"
            };
            let mut answers = collection_reply(example, title, action, fields);
            answers["intake"] = json!({"goal":note,"facts":[]});
            answers["market"] = json!({"substitute":"A spreadsheet","tradeoff":"Hard to browse on a phone","hypothesis":"Fast entry could save time."});
            answers["research"] = json!({"hypothesis":"People revisit recent records","test":"Ask a reader to locate an older record."});
            answers["product"]["assumptions"] = json!(["Only one person uses the collection."]);
            let sketch = &mut answers["design"];
            sketch["empty"] = json!("Your collection starts here");
            sketch["error"] = json!("Could not load records. Try again.");
            sketch["loading"] = json!("Loading records");
            sketch["reason"] = json!("Group related fields and show recent records.");
            *f.overrides.lock().await = answers;
            f.app.session.lock().await.apps.adaptive = true;
            let q=f.send(json!({"op":"plan","scope":"proposal","note":note,"autonomy":mode,"limit":1000000})).await?;
            f.send(start(&q)).await?;
            f.release.notify_one();
            if mode == "supervised" {
                for gate in ["requirements", "sketch"] {
                    let v = f.wait_for("awaiting_approval").await;
                    assert_eq!(v["gate"], gate);
                    f.send(approve(&v)).await?;
                }
            }
            if mode == "collaborative" {
                let v = f.wait_for("awaiting_approval").await;
                assert_eq!(v["gate"], "proposal");
                f.send(approve(&v)).await?;
            }
            let ready = f.wait_for("blocked").await;
            let mut op = command(&ready, "build_proposal");
            op["source_only"] = json!(true);
            let source = f.send(op).await?;
            f.send(resume(&source)).await?;
            if mode == "supervised" {
                let v = f.wait_for("awaiting_approval").await;
                assert_eq!(v["gate"], "architecture");
                assert!(v["edit_subject"].is_null());
                assert_eq!(f.calls.load(Ordering::SeqCst), 8);
                f.send(approve(&v)).await?;
            }
            let v = f.wait_for("blocked").await;
            assert_eq!(v["reason"], "candidate_generated");
            assert_eq!(v["calls"], 11);
            assert!(v["delivery"].is_null());
            assert!(v["engineering"]["source_digest"].is_string());
            let root = f
                .dir
                .join("candidates/apps")
                .join(v["engineering"]["folder"].as_str().context("folder")?);
            let sql = fs::read_to_string(root.join("source/server/migrations/001.sql"))?;
            assert!(sql.contains(if example == "stock" {
                "f3_number"
            } else {
                "f3_date"
            }));
            assert_eq!(
                v["engineering"]["backend"]["rules"][2]["kind"],
                if example == "stock" { "number" } else { "date" }
            );
            assert_eq!(
                v["engineering"]["frontend"]["total"],
                if example == "stock" { "f3" } else { "none" }
            );
            products.push((
                q["plan"]["digest"].clone(),
                v["engineering"]["source_digest"].clone(),
            ));
            if mode == "collaborative" && env::var("PERSONAL_DOCKER_TEST").as_deref() == Ok("1") {
                for restart in [false, true] {
                    exercise(&root, example, restart)?;
                }
            }
        }
        assert_ne!(products[0].0, products[1].0);
        assert_ne!(products[0].1, products[1].1);
    }
    Ok(())
}

#[tokio::test]
async fn validation_field_only_and_budget() -> Result<()> {
    let mut f = Fixture::new().await?;
    let mut bad = fixture_artifact("product");
    bad["assumptions"] = json!(["a", "b", "c", "d", "e"]);
    bad["title"] = json!("Private retained title");
    *f.overrides.lock().await = json!({"product":bad});
    let q = planned(&f, json!({})).await?;
    f.send(start(&q)).await?;
    f.release.notify_one();
    let failed = f.wait_for("failed").await;
    assert!(
        f.requests.lock().await[4]["system"]
            .as_str()
            .unwrap()
            .contains("at most four assumptions")
    );
    assert_eq!(failed["turns"][4]["strategy"], "field");
    f.restart().await?;
    f.app.session.lock().await.apps.adaptive = true;
    f.send(json!({"op":"reconnect"})).await?;
    let v = f.status().await;
    let q = f.send(command(&v, "recover")).await?;
    assert_eq!(q["calls"], 2);
    assert_eq!(
        q["body"]["output_config"]["format"]["schema"]["required"],
        json!(["value"])
    );
    assert!(!q.to_string().contains("Private retained title"));
    *f.overrides.lock().await = json!({"product":{"value":["a","b","c","d"]}});
    f.send(resume(&q)).await?;
    let done = f.wait_for("awaiting_approval").await;
    assert_eq!(done["brief"]["title"], "Private retained title");
    assert_eq!(done["calls"], 7);
    assert_eq!(done["spent"], 23100);
    assert_eq!(done["turns"][5]["repaired"], "assumptions");
    Ok(())
}

#[tokio::test]
async fn validation_display_and_repeats() -> Result<()> {
    let f = Fixture::new().await?;
    let mut d = fixture_artifact("design");
    d["reason"] = json!("🍏".repeat(100));
    let mut b = fixture_artifact("product");
    b["assumptions"] = json!(["one", "one", "two", "three", "four"]);
    *f.overrides.lock().await = json!({"product":b,"design":d});
    let q = planned(&f, json!({})).await?;
    f.send(start(&q)).await?;
    f.release.notify_one();
    let done = f.wait_for("awaiting_approval").await;
    assert_eq!(done["calls"], 6);
    assert_eq!(done["turns"][5]["adjustments"][0], "reason shortened");
    assert_eq!(done["brief"]["assumptions"].as_array().unwrap().len(), 4);
    assert!(done["sketch"]["reason"].as_str().unwrap().ends_with('…'));
    Ok(())
}

#[tokio::test]
async fn validation_stops_repeated_error() -> Result<()> {
    let f = Fixture::new().await?;
    let mut d = fixture_artifact("design");
    d["fields"][0]["kind"] = json!("number");
    d["fields"][0]["sample"] = json!("NaN");
    *f.overrides.lock().await = json!({"design":d});
    let q = planned(&f, json!({})).await?;
    f.send(start(&q)).await?;
    f.release.notify_one();
    let mut failed = f.wait_for("failed").await;
    for (attempt, strategy) in [(5, "field"), (6, "constrained")] {
        assert_eq!(failed["turns"][attempt]["strategy"], strategy);
        let q = f.send(command(&failed, "recover")).await?;
        if attempt == 6 {
            assert!(q["body"]["system"].as_str().unwrap().contains("Repeated"));
        }
        *f.overrides.lock().await = json!({"design":{"value":"NaN"}});
        f.send(resume(&q)).await?;
        failed = f.wait_for("failed").await;
    }
    assert_eq!(failed["recoverable"], false);
    assert_eq!(failed["turns"][7]["strategy"], "stopped");
    assert!(f.send(command(&failed, "recover")).await.is_err());
    assert_eq!(f.calls.load(Ordering::SeqCst), 8);
    Ok(())
}

#[tokio::test]
async fn validation_recheck_saved_design() -> Result<()> {
    let mut f = Fixture::new().await?;
    let mut d = fixture_artifact("design");
    d["reason"] = json!("x".repeat(260) + "<unsafe>");
    *f.overrides.lock().await = json!({"design":d});
    let q = planned(&f, json!({})).await?;
    f.send(start(&q)).await?;
    f.release.notify_one();
    let failed = f.wait_for("failed").await;
    assert_ne!(failed["can_recheck"], true);
    assert!(f.send(command(&failed, "recheck_design")).await.is_err());
    // Recreate a saved rejection from the older response policy. A second
    // attempt used the first failure's field hint.
    {
        let mut s = f.app.session.lock().await;
        let mut c = s.apps.current.clone().unwrap();
        let mut again = c.receipts.last().unwrap().clone();
        let mut old = base_request(&c)?.unwrap();
        old["system"] = json!(format!(
            "{} Return a corrected reply. reason · Use at most 240 UTF-8 bytes. Follow the schema. Use the same inputs.",
            old["system"].as_str().unwrap()
        ));
        again.request = hash(old.to_string());
        again.effect = nonce();
        again.micros = Some(0);
        again.rejection.as_mut().unwrap().raw = Some({
            d["reason"] = json!("é".repeat(160));
            d.to_string()
        });
        c.receipts.push(again);
        c.deadline = 1;
        s.save_app(c)?;
    }
    f.restart().await?;
    f.app.session.lock().await.apps.adaptive = true;
    let v = f.status().await;
    assert_eq!(v["can_recheck"], true);
    assert_eq!(v["recoverable"], false);
    assert!(f.send(command(&v, "recover")).await.is_err());
    let cmd = command(&v, "recheck_design");
    let reviewed = f.send(cmd.clone()).await?;
    assert_eq!(reviewed["state"], "awaiting_approval");
    assert_eq!(reviewed["gate"], "proposal");
    assert_eq!(reviewed["spent"], v["spent"]);
    assert_eq!(reviewed["calls"], v["calls"]);
    assert_eq!(reviewed["turns"][6]["issue"]["field"], "reason");
    assert!(reviewed["route"]["state"]["done"]["design"].is_string());
    assert!(f.send(cmd).await.is_err());
    assert!(f.app.session.lock().await.apps.grant.is_none());
    assert_eq!(f.calls.load(Ordering::SeqCst), 6);
    let mut edit = command(&reviewed, "revise");
    edit["decision"] = reviewed["edit_subject"].clone();
    edit["feedback"] = json!("Use a grid");
    edit["design_only"] = json!(true);
    f.send(edit).await?;
    let s = f.app.session.lock().await;
    let updated = request(s.apps.current.as_ref().unwrap())?.unwrap();
    assert!(
        !updated["system"]
            .as_str()
            .unwrap()
            .contains("corrected reply")
    );
    Ok(())
}

#[tokio::test]
async fn validation_rechecks_frozen_fields() -> Result<()> {
    let f = Fixture::new().await?;
    let mut bad = fixture_artifact("product");
    bad["assumptions"] = json!(["a", "b", "c", "d", "e"]);
    bad["examples"][0]["id"] = json!("wrong");
    *f.overrides.lock().await = json!({"product":bad});
    let q = planned(&f, json!({})).await?;
    f.send(start(&q)).await?;
    f.release.notify_one();
    let stopped = f.wait_for("failed").await;
    let q = f.send(command(&stopped, "recover")).await?;
    assert!(
        q["body"]["system"]
            .as_str()
            .unwrap()
            .ends_with("All other fields are frozen.")
    );
    *f.overrides.lock().await = json!({"product":{"value":["a","b","c","d"]}});
    f.send(resume(&q)).await?;
    let failed = f.wait_for("failed").await;
    assert_eq!(failed["turns"][5]["issue"]["field"], "examples[0].id");
    assert_eq!(failed["turns"][5]["strategy"], "field");
    assert_eq!(f.calls.load(Ordering::SeqCst), 6);
    Ok(())
}

#[tokio::test]
async fn validation_syntax_positions_share_limit() -> Result<()> {
    let f = Fixture::new().await?;
    *f.overrides.lock().await = json!({"market":{}});
    let q = planned(&f, json!({})).await?;
    f.send(start(&q)).await?;
    f.release.notify_one();
    f.wait_for("failed").await;
    let mut c = f.app.session.lock().await.apps.current.clone().unwrap();
    let body = base_request(&c)?.unwrap();
    let mut r = c.receipts.pop().unwrap();
    for (i, raw) in ["{", "{   ", "{\n "].iter().enumerate() {
        let mut audit = reply_rules::Audit::default();
        let issue = recovery::diagnose(&body, raw, &anyhow::anyhow!("parse"));
        let rejection = c.reject_reply("market", None, issue, None, Some(&body), &mut audit);
        assert_eq!(rejection.retryable, i < 2);
        r.rejection = Some(rejection);
        r.audit = audit;
        c.receipts.push(r.clone());
    }
    Ok(())
}

#[test]
fn workspace_plan() {
    use factorium_domain::workspace::*;
    let p: Plan = serde_json::from_str(include_str!(
        "../../../../fixtures/workspace-tests/lending.json"
    ))
    .unwrap();
    assert_eq!(p.compile().unwrap().len(), 20);
    for change in 0..6 {
        let mut broken = p.clone();
        match change {
            0 => broken.tasks[0].after.push("frontend".into()),
            1 => broken.checks.clear(),
            2 => broken.tasks[0].owns.clear(),
            3 => broken.review = "revise".into(),
            4 => broken.questions.push("Who approves?".into()),
            _ => broken.tasks[1].id = "frontend".into(),
        }
        assert!(broken.compile().is_err());
    }
}

#[tokio::test]
async fn workspace_plan_roundtrip() -> Result<()> {
    use crate::workspace::{Workspace, control};
    let dir = env::temp_dir().join(nonce());
    let mut s = Session::new(Ledger::open(&dir)?);
    s.workspace = Some(Workspace::open(&s.ledger, true)?);
    let app = Arc::new(App {
        session: Mutex::new(s),
        token: nonce(),
        worker: LOCAL.into(),
        origin: String::new(),
    });
    let view = || async { app.session.lock().await.workspace.as_ref().unwrap().view() };
    let initial = view().await;
    control(
        app.clone(),
        "plan".into(),
        initial["rev"].as_str().unwrap().into(),
        json!({"note":initial["examples"][0],"mode":"Collaborative","consent":true}),
    )
    .await?;
    let token = view().await["rev"].as_str().unwrap().to_string();
    control(app.clone(), "approve".into(), token.clone(), json!({})).await?;
    assert!(
        control(app.clone(), "approve".into(), token, json!({}))
            .await
            .is_err()
    );
    for _ in 0..100 {
        if view().await["running"] != true {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let s = app.session.lock().await;
    let v = Workspace::open(&s.ledger, true)?.view();
    assert_eq!(v["phase"], "proposal");
    assert_eq!(v["events"].as_array().unwrap().len(), 9);
    assert_eq!(s.ledger.data.spent, 0);
    Ok(())
}

#[test]
fn workspace_edits() -> Result<()> {
    use crate::workspace::source::*;
    let base = Tree::default();
    let input =
        json!({"src/main.tsx":"demo","src/view.test.tsx":"assert","src/style.css":"body{}"});
    let first = apply_edits(&base, &base.digest(), "frontend", &input)?;
    assert!(first.assemble().is_err());
    for path in [
        "src/../file",
        "src/.link",
        "server/src/main.rs",
        "src/f.tsx/other",
        "src/a.rs",
        "../src/main.tsx",
        "src/main.tsx\\",
    ] {
        assert!(apply_edits(&base, &base.digest(), "frontend", &json!({path:"a"})).is_err());
    }
    assert!(apply_edits(&first, &base.digest(), "frontend", &input).is_err());
    assert!(base.files.is_empty());
    Ok(())
}
#[test]
fn workspace_edits_join() -> Result<()> {
    use crate::workspace::source::*;
    let mut hashes = Vec::new();
    for example in 0..2 {
        let mut tree = Tree::default();
        for id in ["frontend", "backend"] {
            tree = apply_edits(&tree, &tree.digest(), id, &fixture(example, id))?;
        }
        tree.assemble()?;
        hashes.push(tree.digest());
    }
    assert_ne!(hashes[0], hashes[1]);
    Ok(())
}

#[test]
fn workspace_build() -> Result<()> {
    use crate::workspace::source::*;
    if env::var("PERSONAL_DOCKER_TEST").as_deref() != Ok("1") {
        return Ok(());
    }
    for (i, plan) in [
        include_str!("../../../../fixtures/workspace-tests/lending.json"),
        include_str!("../../../../fixtures/workspace-tests/menu.json"),
    ]
    .iter()
    .enumerate()
    {
        let mut tree = Tree::default();
        for id in ["frontend", "backend"] {
            tree = apply_edits(&tree, &tree.digest(), id, &fixture(i, id))?;
        }
        let p: factorium_domain::workspace::Plan = serde_json::from_str(plan)?;
        let result = verify_tree(&tree, &p)?;
        assert_eq!(result["passed"], true, "{result}");
        assert_eq!(result["checks"]["completed"], 2);
    }
    Ok(())
}
#[test]
fn workspace_repair_routes_only_confirmed_defects() {
    use crate::workspace::route_failure;
    let mut r = json!({"tree":"a","stage":"browser","passed":false,"failure":{"criterion":"approval","operation":"race","kind":"unexpected result"}});
    assert_eq!(route_failure(&r, "a", true, false), Some("backend"));
    assert_eq!(route_failure(&r, "a", true, true), None);
    assert_eq!(route_failure(&r, "a", false, false), None);
    assert_eq!(route_failure(&r, "stale", true, false), None);
    r["failure"]["operation"] = json!("layout");
    assert_eq!(route_failure(&r, "a", true, false), Some("frontend"));
    r["failure"]["kind"] = json!("browser unavailable");
    assert_eq!(route_failure(&r, "a", true, false), None);
}

#[tokio::test]
async fn workspace_repair_loop() -> Result<()> {
    if env::var("PERSONAL_DOCKER_TEST").as_deref() != Ok("1") {
        return Ok(());
    }
    use crate::workspace::{Workspace, control};
    let dir = env::temp_dir().join(nonce());
    let mut s = Session::new(Ledger::open(&dir)?);
    s.workspace = Some(Workspace::open(&s.ledger, true)?);
    let app = Arc::new(App {
        session: Mutex::new(s),
        token: nonce(),
        worker: LOCAL.into(),
        origin: String::new(),
    });
    let view = || async { app.session.lock().await.workspace.as_ref().unwrap().view() };
    for (op, expected) in [
        ("plan", "proposal"),
        ("source", "source"),
        ("verify", "verified"),
    ] {
        let v = view().await;
        let args = json!({"digest":v["digest"],"note":v["examples"][0],"consent":true,"mode":"Collaborative","repair":true,"fault":true});
        control(
            app.clone(),
            op.into(),
            v["rev"].as_str().unwrap().into(),
            args,
        )
        .await?;
        let token = view().await["rev"].as_str().unwrap().to_string();
        control(app.clone(), "approve".into(), token, json!({})).await?;
        for _ in 0..1500 {
            if view().await["running"] != true {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        }
        let v = view().await;
        assert_eq!(v["phase"], expected, "{}", v["feedback"]);
    }
    let v = view().await;
    assert_eq!(v["repaired"], true);
    let checks: Vec<_> = v["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["role"] == "tool.checks")
        .collect();
    assert_eq!(checks.len(), 2);
    assert_eq!(checks[0]["output"]["passed"], false);
    assert_eq!(checks[1]["output"]["passed"], true);
    assert_ne!(checks[0]["output"]["tree"], checks[1]["output"]["tree"]);
    Ok(())
}
