"""Managed fixture tests for Phase 5. No external connectors."""
import os
import tempfile
import subprocess
import time
from pathlib import Path
from phase2 import ROOT, cluster, deliver, start, wait_phase, request, login, sql
from test_phase1 import port, process, await_port


def test(env, folder, app):
    deliver(env)
    op, editor, reviewer, admin, viewer = [
        login(env, x) for x in ("operator", "editor", "maintainer", "admin", "viewer")
    ]
    run = start(env, op)
    url = ROOT + "/runs/" + run
    before = wait_phase(env, url, viewer, "waiting")
    path = url + "/experiment"

    def send(action, key, version, who=op, status=200, **kw):
        return request(
            env, path, dict(action=action, key=key, version=version, **kw), who, status
        )

    assert request(env, path, cookie=viewer)["state"] == "disabled"
    send("propose", "denied", 0, viewer, 403)
    plan = send("propose", "proposal", 0)
    send("approve", "self", 1, op, 403)
    sql(env, "UPDATE runs SET cap=6000000")
    send("approve", "low", 1, reviewer, 409)
    sql(env, "UPDATE runs SET cap=15000000")
    frozen = send("approve", "approved", 1, reviewer)
    assert frozen["state"] == "running" and plan["plan"] == frozen["plan"]
    assert request(env, url, cookie=op)["cost"]["reserved"] == 3000000
    one = send("advance", "pair1", 2)
    assert one == send("advance", "pair1", 2)
    send("advance", "old", 2, op, 409)
    app.kill()
    app.wait()
    with process(["target/debug/factorium", "serve"], env, None) as new:
        await_port(new, int(env["FACTORIUM_PORT"]))
        assert request(env, path, cookie=op) == one
        for i in range(3, 7):
            end = send("advance", f"trial-{i}", i)
        assert (
            end["choice"] == "indexed"
            and end["variants"]["shortcut"]["reason"] == "AC3 failed"
        )
        assert len(end["samples"]) == 5 and end["spent"] == 3000000
        after = request(env, url, cookie=op)
        assert after["cost"]["settled"] == before["cost"]["settled"] + 3000000
        assert (
            after["eligible"]
            and after["subject"] == before["subject"]
            and not after.get("receipt")
        )
        print(
            "PASS F17 shared cap, approval, restart, trial replay, AC3 rejection and recommendation",
            flush=True,
        )
        imp = url + "/improvement"

        def edit(action, version, actor=reviewer, status=200, **other):
            return request(
                env,
                imp,
                dict(
                    action=action,
                    key="improve-" + action + str(version) + str(status),
                    version=version,
                    **other,
                ),
                actor,
                status,
            )

        edit("propose", 0, editor, 422, source="holdout")
        proposal = edit("propose", 0, editor)
        assert proposal["evaluation"]["trials"] == 9 and proposal["state"] == "review"
        edit("shadow", 1, editor, 403)
        edit("promote", 1, reviewer, 409)
        assert edit("shadow", 1)["shadow"]["failures"] == 0
        pin = edit("canary", 2)["pin"]
        edit("promote", 3, reviewer, 409)

        def trial(key, pin):
            rid = request(
                env,
                ROOT + "/runs",
                dict(key=key, reason="AC3 trial", expected=1, cohort=pin),
                op,
                202,
            )["id"]
            v = wait_phase(env, ROOT + "/runs/" + rid, op, "waiting")
            assert not v["eligible"] and v["plan"]["inputs"]["correction"] == pin
            assert any(
                ref["reason"] == "correction"
                for c in v["contexts"]
                for ref in c["refs"]
            )
            return rid

        affected = trial("trial", pin)
        rollback = edit("safety", 3)
        assert rollback["state"] == "revoked" and rollback["affected"] == [affected]
        parked = request(env, ROOT + "/runs/" + affected, cookie=op)
        assert parked["control"] == "paused" and not parked["eligible"]
        assert request(env, url, cookie=op)["plan"] == before["plan"]
        request(
            env,
            ROOT + "/runs",
            dict(key="retired", expected=1, reason="old", cohort=pin),
            op,
            409,
        )
        edit("propose", 4, editor)
        edit("shadow", 5)
        second = edit("canary", 6)["pin"]
        assert pin != second
        safe = trial("trial2", second)
        assert edit("promote", 7)["state"] == "active"
        assert request(env, ROOT + "/runs/" + safe, cookie=op)["eligible"]
        assert edit("restore", 8)["state"] == "restored"
        assert request(env, ROOT + "/runs/" + safe, cookie=op)["eligible"]
        print(
            "PASS F18 holdout rejection, shadow, isolated canary, safety stop, promotion and restore",
            flush=True,
        )
        docs = url + "/documents"
        original = request(env, docs, cookie=viewer)
        assert (
            original["manifest"]["candidate"] == 5
            and original["history"][0]["candidate"] == 4
        )

        def doc(action, version, actor, status=200, **extra):
            return request(
                env,
                docs,
                dict(
                    action=action,
                    key=f"doc-{action}-{version}-{status}",
                    version=version,
                    **extra,
                ),
                actor,
                status,
            )

        stale = doc("revise", 2, editor)
        assert stale["state"] == "stale"
        gate = ROOT + "/gates/" + run + "/decisions"

        def approve(digest, status):
            v = request(env, url, cookie=reviewer)
            request(
                env,
                gate,
                dict(
                    key="signed-docs",
                    action="approve",
                    expected=v["version"],
                    reason="Reviewed candidate and docs",
                    subject=v["subject"],
                    documents=digest,
                ),
                reviewer,
                status,
            )

        approve(original["digest"], 409)
        doc("verify", 3, editor, 403)
        checked = doc("verify", 3, reviewer)
        assert (
            checked["state"] == "verified" and checked["digest"] != original["digest"]
        )
        approve(original["digest"], 409)
        approve(checked["digest"], 202)
        wait_phase(env, url, viewer, "completed")
        proof = dict(
            release="fixture-5",
            candidate=before["manifest"]["digest"],
            digest=checked["digest"],
        )
        doc("deploy", 4, op, 409, **dict(proof, candidate="wrong"))
        doc("deploy", 4, op, **proof)
        doc("publish", 5, admin, 409, **dict(proof, digest="wrong"))
        doc("publish", 5, admin, 409, **dict(proof, release="wrong"))
        published = doc("publish", 5, admin, **proof)
        rolled = doc("rollback", 6, op, **proof)
        assert (
            rolled["published"] == published["published"] and rolled["state"] == "stale"
        )
        assert len(rolled["history"]) == 7 and rolled["correction"] == "docs"
        print(
            "PASS F19 stale examples, isolated retest, G3 digest, publication mismatch and rollback",
            flush=True,
        )
        subprocess.run(
            ["node", "apps/console/phase5.mjs"],
            env=dict(
                os.environ, FACTORIUM_PORT=env["FACTORIUM_PORT"], RUN=run, COOKIE=op
            ),
            check=True,
        )


def main():
    binary = "target/debug/factorium"
    with tempfile.TemporaryDirectory(dir="/tmp", prefix="fctr5-") as temp, cluster(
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
                test(env, folder, app)


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Enable assertions")
    now = time.monotonic()
    main()
    print(f"Phase 5 checks completed in {time.monotonic()-now:.2f}s")
