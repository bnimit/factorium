"""Offline trial checks. No provider binding, external endpoint or live switch."""
import argparse
import json
import os
import subprocess
import time
from uuid import uuid4

import creation_worker as worker
from phase6 import fixture
from product_runner import canonical, sha
from test_creation_evidence import DEBUG, RELEASE, Experiment, Destination, pin
from test_creation_worker import exercise


CHECKS = {
    "isolation": "isolation",
    "retention": "isolation",
    "stop_drill": "operator",
    "cleanup": "builder",
    "verification": "verifier",
    "restore": "reproducer",
    "authority": "custodian",
}


def scope_for(t):
    return dict(
        schema="trial.scope.v2",
        kind="module",
        origin="fixture",
        module_scope=t.pin,
        tenant="team",
        project="widgets",
        product=str(uuid4()),
        actors={name: str(uuid4()) for name in t.keys},
        binding_generation=3,
        revocation_epoch=5,
        policy=sha(b"offline policy"),
        images=worker.IMAGES,
        host=sha(b"worker"),
        restore_host=sha(b"second"),
        artifact=sha(b"sealed practice archive"),
        tools=[],
        disclosure=["brief", "source", "change"],
        issued_ms=t.scope["issued"] * 1000,
        expires_ms=t.scope["expires"] * 1000,
    )


def provision(t, scope):
    subject = pin(scope)
    grant = worker.sign(t.keys["custodian"][0], scope)
    (t.root / "trial.json").write_bytes(canonical(grant))
    (t.root / "active-trial").write_text(subject)
    for check, role in CHECKS.items():
        statement(t, scope, check, role)


def statement(t, scope, check, role, **changes):
    now = int(time.time() * 1000)
    payload = dict(
        schema="trial.check.v2",
        scope=pin(scope),
        check=check,
        passed=True,
        issued_ms=now,
        expires_ms=now + 55000 if check == "authority" else scope["expires_ms"],
        proof=sha(check.encode()),
    )
    payload.update(changes)
    signed = worker.sign(t.keys[role][0], payload)
    (t.root / (check + ".json")).write_bytes(canonical(signed))


def read(t, blocker=None):
    p = subprocess.run(
        [DEBUG, "trial-readiness", t.root], env=t.env, capture_output=True, timeout=10
    )
    assert p.returncode == 0 and p.stdout, "missing read-only readiness report"
    report = json.loads(p.stdout)
    assert report["dispatch"] is False and report["origin"] == "fixture"
    assert not Destination.responses
    if blocker:
        assert report["status"] == "blocked" and blocker in report["blockers"], report
    else:
        assert report["status"] == "verified" and not report["blockers"], report
        assert report["checks"]["restore"]["role"] == "reproducer"
        assert report["checks"]["authority"]["expires_ms"] <= report["expires_ms"]
    return report


def readiness(args):
    with fixture(remote=Destination) as f:
        t = Experiment(f)
        s = scope_for(t)
        read(t, "scope")
        provision(t, s)
        # A report needs no private gateway signing key.
        (t.root / "gateway.pem").unlink()
        read(t)
        for check, role in CHECKS.items():
            (t.root / (check + ".json")).unlink()
            read(t, check)
            statement(t, s, check, role, passed=False)
            read(t, check)
            statement(t, s, check, role, expires_ms=int(time.time()) - 1)
            read(t, check)
            statement(t, s, check, role)
        statement(t, s, "restore", "reproducer", issued_ms=1, expires_ms=2)
        read(t, "restore")
        statement(t, s, "restore", "operator")
        read(t, "restore")
        statement(t, s, "restore", "reproducer")
        statement(
            t,
            s,
            "authority",
            "custodian",
            issued_ms=s["issued_ms"],
            expires_ms=s["expires_ms"],
        )
        read(t, "authority")
        for edit in [
            dict(origin="live"),
            dict(actors=s["actors"] | {"reproducer": s["actors"]["operator"]}),
            dict(expires_ms=t.scope["expires"]),
            dict(issued_ms=t.scope["issued"]),
            dict(restore_host=s["host"]),
            dict(images=worker.IMAGES | {"builder": "wrong"}),
            dict(module_scope=sha(b"different assignment")),
            dict(tools=["shell"]),
        ]:
            provision(t, s | edit)
            read(t, "scope")
        provision(t, s)
        (t.root / "active-trial").write_text("revoked")
        read(t, "authority")
        (t.root / "active-trial").write_text(pin(s))
        (t.root / "STOP").touch()
        read(t, "authority")
        (t.root / "STOP").unlink()
        (t.root / "STOP").symlink_to("missing")
        read(t, "authority")
        (t.root / "STOP").unlink()
        (t.root / "QUARANTINE").touch()
        read(t, "cleanup")
        (t.root / "QUARANTINE").unlink()
        read(t)
        (t.root / "reproducer.pub").write_bytes(t.trust["operator"].read_bytes())
        read(t, "module")
        # Never probe a real environment with a test root.
        result = subprocess.run(
            [RELEASE, "trial-readiness", t.root],
            env=t.env,
            capture_output=True,
            timeout=10,
        )
        assert result.returncode and not result.stdout
    exercise(args)
    print("PASS signed readiness, revocation, isolation, restore and closed dispatch")


def main():
    parser = argparse.ArgumentParser()
    cases = {"readiness": readiness}
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--case", choices=cases)
    group.add_argument("--all", action="store_true")
    parser.add_argument("--browser", action="store_true")
    parser.add_argument("--faults", action="store_true")
    args = parser.parse_args()
    if not __debug__ or any(
        k.startswith(("PILOT_", "OPENAI_", "ANTHROPIC_", "OPENROUTER_"))
        for k in os.environ
    ):
        parser.error(
            "use an isolated environment with no provider settings and assertions enabled"
        )
    for name, run in cases.items():
        if args.all or args.case == name:
            run(args)


if __name__ == "__main__":
    main()
