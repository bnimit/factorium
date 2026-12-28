use super::*;
use factorium_pilot::provider::sandbox::{Meter, SandboxReply};

fn metered(l: &mut Ledger, model: &str, request: &str) -> Result<Value> {
    let rate = tariff(model)?;
    l.hold(rate.maximum()?, "frontend", model)?;
    l.record_reply(&SandboxReply {
        http: Some(200),
        stop: Some("end_turn"),
        request_id: Some(request.into()),
        usage: Some(Meter {
            input: 500,
            output: 200,
            micros: rate.charge(500, 200)?,
        }),
        ..Default::default()
    })?;
    let b = serde_json::to_value(&l.data)?;
    let time = b["history"].as_array().unwrap().last().unwrap()["time"].clone();
    Ok(json!({"request_id":request,"time":time,"model":model,"input":500,"output":200}))
}

#[test]
fn billing_delayed_rows_never_charge_or_clear_a_hold() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("factorium-billing-{}", nonce()));
    let mut l = Ledger::open(&dir)?;
    let row = metered(&mut l, CLAUDE, "req_first")?;
    let other = metered(&mut l, OPENAI, "req_second")?;
    let spent = l.data.spent;
    assert_eq!(spent, 5775);
    l.hold(100, "review", CLAUDE)?;
    let hold = l.data.hold_id.clone();
    drop(l);
    let mut l = Ledger::open(&dir)?;
    assert_eq!(l.billing_view()["pending"], 2);
    fs::write(
        dir.join("billing-report.json"),
        json!([other, other, row]).to_string(),
    )?;
    l.poll_billing()?;
    let before = fs::read(dir.join("balance.json"))?;
    assert!(!String::from_utf8_lossy(&before).contains("req_first"));
    l.poll_billing()?;
    assert_eq!(before, fs::read(dir.join("balance.json"))?);
    assert_eq!(l.billing_view()["matched"], 2);
    assert_eq!(
        (l.data.spent, l.data.held, &l.data.hold_id),
        (spent, 100, &hold)
    );
    assert!(l.hold(1, "frontend", CLAUDE).is_err());
    Ok(())
}

#[tokio::test]
async fn billing_conflict_fences_work_and_requires_fresh_approval() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("factorium-billing-{}", nonce()));
    let mut s = Session::new(Ledger::open(&dir)?);
    let row = metered(&mut s.ledger, CLAUDE, "req_valid")?;
    s.act(Command::Connect {
        model: CLAUDE.into(),
        key: "sk-ant-fake-key-for-sandbox".into(),
        limit: 1_000_000,
    })
    .await?;
    let quote = s.quote("frontend".into(), "Try a revision".into(), String::new())?;
    let id = s.status()["billing"]["rows"][0]["id"].clone();
    let compare = |record: Value| {
        serde_json::from_value::<Command>(json!({"action":"reconcile","id":id,"record":record}))
            .unwrap()
    };
    let mut wrong = row.clone();
    wrong["request_id"] = json!("req_unrelated");
    assert!(s.act(compare(wrong)).await.is_err());
    assert_eq!(s.status()["billing"]["pending"], 1);
    let mut bad = row.clone();
    bad["output"] = json!(201);
    fs::write(
        dir.join("billing-report.json"),
        json!([bad, row]).to_string(),
    )?;
    s.sync_billing();
    assert_eq!(s.status()["billing"]["conflicts"], 1);
    assert!(s.ledger.hold(1, "review", CLAUDE).is_err());
    assert!(
        s.ledger
            .hold_workflow(
                1,
                factorium_domain::agent_workflow::Role::Review,
                CLAUDE,
                "a".repeat(64)
            )
            .is_err()
    );
    assert!(
        s.quote("frontend".into(), "Try again".into(), String::new())
            .is_err()
    );
    fs::remove_file(dir.join("billing-report.json"))?;
    s.act(compare(row.clone())).await?;
    assert_eq!(s.status()["billing"]["matched"], 1);
    assert!(s.claim(quote["id"].as_str().unwrap()).is_err());
    s.act(compare(row)).await?;
    assert_eq!(s.ledger.data.spent, 4500);
    Ok(())
}

#[test]
fn billing_legacy_build_requires_explicit_match_after_rollover() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("factorium-billing-{}", nonce()));
    let mut l = Ledger::open(&dir)?;
    let mut row = metered(&mut l, CLAUDE, "req_old")?;
    let mut data = serde_json::to_value(&l.data)?;
    data.as_object_mut().unwrap().remove("billing");
    drop(l);
    fs::write(dir.join("balance.json"), data.to_string())?;
    let mut l = Ledger::open(&dir)?;
    let id = l.billing_view()["rows"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    for _ in 0..21 {
        l.hold(1, "review", CLAUDE)?;
        l.count_maximum()?;
    }
    drop(l);
    let mut l = Ledger::open(&dir)?;
    let path = dir.join("billing-report.json");
    fs::write(&path, json!([row]).to_string())?;
    l.poll_billing()?;
    assert_eq!(l.billing_view()["pending"], 1);
    fs::write(&path, "broken")?;
    assert!(l.poll_billing().is_err());
    let mut stale = row.clone();
    stale["time"] = json!(1);
    assert!(l.reconcile(&id, serde_json::from_value(stale)?).is_err());
    row["micros"] = json!(4500);
    l.reconcile(&id, serde_json::from_value(row)?)?;
    assert_eq!(l.billing_view()["matched"], 1);
    assert_eq!(l.data.spent, 4521);
    Ok(())
}

#[test]
fn billing_report_cannot_reuse_one_row_for_two_local_requests() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("factorium-billing-{}", nonce()));
    let mut l = Ledger::open(&dir)?;
    let row = metered(&mut l, CLAUDE, "req_duplicate")?;
    metered(&mut l, CLAUDE, "req_duplicate")?;
    fs::write(dir.join("billing-report.json"), json!([row]).to_string())?;
    l.poll_billing()?;
    assert_eq!(l.billing_view()["matched"], 0);
    assert_eq!(l.data.spent, 9000);
    Ok(())
}

#[tokio::test]
async fn billing_conflict_arriving_after_preview_fences_claim_before_next_tick() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("factorium-billing-{}", nonce()));
    let mut s = Session::new(Ledger::open(&dir)?);
    let mut row = metered(&mut s.ledger, CLAUDE, "req_late")?;
    s.act(Command::Connect {
        model: CLAUDE.into(),
        key: "sk-ant-fake-key-for-sandbox".into(),
        limit: 1_000_000,
    })
    .await?;
    let quote = s.quote("frontend".into(), "Change a title".into(), String::new())?;
    row["micros"] = json!(7777);
    fs::write(dir.join("billing-report.json"), json!([row]).to_string())?;
    assert!(s.claim(quote["id"].as_str().unwrap()).is_err());
    assert_eq!(s.ledger.data.held, 0);
    assert!(s.ledger.billing_blocked());
    assert_eq!(s.ledger.data.spent, 4500);
    Ok(())
}
