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
        import json

        sample = ROOT + "/runs/r42/investigation"

        def case(who, action, status=200, path=sample, **params):
            return request(env, path, dict(action=action, **params), who, status)

        def grant(path=sample, export=False):
            return case(admin, "open", path=path, purpose="retry", export=export)[
                "case"
            ]

        limited = grant()
        case(op, "export", 403, case=limited)
        ticket = grant(export=True)
        case(viewer, "search", 403, case=ticket)
        case(
            op,
            "search",
            403,
            path=sample.replace("visualizer-import-pilot", "private"),
            case=ticket,
        )
        case(op, "search", 403, path=url + "/investigation", case=ticket)
        report = case(op, "search", case=ticket)
        assert [e["seq"] for e in report["events"]] == list(range(117, 123))
        assert (
            report["events"][0]["evidence"] == "proof_17"
            and report["events"][-1]["receipt"] == "draft_42"
        )
        assert report["impact"] == "unknown" and not report["gaps"]
        decision = case(op, "search", case=ticket, query="G3")
        assert [e["seq"] for e in decision["events"]] == [121] and not decision["gaps"]
        case(admin, "hold", case=ticket)
        sql(env, "DELETE FROM evidence_objects WHERE run='r42' AND ref='proof_17'")
        assert (
            sql(
                env,
                "SELECT count(*) FROM evidence_objects WHERE run='r42' AND ref='proof_17'",
            )
            == "1"
        )
        case(admin, "release", case=ticket)
        sql(
            env,
            "DELETE FROM evidence_objects WHERE run='r42' AND ref='proof_17'; CREATE TABLE saved_receipt AS SELECT * FROM audit_queue WHERE entry->>'receipt'='draft_42'; DELETE FROM audit_queue WHERE entry->>'receipt'='draft_42'",
        )
        gap = case(op, "export", case=ticket)
        assert (
            "missing receipt" in gap["gaps"]
            and "expired or missing proof_17" in gap["gaps"]
        )
        sql(env, "INSERT INTO audit_queue SELECT * FROM saved_receipt")
        actual = url + "/investigation"
        real_ticket = grant(actual, True)
        request(
            env,
            gate,
            dict(
                key="spoof",
                action="approve",
                expected=1,
                reason="secret words",
                subject="private subject",
            ),
            reviewer,
            409,
        )
        actual_report = case(op, "export", path=actual, case=real_ticket)
        assert any(e["action"] == "receipt.confirmed" for e in actual_report["events"])
        assert any(
            e.get("candidate") == 4 and e.get("evidence") == "proof_17"
            for e in actual_report["events"]
        )
        assert actual_report["lineage"]["documentation"]["state"] == "stale"
        assert actual_report["lineage"]["documentation"]["published"]["revision"] == 3
        assert not actual_report["gaps"]
        assert "private subject" not in json.dumps(actual_report)
        assert "Reviewed candidate and docs" not in json.dumps(actual_report)
        assert sql(env, "SELECT count(*) FROM audit WHERE action='case.export'") == "2"
        sql(env, "UPDATE investigations SET expires=now() WHERE run='r42'")
        case(op, "export", 403, case=ticket)

        def forward(ok=True):
            p = subprocess.run(
                ["target/debug/factorium", "forward"], env=env, capture_output=True
            )
            assert (p.returncode == 0) == ok, p.stderr[:500]

        sql(env, "ALTER DATABASE factorium_archive ALLOW_CONNECTIONS false")
        forward(False)
        assert (
            int(sql(env, "SELECT count(*) FROM audit_queue WHERE delivered IS NULL"))
            > 0
        )
        sql(env, "ALTER DATABASE factorium_archive ALLOW_CONNECTIONS true")
        forward()
        count = sql(env, "SELECT count(*) FROM audit_queue")
        sql(env, "UPDATE audit_queue SET delivered=NULL")
        forward()
        assert (
            sql(
                env,
                "SELECT has_database_privilege('factorium_app','factorium_archive','CONNECT')",
            )
            == "f"
        )
        archived = subprocess.check_output(
            [
                "psql",
                "-XAtq",
                "-h",
                env["FACTORIUM_SOCKET"],
                "-U",
                "postgres",
                "-d",
                "factorium_archive",
                "-c",
                "SELECT count(*) FROM records",
            ],
            text=True,
        ).strip()
        assert (
            archived == count
            and sql(env, "SELECT count(*) FROM audit_queue WHERE delivered IS NULL")
            == "0"
        )
        print("Injecting audit write denial. SQLSTATE 42501 is expected.", flush=True)
        sql(env, "REVOKE INSERT ON audit FROM factorium_app")
        request(
            env,
            ROOT,
            dict(key="unlogged", reason="denied", open=False, expected=1),
            admin,
            500,
        )
        assert request(env, ROOT, cookie=op)["open"]
        subprocess.run(
            ["target/debug/factorium", "emergency-stop"], env=env, check=True
        )
        assert not request(env, ROOT, cookie=op)["open"]
        sql(env, "GRANT INSERT ON audit TO factorium_app")
        forward()
        assert (
            sql(env, "SELECT count(*) FROM audit WHERE action='emergency.stop'") == "1"
        )
        return_ticket = grant(export=True)
        print(
            "PASS F20 cases, gaps, redaction, expiry, archive replay, fail-closed and independent stop",
            flush=True,
        )
        subprocess.run(
            ["node", "apps/console/phase5.mjs"],
            env=dict(
                os.environ,
                FACTORIUM_PORT=env["FACTORIUM_PORT"],
                RUN=run,
                COOKIE=op,
                TICKET=return_ticket,
                CURRENT_CASE=real_ticket,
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
