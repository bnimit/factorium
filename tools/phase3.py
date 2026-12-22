"""Phase 3 fixture acceptance. Isolated from running demos."""
from pathlib import Path
from concurrent.futures import ThreadPoolExecutor
import json
import hashlib
import os
import subprocess
import tempfile
import time
import phase4
from phase2 import sql
from phase2 import (
    identity,
    cluster,
    deliver,
    login,
    request,
    ROOT,
    start,
    wait_phase,
)
from test_phase1 import port, process, await_port


def registry(env, operator, viewer, run):
    editor = login(env, "editor")
    reviewer = login(env, "maintainer")
    path = ROOT + "/agents/backend/versions"
    before = request(env, path, cookie=viewer)
    assert before["active"] == 1
    prompt = (
        before["versions"][0]["prompt"]
        + "\nVerify {{criterion}} before recording evidence."
    )

    def edit(key, expected, action, **values):
        return dict(
            key=key, expected=expected, action=action, reason="Test revision", **values
        )

    invalid = edit("bad", 1, "draft", prompt=prompt + " {{secret}}")
    failed = request(env, path, invalid, editor)
    assert not failed["passed"]
    request(env, path, edit("reject", 2, "activate", version=2), reviewer, 409)
    body = edit("new", 2, "draft", prompt=prompt)
    request(env, path, body, viewer, 403)
    new = request(env, path, body, editor)
    assert new["passed"] and new["trials"] >= 6
    assert request(env, path, body, editor) == new
    request(env, path, dict(body, key="stale"), editor, 409)
    activate = edit("activate", 3, "activate", version=3)
    request(env, path, activate, editor, 403)
    request(env, path, activate, reviewer)
    assert request(env, path, cookie=viewer)["active"] == 3
    other = start(env, operator, "changed")
    request(env, path, edit("rollback", 4, "activate", version=1), reviewer)
    assert request(env, path, cookie=viewer)["active"] == 1
    wait_phase(env, ROOT + "/runs/" + other, viewer, "waiting")
    for rid, version in [(run, 1), (other, 3)]:
        view = request(env, ROOT + "/runs/" + rid, cookie=viewer)
        assert len(view["pins"]) == 20 and view["pins"]["backend"] == version
    request(env, path, cookie=login(env, "outsider"), expected=403)
    print(
        "PASS F07 invalid draft, replay, independent activation, pinning and rollback",
        flush=True,
    )


def budget(env, viewer, run):
    view = request(env, ROOT + "/runs/" + run, cookie=viewer)
    assert view["cost"]["settled"] >= 600000 and view["cost"]["reserved"] == 0
    assert (
        sql(
            env,
            "SELECT count(*) FROM calls WHERE role='backend' AND version=3 AND billed=300000",
        )
        == "1"
    )
    sql(
        env,
        """INSERT INTO runs(tenant,project,id,issue,revision,owner,pins,plan,cap,seq,snapshot)
          SELECT tenant,project,'probe',issue,revision,owner,pins,plan,1000000,1,'{"phase":"building"}'
          FROM runs LIMIT 1""",
    )

    def reserve(i, tool="sandbox.patch"):
        return json.loads(
            sql(
                env,
                f"SELECT reserve_call('probe','task-{i}','backend','{tool}')",
                "factorium_broker",
            )
        )

    assert reserve(0, "publish")["error"] == "denied"
    with ThreadPoolExecutor(10) as pool:
        replies = list(pool.map(reserve, range(10)))
    winners = [i for i, r in enumerate(replies) if r.get("status") == "reserved"]
    assert len(winners) == 2 and sum(r.get("error") == "budget" for r in replies) == 8
    i = winners[0]
    assert reserve(i)["status"] == "reserved"
    assert reserve(i, "repo.read")["error"] in ("conflict", "denied")

    def finish(cost):
        return sql(
            env,
            f"SELECT settle_call('probe','task-{i}',{cost},'proof')",
            "factorium_broker",
        )

    assert (
        finish(500001) == "f"
        and finish(300000) == "t"
        and finish(300000) == "t"
        and finish(200000) == "f"
    )
    assert reserve(99)["error"] == "budget"
    sql(env, "UPDATE calls SET deadline=now()-interval '1 second' WHERE id='probe'")
    assert reserve(winners[1])["error"] == "uncertain"
    assert (
        sql(env, "SELECT sum(coalesce(billed,maximum)) FROM calls WHERE id='probe'")
        == "800000"
    )
    print(
        "PASS F08 scoped broker, ten contenders, two reservations, timeout hold and exact settlement",
        flush=True,
    )


def discovery(env, operator, viewer, run):
    normal = request(env, ROOT + "/runs/" + run, cookie=viewer)
    assert [x["role"] for x in normal["discovery"]] == [
        "intake",
        "market",
        "research",
        "feasibility",
        "product",
    ]
    assert all(x["citations"] and x["status"] == "pass" for x in normal["discovery"])
    assert normal["discovery"][-1]["payload"]["acceptance"] == ["AC3"]
    for case in ("disputed", "missing"):
        body = dict(expected=1, key=case, reason="Test evidence", evidence=case)
        run_id = request(env, ROOT + "/runs", body, operator, 202)["id"]
        blocked = wait_phase(env, ROOT + "/runs/" + run_id, viewer, "blocked")
        assert not blocked["subject"] and not blocked["patches"]
        brief = blocked["discovery"][-1]
        assert (
            brief["owner"] == "fixture_product_owner" and brief["status"] == "blocked"
        )
        assert case in brief["questions"][0] and not brief.get("answer")
        assert not any(e["kind"] == "building" for e in blocked["events"])
        assert blocked["cost"]["settled"] == 1500000
        assert (
            sql(
                env,
                f"SELECT count(*) FROM audit WHERE action='discovery.escalated' AND detail->>'run'='{run_id}'",
            )
            == "1"
        )
    print(
        "PASS F09 cited brief, disputed and missing claims routed before engineering",
        flush=True,
    )


def runner(env, run, viewer, folder):
    state = request(env, ROOT + "/runs/" + run, cookie=viewer)
    assert (
        subprocess.check_output(
            ["target/debug/factorium-experiment", "replay", run],
            env=env,
            text=True,
            timeout=30,
        ).strip()
        == "compatible"
    )
    assert state["cost"] == dict(cap=15000000, settled=5700000, reserved=0)
    assert state["eligible"]
    manifest = state["manifest"]
    assert manifest["verdict"] == "pass" and manifest["egress"] == "denied"
    assert manifest["verifier"] == "automation" and len(manifest["images"]) == 2
    assert "CANARY" not in json.dumps(state) and "[redacted]" in manifest["log"]
    assert hashlib.sha256(manifest["patch"].encode()).hexdigest() == manifest["digest"]
    assert (
        sql(
            env,
            "SELECT count(distinct snapshot->'manifest'->>'digest') FROM runs WHERE snapshot->>'phase'='waiting'",
        )
        == "1"
    )
    assert (
        sql(env, "SELECT count(*) FROM calls WHERE role='automation' AND billed=300000")
        == "2"
    )
    tree = folder / "apply"
    (tree / "fixture").mkdir(parents=True)
    for name in ["import.rs", "retry.tsx"]:
        (tree / "fixture" / name).write_bytes(Path("fixtures/base", name).read_bytes())
    subprocess.run(
        ["git", "apply", "--whitespace=error", "-"],
        input=manifest["patch"].encode(),
        cwd=tree,
        check=True,
    )
    for artifact in manifest["files"]:
        assert (
            hashlib.sha256((tree / artifact["path"]).read_bytes()).hexdigest()
            == artifact["sha256"]
        )
    assert not subprocess.check_output(
        [
            "docker",
            "--host",
            "unix:///var/run/docker.sock",
            "ps",
            "-aq",
            "--filter",
            "label=factorium.job=" + run,
        ]
    ).strip()
    print(
        "PASS F10 reproducible patch, external reapply, isolated tests, egress denial, redaction and cleanup",
        flush=True,
    )


def test(env, folder):
    deliver(env)
    operator = login(env, "operator")
    viewer = login(env, "viewer")
    run = start(env, operator)
    wait_phase(env, ROOT + "/runs/" + run, viewer, "waiting")
    discovery(env, operator, viewer, run)
    registry(env, operator, viewer, run)
    budget(env, viewer, run)
    runner(env, run, viewer, folder)
    discovery_id = phase4.test(env, operator, viewer, run)
    browser = dict(
        os.environ,
        FACTORIUM_PORT=env["FACTORIUM_PORT"],
        RUN=run,
        DISCOVERY=discovery_id,
        EDITOR=identity(env, "editor"),
        REVIEWER=identity(env, "maintainer"),
    )
    subprocess.run(["node", "apps/console/phase3.mjs"], env=browser, check=True)


def main():
    binary = "target/debug/factorium"
    with tempfile.TemporaryDirectory(dir="/tmp", prefix="fctr3-") as temp, cluster(
        Path(temp)
    ) as env:
        folder = Path(temp)
        grpc = port()
        env["FACTORIUM_TEMPORAL_PORT"] = str(grpc)
        for _ in range(2):
            subprocess.run([binary, "migrate"], env=env, check=True)
        server = [
            os.getenv("TEMPORAL_CLI", ".factorium/bin/temporal"),
            "server",
            "start-dev",
            "--headless",
            "--ip",
            "127.0.0.1",
            "--port",
            str(grpc),
            "--db-filename",
            folder / "history.db",
        ]
        worker = ["target/debug/factorium-experiment", "worker", folder / "effects.db"]
        with process(server, env, subprocess.DEVNULL) as temporal:
            await_port(temporal, grpc)
            with process(worker, env, None), process(
                [binary, "serve"], env, None
            ) as app:
                await_port(app, int(env["FACTORIUM_PORT"]))
                test(env, folder)


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Enable assertions")
    now = time.monotonic()
    main()
    print(f"Phase 3 checks completed in {time.monotonic()-now:.2f}s")
