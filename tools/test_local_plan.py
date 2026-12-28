"""Creator contract rehearsals on disposable pilot workspaces."""
from copy import deepcopy
import json
import subprocess

from trial_cohort import journey_slots
from trial_evidence import check_product_turns, pin
from design_evaluator import check_local_sketch
from trial_checks import workspace, start, send, uid, browser
from creator_checks import create

JOURNAL = "I want a little journal to see how my mood changes."
SPLIT = "Help me split shared expenses with friends as one organizer."
QUEUE = "/v1/products/trial-review"


def setup_review(t):
    t.policy["products"].update(
        engineering_lead="engineer",
        design_evaluator="case-worker",
        trial_build_cap_micros=0,
    )
    t.restart()


def scope(t, note, mode="local_web"):
    d = start(t, note, mode)
    assert d["local"]["phase"] == "clarify"
    send(t, d, "answer", 409, value=1)
    d = send(t, d, "answer", skip=True)
    local = d["local"]
    assert local["phase"] == "scope" and local["scope"]["setting"]["skipped"]
    assert local["evidence"]["demand"] == "unverified"
    assert not d["dispatch"] and local["quote"]["remaining"] == 18
    return d


def sketch(t, d):
    digest = d["local"]["scope"]["digest"]
    send(t, d, "confirm_scope", 409, digest=digest, accept_limits=False)
    d = send(t, d, "confirm_scope", digest=digest, accept_limits=True)
    assert d["local"]["phase"] == "admission" and not d.get("design")
    return send(t, d, "admit_design", digest=digest)


def product_turns(args):
    replies = []
    with workspace() as t:
        for mode in ("local_web", "local_history"):
            d = scope(t, JOURNAL, mode)
            local = d["local"]
            replies.append(
                (local["intake"]["question"], local["scope"]["goals"][1]["example"])
            )
            assert [r["subject"]["scope"]["actor"] for r in local["turns"]] == [
                "intake",
                "market",
                "research",
                "feasibility",
                "product",
            ]
            send(t, d, "withdraw")
    assert all(a != b for a, b in zip(*replies))
    print("PASS alternate product replies and skipped assumptions")


def design_intent(args):
    with workspace() as t:
        setup_review(t)
        for note, widget in [(SPLIT, "receipt"), (JOURNAL, "timeline")]:
            if args.browser:
                create(t, note)
                browser(t, "local-" + widget)
                d = t.api(t.root + "/trials")["current"]
                t.run = t.root + "/trials/" + d["run"]
                if widget == "timeline":
                    check_product_turns(d)
            else:
                d = sketch(t, scope(t, note))
            check_local_sketch(d)
            assert d["design"]["subject"]["spec"]["widget"] == widget
            send(t, d, "withdraw")
    print("PASS two distinct interactive designs")


def approved(t, note, keep=False):
    d = sketch(t, scope(t, note))
    old = d["design"]["digest"]
    paused = send(t, d, "pause")
    send(t, paused, "refine", 409, digest=old, feedback="Change order")
    d = send(t, paused, "resume")
    previous = d
    d = send(t, d, "refine", digest=old, feedback="Switch the order")
    digest = d["design"]["digest"]
    assert old != digest
    for stale in [previous, d]:
        send(t, stale, "approve_design", 409, digest=old, share=True, tested=True)
    d = send(t, d, "approve_design", digest=digest, share=True, tested=True)
    t.api(QUEUE, status=403)
    (item,) = t.api(QUEUE, role="engineer")["items"]
    assert note not in json.dumps(item) and item["design"]["digest"] == digest
    vote = dict(
        product=d["product"],
        run=d["run"],
        expected_seq=d["seq"],
        command_id=uid(),
        digest=digest,
        approve=True,
        reason="Tested examples and recovery",
    )
    t.api(QUEUE, vote, status=403)
    t.api(QUEUE, vote | dict(digest=old), "engineer", 409)
    assert t.api(QUEUE, vote, "engineer") == t.api(QUEUE, vote, "engineer")
    d = t.api(t.run)
    contract = d["local"]["contract"]
    assert contract["design"] == digest and not d.get("tasks")
    send(t, d, "authorize_handoff", 409, digest=contract["digest"])
    d = send(t, d, "confirm_plan", digest=contract["digest"])
    assert not d["local"].get("inputs")
    d = send(t, d, "authorize_handoff", digest=contract["digest"])
    t.restart()
    assert t.api(t.run) == d and d["local"]["phase"] == "ready" and not d["dispatch"]
    check_product_turns(d)
    check_local_sketch(d)
    reject(check_product_turns, d | dict(note="Different note"))
    for missing in ("g2", "execution", "inputs"):
        forged = deepcopy(d)
        del forged["local"][missing]
        reject(check_product_turns, forged)
    for key, bad in [
        ("ordinal", 2),
        ("actor", "review"),
        ("project", uid()),
        ("parent", "0" * 64),
    ]:
        forged = deepcopy(d)
        forged["local"]["turns"][0]["subject"]["scope"][key] = bad
        reject(check_product_turns, forged)
    for key, bad in [
        ("excluded", ["Saving entries"]),
        ("guidance", {}),
        ("renderer", "0" * 64),
    ]:
        forged = deepcopy(d)
        forged["design"]["subject"][key] = bad
        forged["design"]["digest"] = pin(forged["design"]["subject"])
        reject(check_local_sketch, forged)
    inputs = d["local"]["inputs"]
    assert inputs["integration"]["after"] == ["backend", "frontend"]
    assert all(i["contract"] == contract["digest"] for i in inputs.values())
    if keep:
        return d
    changed = send(t, d, "revise")
    assert not changed.get("design") and not changed["local"].get("inputs")
    send(t, changed, "authorize_handoff", 409, digest=contract["digest"])
    updated = send(t, changed, "answer", value=5)
    assert updated["local"]["scope"]["digest"] != contract["scope"]["digest"]
    quote = updated["local"]["quote"]
    assert quote["blocked"] and quote["completed"] == 12 and quote["calls"] == 30
    send(
        t,
        updated,
        "confirm_scope",
        409,
        digest=updated["local"]["scope"]["digest"],
        accept_limits=True,
    )
    send(t, updated, "withdraw")
    assert not t.api(QUEUE, role="engineer")["items"]
    return contract, inputs


def design_decision(args):
    with workspace() as t:
        setup_review(t)
        a, x = approved(t, JOURNAL)
        b, y = approved(t, SPLIT)
        assert all(a[k] != b[k] for k in ("design", "api", "storage", "scope"))
        assert x != y
        # A policy change must stop an in-flight review even across restart.
        d = sketch(t, scope(t, "Mood journal"))
        d = send(
            t,
            d,
            "approve_design",
            digest=d["design"]["digest"],
            share=True,
            tested=True,
        )
        for key in ("engineering_lead", "design_evaluator", "trial_build_cap_micros"):
            t.policy["products"].pop(key)
        t.restart()
        stale = t.api(t.run)
        assert stale["local"]["phase"] == "stale" and not stale.get("design")
        send(t, stale, "revise", 409)
        send(t, stale, "withdraw")
        d = sketch(t, scope(t, "Split a bill"))
        assert not d["has_reviewer"]
        send(
            t,
            d,
            "approve_design",
            409,
            digest=d["design"]["digest"],
            share=True,
            tested=True,
        )
        send(t, d, "withdraw")
    print("PASS independent approvals, invalidation, restart and offline handoff")


def trial_boundary(args):
    with workspace() as t:
        d = start(
            t, "I need an Android voice journal with automatic grouping.", "local_web"
        )
        assert d["local"]["phase"] == "unsupported" and not d.get("tasks")
        send(t, d, "answer", 409, value=7)
        d = start(
            t, "Track my mood twice a day and email a weekly report.", "local_web"
        )
        assert d["local"]["phase"] == "unsupported" and not d["local"]["turns"]
    subprocess.run(
        [
            "cargo",
            "test",
            "--locked",
            "-p",
            "factorium-pilot",
            "--lib",
            "provider::product_turn",
        ],
        check=True,
    )
    print("PASS device feasibility and trial boundary")


def reject(function, *args):
    try:
        function(*args)
    except ValueError:
        return
    raise AssertionError("accepted stale or unsupported evidence")


def journey_budget(args):
    pairs = [("verification", "frontend"), ("retest", "backend")]
    for profile, count in [("browser-local-v1", 22), ("local-web-v1", 23)]:
        slots = journey_slots(profile, True, True, pairs)
        assert len(slots) == len(set(slots)) == count
        assert slots.index(("change", "design", 1)) < slots.index(
            ("change", "backend", 1)
        )
        for stage, owner in pairs:
            assert slots[slots.index((stage, owner, 1)) + 1] == (stage, "review", 1)
        reject(journey_slots, profile, True, True, pairs + pairs[:1])

    with workspace() as t:
        d = scope(t, JOURNAL)
        q = d["local"]["quote"]
        assert (q["calls"], q["remaining"], q["seconds"], q["maximum"]) == (
            23,
            18,
            1710,
            0,
        )
    subprocess.run(
        [
            "cargo",
            "test",
            "--locked",
            "-p",
            "factorium-domain",
            "--lib",
            "journey_budget",
        ],
        check=True,
    )
    print("PASS offline journey budget")
