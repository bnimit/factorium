"""Run with the managed services in tools/phase3.py."""
from phase2 import ROOT, request, login, sql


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
