"""Offline trial checks. No provider binding, external endpoint or live switch."""
import argparse
import json
import os
import subprocess
import sys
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


def exact_request(args):
    for mode in ["ok", "bad", "redirect", "oversize"] if args.faults else ["ok"]:
        reviewed_case(mode)


def reviewed_case(mode):
    from agent_flow import Stream
    from test_creation_evidence import BRIEF, BLANK
    from concurrent.futures import ThreadPoolExecutor
    from phase6 import sql

    class Peer(Destination):
        def do_POST(self):
            if mode not in ("redirect", "oversize"):
                super().do_POST()
                return
            Stream.calls.append(
                json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            )
            if mode == "redirect":
                self.send_response(307)
                self.send_header("Location", "/unexpected")
                self.end_headers()
            else:
                self.send_response(200)
                self.send_header("Content-Type", "text/event-stream")
                self.end_headers()
                self.wfile.write(b"x" * 262145)

    with fixture(remote=Peer) as f:
        t = Experiment(f)
        Stream.mode = mode
        s = scope_for(t)
        provision(t, s)
        data = dict(brief=BRIEF, prior="", change="")

        def call(msg, fail=False):
            p = subprocess.run(
                [DEBUG, "trial-review", t.root],
                env=t.env,
                input=canonical(msg),
                capture_output=True,
                timeout=15,
            )
            if fail:
                assert p.returncode and not p.stdout and BRIEF.encode() not in p.stderr
                return
            assert p.returncode == 0, "reviewed turn unavailable"
            return json.loads(p.stdout)

        def preview(role):
            auth = worker.sign(
                t.keys[role][0], ["trial-preview", pin(s), role, pin(data)]
            )
            return call(dict(action="preview", role=role, input=data, access=auth))

        a = preview("operator")
        assert a == preview("reviewer")
        quote = a["quote"]
        review = quote["review"]
        assert review["request"] == pin(a["body"]) == quote["request"]
        assert review["scope"] == pin(s) and review["project"] == s["project"]
        assert review["approver"] == s["actors"]["reviewer"]
        assert (
            review["permitted_files"] == ["app.mjs"]
            and review["maximum"] == quote["maximum"]
        )
        approvals = {
            role: worker.sign(
                t.keys[role][0], dict(action="send", role=role, quote=quote)
            )
            for role in ("operator", "reviewer")
        }
        baseline = worker.sign(
            t.keys["verifier"][0],
            dict(
                schema="module.baseline.v1",
                scope=t.pin,
                stage=0,
                base=sha(BLANK.encode()),
                suite=t.scope["suites"][0],
                passed=False,
            ),
        )
        reserve = dict(action="reserve", input=data, baseline=baseline, **approvals)
        call(reserve | {"reviewer": approvals["operator"]}, True)
        for field, value in [
            ("model", "changed"),
            ("prompt", sha(b"other")),
            ("tariff", sha(b"other")),
            ("endpoint", "https://example.invalid"),
            ("expires_ms", 1),
            ("binding_generation", 4),
            ("permitted_files", ["all"]),
            ("project", "elsewhere"),
        ]:
            wrong = quote | {"review": review | {field: value}}
            sig = worker.sign(
                t.keys["reviewer"][0], dict(action="send", role="reviewer", quote=wrong)
            )
            call(reserve | {"reviewer": sig}, True)
        lease = call(reserve)["lease"]
        dispatch = dict(action="dispatch", input=data, lease=lease)
        if mode != "ok":
            rejected = call(dispatch)
            receipt = worker.checked(t.trust["gateway"], rejected["receipt"])
            assert receipt["outcome"] == "uncertain" and receipt["micros"] is None
            assert receipt["effect"] == lease and receipt["subject"] == pin(review)
            assert rejected["held"] == review["maximum"]
            call(dispatch, True)
            assert Stream.calls == [a["body"]]
            assert sql(t.pg, "SELECT state FROM module_attempt") == "held"
            print("PASS one held exposure after", mode)
            return
        call(dispatch | {"input": data | {"brief": "new note"}}, True)
        for edit in [
            dict(binding_generation=9),
            dict(project="different"),
            dict(revocation_epoch=6),
        ]:
            provision(t, s | edit)
            call(dispatch, True)
        provision(t, s)
        (t.root / "STOP").touch()
        call(dispatch, True)
        (t.root / "STOP").unlink()
        assert not Stream.calls

        # Two CLI processes race the same durable effect.
        def race(_):
            return subprocess.run(
                [DEBUG, "trial-review", t.root],
                env=t.env,
                input=canonical(dispatch),
                capture_output=True,
                timeout=15,
            )

        with ThreadPoolExecutor(2) as pool:
            results = list(pool.map(race, range(2)))
        assert sorted(p.returncode for p in results) == [0, 1]
        response = json.loads(next(p.stdout for p in results if p.returncode == 0))
        receipt = worker.checked(t.trust["gateway"], response["gateway"])["turn"]
        assert (
            receipt["schema"] == "trial.receipt.v2" and receipt["origin"] == "fixture"
        )
        assert receipt["effect"] == lease and receipt["subject"] == pin(review)
        assert receipt["response"] == pin(response["response"])
        assert receipt["provider_id"] == response["response"]["message_id"]
        assert receipt["micros"] == 150 and receipt["outcome"] == "received"
        assert Stream.calls == [a["body"]]
        call(dispatch, True)
        assert sql(t.pg, "SELECT state FROM module_attempt") == "held"
        assert len(Stream.calls) == 1
        # Settle against the provider receipt. The original source must not
        # authorize a new project or a change in the legacy rehearsal.
        t.last = a
        usage = t.usage(lease)
        call(dict(action="settle", usage=worker.sign(t.keys["usage"][0], usage)))
        data.update(
            prior=response["response"]["answer"]["next"], change="Count backwards"
        )
        preview("operator")
        s = s | {"project": "other-project"}
        provision(t, s)
        access = worker.sign(
            t.keys["operator"][0], ["trial-preview", pin(s), "operator", pin(data)]
        )
        call(dict(action="preview", role="operator", input=data, access=access), True)
        t.preview(change=True, fail=True)
        for cmd in [reserve, dispatch]:
            result = subprocess.run(
                [RELEASE, "trial-review"],
                env=t.env,
                input=canonical(cmd),
                capture_output=True,
                timeout=8,
            )
            assert result.returncode and not result.stdout
    print(
        "PASS exact request, dual review, stale permissions, single dispatch and receipt"
    )


class Reviewed(Experiment):
    command = "trial-review"

    def __init__(self, f):
        super().__init__(f)
        self.overlay = scope_for(self)
        provision(self, self.overlay)

    def prepare(self, change=False):
        from agent_flow import Stream
        from test_creation_evidence import source

        proposal = super().prepare(change)
        if not change:
            return proposal
        # Settlement and a legacy baseline alone do not prove acceptance.
        self.invoke(proposal, fail=True)
        stale = proposal["input"] | {"prior": source(False) + " "}
        access = worker.sign(
            self.keys["operator"][0],
            ["trial-preview", pin(self.overlay), "operator", pin(stale)],
        )
        self.invoke(
            dict(action="preview", role="operator", input=stale, access=access), True
        )

        passed = dict(
            schema="trial.change.v2",
            subject=pin(self.last["quote"]),
            acceptance=self.acceptance,
            suite=self.scope["suites"][0],
            passed=True,
        )

        def signed(**edits):
            return proposal | {
                "baseline": worker.sign(self.keys["verifier"][0], passed | edits)
            }

        self.invoke(signed(passed=False), True)
        self.invoke(signed(subject=sha(b"earlier change")), True)
        self.invoke(
            signed(
                acceptance=worker.sign(
                    self.keys["operator"][0],
                    self.acceptance["payload"] | {"tree": sha(b"manual edit")},
                )
            ),
            True,
        )
        self.invoke(
            signed(
                acceptance=worker.sign(
                    self.keys["reviewer"][0], self.acceptance["payload"]
                )
            ),
            True,
        )
        assert len(Stream.calls) == 1
        return signed()


def module_pair(args):
    import creation_evidence as ev
    from test_creation_evidence import crash_boundaries, collect, denied
    from phase6 import sql

    with fixture(remote=Destination) as f:
        x = Reviewed(f)
        result = collect(x, replay=True)
        assert (
            sql(
                x.pg,
                "SELECT count(*) FROM module_attempt WHERE state='settled' AND settled=150",
            )
            == "2"
        )

        def host(role, host_id, names):
            return worker.sign(
                x.keys[role][0],
                dict(
                    schema="trial.host.v2",
                    scope=pin(x.overlay),
                    host=host_id,
                    export=pin(result["export"]),
                    runs={name: pin(result[name]) for name in names},
                ),
            )

        result["build_host"] = host(
            "builder", x.overlay["host"], ["starter", "initial", "change"]
        )
        result["replay_host"] = host(
            "reproducer", x.overlay["restore_host"], ["rebuild"]
        )
        active = x.root / "active"
        journal = x.root / "consumed.sqlite"

        def check(**edits):
            return ev.verify(
                result | edits,
                x.trust,
                active,
                journal,
                origin="loopback",
                reviewed=True,
            )

        first, second = result["turns"]
        # Fixture results cannot be promoted through the private verifier CLI.
        record = x.root / "record.json"
        record.write_bytes(canonical(result))
        rejected = subprocess.run(
            [
                sys.executable,
                "-B",
                "tools/creation_evidence.py",
                "--module-pair",
                "--record",
                record,
                "--sha256",
                pin(result),
                "--trust",
                x.root,
            ],
            env=x.env,
            capture_output=True,
            timeout=10,
        )
        assert (
            rejected.returncode == 2
            and not rejected.stdout
            and b"Unverified" in rejected.stderr
        )
        # Changing state through the old button cannot hide a new no-op.
        before, after = result["suites"]
        no_op = after | {
            "steps": [0, 0, "reload", 1, 0, "reload"],
            "bodies": ["0", "2", "4", "4", "4", "6", "6"],
        }
        denied(ev.check_pair, result | {"suites": [before, no_op]})
        denied(check, manual_edits=True)
        denied(check, turns=[first, first])
        denied(check, turns=[first, second | {"gateway": first["gateway"]}])
        denied(check, turns=[first, second | {"settlement": first["settlement"]}])
        denied(check, turns=[first, second | {"baseline": first["baseline"]}])
        denied(check, turns=[first, second | {"response": first["response"]}])
        event = second["gateway"]["payload"]
        for edit in (
            dict(micros=1),
            dict(origin="live"),
            dict(effect=first["gateway"]["payload"]["lease"]),
            dict(outcome="uncertain"),
        ):
            wrong = worker.sign(
                x.keys["gateway"][0], event | {"turn": event["turn"] | edit}
            )
            denied(check, turns=[first, second | {"gateway": wrong}])
        edited = result["export"]["files"].copy()
        edited["app.mjs"] += " "
        denied(check, export=result["export"] | {"files": edited})
        denied(check, replay_host=host("reproducer", x.overlay["host"], ["rebuild"]))
        denied(
            check,
            rebuild=result["rebuild"]
            | {"observation": result["change"]["observation"]},
        )
        (x.root / "QUARANTINE").touch()
        denied(check)
        (x.root / "QUARANTINE").unlink()
        (x.root / "active-trial").write_text(sha(b"revoked"))
        denied(check)
        (x.root / "active-trial").write_text(pin(x.overlay))
        assert not journal.exists()
        proof = check()
        assert (
            proof["micros"] == 300
            and proof["requests"] == 2
            and proof["origin"] == "loopback"
        )
        assert proof["tree"] == result["export"]["tree"] and proof[
            "trial_scope"
        ] == pin(x.overlay)
        review = proof.get("review")
        assert review, "The product reviewer cannot see costs for each verified turn"
        assert review["tariff"] == x.scope["tariff"]
        assert review["dispatch"] is False
        for source, measured in zip(result["turns"], review["turns"], strict=True):
            assert measured == {
                k: source["response"][k]
                for k in ("input_tokens", "output_tokens", "micros")
            }
        assert "message_id" not in json.dumps(review)
        denied(check)
        # A stored digest or settlement substituted after dispatch must not
        # produce another authenticated preview, even with the right source.
        statement(x, x.overlay, "authority", "custodian")
        x.preview(change=True)
        tree = result["turns"][0]["gateway"]["payload"]["tree"]
        sql(x.pg, "UPDATE module_attempt SET tree_digest=repeat('0',64) WHERE stage=0")
        x.preview(change=True, fail=True)
        sql(
            x.pg,
            f"UPDATE module_attempt SET tree_digest='{tree}',settlement=(SELECT settlement FROM module_attempt WHERE stage=1) WHERE stage=0",
        )
        x.preview(change=True, fail=True)
        print(
            "PASS reviewed change, acceptance, settled receipts, hidden browser checks and fixture replay"
        )
    if args.faults:
        crash_boundaries(Reviewed)


def main():
    from trial_checks import (
        design_match,
        evidence_rights,
        intent_continuity,
        scope_trace,
    )

    from trial_checks import execution_graph

    from trial_checks import source_lineage

    from trial_checks import independent_verdict

    from trial_checks import repair_budget

    from trial_checks import record_rules

    from trial_checks import preview_identity

    from trial_checks import behavior_change

    from trial_checks import portable_product

    from trial_checks import cohort_integrity
    from test_release_dispatch import release_dispatch, release_pair

    parser = argparse.ArgumentParser()
    from test_local_app import local_slice
    import test_local_plan
    import test_local_join
    import test_local_quality
    import test_local_revision

    cases = {
        "local_slice": local_slice,
        "local_revision": test_local_revision.local_revision,
        "local_join": test_local_join.local_join,
        "creator_release": test_local_quality.creator_release,
        "design_fidelity": test_local_quality.design_fidelity,
        "visual_repair": test_local_quality.visual_repair,
        "product_turns": test_local_plan.product_turns,
        "design_intent": test_local_plan.design_intent,
        "design_decision": test_local_plan.design_decision,
        "trial_boundary": test_local_plan.trial_boundary,
        "journey_budget": test_local_plan.journey_budget,
        "readiness": readiness,
        "exact_request": exact_request,
        "release_dispatch": release_dispatch,
        "release_pair": release_pair,
        "module_pair": module_pair,
        "intent_continuity": intent_continuity,
        "evidence_rights": evidence_rights,
        "scope_trace": scope_trace,
        "design_match": design_match,
        "execution_graph": execution_graph,
        "source_lineage": source_lineage,
        "independent_verdict": independent_verdict,
        "repair_budget": repair_budget,
        "record_rules": record_rules,
        "preview_identity": preview_identity,
        "behavior_change": behavior_change,
        "portable_product": portable_product,
        "cohort_integrity": cohort_integrity,
    }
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
