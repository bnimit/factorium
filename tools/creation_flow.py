"""Offline creation regressions. Isolated temporary databases and fictional identities only."""
import argparse
import base64
import concurrent.futures
import hashlib
import json
import os
import shutil
import subprocess
import tempfile
import time
from pathlib import Path

from agent_flow import Stream, Trial, uid
from phase6 import fixture, sql
from test_phase1 import process, await_port, port

CASES = """stale_quote isolated_build lost_reply voice_control grounded_scope design_contract
planned_work original_app false_green stale_copy portable_build evidence_chain""".split()


def signed(key, claims):
    def encode(v):
        return base64.urlsafe_b64encode(v).rstrip(b"=")

    message = b".".join(
        encode(json.dumps(v).encode()) for v in [dict(alg="RS256", typ="JWT"), claims]
    )
    signature = subprocess.check_output(
        ["openssl", "dgst", "-sha256", "-sign", key], input=message
    )
    return (message + b"." + encode(signature)).decode()


def stale_quote(t):
    t.prepare()
    root = t.root + "/creations"
    t.api(root, {}, status=404)
    with tempfile.TemporaryDirectory() as folder:
        key = Path(folder) / "review.pem"
        subprocess.run(
            ["openssl", "genrsa", "-out", key, "2048"],
            check=True,
            stderr=subprocess.DEVNULL,
        )
        pub = subprocess.check_output(
            ["openssl", "rsa", "-pubout", "-in", key], stderr=subprocess.DEVNULL
        ).decode()
        policy = dict(
            provider="openai",
            trial=uid(),
            review_key=pub,
            binding=uid(),
            limit=70000,
            calls=4,
        )
        t.policy["products"]["creation"] = policy
        t.restart()

        def create(path=root):
            return dict(
                command_id=uid(),
                expected_revision=t.revision,
                note_ref=path.split("/")[-2],
                mode="offline",
            )

        def command(r, action, **kw):
            return dict(
                command_id=uid(),
                expected_seq=r["sequence"],
                subject_digest=r["subject"],
                action=action,
                **kw,
            )

        def approve(r, **kw):
            claims = dict(
                iss="creation-review",
                aud="offline",
                trial=policy["trial"],
                subject=r["subject"],
                exp=int(time.time()) + 180,
                iat=int(time.time()),
            )
            claims.update(kw)
            return command(r, "approve", proof=signed(key, claims))

        def worker(action="next", status=200, **kw):
            return t.api(
                "/v1/products/creation-worker",
                dict(action=action, **kw),
                "turn-worker",
                status,
            )

        if t.args.browser:
            from agent_flow import browser

            browser(t, "creation")
        req = create()
        r = t.api(root, req)
        path = root + "/" + r["run"]
        assert r == t.api(root, req) and r["state"] == "waiting"
        t.api(root, dict(req, note_ref=uid()), status=409)
        t.api(root, create(), status=409)
        t.api(path, role="admin", status=403)
        t.api("/v1/products/" + uid() + "/creations/" + r["run"], status=404)
        t.api(path + "/commands", approve(r), status=403)
        t.api(path + "/commands", command(r, "approve"), "reviewer", 403)
        for changes in [
            dict(subject="0" * 64),
            dict(trial=uid()),
            dict(exp=1),
            dict(aud="live"),
        ]:
            t.api(path + "/commands", approve(r, **changes), "reviewer", 403)
        t.api(
            path + "/commands",
            command(
                r,
                "approve",
                proof=signed(
                    t.tmp / "identity.pem",
                    dict(
                        iss="creation-review",
                        aud="offline",
                        trial=policy["trial"],
                        subject=r["subject"],
                        iat=int(time.time()),
                        exp=int(time.time()) + 120,
                    ),
                ),
            ),
            "reviewer",
            403,
        )
        assert not worker()["run"]
        auth = approve(r)
        ready = t.api(path + "/commands", auth, "reviewer")
        assert ready == t.api(path + "/commands", auth, "reviewer")
        assert ready["reserved"] > 35000
        t.api(path + "/commands", approve(r), "reviewer", 409)
        first = worker()
        t.restart()
        assert worker() == first
        worker("dispatch", 409, run=first["run"], lease=uid())
        sql(t.pg, "UPDATE creation_outbox SET deadline=now()-interval '1 minute'")
        second = worker()
        assert second["lease"] != first["lease"]
        worker("dispatch", 409, **first)
        import product_runner

        p = port()
        with process(
            [
                shutil.which("temporal") or ".factorium/bin/temporal",
                "server",
                "start-dev",
                "--headless",
                "--ip",
                "127.0.0.1",
                "--port",
                str(p),
            ],
            dict(os.environ),
            subprocess.DEVNULL,
        ) as temporal:
            await_port(temporal, p)
            assert (
                product_runner.once(
                    worker, p, "target/debug/factorium-experiment", creation=True
                )
                == "blocked"
            )
        assert worker("dispatch", **second)["state"] == "blocked"
        assert t.api(path)["reserved"] == 0
        events = t.api(path + "/events?after=1")["events"]
        assert [e["sequence"] for e in events] == [2, 3]
        assert "Sort books" not in json.dumps(events)
        assert not sql(t.pg, "SELECT run FROM creation_runs", "pilot_api")
        # Force the final audit write to fail and verify rollback, including the outbox.
        r = t.api(root, create())
        path = root + "/" + r["run"] + "/commands"
        auth = approve(r)
        sql(
            t.pg,
            "ALTER TABLE pilot_audit ADD CONSTRAINT audit_fault CHECK(event <> 'creation.offline') NOT VALID",
        )
        t.api(path, auth, "reviewer", 503)
        sql(t.pg, "ALTER TABLE pilot_audit DROP CONSTRAINT audit_fault")
        assert not worker()["run"]
        other = t.api(
            "/v1/products",
            dict(
                action="create",
                note="Synthetic other note",
                goal="Sort games",
                excluded="No sync",
                command_id=uid(),
                expected_revision=0,
            ),
        )
        other_root = "/v1/products/" + other["id"] + "/creations"
        second_run = t.api(other_root, create(other_root))

        def race(item):
            try:
                return t.api(*item)
            except AssertionError as e:
                assert e.args[0][1:] == (409, 200)
                return None

        with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
            attempts = list(
                pool.map(
                    race,
                    [
                        (path, auth, "reviewer"),
                        (
                            other_root + "/" + second_run["run"] + "/commands",
                            approve(second_run),
                            "reviewer",
                        ),
                    ],
                )
            )
            assert sum(bool(v) for v in attempts) == 1
            win = next(v for v in attempts if v)
            win_path = "/v1/products/" + win["product"] + "/creations/" + win["run"]
            lease = worker()
            list(
                pool.map(
                    race,
                    [
                        (win_path + "/commands", command(win, "cancel")),
                        (
                            "/v1/products/creation-worker",
                            dict(action="dispatch", **lease),
                            "turn-worker",
                        ),
                    ],
                )
            )
            assert t.api(win_path)["state"] in ("cancelled", "blocked")
        assert not worker()["run"]
        loser = second_run if win["run"] == r["run"] else r
        cmd = (
            "/v1/products/"
            + loser["product"]
            + "/creations/"
            + loser["run"]
            + "/commands"
        )
        win = t.api(cmd, approve(loser), "reviewer")
        held = t.api(cmd, command(win, "hold"), "reviewer")
        assert not worker()["run"] and held["held"] == held["maximum"]
        t.restart()
        t.api(cmd, command(held, "cancel"), status=409)
        t.api(
            cmd,
            command(held, "reconcile", amount=1, proof=auth["proof"]),
            "reviewer",
            403,
        )
        digest = hashlib.sha256(
            json.dumps(["settle", held["subject"], 1], separators=(",", ":")).encode()
        ).hexdigest()
        proof = approve(held, subject=digest)["proof"]
        settle = command(held, "reconcile", amount=1, proof=proof)
        assert t.api(cmd, settle, "reviewer")["settled"] == 1
        assert t.api(cmd, settle, "reviewer")["held"] == 0
        if t.args.faults:
            r = t.api(root, create())
            path = root + "/" + r["run"] + "/commands"
            review = approve(r)
            t.api(path, review, "reviewer")
            stale = worker()
            t.policy["reviewer"] = "replacement"
            t.restart()
            t.api(path, review, "reviewer", 403)
            assert worker("dispatch", **stale)["state"] == "cancelled"
            assert t.api(root + "/" + r["run"])["reserved"] == 0
            t.policy["products"].pop("creation")
            t.restart()
            t.api(root, create(), status=404)
            # No supported deployment uses a role-switching local session for creation.
            t.policy["products"]["creation"] = policy
            t.policy["discovery"]["sessions"] = True
            (t.tmp / "policy.json").write_text(json.dumps(t.policy))
            from phase6 import APP

            assert (
                subprocess.run(
                    [APP, "migrate"], env=t.cfg, stderr=subprocess.DEVNULL
                ).returncode
                != 0
            )
        assert not sql(t.pg, "SELECT digest FROM pilot_jobs")
        assert not Stream.calls
        print("PASS trial admission, lease recovery and disabled dispatch")


def main():
    if any(
        os.environ.get(name)
        for name in (
            "OPENAI_API_KEY",
            "ANTHROPIC_API_KEY",
            "OPENROUTER_API_KEY",
            "PILOT_EVALUATION",
            "PILOT_DIR",
            "DATABASE_URL",
        )
    ):
        raise SystemExit(
            "Use an offline environment without provider or pilot credentials"
        )
    if not __debug__:
        raise SystemExit("Enable assertions")
    parser = argparse.ArgumentParser()
    g = parser.add_mutually_exclusive_group(required=True)
    g.add_argument("--case", choices=CASES)
    g.add_argument("--through", choices=[f"F{i}" for i in range(81, 81 + len(CASES))])
    g.add_argument("--all", action="store_true")
    parser.add_argument("--browser", action="store_true")
    parser.add_argument("--faults", action="store_true")
    args = parser.parse_args()
    pending = False
    for case in (
        [args.case]
        if args.case
        else CASES[: int(args.through[1:]) - 80 if args.through else None]
    ):
        if case == "stale_quote":
            with fixture(remote=Stream) as f:
                trial = Trial(*f)
                trial.args = args
                try:
                    stale_quote(trial)
                finally:
                    trial.close()
        elif case == "isolated_build":
            from test_creation_worker import exercise

            exercise(args)
        elif case in (
            "voice_control",
            "grounded_scope",
            "design_contract",
            "planned_work",
            "original_app",
            "false_green",
            "stale_copy",
            "portable_build",
        ):
            from creator_checks import exercise

            exercise(case, args)
        elif case == "evidence_chain":
            from test_creation_evidence import evidence_chain

            evidence_chain()
        elif case == "lost_reply":
            from test_creation_evidence import failures, journey, crash_boundaries

            failures()
            if args.faults:
                crash_boundaries()
            if args.browser:
                journey()
        else:
            pending = True
            print("PENDING", case)
    if pending:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
