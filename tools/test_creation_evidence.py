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
            [DEBUG, "module-rehearsal", self.root],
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
        access = sign(self.keys[role][0], ["preview", self.pin, role, pin(arguments)])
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
        folder = x.root / ("reproducer" if rebuild else role)
        folder.mkdir(mode=0o700, exist_ok=True)
        return w.Host(folder, role, x.keys["reproducer" if rebuild else role][0], trust)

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


def journey():
    import creation_evidence as ev
    from verify_product import trial_export

    with fixture(remote=Destination) as f:
        x = Experiment(f)
        active = x.root / "active"
        journal = x.root / "proofs.db"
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
        result["rebuild"] = built(x, "rebuild", result["export"]["files"]["app.mjs"])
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


def crash_boundaries():
    # Stall a real child on the assignment lock. Terminate only our own child,
    # then repeat once the loopback peer has read the request.
    with fixture(remote=Destination) as f:
        x = Experiment(f)
        proposal = x.prepare()
        lease = x.invoke(proposal)["lease"]
        payload = canonical(dict(action="dispatch", lease=lease, input=x.last["input"]))

        def interrupted(arrived):
            with subprocess.Popen(
                [DEBUG, "module-rehearsal", x.root],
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
        assert x.settle(x.usage(lease))["payload"]["micros"] == 150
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
