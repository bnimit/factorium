use Autonomy::*;
use Gate::*;
use Work::*;
use factorium_domain::app_run::*;

const MODES: [Autonomy; 3] = [Collaborative, FullyAutonomous, Supervised];
const CHECKS: [Work; 4] = [LocalChecks, Automation, Review, HostVerdict];

fn draft(mode: Autonomy) -> Run {
    Run::new([1; 32], Draft { autonomy: mode })
}
fn apply(run: &mut Run, event: Event) -> Transition {
    let change = decide(run, event).unwrap();
    *run = change.run.clone();
    change
}
fn pending(run: &Run) -> Decision {
    let Next::Decision(d) = run.next() else {
        panic!("expected a decision, got {:?}", run.next())
    };
    d
}
fn respond(run: &mut Run, choice: Choice) {
    let subject = pending(run);
    assert!(apply(run, Event::Respond(subject, choice)).effect.is_none());
}
fn claim(run: &mut Run, work: Work) -> Ticket {
    let Next::Work(ticket) = run.next() else {
        panic!("expected {work:?}, got {:?}", run.next())
    };
    assert_eq!(ticket.work, work);
    for denied in [Authority::Missing, Authority::OtherProfile] {
        assert!(decide(run, Event::Claim(ticket.clone(), denied)).is_err());
    }
    let effect = Event::Claim(ticket.clone(), Authority::Personal);
    assert_eq!(apply(run, effect.clone()).effect, Some(ticket.clone()));
    assert!(decide(run, effect).is_err());
    ticket
}
fn finish(run: &mut Run, work: Work, outcome: Outcome) -> Transition {
    let ticket = claim(run, work);
    let change = apply(run, Event::Complete(ticket, outcome));
    assert!(change.effect.is_none());
    change
}
fn brief(run: &mut Run, issue: Issue) -> Transition {
    finish(
        run,
        Discovery,
        Outcome::Brief {
            digest: [2; 32],
            issue,
        },
    )
}
fn artifact(run: &mut Run, work: Work, n: u8) {
    finish(run, work, Outcome::Artifact([n; 32]));
}
fn reversible() -> Issue {
    Issue::Reversible {
        recommendation: "Multiple entries".into(),
        reason: "Preserves each check-in".into(),
    }
}

#[test]
fn app_run_policy_defaults_only_omitted_draft_selection() {
    let d: Draft = serde_json::from_str("{}").unwrap();
    assert_eq!(d.autonomy, Collaborative);
    for (name, mode) in [
        ("collaborative", Collaborative),
        ("fully_autonomous", FullyAutonomous),
        ("supervised", Supervised),
    ] {
        let wire = serde_json::json!({"autonomy":name});
        assert_eq!(
            serde_json::from_value::<Draft>(wire.clone())
                .unwrap()
                .autonomy,
            mode
        );
        assert_eq!(
            serde_json::to_value(Draft { autonomy: mode }).unwrap(),
            wire
        );
    }
    for invalid in [
        r#"{"autonomy":"auto"}"#,
        r#"{"autonomy":{"fully_autonomous":null}}"#,
        r#"["fully_autonomous"]"#,
        r#"{"autonomy":"supervised","autonomy":"fully_autonomous"}"#,
        r#"{"autonomy":null}"#,
        r#"{"autnomy":"supervised"}"#,
        r#"{"autonomy":1}"#,
    ] {
        assert!(serde_json::from_str::<Draft>(invalid).is_err());
    }
}

#[test]
fn app_run_policy_matrix() {
    for mode in MODES {
        let mut run = draft(mode);
        let mut gates = vec![];
        let mut work = vec![];
        for _ in 0..24 {
            match run.next() {
                Next::Decision(d) => {
                    gates.push(d.gate);
                    respond(&mut run, Choice::Approve);
                }
                Next::Work(t) => {
                    work.push(t.work);
                    match t.work {
                        Discovery => {
                            brief(&mut run, Issue::Clear);
                        }
                        LocalChecks | Automation | Review | HostVerdict => {
                            finish(&mut run, t.work, Outcome::Passed([8; 32]));
                        }
                        _ => artifact(&mut run, t.work, work.len() as u8),
                    }
                }
                Next::Ready(_) => break,
                other => panic!("unexpected {other:?}"),
            }
        }
        assert!(matches!(run.next(), Next::Ready(_)));
        assert_eq!(
            gates,
            match mode {
                FullyAutonomous => vec![],
                Collaborative => vec![Proposal],
                Supervised => vec![Requirements, Sketch, Architecture, Release],
            }
        );
        assert_eq!(
            work,
            [
                Discovery,
                Design,
                Contract,
                Frontend,
                Backend,
                Integration,
                LocalChecks,
                Automation,
                Review,
                HostVerdict
            ]
        );
        let Next::Ready(decision) = run.next() else {
            panic!()
        };
        let mut wrong = decision.clone();
        wrong.run = [0; 32];
        assert!(decide(&run, Event::Accept(wrong)).is_err());
        let accepted = apply(&mut run, Event::Accept(decision.clone()));
        assert_eq!(accepted.records[0].by, By::Creator);
        assert_eq!(run.next(), Next::Accepted);

        let mut run = draft(mode);
        let change = brief(&mut run, reversible());
        if mode == FullyAutonomous {
            assert!(
                change
                    .records
                    .iter()
                    .any(|r| r.decision.gate == Clarification
                        && r.by == By::Policy
                        && r.choice == Choice::Answer("Multiple entries".into())
                        && r.reason == "Preserves each check-in")
            );
            assert!(matches!(run.next(),Next::Work(t) if t.work==Design));
        } else {
            assert_eq!(pending(&run).gate, Clarification);
            assert!(decide(&run, Event::Respond(pending(&run), Choice::Approve)).is_err());
            respond(&mut run, Choice::Answer("One per day".into()));
            assert_eq!(run.answer(), Some("One per day"));
        }
        for (issue, block) in [
            (Issue::Conflict, Block::Conflict),
            (Issue::Unsupported, Block::Unsupported),
        ] {
            let mut run = draft(mode);
            brief(&mut run, issue);
            assert_eq!(run.next(), Next::Blocked(block));
            assert!(decide(&run, Event::Accept(decision.clone())).is_err());
        }
    }
}

#[test]
fn app_run_policy_rejected_scope_and_stale_decisions() {
    let mut run = draft(Supervised);
    brief(&mut run, Issue::Clear);
    let d = pending(&run);
    let mut stale = d.clone();
    stale.subject = [9; 32];
    assert!(decide(&run, Event::Respond(stale, Choice::Approve)).is_err());
    respond(&mut run, Choice::Reject);
    assert_eq!(run.next(), Next::Stopped);
    assert!(decide(&run, Event::Respond(d, Choice::Approve)).is_err());
    assert!(decide(&run, Event::Resume).is_err());
}

#[test]
fn app_run_policy_paused_switch_rebinds_without_promoting_a_default() {
    let mut run = draft(Collaborative);
    brief(&mut run, Issue::Clear);
    artifact(&mut run, Design, 3);
    let old = pending(&run);
    assert!(decide(&run, Event::Switch(FullyAutonomous)).is_err());
    apply(&mut run, Event::Pause);
    assert_eq!(run.next(), Next::Paused);
    apply(&mut run, Event::Switch(FullyAutonomous));
    assert!(decide(&run, Event::Respond(old.clone(), Choice::Approve)).is_err());
    apply(&mut run, Event::Resume);
    let Next::Work(ticket) = run.next() else {
        panic!()
    };
    assert_eq!(ticket.work, Contract);
    apply(&mut run, Event::Pause);
    apply(&mut run, Event::Switch(Supervised));
    apply(&mut run, Event::Resume);
    assert_eq!(pending(&run).gate, Requirements);
    assert!(decide(&run, Event::Respond(old, Choice::Approve)).is_err());
    respond(&mut run, Choice::Approve);
    assert_eq!(pending(&run).gate, Sketch);
    respond(&mut run, Choice::Approve);
    assert!(decide(&run, Event::Claim(ticket, Authority::Personal)).is_err());
}

fn candidate(mode: Autonomy) -> Run {
    let mut run = draft(mode);
    brief(&mut run, Issue::Clear);
    if mode == Supervised {
        respond(&mut run, Choice::Approve);
    }
    artifact(&mut run, Design, 3);
    if mode != FullyAutonomous {
        respond(&mut run, Choice::Approve);
    }
    artifact(&mut run, Contract, 4);
    if mode == Supervised {
        respond(&mut run, Choice::Approve);
    }
    let ui = claim(&mut run, Frontend);
    let db = claim(&mut run, Backend);
    assert_eq!(run.next(), Next::Waiting);
    apply(&mut run, Event::Complete(db, Outcome::Artifact([6; 32])));
    assert_eq!(run.next(), Next::Waiting);
    apply(&mut run, Event::Complete(ui, Outcome::Artifact([5; 32])));
    artifact(&mut run, Integration, 7);
    run
}

#[test]
fn app_run_policy_edits_invalidate_dependents_and_late_results() {
    let mut run = candidate(Supervised);
    let late = claim(&mut run, LocalChecks);
    apply(&mut run, Event::Revise(Edit::Design));
    assert!(
        decide(
            &run,
            Event::Complete(late.clone(), Outcome::Passed([9; 32]))
        )
        .is_err()
    );
    apply(&mut run, Event::Retire(late.clone()));
    assert!(decide(&run, Event::Retire(late)).is_err());
    assert_eq!(run.artifact(Discovery), Some([2; 32]));
    for w in [Design, Contract, Frontend, Backend, Integration] {
        assert_eq!(run.artifact(w), None);
    }
    artifact(&mut run, Design, 10);
    assert_eq!(pending(&run).gate, Sketch);
    apply(&mut run, Event::Revise(Edit::Requirements));
    assert_eq!(run.artifact(Discovery), None);
    assert!(matches!(run.next(),Next::Work(t) if t.work==Discovery));
}

#[test]
fn app_run_policy_defect_returns_to_owner_and_repeats_every_check() {
    for mode in MODES {
        let mut run = candidate(mode);
        for work in [LocalChecks, Automation] {
            finish(&mut run, work, Outcome::Passed([9; 32]));
        }
        finish(
            &mut run,
            Review,
            Outcome::Defect {
                owner: Owner::Backend,
                finding: [10; 32],
            },
        );
        if mode == Supervised {
            assert_eq!(pending(&run).gate, Repair);
            respond(&mut run, Choice::Approve);
        }
        assert_eq!(run.artifact(Frontend), Some([5; 32]));
        assert_eq!(run.artifact(Backend), None);
        assert_eq!(run.artifact(LocalChecks), None);
        let ticket = claim(&mut run, Backend);
        assert_eq!(ticket.finding, Some([10; 32]));
        apply(
            &mut run,
            Event::Complete(ticket, Outcome::Artifact([11; 32])),
        );
        artifact(&mut run, Integration, 12);
        for check in CHECKS {
            finish(&mut run, check, Outcome::Passed([13; 32]));
        }
        if mode == Supervised {
            respond(&mut run, Choice::Approve);
        }
        assert!(matches!(run.next(), Next::Ready(_)));
    }
}

#[test]
fn app_run_policy_replacing_a_delegated_answer_requires_a_fresh_design() {
    let mut run = draft(FullyAutonomous);
    brief(&mut run, reversible());
    artifact(&mut run, Design, 3);
    artifact(&mut run, Contract, 4);
    apply(&mut run, Event::Pause);
    apply(&mut run, Event::Switch(Collaborative));
    apply(&mut run, Event::Resume);
    assert_eq!(pending(&run).gate, Clarification);
    respond(&mut run, Choice::Answer("One per day".into()));
    assert_eq!(run.artifact(Contract), None);
    assert_eq!(run.artifact(Design), None);
    assert_eq!(run.artifact(Discovery), Some([2; 32]));
    artifact(&mut run, Design, 5);
    assert_eq!(pending(&run).gate, Proposal);
}

#[test]
fn app_run_policy_inflight_pause_stop_and_wrong_results() {
    let mut run = candidate(FullyAutonomous);
    let check = claim(&mut run, LocalChecks);
    assert!(
        decide(
            &run,
            Event::Complete(check.clone(), Outcome::Artifact([8; 32]))
        )
        .is_err()
    );
    apply(&mut run, Event::Pause);
    assert!(decide(&run, Event::Switch(Supervised)).is_err());
    assert!(decide(&run, Event::Resume).is_err());
    apply(&mut run, Event::Complete(check, Outcome::Passed([9; 32])));
    assert_eq!(run.next(), Next::Paused);
    apply(&mut run, Event::Resume);
    let qa = claim(&mut run, Automation);
    apply(&mut run, Event::Stop);
    assert!(decide(&run, Event::Complete(qa, Outcome::Passed([10; 32]))).is_err());
    assert_eq!(run.next(), Next::Stopped);
}

#[test]
fn app_run_policy_peer_results_are_bound_to_their_inputs() {
    let mut a = draft(FullyAutonomous);
    let mut b = draft(FullyAutonomous);
    for (run, n) in [(&mut a, 1), (&mut b, 2)] {
        brief(run, Issue::Clear);
        artifact(run, Design, n);
        artifact(run, Contract, 3);
    }
    let other = claim(&mut a, Frontend);
    let ticket = claim(&mut b, Frontend);
    assert!(decide(&b, Event::Complete(other, Outcome::Artifact([5; 32]))).is_err());
    let backend = claim(&mut b, Backend);
    apply(&mut b, Event::Complete(ticket, Outcome::Failed));
    assert_eq!(b.next(), Next::Failed);
    assert!(decide(&b, Event::Complete(backend, Outcome::Artifact([6; 32]))).is_err());
}

#[test]
fn app_run_policy_old_acceptance_cannot_cross_a_revision() {
    let mut run = candidate(FullyAutonomous);
    for w in CHECKS {
        finish(&mut run, w, Outcome::Passed([8; 32]));
    }
    let Next::Ready(subject) = run.next() else {
        panic!()
    };
    let old = Event::Accept(subject);
    apply(&mut run, Event::Pause);
    apply(&mut run, Event::Resume);
    assert!(decide(&run, old).is_err());
}
#[test]
fn app_run_policy_repair_subject_covers_the_failed_candidate() {
    let mut first = candidate(Supervised);
    let mut second = first.clone();
    for (run, n) in [(&mut first, 7), (&mut second, 8)] {
        apply(run, Event::Revise(Edit::Architecture));
        artifact(run, Contract, 4);
        respond(run, Choice::Approve);
        artifact(run, Frontend, 5);
        artifact(run, Backend, 6);
        artifact(run, Integration, n);
        finish(
            run,
            LocalChecks,
            Outcome::Defect {
                owner: Owner::Frontend,
                finding: [9; 32],
            },
        );
    }
    assert_ne!(pending(&first).subject, pending(&second).subject);
    respond(&mut first, Choice::Approve);
    assert_eq!(claim(&mut first, Frontend).candidate, Some([7; 32]));
}
#[test]
fn app_run_policy_edits_do_not_release_running_work() {
    let mut run = candidate(Collaborative);
    claim(&mut run, LocalChecks);
    apply(&mut run, Event::Revise(Edit::Design));
    assert_eq!(run.next(), Next::Waiting);
    apply(&mut run, Event::Pause);
    assert!(decide(&run, Event::Switch(Supervised)).is_err());
}

#[test]
fn app_run_policy_revised_answer_keeps_discovery_and_revokes_the_old_proposal() {
    let mut run = draft(Collaborative);
    brief(&mut run, reversible());
    respond(&mut run, Choice::Answer("One entry daily".into()));
    artifact(&mut run, Design, 3);
    let proposal = pending(&run);
    let edit = Event::AmendAnswer(run.answer_subject().unwrap(), "Many entries".into());
    let revised = apply(&mut run, edit.clone());
    assert!(revised.effect.is_none());
    assert_eq!(revised.records[0].by, By::Creator);
    assert!(decide(&run, edit).is_err());
    assert_eq!(run.answer(), Some("Many entries"));
    assert_eq!(run.artifact(Discovery), Some([2; 32]));
    assert_eq!(run.artifact(Design), None);
    artifact(&mut run, Design, 3);
    assert_ne!(pending(&run).subject, proposal.subject);
    assert!(decide(&run, Event::Respond(proposal, Choice::Approve)).is_err());
}

#[test]
fn app_run_policy_supervised_rechecks_requirements_after_answer_edit() {
    let mut run = draft(Supervised);
    brief(&mut run, reversible());
    respond(&mut run, Choice::Answer("One".into()));
    respond(&mut run, Choice::Approve);
    let provider = claim(&mut run, Design);
    let subject = run.answer_subject().unwrap();
    assert!(decide(&run, Event::AmendAnswer(subject.clone(), "   ".into())).is_err());
    apply(&mut run, Event::AmendAnswer(subject, "Multiple".into()));
    assert_eq!(run.next(), Next::Waiting);
    apply(&mut run, Event::Retire(provider));
    assert_eq!(pending(&run).gate, Requirements);
}
