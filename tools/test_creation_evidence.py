"""Local module trial regression with fake provider receipts and disposable signers."""
import json
import os
from pathlib import Path
import subprocess
import time
import unittest
from uuid import uuid4

from agent_flow import Stream
from phase6 import fixture, sql
from product_runner import canonical, sha
from test_creation_worker import fresh_key
from creation_worker import sign

DEBUG = "target/debug/factorium-pilot"
RELEASE = "target/release/factorium-pilot"
ROLES = (
    "custodian",
    "isolation",
    "operator",
    "reviewer",
    "gateway",
    "usage",
    "builder",
    "verifier",
    "reproducer",
)
BRIEF = "Count pairs of buttons. Add one pair per click and save the total."
CHANGE = "Add a second action that removes a pair but never goes below zero."
BLANK = json.loads(Path("config/module-prompt.json").read_text())["starter"]


def source(changed):
    actions = '["Add","Remove"]' if changed else '["Add"]'
    increment = 'a==="Remove"?-2:2' if changed else "2"
    return (
        'export function view(s){return {title:"Pairs",body:String(s.n||0),actions:'
        + actions
        + "}};"
        "export function update(s,a){return {n:Math.max(0,(s.n||0)+("
        + increment
        + "))}}"
    )


def suite(changed):
    return dict(
        steps=[0, 0, "reload", 1, "reload", 1, 1, "reload"]
        if changed
        else [0, 0, "reload"],
        bodies=["0", "2", "4", "4", "2", "2", "0", "0", "0"]
        if changed
        else ["0", "2", "4", "4"],
        title="Pairs",
        actions=["Add", "Remove"] if changed else ["Add"],
    )


def pin(item):
    return sha(canonical(item))


class Destination(Stream):
    def do_POST(self):
        try:
            super().do_POST()
        except (BrokenPipeError, ConnectionResetError):
            if Stream.mode != "wait":
                raise

    responses = []

    def record_response(self, meta, result):
        self.responses.append((meta, json.loads(result)))


class Experiment:
    command = "module-rehearsal"

    def __init__(self, f):
        self.root, cfg, self.pg, _ = f
        self.keys = {name: fresh_key(self.root, name) for name in ROLES}
        self.trust = {name: pair[1] for name, pair in self.keys.items()}
        # The independent signers are test-only and never enter an HTTP request.
        self.env = {"PATH": os.environ["PATH"]}
        self.trial = str(uuid4())
        self.assignment = str(uuid4())
        self.port = int(cfg["PILOT_TEST_PORT"])
        self.scope = dict(
            schema="module.scope.v1",
            trial=self.trial,
            assignment=self.assignment,
            origin="loopback",
            endpoint=f"http://127.0.0.1:{self.port}/v1/responses",
            region="test",
            binding=str(uuid4()),
            tariff=dict(
                provider="openai",
                model="gpt-test",
                input_micros_per_million=3000000,
                output_micros_per_million=15000000,
            ),
            brief=sha(BRIEF.encode()),
            starter=sha(BLANK.encode()),
            suites=[pin(suite(False)), pin(suite(True))],
            terms=sha(b"fixture terms"),
            isolation=sha(b"fictional review"),
            retention=sha(b"fixture deletion"),
            stop_owner="incident-test",
            issued=int(time.time()),
            expires=int(time.time()) + 900,
            calls=2,
            limit=125000,
        )
        self.scope["identities"] = {
            name: sha(pub.read_bytes()) for name, pub in self.trust.items()
        }
        self.scope["prompt"] = sha(Path("config/module-prompt.json").read_bytes())
        from creation_worker import recipe

        self.scope["recipe"] = recipe()
        sql(
            self.pg,
            "CREATE ROLE module_gateway LOGIN NOSUPERUSER NOINHERIT NOBYPASSRLS",
        )
        self.register()
        Destination.responses.clear()
        Stream.calls.clear()
        Stream.mode = "ok"
        Stream.proposal = source(False)

    def register(self):
        self.pin = pin(self.scope)
        self.grant = {
            name: sign(self.keys[name][0], self.scope)
            for name in ("isolation", "custodian")
        }
        (self.root / "scope.json").write_bytes(canonical(self.grant))
        (self.root / "active").write_text(self.pin)
        for _ in range(2):
            sql(
                self.pg,
                "SET client_min_messages=warning;"
                + Path("crates/pilot/module.sql").read_text(),
            )
        sql(self.pg, f"INSERT INTO module_assignment VALUES(true,'{self.pin}',false)")

    def invoke(self, msg, fail=False):
        p = subprocess.run(
            [DEBUG, self.command, self.root],
            env=self.env,
            input=canonical(msg),
            capture_output=True,
            timeout=45,
        )
        if fail:
            assert p.returncode and not p.stdout and BRIEF.encode() not in p.stderr, (
                msg["action"],
                p.returncode,
            )
            return None
        assert p.returncode == 0, (msg["action"], p.stderr[-320:])
        return json.loads(p.stdout)

    def preview(self, role="operator", change=False, fail=False):
        arguments = dict(
            brief=BRIEF,
            prior=source(False) if change else "",
            change=CHANGE if change else "",
        )
        subject = (
            ["preview", self.pin]
            if self.command == "module-rehearsal"
            else ["trial-preview", pin(self.overlay)]
        )
        access = sign(self.keys[role][0], [*subject, role, pin(arguments)])
        return self.invoke(
            dict(action="preview", role=role, access=access, input=arguments), fail
        )

    def prepare(self, change=False):
        a = self.preview(change=change)
        assert a == self.preview("reviewer", change)
        self.preview("usage", change, True)
        assert a["quote"]["request"] == pin(a["body"])
        self.last = a
        approvals = {
            role: sign(
                self.keys[role][0], dict(action="send", role=role, quote=a["quote"])
            )
            for role in ("operator", "reviewer")
        }
        baseline = sign(
            self.keys["verifier"][0],
            dict(
                schema="module.baseline.v1",
                scope=self.pin,
                stage=int(change),
                base=a["quote"]["base"],
                suite=self.scope["suites"][0],
                passed=change,
            ),
        )
        return dict(action="reserve", input=a["input"], baseline=baseline, **approvals)

    def dispatch(self, lease, fail=False):
        return self.invoke(
            dict(action="dispatch", input=self.last["input"], lease=lease), fail
        )

    def usage(self, lease):
        meta, answer = Destination.responses[-1]
        return dict(
            schema="module.usage.v1",
            scope=self.pin,
            lease=lease,
            request=self.last["quote"]["request"],
            message_id=meta["id"],
            input_tokens=meta["usage"]["input_tokens"],
            output_tokens=meta["usage"]["output_tokens"],
            micros=150,
        )

    def settle(self, usage, fail=False):
        return self.invoke(
            dict(action="settle", usage=sign(self.keys["usage"][0], usage)), fail
        )


def failures():
    with fixture(remote=Destination) as f:
        x = Experiment(f)
        proposal = x.prepare()
        x.invoke(proposal | {"reviewer": proposal["operator"]}, True)
        x.invoke(
            proposal | {"input": proposal["input"] | {"brief": "Revised note"}}, True
        )
        a = x.invoke(proposal)
        assert a == x.invoke(proposal) and not Stream.calls
        # Every call runs in a new process. Simulate loss before and after sending.
        lease = a["lease"]
        assert a["reserved"] == 60672
        x.dispatch("0" * 64, True)
        Stream.mode = "lost"
        held = x.dispatch(lease)
        assert held == dict(held=a["reserved"], state="held") and len(Stream.calls) == 1
        x.dispatch(lease, True)
        x.invoke(proposal, True)
        x.preview(change=True, fail=True)
        u = x.usage(lease)
        x.settle(u | {"lease": "0" * 64}, True)
        x.settle(u | {"micros": 0}, True)
        assert len(Stream.calls) == 1
        receipt = x.settle(u)
        assert receipt == x.settle(u)
        assert receipt["payload"]["micros"] == 150
        x.settle(u | {"message_id": "fixture-duplicate"}, True)
        x.preview(change=True, fail=True)
        assert len(Stream.calls) == 1
        assert not sql(x.pg, "SELECT digest FROM pilot_jobs")
        print("PASS lost reply, restart, no replay and single reconciliation")


def denied(fn, *args, **kwargs):
    try:
        fn(*args, **kwargs)
    except ValueError:
        return
    raise AssertionError("unexpected evidence acceptance")


def built(x, name, code, steps=None):
    import creation_worker as w
    import creation_verifier as v
    import creation_evidence as ev

    rebuild = name == "rebuild"
    trust = ev.roots(x.trust, rebuild)
    grant = sign(
        x.keys["reviewer"][0],
        w.inventory(x.trial, ev.assignment_run(x.scope, name), code, trust),
    )

    def host(role):
        folder = x.root / (("replay-" if rebuild else "") + role)
        folder.mkdir(mode=0o700, exist_ok=True)
        return w.Host(
            folder,
            role,
            x.keys["reproducer" if rebuild and role == "builder" else role][0],
            trust,
        )

    package = w.build(host("builder"), grant, code)
    item = dict(grant=grant, package=package)
    if steps is not None:
        item["observation"] = v.observe(
            host("verifier"), grant, canonical(package), steps
        )
    return item


def successful_turn(x, change):
    proposal = x.prepare(change)
    lease = x.invoke(proposal)["lease"]
    Stream.proposal = source(change)
    received = x.dispatch(lease)
    assert received["state"] == "held"
    x.dispatch(lease, True)
    usage = x.usage(lease)
    x.settle(usage | {"message_id": "fixture-other"}, True)
    settled = x.settle(usage)
    assert x.settle(usage) == settled
    assert Stream.calls[-1] == x.last["body"]
    assert received["response"]["answer"]["next"] == Stream.proposal
    return dict(
        **x.last,
        **{k: proposal[k] for k in ("operator", "reviewer", "baseline")},
        gateway=received["gateway"],
        response=received["response"],
        usage=sign(x.keys["usage"][0], usage),
        settlement=settled,
    )


def collect(x, replay=False):
    import creation_evidence as ev
    from verify_product import trial_export

    result = dict(grant=x.grant, suites=[suite(False), suite(True)], turns=[])
    result["starter"] = built(x, "starter", BLANK, suite(False)["steps"])
    ev.observed(x.scope, x.trust, "starter", BLANK, result["starter"], suite(False))
    for stage, name in enumerate(("initial", "change")):
        row = successful_turn(x, bool(stage))
        result["turns"].append(row)
        event = row["gateway"]["payload"]
        code = row["response"]["answer"]["next"]
        item = built(x, name, code, suite(bool(stage))["steps"])
        files = ev.observed(x.scope, x.trust, name, code, item, suite(bool(stage)))
        item["decision"] = sign(
            x.keys["operator"][0],
            dict(
                schema="module.accept.v1",
                scope=x.pin,
                stage=stage,
                tree=pin(files),
                observed=pin(item["observation"]),
                lease=event["lease"],
            ),
        )
        result[name] = item
        if stage == 0:
            x.acceptance = item["decision"]
    assert len(Stream.calls) == 2
    result["export"] = trial_export(x.pin, "loopback", files, event)
    result["export_reviews"] = {
        role: sign(
            x.keys[role][0],
            dict(
                schema="module.transfer.v1",
                role=role,
                scope=x.pin,
                export=pin(result["export"]),
                adapter=sha(Path("tools/verify_product.py").read_bytes()),
            ),
        )
        for role in ("operator", "reviewer")
    }
    result["rebuild"] = built(
        x,
        "rebuild",
        result["export"]["files"]["app.mjs"],
        suite(True)["steps"] if replay else None,
    )
    result["reproduction"] = sign(
        x.keys["reproducer"][0],
        dict(
            schema="module.rebuild.v1",
            scope=x.pin,
            export=pin(result["export"]),
            build=pin(result["rebuild"]),
            tree=pin(files),
        ),
    )
    return result


def journey():
    import creation_evidence as ev

    with fixture(remote=Destination) as f:
        x = Experiment(f)
        active = x.root / "active"
        journal = x.root / "proofs.db"
        result = collect(x)
        files = result["change"]["package"]["files"]
        denied(ev.verify, result, x.trust, active, journal)

        def check(value):
            return ev.verify(value, x.trust, active, journal, origin="loopback")

        denied(
            check,
            result | {"export_reviews": dict(operator=result["change"]["decision"])},
        )
        denied(check, result | {"export": result["export"] | {"origin": "live"}})
        denied(check, result | {"reproduction": result["change"]["decision"]})
        denied(check, result | {"turns": result["turns"][:1] * 2})
        proof = check(result)
        assert (
            proof["micros"] == 300
            and proof["origin"] == "loopback"
            and proof["tree"] == pin(files)
        )
        denied(check, result)
        withdrawal = sign(x.keys["operator"][0], ["withdraw", x.pin])
        assert (
            x.invoke(dict(action="withdraw", decision=withdrawal))["state"]
            == "withdrawn"
        )
        x.preview(fail=True)
        assert (x.root / "STOP").exists()
        denied(
            ev.verify, result, x.trust, active, x.root / "fresh.db", origin="loopback"
        )
        assert "export" not in sql(x.pg, "SELECT row_to_json(t) FROM module_attempt t")
        assert not sql(x.pg, "SELECT digest FROM pilot_jobs")
        print(
            "PASS loopback starter failure, two authorized outputs, changed behavior, reload, export, independent rebuild and withdrawal"
        )


def crash_boundaries(factory=Experiment):
    # Stall a real child on the assignment lock. Terminate only our own child,
    # then repeat once the loopback peer has read the request.
    with fixture(remote=Destination) as f:
        x = factory(f)
        proposal = x.prepare()
        lease = x.invoke(proposal)["lease"]
        payload = canonical(dict(action="dispatch", lease=lease, input=x.last["input"]))

        def interrupted(arrived):
            with subprocess.Popen(
                [DEBUG, x.command, x.root],
                env=x.env,
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
            ) as child:
                try:
                    child.stdin.write(payload)
                    child.stdin.close()
                    deadline = time.monotonic() + 6
                    while not arrived():
                        assert child.poll() is None and time.monotonic() < deadline
                        time.sleep(0.04)
                finally:
                    if child.poll() is None:
                        child.kill()
                    child.wait(timeout=4)
                assert not child.stdout.read()

        with subprocess.Popen(
            [
                "psql",
                "-XAtq",
                "-h",
                x.pg["FACTORIUM_SOCKET"],
                "-p",
                "5432",
                "-U",
                "postgres",
                "-d",
                "postgres",
            ],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            text=True,
        ) as holder:
            holder.stdin.write("BEGIN; SELECT 1 FROM module_assignment FOR UPDATE;\n")
            holder.stdin.flush()
            assert holder.stdout.readline().strip() == "1"
            try:
                interrupted(
                    lambda: sql(
                        x.pg,
                        "SELECT count(*) FROM pg_stat_activity WHERE usename='module_gateway' AND wait_event_type='Lock'",
                    )
                    == "1"
                )
            finally:
                holder.stdin.close()
        assert not Stream.calls and x.invoke(proposal)["lease"] == lease
        Stream.arrived.clear()
        Stream.release.clear()
        Stream.mode = "wait"
        try:
            interrupted(Stream.arrived.is_set)
        finally:
            Stream.release.set()
        x.dispatch(lease, True)
        assert (
            len(Stream.calls) == 1
            and sql(x.pg, "SELECT state FROM module_attempt") == "held"
        )
        x.invoke(
            dict(
                action="withdraw",
                decision=sign(x.keys["operator"][0], ["withdraw", x.pin]),
            )
        )
        usage = x.usage(lease)
        receipt = x.settle(usage)
        assert receipt["payload"]["micros"] == 150 and x.settle(usage) == receipt
        x.dispatch(lease, True)
        x.preview(change=True, fail=True)
        assert len(Stream.calls) == 1
        assert (
            sql(
                x.pg,
                "SELECT count(*) FROM module_attempt WHERE source_digest IS NOT NULL",
            )
            == "0"
        )
        assert (
            sql(x.pg, "SELECT count(*) FROM module_audit WHERE event='settled'") == "1"
        )
        print(
            "PASS worker death before and after send, withdrawal and delayed settlement"
        )


class EvidenceTests(unittest.TestCase):
    def test_crash_boundaries(self):
        crash_boundaries()

    def test_failures(self):
        failures()

    def test_source_and_usage_links(self):
        import creation_evidence as ev
        from copy import deepcopy

        with fixture(remote=Destination) as f:
            x = Experiment(f)
            row = successful_turn(x, False)
            self.assertEqual(ev.turn(x.scope, x.trust, row, 0, BLANK)[0], source(False))
            system = row["body"]["instructions"]
            ev.check_instruction(system)
            denied(ev.check_instruction, system + " More instructions.")
            denied(ev.check_instruction, system.removesuffix("untrusted data."))
            for field in ("usage", "settlement", "reviewer", "gateway", "baseline"):
                bad = deepcopy(row)
                bad[field] = row["operator"]
                denied(ev.turn, x.scope, x.trust, bad, 0, BLANK)
            for key, value in [
                ("model", "different"),
                ("request", "0" * 64),
                ("stage", 1),
            ]:
                bad = deepcopy(row)
                bad["quote"][key] = value
                denied(ev.turn, x.scope, x.trust, bad, 0, BLANK)
            bad = deepcopy(row)
            bad["response"]["answer"]["next"] = source(True)
            denied(ev.turn, x.scope, x.trust, bad, 0, BLANK)
            denied(ev.registered, x.grant, x.pin, x.trust, "live")
            denied(
                ev.registered,
                x.grant,
                x.pin,
                x.trust | {"usage": x.trust["gateway"]},
                "loopback",
            )
            (x.root / "STOP").touch()
            x.preview(fail=True)
            self.assertEqual(len(Stream.calls), 1)

    def test_only_local_rehearsal(self):
        import sys

        for command in [
            [DEBUG, "module-evaluate"],
            [DEBUG, "module-rehearsal"],
            [DEBUG, "serve"],
            [sys.executable, "-B", "tools/evaluate_module.py", "--live"],
        ]:
            result = subprocess.run(
                command,
                input=b"{}",
                capture_output=True,
                env={"PATH": os.environ["PATH"], "PILOT_EVALUATION": "live"},
            )
            self.assertNotEqual(result.returncode, 0)
            self.assertFalse(result.stdout)
        if Path(RELEASE).is_file():
            for op in ("module-rehearsal", "module-evaluate", "serve"):
                result = subprocess.run(
                    [RELEASE, op],
                    input=canonical(
                        dict(
                            action="dispatch",
                            lease="0" * 64,
                            input=dict(brief=BRIEF, change="", prior=""),
                        )
                    ),
                    capture_output=True,
                    env={"PATH": os.environ["PATH"]},
                )
                self.assertNotEqual(result.returncode, 0)
                self.assertFalse(result.stdout)

    def test_stale_scope_and_independent_grants(self):
        import creation_evidence as ev

        with fixture(remote=Destination) as f:
            x = Experiment(f)
            request = x.prepare()
            x.invoke(request | {"baseline": request["operator"]}, True)
            args = request["input"]
            bad = sign(x.keys["operator"][0], ["preview", x.pin, "reviewer", pin(args)])
            x.invoke(
                dict(action="preview", role="reviewer", input=args, access=bad), True
            )
            sql(x.pg, "DELETE FROM module_audit WHERE event='preview.reviewer'")
            x.invoke(request, True)
            x.preview("reviewer")
            scopefile = x.root / "scope.json"
            active = x.root / "active"
            for changes in (
                dict(origin="live"),
                dict(expires=int(time.time()) - 1),
                dict(limit=1),
                dict(endpoint="https://unapproved.invalid"),
                dict(calls=3),
                dict(prompt="0" * 64),
                dict(assignment=x.trial),
                dict(region=""),
                dict(trial="not-an-id"),
            ):
                scope = x.scope | changes
                grant = {
                    role: sign(x.keys[role][0], scope)
                    for role in ("custodian", "isolation")
                }
                scopefile.write_bytes(canonical(grant))
                active.write_text(pin(scope))
                x.invoke(request, True)
                denied(ev.registered, grant, pin(scope), x.trust, "loopback")
            scopefile.write_bytes(canonical(x.grant))
            active.write_text(x.pin)
            lease = x.invoke(request)["lease"]
            active.write_text("0" * 64)
            x.dispatch(lease, True)
            active.write_text(x.pin)
            (x.root / "reviewer.pub").write_bytes(
                (x.root / "operator.pub").read_bytes()
            )
            x.dispatch(lease, True)
            assert not Stream.calls
            assert sql(x.pg, "SELECT state FROM module_attempt") == "reserved"

    def test_duplicate_evidence_is_atomic(self):
        import creation_evidence as ev
        from tempfile import TemporaryDirectory

        with TemporaryDirectory() as root:
            db = Path(root) / "evidence.db"
            ev.consume(db, ["one", "two"])
            denied(ev.consume, db, ["three", "two"])
            ev.consume(db, ["three"])
            denied(ev.consume, db, ["four", "four"])


class CohortTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        import tempfile

        folder = tempfile.TemporaryDirectory()
        cls.addClassCleanup(folder.cleanup)
        cls.f = FictionalCohort(Path(folder.name))

    def setUp(self):
        from copy import deepcopy

        self.r = deepcopy(self.f.record)
        self.db = self.f.root / (self._testMethodName + ".sqlite")
        self.f.active.write_text(pin(self.f.scope))

    def check(self):
        import creation_evidence as ev

        return ev.verify_cohort(self.r, self.f.trust, self.f.active, self.db)

    def test_sealed_assessment(self):
        report = self.check()
        route = report["routes"][0]
        self.assertEqual(report["decision"], "stop")
        self.assertFalse(report["release_authorized"])
        self.assertEqual(route["evidence"], "offline_only")
        self.assertEqual(route["outcomes"], {"accepted": 1, "provider_failure": 1})
        self.assertEqual(route["eligible"], 2)
        self.assertEqual(route["passed_cases"], {"expense": 1, "android_voice": 1})
        self.assertEqual(route["metrics"]["repairs"], 1)
        self.assertEqual(
            route["files"], dict(supplied=6, generated=6, repaired=0, manual=0)
        )
        self.assertEqual(report["totals"], dict(calls=17, tokens=221, cost_micros=272))
        self.assertEqual(route["metrics"]["cost_per_accepted_micros"], 272)
        self.assertIsNone(route["metrics"]["cost_per_success_micros"])
        self.assertNotIn("Fictional", json.dumps(report))
        denied(self.check)

    def test_concurrent_reservations_cannot_exceed_authorized_spend(self):
        # Realized charges fit. The three initial reservations together do not.
        import evaluate_agents as scorer
        from unittest.mock import patch

        with patch.object(self.f, "scope", self.r["scope"]), patch.object(
            self.f, "plan", self.r["registration"]
        ), patch.object(self.f, "policy", self.r["policy"]):
            self.f.policy["limits"]["cost_micros"] = 50000
            self.f.plan["freeze"] = pin(self.f.policy)
            self.f.scope["registration"] = scorer.binding(self.f.plan)
            self.f.active.write_text(pin(self.f.scope))
            self.r["grants"] = self.f.certs(
                "custodian isolation operator reviewer",
                "authorize_cohort",
                self.f.scope,
            )
            self.r["attempts"] = [
                self.f.attempt(task) for task in self.f.plan["assignments"]
            ]
            self.f.seal_trials(self.r["trials"])
            self.f.close(self.r)
            denied(self.check)
            self.assertFalse(self.db.exists())

    def test_assisted_spec_stops_even_with_signatures(self):
        item = self.r["attempts"][0]
        item["outcome"]["intervention"] = "spec"
        self.f.audit(item)
        self.f.close(self.r)
        row = self.check()["routes"][0]
        self.assertIn("assistance", row["blocked"])
        self.assertEqual(row["assisted"], 1)
        self.assertEqual(row["decision"], "stop")

    def test_rejected_chains(self):
        from copy import deepcopy

        for failure in (
            "assignment",
            "missing_failure",
            "mixed_origin",
            "stale_approval",
            "absent_rebuild",
            "control",
            "time",
            "wrong_usage",
            "actor",
            "repair",
            "tree",
            "trial",
            "roster",
            "prior",
            "memory",
            "cost",
            "hold",
            "altered_source",
        ):
            with self.subTest(failure=failure):
                self.r = deepcopy(self.f.record)
                items = self.r["attempts"]
                events = items[0]["events"]
                first = events[0]["data"]
                if failure == "assignment":
                    items[0]["id"] = items[1]["id"]
                elif failure == "missing_failure":
                    items.pop()
                elif failure == "mixed_origin":
                    first["response"]["origin"] = "live"
                    first["gateway"] = self.f.certs(
                        "gateway", "response", first["response"]
                    )["gateway"]
                elif failure == "stale_approval":
                    first["quote"]["expires"] = events[0]["at"]
                    first["approval"] = self.f.certs(
                        "operator reviewer", "send", first["quote"]
                    )
                elif failure == "absent_rebuild":
                    events.pop()
                    self.f.audit(items[0])
                elif failure == "control":
                    items[1]["events"].append(events[4])
                elif failure == "time":
                    items[0]["outcome"]["finish"] = self.f.closed + 1
                elif failure == "wrong_usage":
                    first["usage"] = events[1]["data"]["usage"]
                elif failure == "actor":
                    first["approval"]["reviewer"] = first["approval"]["operator"]
                elif failure == "repair":
                    events.pop(12)
                elif failure == "tree":
                    events[-1]["data"]["facts"]["tree"] = pin("different tree")
                elif failure == "trial":
                    self.r["trials"]["recovery"][0]["held"] = False
                    self.f.seal_trials(self.r["trials"])
                elif failure == "roster":
                    self.r["trials"]["creators"].pop()
                    self.f.seal_trials(self.r["trials"])
                elif failure == "prior":
                    self.r["prerequisites"]["module"]["assignment"] = items[0]["id"]
                elif failure == "memory":
                    first["quote"]["memory"] = items[1]["outcome"]["memory"]
                elif failure == "cost":
                    items[2]["outcome"]["ledger"]["cost_micros"] = 0
                    self.f.audit(items[2])
                elif failure == "hold":
                    items[2]["outcome"]["state"] = "held"
                    self.f.audit(items[2])
                elif failure == "altered_source":
                    events[7]["data"]["response"]["content"]["files"][
                        "src/storage.mjs"
                    ] = "manual"
                self.f.close(self.r)
                denied(self.check)
                self.assertFalse(self.db.exists())

    def test_reused_answer_with_new_provider_id(self):
        # Two individually signed calls reuse one answer. Reissue the complete
        # second chain and its audit so only global replay detection can stop it.
        from unittest.mock import patch

        original = self.r["attempts"][0]["events"][0]["data"]["response"]["content"]
        with patch.object(self.f, "reply", return_value=original):
            self.r["attempts"][1] = self.f.attempt(self.f.plan["assignments"][1])
        self.f.close(self.r)
        denied(self.check)
        self.assertFalse(self.db.exists())

    def test_revocation_and_separate_keys(self):
        import creation_evidence as ev
        from unittest.mock import patch

        stop = self.f.root / "STOP"
        stop.touch()
        try:
            denied(self.check)
        finally:
            stop.unlink()
        denied(
            ev.verify_cohort,
            self.r,
            self.f.trust | {"usage": self.f.trust["gateway"]},
            self.f.active,
            self.db,
        )
        self.f.active.write_text(pin("new scope"))
        denied(self.check)
        self.f.active.write_text(pin(self.f.scope))
        with patch(
            "creation_evidence.time.time", return_value=self.f.scope["expires"] / 1000
        ):
            denied(self.check)
        import evaluate_agents as scorer

        score = scorer.score

        def revoke(*args):
            self.f.active.write_text(pin("withdrawn"))
            return score(*args)

        with patch.object(scorer, "score", side_effect=revoke):
            denied(self.check)
        self.assertFalse(self.db.exists())

    def test_cli_pin_privacy_and_replay(self):
        import sys

        path = self.f.root / "private.json"
        path.write_bytes(canonical(self.r))
        command = [
            sys.executable,
            "-B",
            "tools/creation_evidence.py",
            "--record",
            path,
            "--trust",
            self.f.root,
            "--sha256",
        ]
        for digest, code in [(pin("other"), 2), (pin(self.r), 0), (pin(self.r), 2)]:
            result = subprocess.run(command + [digest], capture_output=True)
            self.assertEqual(result.returncode, code)
            if code:
                self.assertFalse(result.stdout)
            else:
                self.assertEqual(json.loads(result.stdout)["decision"], "stop")
            self.assertNotIn(b"Fictional", result.stdout + result.stderr)

    def test_invented_report_has_no_authority(self):
        import creation_evidence as ev
        import evaluate_agents as scorer
        from test_evaluate_agents import example

        plan, invented = example()
        self.assertEqual(scorer.score(plan, invented)["decision"], "review_required")
        denied(ev.verify_cohort, invented, {}, None, None)


def evidence_chain():
    suite = unittest.defaultTestLoader.loadTestsFromTestCase(CohortTests)
    if not unittest.TextTestRunner(verbosity=1).run(suite).wasSuccessful():
        raise SystemExit(1)
    print("PASS signed cohort evidence, original assignments and fail-closed scoring")


class FictionalCohort:
    """Disposable authorities for one offline browser route. No service or network."""

    def __init__(self, root):
        import creation_evidence as ev
        import evaluate_agents as scorer

        self.root = root
        self.keys = {name: fresh_key(root, name) for name in ev.COHORT_KEYS}
        self.trust = {name: pair[1] for name, pair in self.keys.items()}
        self.active = root / "active"
        self.closed = int(time.time() * 1000) - 1000
        self.start = self.closed - 2000
        route = dict(
            provider="openai",
            model=pin("fictional"),
            runtime="browser",
            origin="simulated",
        )
        prompts = {k: pin(k) for k in set(ev.STAGES.values())}
        limits = dict(calls=48, cost_micros=100000, **dict.fromkeys(scorer.TIMES, 3000))
        self.policy = dict(
            profile="browser-local-v1",
            route=route,
            prompts=prompts,
            limits=limits,
            tariff=dict(
                provider=route["provider"],
                model=route["model"],
                input_micros_per_million=1000000,
                output_micros_per_million=2000000,
            ),
            starter=pin(ev.w.runner.POLICY["browser-local-v1"]),
            **{
                name: pin(name)
                for name in "generator grader images failure rubric retention terms region".split()
            },
        )
        assignments = [
            dict(id=pin(name), case=name, parent=None)
            for name in ("expense", "android_voice", "unseen")
        ]
        suites = {t["id"]: pin(["protected", t["id"]]) for t in assignments}
        self.plan = dict(
            schema="agent-cohort.v1",
            routes=[route],
            freeze=pin(self.policy),
            assignments=assignments,
            protected=list(suites.values()),
            limits=limits,
            creators=["beginner", "developer"],
            recovery=["dispatch"],
        )
        self.scope = dict(
            schema="creator.cohort.v1",
            trial=pin("original"),
            issued=self.start - 10,
            selected=self.start - 20,
            frozen=self.start - 30,
            expires=self.start + 1800000,
            registration=scorer.binding(self.plan),
            assignments=suites,
            module_proof=pin("module"),
            product_proof=pin("product"),
            identities={name: ev.w.key_id(path) for name, path in self.trust.items()},
            creator_ids=[pin("beginner-1"), pin("developer-1")],
            recovery_ids=[pin("interrupt")],
        )
        self.active.write_text(pin(self.scope))
        self.record = dict(
            policy=self.policy,
            registration=self.plan,
            scope=self.scope,
            grants=self.certs(
                "custodian isolation operator reviewer", "authorize_cohort", self.scope
            ),
        )
        self.record["prerequisites"] = {}
        for stage, at in (("module", self.start - 50), ("product", self.start - 40)):
            assigned = pin(["exploratory", stage])
            signatures = self.certs(
                "reviewer verifier reproducer host",
                "verified_" + stage,
                dict(
                    assignment=assigned,
                    at=at,
                    origin="simulated",
                    proof=self.scope[stage + "_proof"],
                    passed=True,
                    independent=True,
                ),
            )
            self.record["prerequisites"][stage] = dict(
                assignment=assigned, at=at, signatures=signatures
            )
        self.record["attempts"] = [self.attempt(task) for task in assignments]
        trials = dict(
            signoffs=list(scorer.SIGNOFFS),
            recovery=[
                dict(
                    id=pin("interrupt"),
                    kind="dispatch",
                    at=self.start,
                    outcome="resumed",
                    before=pin("same"),
                    after=pin("same"),
                    uncertain=True,
                    held=True,
                )
            ],
            creators=[
                dict(
                    id=pin(role + "-1"),
                    kind=role,
                    at=self.start,
                    outcome="independent",
                    consent=pin([role, "consent"]),
                    disclosure=pin([role, "choice"]),
                    block=None,
                    preview=True,
                    change=True,
                    coached=False,
                    confused=False,
                )
                for role in self.plan["creators"]
            ],
        )
        self.record["trials"] = trials
        self.seal_trials(trials)
        self.close(self.record)

    def sign(self, role, body):
        return sign(self.keys[role][0], body)

    def certs(self, roles, kind, subject):
        import creation_evidence as ev

        return {
            r: self.sign(r, ev.certificate(kind, subject, r)) for r in roles.split()
        }

    def seal_trials(self, trials):
        trials.pop("signatures", None)
        trials["signatures"] = self.certs(
            "observer operator isolation",
            "trials",
            dict(scope=pin(self.scope), closed=self.closed, **trials),
        )

    def close(self, record):
        attempts = record["attempts"]
        ledger = {
            k: sum(a["outcome"]["ledger"][k] for a in attempts)
            for k in ("tokens", "cost_micros", "calls")
        }
        summary = dict(
            scope=pin(record["scope"]),
            attempts=pin(attempts),
            trials=pin(record["trials"]),
            at=self.closed,
            ledger=ledger,
        )
        record["close"] = dict(
            at=self.closed,
            ledger=ledger,
            signatures=self.certs("custodian usage reviewer", "close", summary),
        )

    def audit(self, item):
        ctx = dict(
            scope=pin(self.scope),
            assignment=item["id"],
            suite=self.scope["assignments"][item["id"]],
        )
        chain = pin(ctx)
        for event in item["events"]:
            chain = pin([chain, event])
        item["audit"] = self.certs(
            "custodian reviewer usage",
            "audit",
            dict(
                context=ctx, chain=chain, start=item["start"], outcome=item["outcome"]
            ),
        )

    def reply(self, case, n, paths):
        return dict(
            proposal=f"Fictional {case} answer {n}",
            files={p: f"// {p} synthetic edit {n}" for p in paths},
        )

    def attempt(self, task):
        import creation_evidence as ev

        key = task["id"]
        case = task["case"]
        context = dict(
            scope=pin(self.scope), assignment=key, suite=self.scope["assignments"][key]
        )
        memory = pin(["isolated", context])
        prior = pin(context)
        source = ev.w.runner.POLICY["browser-local-v1"].copy()
        origins = dict.fromkeys(source, "supplied")
        steps = """interpret scope feasibility decision design plan baseline domain view integrate critique
        verify diagnosis repair critique verify request change critique_change retest accept documentation
        export reproduce""".split()
        state = "accepted"
        if case == "android_voice":
            steps = ["interpret", "decision"]
            state = "unsupported"
        if case == "unseen":
            steps = ["interpret"]
            state = "provider_failure"
        events = []
        calls = 0
        dist = None
        for n, kind in enumerate(steps, 1):
            at = self.start + n * 10
            tree = pin(source)
            if kind in ev.STAGES or kind == "repair":
                agent = ev.STAGES.get(kind, "frontend")
                calls += 1
                q = dict(
                    context=context,
                    prior=prior,
                    stage=kind,
                    agent=agent,
                    route=self.policy["route"],
                    prompt=self.policy["prompts"][agent],
                    memory=pin([memory, agent, kind]),
                    base=tree,
                    inputs=[pin([key, n, "approved"])],
                    packet=pin([key, n, "provider packet"]),
                    attempt=calls,
                    approved=at - 4,
                    expires=at + 100,
                    maximum=17920,
                )
                paths = ev.WRITES.get(
                    kind, ["src/View.tsx"] if kind == "repair" else []
                )
                reply = self.reply(case, n, paths)
                for path, text in reply["files"].items():
                    source[path] = sha(text.encode())
                    origins[path] = dict(
                        role=agent, response=pin(reply), path=path, digest=source[path]
                    )
                failed = case == "unseen"
                answer = dict(
                    request=pin(q),
                    origin="simulated",
                    at=at - 1,
                    message=pin([case, n]),
                    status="failed" if failed else "ok",
                    content=None if failed else reply,
                )
                usage = dict(response=pin(answer), input=10, output=3, micros=16)
                data = dict(
                    quote=q,
                    approval=self.certs("operator reviewer", "send", q),
                    response=answer,
                    gateway=self.certs("gateway", "response", answer)["gateway"],
                    usage=self.sign("usage", usage),
                    settlement=self.sign(
                        "gateway",
                        dict(
                            request=pin(q),
                            usage=pin(usage),
                            at=at,
                            status=answer["status"],
                        ),
                    ),
                )
            else:
                roles = "operator"
                if kind == "decision":
                    roles = "operator reviewer"
                    facts = dict(
                        outcome="unsupported"
                        if case == "android_voice"
                        else "approved",
                        constraints_preserved=True,
                        clarified=True,
                        criteria=pin([key, "requirements"]),
                    )
                elif kind == "baseline":
                    roles = "verifier"
                    facts = dict(tree=tree, blank=True, passed=False)
                elif kind in ("verify", "retest"):
                    roles = "builder verifier"
                    checks = "cents month_boundary edit delete offline critical security original memory_isolated".split()
                    if kind == "retest":
                        checks += ["change", "prior_behavior"]
                    dist = pin(["built", tree])
                    facts = dict(
                        tree=tree,
                        distribution=dist,
                        checks=sorted(checks),
                        passed=n != 12,
                        tools=pin([case, n, "isolated tools"]),
                        provenance=pin(origins),
                    )
                elif kind == "request":
                    facts = dict(base=tree, feedback=pin("add requested control"))
                elif kind == "accept":
                    facts = dict(tree=tree, distribution=dist, accepted=True)
                elif kind == "export":
                    roles = "operator reviewer"
                    facts = dict(
                        tree=tree,
                        distribution=dist,
                        archive=pin(["archive", tree]),
                        documentation=pin(reply),
                        private_inputs=False,
                    )
                elif kind == "reproduce":
                    roles = "reproducer host"
                    facts = dict(
                        tree=tree,
                        distribution=dist,
                        archive=pin(["archive", tree]),
                        fresh_host=True,
                        offline=True,
                        edits=False,
                        tests=True,
                        replay=True,
                    )
                subject = dict(context=context, prior=prior, at=at, facts=facts)
                data = dict(facts=facts, signatures=self.certs(roles, kind, subject))
            event = dict(kind=kind, data=data, at=at)
            events.append(event)
            prior = pin([prior, event])
        finish = at + 20
        item = dict(
            id=key,
            start=self.start,
            events=events,
            outcome=dict(
                state=state,
                incidents=[],
                intervention="none",
                finish=finish,
                intervals=[
                    dict(kind="active_ms", until=at),
                    dict(kind="cleanup_ms", until=finish),
                ],
                memory=memory,
                ledger=dict(calls=calls, tokens=calls * 13, cost_micros=calls * 16),
            ),
        )
        self.audit(item)
        return item
