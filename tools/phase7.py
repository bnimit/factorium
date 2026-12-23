"""Phase 7 local intake and workflow checks."""
import json
import tempfile
import subprocess
from pathlib import Path
from phase2 import cluster, request, login, sql
from test_phase1 import await_port, process

ROOT = "/v1/factory"
BINARY = "target/debug/factorium"


def brief(key="first"):
    return dict(
        key=key,
        onboarding={
            f["id"]: f["example"]
            for g in json.loads(Path("config/onboarding.json").read_text())
            for f in g["fields"]
        },
        synthetic=True,
        repository="https://github.com/example/widgets.git",
        title="Search latency",
        problem="Search times out on long lists.",
        criteria="Results appear within 250 ms\nKeyboard focus stays put",
        constraints="No new dependencies",
        notes="See test sample",
        profile="feature",
        cap=12000000,
    )


def intake(env):
    operator = login(env, "operator")
    viewer = login(env, "viewer")
    request(env, ROOT, expected=401)
    request(env, ROOT, brief(), viewer, 403)
    request(env, ROOT, brief(), login(env, "outsider"), 403)
    for patch in [
        dict(repository="https://token@github.com/owner/repo"),
        dict(repository="org/../repo"),
        dict(repository="https://example.test/org/repo"),
        dict(problem=" "),
        dict(synthetic=False),
        dict(onboarding={}),
        dict(notes="-----BEGIN PRIVATE KEY-----"),
        dict(onboarding=dict(brief()["onboarding"], rollback="  ")),
        dict(profile="live"),
        dict(cap=500000),
        dict(notes="a" * 17000),
    ]:
        request(env, ROOT, dict(brief(), **patch), operator, 422)
    saved = request(env, ROOT, brief(), operator)
    assert saved == request(env, ROOT, brief(), operator)
    request(env, ROOT, dict(brief(), title="changed"), operator, 409)
    rows = request(env, ROOT, cookie=operator)["projects"]
    assert len(rows) == 1 and rows[0]["brief"]["repository"] == "example/widgets"
    assert rows[0]["digest"] == saved["digest"] and rows[0]["id"] == saved["id"]
    assert sql(env, "SELECT count(*) FROM work_items") == "0"
    assert (
        sql(
            env,
            "SELECT count(*) FROM audit WHERE action='factory.intake' AND detail::text LIKE '%long lists%'",
        )
        == "0"
    )
    print(
        "PASS scoped intake, validation, replay, conflict, private audit and isolation",
        flush=True,
    )
    return operator, saved


def main():
    with tempfile.TemporaryDirectory(dir="/tmp", prefix="f7-") as tmp, cluster(
        Path(tmp)
    ) as env:
        for _ in range(2):
            subprocess.run([BINARY, "migrate"], env=env, check=True)
        with process([BINARY, "serve"], env, None) as app:
            await_port(app, int(env["FACTORIUM_PORT"]))
            intake(env)


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Enable assertions")
    main()
