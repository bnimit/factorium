"""Phase 7 local intake and workflow checks."""
from verify_package import verify
import argparse
import time
import json
import tempfile
import subprocess
from pathlib import Path
from phase2 import cluster, request, login, sql
from test_phase1 import await_port, process, port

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
        dict(criteria="one\n" * 33),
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


def execution(env, operator, saved, worker):
    reviewer = login(env, "maintainer")

    def launch(key, project):
        body = dict(
            key=key, brief=project["id"], digest=project["digest"], generation=1
        )
        path = ROOT + "/runs"
        request(env, path, body, reviewer, 403)
        request(env, path, dict(body, digest="bad"), operator, 409)
        run = request(env, path, body, operator)
        assert run == request(env, path, body, operator)
        request(env, path, dict(body, key=key + "-again"), operator, 409)
        return run["id"]

    def wait(run, gate):
        deadline = time.monotonic() + 50
        while time.monotonic() < deadline:
            v = request(
                env, "/v1/projects/visualizer-import-pilot/runs/" + run, cookie=operator
            )
            if v["phase"] == gate or (v["phase"] == "waiting" and v["gate"] == gate):
                return v
            assert v["phase"] != "blocked", v["events"][-1]
            time.sleep(0.16)
        raise RuntimeError((gate, v["phase"], v["events"][-2:]))

    def act(view, action):
        body = dict(
            key=view["id"] + view["gate"],
            run=view["id"],
            expected=view["version"],
            subject=view["subject"],
            action=action,
            reason="Checked the current output",
        )
        path = ROOT + "/decision"
        if action == "cancel":
            request(env, path, body, reviewer, 403)
            request(env, path, body, operator)
            return
        request(env, path, body, operator, 403)
        request(env, path, dict(body, subject="wrong"), reviewer, 409)
        reply = request(env, path, body, reviewer)
        assert reply == request(env, path, body, reviewer)

    run = launch("delivery", saved)
    first = wait(run, "G1")
    request(
        env,
        "/v1/projects/visualizer-import-pilot/runs/" + run,
        cookie=login(env, "viewer"),
        expected=403,
    )
    assert not request(env, "/v1/accounts/me", cookie=login(env, "viewer"))["runs"]
    assert len(first["reports"]) == 5 and first["brief"]["title"] == "Search latency"
    worker.terminate()
    worker.wait(timeout=8)
    act(first, "approve")
    with process(worker.args, env, None) as restarted:
        second = wait(run, "G2")
        assert len(second["reports"]) == 8
        act(second, "approve")
        third = wait(run, "G3")
        assert len(third["reports"]) == 19
        assert third["packet"]["brief"]["criteria"] == brief()["criteria"]
        assert third["cost"]["settled"] == 9500000
        act(third, "approve")
        done = wait(run, "completed")
        assert done["receipt"]["subject"] == third["subject"]
        download = dict(
            run=run,
            package=done["packet"],
            receipt=done["receipt"],
            plan=done["plan"],
            reviews=done["reviews"],
        )
        assert verify(download) == done["subject"]
        download["package"]["brief"]["problem"] = "changed"
        try:
            verify(download)
        except ValueError:
            pass
        else:
            raise AssertionError("tampered package accepted")
        assert restarted.poll() is None
        for action in ["approve", "reject", "cancel"]:
            item = request(
                env,
                ROOT,
                dict(brief(action), profile="discovery", cap=2500000),
                operator,
            )
            run = launch("run-" + action, item)
            act(wait(run, "G1"), action)
            wait(run, "completed" if action == "approve" else "cancelled")
        assert sql(env, "SELECT count(*) FROM calls") == "34"
        print(
            "PASS scoped run, three independent gates, worker restart, delivery, discovery, rejection and billing",
            flush=True,
        )


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--browser", action="store_true")
    browser = parser.parse_args().browser
    with tempfile.TemporaryDirectory(dir="/tmp", prefix="f7-") as tmp, cluster(
        Path(tmp)
    ) as env:
        for _ in range(2):
            subprocess.run([BINARY, "migrate"], env=env, check=True)
        env["FACTORIUM_TEMPORAL_PORT"] = str(port())
        if browser:
            env["FACTORIUM_FACTORY_DEMO"] = "ephemeral"
        server = [
            ".factorium/bin/temporal",
            "server",
            "start-dev",
            "--headless",
            "--ip",
            "127.0.0.1",
            "--port",
            env["FACTORIUM_TEMPORAL_PORT"],
            "--db-filename",
            tmp + "/history.db",
        ]
        with process(server, env, subprocess.DEVNULL) as temporal, process(
            [BINARY, "serve"], env, None
        ) as app:
            await_port(temporal, int(env["FACTORIUM_TEMPORAL_PORT"]))
            await_port(app, int(env["FACTORIUM_PORT"]))
            assert request(env, ROOT + "/demo")["enabled"] == browser
            request(
                env,
                ROOT + "/demo",
                dict(actor="admin" if browser else "operator"),
                expected=403,
            )
            operator, saved = intake(env)
            with process(
                ["target/debug/factorium-experiment", "worker", tmp + "/effects.db"],
                env,
                None,
            ) as worker:
                execution(env, operator, saved, worker)
            index = request(env, ROOT, cookie=operator)
            assert (
                len(index["runs"]) == 4 and index["audit"][0]["action"] == "run.closed"
            )
            if browser:
                with process(worker.args, env, None):
                    subprocess.run(
                        ["node", "apps/console/phase7.mjs", env["FACTORIUM_PORT"]],
                        check=True,
                    )


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Enable assertions")
    main()
