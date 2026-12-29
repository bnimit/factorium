use factorium_domain::adaptive::*;
fn app(outcome: Outcome) -> Facts {
    Facts::new("project-1", "note-1", outcome)
}
#[test]
fn route_matrix() {
    let mut f = app(Outcome::Discovery);
    assert!(compile(&f, None).is_err());
    f.risk = Risk::Local;
    let plan = compile(&f, None).unwrap();
    assert_eq!(plan.roles.len(), 20);
    assert_eq!(plan.agents().count(), 5);
    f.outcome = Outcome::Verify;
    assert_eq!(compile(&f, None).unwrap().agents().count(), 15);
    f.risk = Risk::Migration;
    f.performance = true;
    f.copy = true;
    let plan = compile(&f, None).unwrap();
    assert_eq!(plan.roles.values().filter(|d| d.selected).count(), 19);
    f.outcome = Outcome::Observation;
    assert!(compile(&f, None).is_err());
    f.accepted = true;
    f.consent = true;
    assert_eq!(
        compile(&f, None).unwrap().agents().collect::<Vec<_>>(),
        ["insights"]
    );
    f.outcome = Outcome::Defect;
    assert!(compile(&f, None).is_err());
    f.change = Some(Change::Service);
    let plan = compile(&f, None).unwrap();
    assert!(plan.nodes.contains_key("tool.reproduce"));
    assert!(!plan.nodes.contains_key("frontend"));
}
#[test]
fn deny_invalid_graph() {
    let mut f = app(Outcome::Verify);
    f.risk = Risk::Local;
    for (a, b) in [
        ("frontend", "lead"),
        ("review", "review"),
        ("unknown", "lead"),
        ("review", "frontend"),
    ] {
        assert!(compile(&f, Some(&Proposal::order(a, b))).is_err());
    }
    let mut plan = compile(&f, None).unwrap();
    plan.nodes.remove("gate.build");
    assert!(plan.validate().is_err());
    let mut p = Proposal::order("frontend", "backend");
    p.edges.push(p.edges[0].clone());
    assert!(compile(&f, Some(&p)).is_err());
}
#[test]
fn stable_replay() {
    let mut f = app(Outcome::Verify);
    f.risk = Risk::Local;
    let mut p = Proposal::order("market", "research");
    p.edges.push(("frontend".into(), "backend".into()));
    let first = compile(&f, Some(&p)).unwrap();
    p.edges.reverse();
    assert_eq!(compile(&f, Some(&p)).unwrap(), first);
    f.prompts.insert("lead".into(), "v2".into());
    assert_ne!(compile(&f, Some(&p)).unwrap().digest, first.digest);
}
#[test]
fn concurrent_claims() {
    use schedule::*;
    let mut f = app(Outcome::Proposal);
    f.risk = Risk::Local;
    let p = compile(&f, None).unwrap();
    let mut s = Snapshot::default();
    s.claim(&p, "intake", "first", 10).unwrap();
    assert!(s.claim(&p, "intake", "second", 11).is_err());
    s.record("intake", "complete", "out", 12, 12);
    assert_eq!(ready(&p, &s), ["feasibility", "market", "research"]);
    assert!(s.claim(&p, "research", "first", 13).is_err());
    s.claim(&p, "market", "second", 13).unwrap();
    assert!(s.claim(&p, "research", "third", 13).is_err());
    let replay = serde_json::from_value(serde_json::to_value(&s).unwrap()).unwrap();
    assert_eq!(ready(&p, &s), ready(&p, &replay));
}
