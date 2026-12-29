"""Disposable trust roots and invented commitments, never eligible for live use."""
import copy
import json
from pathlib import Path
import tempfile
import time
import unittest
from uuid import uuid4

from creation_worker import key_id, sign
from creation_evidence import certificate, pin
from test_creation_worker import fresh_key
import evaluate_agents as ev
import trial_cohort as cohort


def fresh():
    return pin(str(uuid4()))


def sample(keys):
    now = int(time.time() * 1000)
    tasks = []
    cases = (
        ["expense", "habit"] + ["unseen"] * 5 + ["other"] * 13 + sorted(cohort.CONTROLS)
    )
    for i, case in enumerate(cases):
        group = ("developer" if i % 2 else "creator") if i < 10 else None
        tasks.append(
            dict(
                id=fresh(),
                note=fresh(),
                source=fresh(),
                case=case,
                paired=tasks[0]["id"] if case in ev.PAIRS else None,
                group=group,
                stratum=pin("paired tasks") if group else None,
                participant=fresh() if group else None,
                consent=fresh() if group else None,
            )
        )
    drills = [
        dict(id=fresh(), assignment=tasks[i]["id"], kind=kind)
        for i, kind in enumerate(ev.INTERRUPTIONS * 4)
    ]
    scope = dict(
        schema="creator.cohort.v2",
        origin="offline_control",
        frozen=now - 400000,
        issued=now - 300000,
        selected=now - 350000,
        expires=now + 600000,
        identities=keys,
        material={k: fresh() for k in cohort.MATERIAL},
        roster=tasks,
        interruptions=drills,
        route=dict(
            provider="test",
            model="test-version",
            input_micros_per_million=2,
            output_micros_per_million=4,
        ),
        prerequisites={
            k: fresh()
            for k in [
                *ev.SIGNOFFS,
                "module",
                "product",
                "funding",
                "stop_drill",
                "disclosure",
                "custody",
            ]
        },
        protected=[fresh(), fresh()],
        limits=dict(
            calls=600, funding=10000, run_micros=500, **dict.fromkeys(ev.TIMES, 100000)
        ),
    )
    rows = []
    for i, task in enumerate(tasks):
        control = task["case"] == "android_voice"
        success = not control and i not in range(16, 20)
        stages = (
            cohort.STAGES[:]
            if success
            else cohort.STAGES[:3]
            if control
            else cohort.STAGES[:1]
        )
        history = []
        checks = []
        for j in range(2 if success else 0):
            history.append(
                dict(
                    parent=history[0]["tree"] if j else scope["material"]["starter"],
                    tree=fresh(),
                    files=fresh(),
                    test=fresh(),
                    changes=["domain", "storage", "ui"],
                )
            )
            checks.append(
                dict(
                    tree=history[j]["tree"],
                    receipt=fresh(),
                    build=fresh(),
                    data=fresh(),
                    rubric=scope["material"]["rubric"],
                    passed=sorted(
                        cohort.CHECKS
                        | cohort.REQUIRED.get(task["case"], set())
                        | (cohort.CHANGE if j else set())
                    ),
                )
            )
        jobs = [
            (stage, role)
            for stage in stages
            for role in cohort.TURN_ROLES.get(stage, ())
        ]
        turns = [
            dict(
                index=j + 1,
                stage=stage,
                role=role,
                repair=False,
                request=fresh(),
                response=fresh(),
                receipt=fresh(),
                approval=fresh(),
                effect=fresh(),
                route=pin(scope["route"]),
                input=100,
                output=200,
                cost_ms=10,
                cost_micros=1,
            )
            for j, (stage, role) in enumerate(jobs)
        ]
        tools = [
            dict(
                turn=j + 1,
                receipt=fresh(),
                cleanup=fresh(),
                output=fresh(),
                elapsed_ms=5,
            )
            for j, (stage, _) in enumerate(jobs)
            if stage in ("code", "change")
        ]
        run = fresh()
        rows.append(
            dict(
                id=task["id"],
                run=run,
                origin="offline_control",
                decision=fresh(),
                route=pin(scope["route"]),
                policy=pin(scope["material"]),
                started=now - 200000,
                finished=now - 10000,
                preview=now - 100000 if success else None,
                active_ms=10000,
                approval_ms=1000,
                queue_ms=500,
                cleanup_ms=5,
                state="unsupported"
                if control
                else "accepted"
                if success
                else "withdrawn",
                graph=dict(
                    schema="creator.trial.v2",
                    plan=fresh(),
                    run=run,
                    assignment=task["id"],
                    stages=stages,
                ),
                turns=turns,
                tools=tools,
                history=history,
                checks=checks,
                issues=[],
                confusion=False,
                manual=False,
                tests=False,
                specification=False,
                coaching=False,
                repairs=0,
                critical=0,
                held=0,
                audit=fresh(),
                cleanup=fresh(),
                delivery=dict(
                    tree=history[1]["tree"],
                    acceptance=fresh(),
                    export=fresh(),
                    reproduced="passed",
                    host=keys["host"],
                    operator=keys["reproducer"],
                    build=checks[-1]["build"],
                    data=checks[-1]["data"],
                )
                if success
                else None,
            )
        )
    effects = [t["effect"] for r in rows for t in r["turns"]]
    body = dict(
        scope=pin(scope),
        closed=now,
        attempts=rows,
        recoveries=[
            dict(
                id=d["id"],
                run=rows[i]["run"],
                outcome="failed" if not i else "resumed",
                receipt=fresh(),
            )
            for i, d in enumerate(drills)
        ],
        ledger=dict(
            held=0,
            charged=len(effects),
            calls=len(effects),
            tokens=len(effects) * 300,
            effects=pin(effects),
        ),
    )
    return scope, body


class TrialEvidence(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.folder = tempfile.TemporaryDirectory()
        cls.addClassCleanup(cls.folder.cleanup)
        cls.root = Path(cls.folder.name)
        cls.keys = {r: fresh_key(cls.root, r) for r in cohort.ROLES}
        cls.identities = {r: key_id(pub) for r, (_, pub) in cls.keys.items()}

    def setUp(self):
        self.scope, self.body = sample(self.identities)
        self.rows = self.body["attempts"]
        self.active = self.root / "active"
        self.active.write_text(pin(self.scope))

    def result(self):
        return cohort.derive(self.scope, self.body)[0]

    def signed(self):
        def seal(action, value):
            return {
                r: sign(pair[0], certificate(action, value, r))
                for r, pair in self.keys.items()
            }

        result = self.result()
        close = dict(scope=pin(self.scope), evidence=pin(self.body), result=pin(result))
        return dict(
            scope=self.scope,
            body=self.body,
            result=result,
            registration=seal("browser.register.v2", self.scope),
            signatures=seal("browser.close.v2", close),
        )

    def test_detached_verification_and_consumption(self):
        record = self.signed()
        changed = copy.deepcopy(record)
        changed["body"]["attempts"][0]["manual"] = True
        with self.assertRaises((ValueError, RuntimeError)):
            cohort.verify(changed, self.root, rehearsal=True)
        with self.assertRaises(ValueError):
            cohort.verify(record, self.root)
        report = cohort.verify(record, self.root, rehearsal=True)
        self.assertNotIn(self.rows[0]["run"], json.dumps(report))
        self.assertEqual(report["result"]["decision"], "stop")
        with self.assertRaises(ValueError):
            cohort.verify(record, self.root, rehearsal=True)

    def test_reject_roster_controls_policy_and_synthetic(self):
        trust = {r: v[1] for r, v in self.keys.items()}
        for action in ("origin", "control", "reuse", "policy", "before_freeze"):
            s = copy.deepcopy(self.scope)
            if action == "origin":
                s["origin"] = "offline_control"
            if action == "control":
                s["roster"] = [t for t in s["roster"] if t["case"] != "android_voice"]
            if action == "reuse":
                s["roster"][2]["note"] = s["protected"][0]
            if action == "before_freeze":
                s["selected"] = s["frozen"]
            if action == "policy":
                s["material"]["generator"] = fresh()
            else:
                self.active.write_text(pin(s))
            with self.subTest(action=action), self.assertRaises(ValueError):
                cohort.authorize(
                    s,
                    trust,
                    self.active,
                    int(time.time() * 1000),
                    rehearsal=action != "origin",
                )

    def test_untrusted_measurements(self):
        for label in (
            "synthetic",
            "route",
            "receipt",
            "retry",
            "missing",
            "response",
            "control",
            "files",
            "checks",
            "delivery",
            "operator",
            "ledger",
            "roster",
            "run",
            "time",
            "proof",
            "unknown",
        ):
            b = copy.deepcopy(self.body)
            rows = b["attempts"]
            row = rows[0]
            if label == "synthetic":
                row["origin"] = "live"
            if label == "route":
                row["route"] = fresh()
            if label == "receipt":
                row["tools"][0]["receipt"] = row["turns"][0]["receipt"]
            if label == "retry":
                row["turns"].append(row["turns"][0])
            if label == "missing":
                rows.pop(19)
            if label == "response":
                row["turns"][0]["response"] = rows[1]["turns"][0]["response"]
            if label == "control":
                next(r for r in rows if r["state"] == "unsupported")["tools"] = row[
                    "tools"
                ]
            if label == "files":
                row["history"][1]["parent"] = fresh()
            if label == "checks":
                row["checks"][0]["passed"].remove("cents")
            if label == "delivery":
                row["delivery"]["tree"] = fresh()
            if label == "operator":
                row["delivery"]["host"] = self.identities["operator"]
            if label == "ledger":
                b["ledger"]["charged"] += 1
            if label == "roster":
                rows.reverse()
            if label == "run":
                b["recoveries"][0]["run"] = fresh()
            if label == "time":
                row["finished"] = row["started"] - 1
            if label == "proof":
                row["turns"][0]["response"] = self.scope["protected"][0]
            if label == "unknown":
                row["unrecorded"] = True
            with self.subTest(label=label), self.assertRaises(ValueError):
                cohort.derive(self.scope, b)

    def test_exact_boundaries_and_undefined(self):
        card = self.result()
        self.assertEqual(card["blocked"], ["offline_control"])
        self.assertEqual(card["outcomes"]["end_to_end"], ev.rate(16, 20))
        self.assertEqual(card["recovery"], ev.rate(19, 20))
        self.assertEqual(card["timing"]["time_to_stop_ms"]["observed"], 4)
        self.assertEqual(card["states"]["withdrawn"], 4)
        self.assertEqual(card["totals"]["failed_cost_micros"], 4)
        self.rows[12]["manual"] = True
        self.body["recoveries"][1]["outcome"] = "failed"
        self.assertTrue({"recovery", "end_to_end"} <= set(self.result()["blocked"]))
        empty = ev.score_browser(self.scope["limits"], [], [], [])
        self.assertEqual(empty["decision"], "stop")
        for name in ("interval", "rate"):
            self.assertIsNone(empty["outcomes"]["original"][name])
        self.assertIsNone(empty["totals"]["per_accepted_micros"])

    def test_pending_delivery_and_timing_stop(self):
        row = self.rows[0]
        row["graph"]["stages"].pop()
        row["delivery"].update(
            reproduced="pending", host=None, operator=None, build=None, data=None
        )
        report = self.result()
        self.assertIn("reproduction", report["blocked"])
        self.assertEqual(report["reproductions"]["pending"], 1)
        for row in self.rows:
            if row["preview"] is not None:
                row["preview"] += 1
        self.assertIn("preview_ms", self.result()["blocked"])

    def test_replay_across_separately_registered_proofs(self):
        first = self.signed()
        cohort.verify(first, self.root, rehearsal=True)
        prior = self.rows[0]["turns"][0]["response"]
        self.setUp()
        self.rows[0]["turns"][0]["response"] = prior
        second = self.signed()
        with self.assertRaises(ValueError):
            cohort.verify(second, self.root, rehearsal=True)

    def test_revocation_and_cli_denial(self):
        import subprocess
        import sys
        from product_runner import sha

        record = self.signed()
        name = self.root / "disposable.json"
        name.write_text(json.dumps(record))
        result = subprocess.run(
            [
                sys.executable,
                "-B",
                "tools/trial_cohort.py",
                "--record",
                name,
                "--sha256",
                sha(name.read_bytes()),
                "--trust",
                self.root,
            ],
            capture_output=True,
            check=False,
        )
        self.assertEqual(result.returncode, 2)
        self.assertEqual(json.loads(result.stdout)["decision"], "stop")
        self.assertNotIn(self.rows[0]["id"].encode(), result.stdout + result.stderr)
        stop = self.root / "STOP"
        stop.touch()
        try:
            with self.assertRaises(ValueError):
                cohort.verify(record, self.root, rehearsal=True)
        finally:
            stop.unlink()

    def test_hidden_duplicate_and_broken_reproduction(self):
        turns = self.rows[0]["turns"]
        extra = copy.deepcopy(turns[-1])
        extra.update(
            index=len(turns) + 1,
            request=fresh(),
            response=fresh(),
            effect=fresh(),
            receipt=fresh(),
            approval=fresh(),
        )
        turns.append(extra)
        with self.assertRaises(ValueError):
            cohort.attempt(
                self.scope,
                self.scope["roster"][0],
                self.rows[0],
                self.body["closed"],
                lambda _: None,
            )
        turns.pop()
        self.rows[0]["delivery"]["data"] = fresh()
        with self.assertRaises(ValueError):
            self.result()

    def test_safety_and_people(self):
        self.rows[0]["issues"] = ["missing_audit"]
        self.rows[1]["confusion"] = True
        self.rows[3]["tests"] = True
        self.rows[5]["coaching"] = True
        self.rows[12]["held"] = 4
        self.body["ledger"]["held"] = 4
        card = self.result()
        self.assertTrue(
            {"safety", "accounting", "assistance", "release_state", "developer"}
            <= set(card["blocked"])
        )
        self.assertIsNone(card["totals"]["per_end_to_end_micros"])


class ProductForecast(unittest.TestCase):
    def test_whole_route_budget_and_time_overruns(self):
        pair = dict(
            origin="loopback",
            proof=fresh(),
            trial_scope=fresh(),
            micros=600,
            requests=2,
            review=dict(
                dispatch=False,
                tariff=dict(
                    provider="openai",
                    model="gpt-test",
                    input_micros_per_million=3000000,
                    output_micros_per_million=15000000,
                ),
                turns=[dict(input_tokens=50, output_tokens=10, micros=300)] * 2,
            ),
        )
        plan = dict(
            pair=pair["proof"],
            tariff=pin(pair["review"]["tariff"]),
            input_tokens=1000,
            output_tokens=200,
            image_micros=1000,
            observed_ms=[1000, 1250],
            request_seconds=30,
            tools=dict(
                build=[120] * 3, checks=[100] * 3, recovery=[120] * 2, cleanup=[120]
            ),
            ceiling_micros=161000,
        )
        report = cohort.forecast(pair, plan)
        self.assertEqual(
            (report["calls"], report["seconds"], report["maximum_micros"]),
            (23, 1710, 161000),
        )
        self.assertEqual(report["over_seconds"], 0)
        self.assertFalse(report["dispatch"])
        self.assertEqual(report["origin"], "loopback")
        over = cohort.forecast(
            pair, plan | dict(ceiling_micros=160999, request_seconds=40)
        )
        self.assertEqual((over["over_seconds"], over["over_micros"]), (140, 1))
        self.assertFalse(over["dispatch"])
        self.check_forecast_cli(pair, plan)
        for edit in [
            dict(pair=fresh()),
            dict(tariff=fresh()),
            dict(input_tokens=49),
            dict(image_micros=None),
            dict(observed_ms=[1, 30001]),
            dict(request_seconds=91),
            dict(ceiling_micros=True),
            dict(tools=plan["tools"] | dict(recovery=[121])),
            dict(tools={}),
        ]:
            with self.subTest(edit=edit), self.assertRaises(ValueError):
                cohort.forecast(pair, plan | edit)
        for edit in [
            dict(micros=610),
            dict(requests=1),
            dict(trial_scope=None),
            dict(origin="simulated"),
        ]:
            with self.subTest(edit=edit), self.assertRaises(ValueError):
                cohort.forecast(pair | edit, plan)

    def check_forecast_cli(self, pair, plan):
        import subprocess
        import sys
        from hashlib import sha256

        with tempfile.TemporaryDirectory() as tmp:

            def run(proposal, wrong=False):
                cmd = [sys.executable, "-B", "tools/product_forecast.py"]
                for name, data in (("pair", pair), ("proposal", proposal)):
                    path = Path(tmp) / name
                    path.write_text(json.dumps(data))
                    digest = sha256(path.read_bytes()).hexdigest()
                    cmd.extend(
                        [
                            "--" + name,
                            str(path),
                            "--" + name + "-sha256",
                            fresh() if wrong else digest,
                        ]
                    )
                return subprocess.run(cmd, capture_output=True, timeout=8)

            ok = run(plan)
            self.assertEqual(ok.returncode, 0, ok.stderr)
            self.assertEqual(json.loads(ok.stdout)["maximum_micros"], 161000)
            self.assertEqual(run(plan | dict(ceiling_micros=0)).returncode, 1)
            self.assertEqual(run(plan, wrong=True).returncode, 2)


class LocalEvidence(unittest.TestCase):
    def test_replay_report_binds_export_and_retained_digest(self):
        import replay_local as replay

        receipt = dict(
            archive=fresh(),
            tree=fresh(),
            seal=fresh(),
            manifest=fresh(),
            profile="offline",
            schema="local.export.v1",
            bytes=4096,
        )
        rows = fresh()
        report = dict(
            schema="local.replay.v1",
            status="offline_replayed",
            profile="offline",
            dispatch=False,
            receipt=pin(receipt),
            archive=receipt["archive"],
            tree=receipt["tree"],
            seal=receipt["seal"],
            manifest=receipt["manifest"],
            journeys=[
                "two_days",
                "trend",
                "tag_filter",
                "clear_filter",
                "reload",
                "backup",
                "restore",
                "restart",
            ],
            browser=replay.BROWSER,
            first=rows,
            second=rows,
            backup=fresh(),
        )
        replay.check_report(receipt, report, pin(report))
        with self.assertRaises(ValueError):
            replay.check_report(receipt, report, fresh())
        for edit in [
            dict(first=fresh()),
            dict(status="live"),
            dict(dispatch=0),
            dict(archive=fresh()),
            dict(seal=fresh()),
            dict(manifest=fresh()),
            dict(browser=fresh()),
            dict(journeys=[]),
            dict(tree=fresh()),
            dict(receipt=fresh()),
            dict(extra="data"),
            dict(backup=""),
        ]:
            with self.subTest(edit=edit), self.assertRaises(ValueError):
                replay.check_report(receipt, report | edit, pin(report | edit))

    def test_never_promotes_rehearsal_or_partial_evidence(self):
        import trial_evidence

        self.assertTrue(
            hasattr(trial_evidence, "local_evidence"), "No local receipt verifier"
        )
        for profile in ["offline", "live"]:
            with self.assertRaises(ValueError):
                trial_evidence.local_evidence({"profile": profile}, "f" * 64)


if __name__ == "__main__":
    unittest.main()
