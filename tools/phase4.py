"""Run with the managed services in tools/phase3.py."""
from phase2 import ROOT, request, login, sql, start, wait_phase


def policy(env, viewer, view):
    path = ROOT + "/policy"
    admin = login(env, "admin")
    reviewer = login(env, "maintainer")
    base = request(env, path, cookie=viewer)["active"]
    assert view["policy"] == base and base["revision"] == 1

    def send(key, action, who=admin, status=200, **params):
        return request(
            env,
            path,
            dict(key="policy-" + key, action=action, expected=1, **params),
            who,
            status,
        )

    checks = dict(
        paths=[f["path"] for f in view["manifest"]["files"]],
        tests=view["manifest"]["tests"],
    )
    assert send("control", "check", **checks)["allowed"]
    for k, values in [
        ("C2", dict(checks, paths=["fixture/unrelated.rs"])),
        ("C3", dict(checks, tests=["changed"])),
    ]:
        result = send(k, "check", **values)
        assert not result["allowed"] and result["rule"] == k and result["owner"]
    send("raise", "draft", status=422, cap=16000000, reason="too high")
    draft = send("draft", "draft", cap=14000000, reason="test ceiling")
    send("self", "approve", status=403, digest=draft["digest"])
    assert (
        sql(
            env,
            "SELECT count(*) FROM audit WHERE action='rule.denied' AND detail ? 'owner' AND detail->>'rule' IN ('C2','C3','C6')",
        )
        == "3"
    )
    assert sql(env, "SELECT count(*) FROM grants") == "0"
    assert send("review", "approve", reviewer, digest=draft["digest"])["active"] == 1
    assert (
        send("publish", "approve", login(env, "admin2"), digest=draft["digest"])[
            "active"
        ]
        == 2
    )
    assert request(env, path, cookie=viewer)["active"]["cap"] == 14000000
    assert request(env, ROOT + "/runs/" + view["id"], cookie=viewer)["policy"] == base
    print(
        "PASS F11 scoped checks, denied self-review, dual approval and immutable pin",
        flush=True,
    )


def test(env, operator, viewer, run):
    sql(
        env,
        "INSERT INTO identities VALUES ('admin2','fixture_tenant'); INSERT INTO memberships SELECT tenant,project,'admin2',role FROM memberships WHERE actor='admin'",
    )
    view = request(env, ROOT + "/runs/" + run, cookie=viewer)
    policy(env, viewer, view)
    contexts = view["contexts"]
    assert len(contexts) == view["cost"]["settled"] // 300000
    assert all(
        x["input"] <= 12000 and x["reserved_output"] == 2000 and len(x["refs"]) >= 6
        for x in contexts
    )
    assert "compiled" not in str(contexts)
    assert sql(
        env,
        f"SELECT count(*) FROM audit WHERE action='call.reserved' AND detail->>'id'='{run}'",
    ) == str(len(contexts))
    print("PASS F12 one bounded manifest per call after replay", flush=True)
    lessons(env, viewer, operator)
    verification(env, view)
    skills(env, operator, viewer)
    return routing(env, view, viewer, operator)


def lessons(env, viewer, operator):
    author = login(env, "editor")
    steward = login(env, "maintainer")
    path = ROOT + "/lessons"

    def search():
        return request(env, path + "?q=persistence", cookie=viewer)

    def send(i, action, actor, status=200, **params):
        return request(
            env,
            path,
            dict(key=f"lesson-{i}-{action}", action=action, **params),
            actor,
            status,
        )

    values = dict(
        text="Check persistence after retry",
        source="issue:1",
        counterexample="Replay without retry",
        test="AC3",
        role="automation",
        days=3,
    )
    a = send(1, "propose", author, **values)["id"]
    assert search() == []
    send(1, "activate", author, 403, id=a)
    send(1, "activate", steward, id=a)
    sql(
        env,
        "INSERT INTO lessons(tenant,project,author,body,expires,state,reviewer) SELECT tenant,'private',author,body,expires,state,reviewer FROM lessons",
    )
    assert [x["id"] for x in search()] == [a]
    request(
        env, "/v1/projects/private/lessons?q=persistence", cookie=viewer, expected=403
    )
    run = start(env, operator, "lesson-check")
    state = wait_phase(env, ROOT + "/runs/" + run, viewer, "waiting")
    assert any(ref["id"] == a for m in state["contexts"] for ref in m["refs"])
    assert "persistence after retry" not in str(state)
    send(1, "revoke", steward, id=a)
    assert search() == []
    assert not request(env, ROOT + "/runs/" + run, cookie=viewer)["eligible"]
    send(1, "purge", steward, id=a)
    assert sql(env, f"SELECT body IS NULL FROM lessons WHERE id='{a}'") == "t"
    assert (
        sql(
            env,
            "SELECT count(*) FROM commands WHERE request::text LIKE '%persistence after retry%'",
        )
        == "0"
    )
    b = send(2, "propose", author, **values)["id"]
    send(2, "activate", steward, id=b)
    sql(env, f"UPDATE lessons SET expires=now() WHERE id='{b}'")
    assert search() == []
    print("PASS F13 private lessons, review, expiry, revocation and purge", flush=True)


def verification(env, view):
    rid = view["id"]
    assert len(view["failures"]) == 1 and view["failures"][0]["trace"] == "proof_17"
    assert view["verification"]["candidate"] == 5 and view["eligible"]
    assert all(
        c["verdict"] == "pass" and c["verifier"] != c["producer"]
        for c in view["checks"]
    )
    request(
        env,
        ROOT + "/gates/" + rid + "/decisions",
        dict(
            key="obsolete",
            expected=view["version"],
            subject=view["failures"][0]["subject"],
            reason="stale",
            action="approve",
        ),
        login(env, "maintainer"),
        409,
    )
    assert (
        sql(
            env,
            f"""SELECT verified_candidate(jsonb_populate_record(r,jsonb_build_object('snapshot',
      jsonb_set(snapshot,'{{verification,verdict}}','"waived"')))) FROM runs r WHERE id='{rid}'""",
        )
        == "f"
    )
    print(
        "PASS F14 one debit, frozen checks, stale subject and waiver rejected",
        flush=True,
    )


def skills(env, operator, viewer):
    path = ROOT + "/skills"
    editor = login(env, "editor")
    reviewer = login(env, "maintainer")

    def send(key, action, rev, actor, digest=None, status=200):
        return request(
            env,
            path,
            dict(
                key="skill-" + key,
                revision=rev,
                reason="Local trial",
                action=action,
                digest=digest,
            ),
            actor,
            status,
        )

    first = send("one", "test", 1, editor)
    assert first["negative"] == "duplicate_detected"
    send("self", "activate", 1, editor, first["digest"], 403)
    send("wrong", "activate", 1, reviewer, "changed", 409)
    send("approve", "activate", 1, reviewer, first["digest"])
    second = send("two", "test", 2, editor)
    send("promote", "activate", 2, reviewer, second["digest"])
    send("rollback", "activate", 1, reviewer, first["digest"])
    run = start(env, operator, "skill-pin")
    url = ROOT + "/runs/" + run
    state = wait_phase(env, url, viewer, "waiting")
    assert state["eligible"] and state["skill"] == first
    assert [m["skill"] for m in state["contexts"] if m.get("skill")] == [first]
    send("kill", "revoke", 1, reviewer, first["digest"])
    send("unsafe", "activate", 1, reviewer, first["digest"], 409)
    assert not request(env, url, cookie=viewer)["eligible"]
    print(
        "PASS F15 tested retry skill, independent review, rollback, pin and revoke",
        flush=True,
    )


def routing(env, view, viewer, operator):
    import subprocess
    import json

    plan = view["plan"]
    assert len(plan["roles"]) == 19 and plan["profile"] == "feature"
    assert set(plan["roles"]) == {m["role"] for m in view["contexts"]}
    assert view["plan_digest"] == plan["digest"]

    def dispatch(profile, risk, status=422):
        return request(
            env,
            ROOT + "/runs",
            dict(
                key=profile + risk,
                reason="Profile check",
                expected=1,
                profile=profile,
                risk=risk,
            ),
            operator,
            status,
        )

    dispatch("defect", "isolated_fixture")
    dispatch("feature", "unknown")
    rid = dispatch("discovery", "isolated_fixture", 202)["id"]
    result = wait_phase(env, ROOT + "/runs/" + rid, viewer, "completed")
    short = result["plan"]
    graph = json.loads(open("config/visualizer-pilot.json").read())["steps"]
    for route in [plan, short]:
        assert route["steps"] == graph[: len(route["steps"])]
    assert (
        len(short["roles"]) == 5
        and len(result["contexts"]) == 5
        and short["steps"][-1]["gate"] == "G1"
    )
    assert not result["receipt"] and not result["eligible"]
    assert result["cost"]["settled"] == 1500000
    assert result["plan_digest"] == short["digest"]
    for _ in range(2):
        assert (
            subprocess.check_output(
                ["target/debug/factorium-experiment", "replay", rid], env=env, text=True
            ).strip()
            == "compatible"
        )
    assert request(env, ROOT + "/runs/" + rid, cookie=viewer)["plan"] == short
    print(
        "PASS F16 closed graph, 5/19 calls, omitted roles, risk and plan replay",
        flush=True,
    )
    return rid
