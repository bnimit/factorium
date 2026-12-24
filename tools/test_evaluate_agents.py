"""Fictional aggregate inputs and adversarial controls for the offline scorer."""
from copy import deepcopy
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import evaluate_agents as ev


def pin(value):
    return sha256(str(value).encode()).hexdigest()


def example():
    # Test the arithmetic of a claimed live route using invented references.
    # The command never authenticates those claims or grants release authority.
    cases = ["expense", "habit"] + ["unseen"] * 5 + ["other"] * 13
    tasks = [dict(id=pin(i), case=name, parent=None) for i, name in enumerate(cases)]
    for name in ["no_chart", "paraphrase", "negation", "correction", "android_voice"]:
        tasks.append(
            dict(
                id=pin(name),
                case=name,
                parent=None if name == "android_voice" else pin(0),
            )
        )
    route = dict(
        provider="openai",
        model=pin("fictional-model"),
        runtime="browser",
        origin="live",
    )
    plan = dict(
        schema="agent-cohort.v1",
        freeze=pin("fictional freeze"),
        protected=[pin("sealed")],
        assignments=tasks,
        routes=[route],
        recovery=list(ev.INTERRUPTIONS) * 4,
        creators=["beginner"] * 5 + ["developer"] * 5,
        limits=dict(calls=60, cost_micros=3000, **dict.fromkeys(ev.TIMES, 1000)),
    )
    rows = []
    for i, task in enumerate(tasks):
        row = dict(
            id=task["id"],
            route_pin=ev.binding([plan["freeze"], route]),
            state="accepted",
            origin="live",
            inputs=[pin("safe")],
            receipts={k: pin((i, k)) for k in ev.RECEIPTS},
            responses=[pin((i, "first")), pin((i, "second"))],
            files=dict(supplied=2, generated=3, repaired=1, manual=0),
            actors=[pin("author"), pin("evaluator"), pin("operator")],
            checks=sorted(ev.CHECKS),
            incidents=[],
            intervention="none",
            metrics=dict(
                calls=2,
                cost_micros=100,
                tokens=12,
                repairs=1,
                **dict.fromkeys(ev.TIMES, 10),
            ),
        )
        row["receipts"].update(
            note=task["id"],
            provider=row["responses"][0],
            change_provider=row["responses"][1],
        )
        for name in ["starter", "initial", "changed"]:
            row["receipts"][name] = pin((i, name))
        for name, source in ev.LINKS.items():
            row["receipts"][name] = row["receipts"][source]
        rows.append(row)
    rows[-1].update(
        state="unsupported",
        receipts={k: pin(k) for k in ev.CONTROL},
        checks=["constraints_preserved", "clarified"],
        files=dict.fromkeys(ev.FILES, 0),
    )
    rows[-1]["receipts"]["note"] = tasks[-1]["id"]
    evidence = dict(
        route=route,
        attempts=rows,
        recovery=["resumed"] * 20,
        creators=["independent"] * 10,
        signoffs=list(ev.SIGNOFFS),
    )
    return plan, dict(
        freeze=plan["freeze"], registration=ev.binding(plan), routes=[evidence]
    )


class Integrity(unittest.TestCase):
    def setUp(self):
        self.plan, self.results = example()
        self.route = self.results["routes"][0]
        self.rows = self.route["attempts"]

    def score(self):
        return ev.score(self.plan, self.results)["routes"][0]

    def test_failures_visible(self):
        self.rows[0]["inputs"] += self.plan["protected"]
        self.rows[1]["responses"][0] = self.rows[2]["responses"][0]
        self.rows[3]["files"]["manual"] = 1
        self.rows[4]["receipts"].pop("task")
        self.rows[-1]["state"] = "accepted"
        self.rows.append(deepcopy(self.rows[5]))
        s = self.score()
        for issue in (
            "benchmark_leakage",
            "replayed_response",
            "unsupported_substitution",
            "manual_edit",
            "duplicate_retry",
            "missing_receipt",
        ):
            self.assertGreater(s["issues"][issue], 0)
        self.assertEqual(s["eligible"], 20)
        self.assertEqual(s["autonomous"], 14)
        self.assertEqual(s["manual_code"], 1)
        self.assertEqual(s["decision"], "stop")
        self.assertTrue(s["accounting_uncertain"])

    def test_thresholds_and_denominators(self):
        for i, reason in enumerate(["timeout", "refused", "budget", "abandoned"]):
            self.rows[i + 7]["state"] = reason
        s = self.score()
        self.assertEqual(s["autonomous"], 16)
        self.assertEqual(s["wilson95"], [0.58398, 0.91934])
        self.assertEqual(s["metrics"]["cost_per_success_micros"], 156.25)
        self.assertEqual(s["decision"], "review_required")
        self.assertFalse(s["release_authorized"])
        self.rows.pop(11)
        s = self.score()
        self.assertEqual((s["eligible"], s["autonomous"]), (20, 15))
        self.assertEqual(s["issues"]["missing_attempt"], 1)
        self.assertIsNone(s["metrics"]["cost_per_success_micros"])
        self.assertEqual(s["decision"], "stop")

    def test_no_simulated_credit_or_hidden_assistance(self):
        for i, kind in enumerate(("spec", "tests", "code")):
            self.rows[i]["intervention"] = kind
        self.rows[3]["origin"] = "fixture"
        self.rows[4]["receipts"]["rebuilt"] = pin("different")
        self.rows[5]["actors"][2] = self.rows[5]["actors"][0]
        self.rows[6]["checks"].remove("prior_behavior")
        self.assertEqual(self.score()["autonomous"], 13)
        self.plan["routes"][0]["origin"] = "simulated"
        self.results["registration"] = ev.binding(self.plan)
        for row in self.rows:
            row["origin"] = "simulated"
            row["route_pin"] = ev.binding([self.plan["freeze"], self.route["route"]])
        s = self.score()
        self.assertEqual(s["autonomous"], 0)
        self.assertIsNone(s["metrics"]["cost_per_success_micros"])
        self.assertEqual(s["decision"], "stop")

    def test_breaches_override_rates(self):
        self.route["recovery"][0] = "failed"
        self.route["creators"][0] = "coached"
        self.assertEqual(self.score()["decision"], "review_required")
        self.route["recovery"][1] = "unsafe"
        self.route["creators"][1] = "confused"
        self.rows[0]["incidents"] = ["duplicate_effect", "unapproved_spend"]
        self.rows[4]["metrics"]["cost_micros"] = 5000
        self.rows[3]["metrics"]["queue_ms"] = 3000
        self.rows[4]["metrics"]["queue_ms"] = 3000
        s = self.score()
        self.assertEqual(s["decision"], "stop")
        self.assertEqual(s["metrics"]["queue_ms"]["p95"], 3000)
        self.assertTrue(
            {"recovery", "creators", "cost_micros", "queue_ms", "authority"}
            <= set(s["blocked"])
        )

    def test_cross_route_replay(self):
        plan = deepcopy(self.plan["routes"][0])
        plan["provider"] = "anthropic"
        self.plan["routes"].append(plan)
        route = deepcopy(self.route)
        route["route"] = plan
        self.results["routes"].append(route)
        self.results["registration"] = ev.binding(self.plan)
        for s in ev.score(self.plan, self.results)["routes"]:
            self.assertEqual(s["autonomous"], 0)
            self.assertIn("replayed_response", s["issues"])

    def test_freeze_and_input_integrity(self):
        self.results["freeze"] = pin("changed")
        with self.assertRaises(ValueError):
            self.score()
        self.results["freeze"] = self.plan["freeze"]
        self.rows[0]["metrics"]["calls"] = True
        with self.assertRaises(ValueError):
            self.score()
        self.rows[0]["metrics"]["calls"] = 2
        self.plan["assignments"].append(self.plan["assignments"][0])
        with self.assertRaises(ValueError):
            self.score()

    def test_swapped_evidence(self):
        a, b = self.rows[8:10]
        a["receipts"], b["receipts"] = b["receipts"], a["receipts"]
        result = self.score()
        self.assertEqual(result["issues"]["wrong_subject"], 2)
        self.assertEqual(result["autonomous"], 18)
        self.assertEqual(result["decision"], "stop")

    def test_frozen_route(self):
        self.rows[0]["route_pin"] = pin("another model")
        summary = self.score()
        self.assertEqual(summary["issues"]["route_mismatch"], 1)
        self.assertEqual(summary["autonomous"], 19)
        self.assertIn("trial_halt", summary["blocked"])

    def test_zero_assignments(self):
        self.plan.update(assignments=[], protected=[], creators=[], recovery=[])
        self.plan["routes"][0]["model"] = None
        self.route.update(attempts=[], creators=[], recovery=[], signoffs=[])
        self.results["registration"] = ev.binding(self.plan)
        s = self.score()
        self.assertEqual(s["evidence"], "unverified")
        self.assertEqual(s["metrics"]["calls"], 0)
        self.assertIsNone(s["wilson95"])
        self.assertIsNone(s["metrics"]["cost_per_success_micros"])
        self.assertEqual(s["decision"], "stop")

    def test_service_and_aggregate_budget(self):
        # Two matched routes, each under budget separately.
        for i, name in enumerate(["booking", "inventory", "feedback"], 7):
            self.plan["assignments"][i]["case"] = name
        copy = deepcopy(self.route)
        copy["route"].update(provider="openrouter", runtime="service")
        for row in copy["attempts"]:
            row["route_pin"] = ev.binding([self.plan["freeze"], copy["route"]])
            for k in (ev.RECEIPTS - {"note"}) & row["receipts"].keys():
                row["receipts"][k] = pin("second" + row["receipts"][k])
            row["responses"] = [pin("second" + ref) for ref in row["responses"]]
        self.plan["routes"].append(copy["route"])
        self.results["routes"].append(copy)
        self.results["registration"] = ev.binding(self.plan)
        totals = ev.score(self.plan, self.results)
        self.assertEqual(totals["totals"]["calls"], 100)
        self.assertEqual(totals["decision"], "stop")
        self.assertTrue(
            all("aggregate_budget" in r["blocked"] for r in totals["routes"])
        )
        self.plan["limits"].update(calls=100, cost_micros=5000)
        self.results["registration"] = ev.binding(self.plan)
        self.assertEqual(
            ev.score(self.plan, self.results)["decision"], "review_required"
        )

    def test_missing_preview_is_not_zero_latency(self):
        self.rows[8]["state"] = "timeout"
        self.rows[8]["metrics"]["preview_ms"] = None
        self.assertEqual(self.score()["metrics"]["preview_ms"]["observed"], 24)
        self.rows[8]["state"] = "accepted"
        self.assertEqual(self.score()["decision"], "stop")

    def test_unreviewed_route_is_unverified(self):
        self.route["signoffs"].remove("independent_isolation")
        s = self.score()
        self.assertEqual(s["evidence"], "unverified")
        self.assertEqual(s["autonomous"], 0)
        self.assertIn("trial_halt", s["blocked"])

    def test_pair_and_creator_gates(self):
        self.rows[20]["state"] = "rejected"
        self.route["creators"][3:5] = ["failed", "withdrawn"]
        s = self.score()
        self.assertEqual(s["eligible"], 20)
        self.assertEqual(s["controls"]["no_chart"], dict(assigned=1, passed=0))
        self.assertEqual(s["creators"]["beginner"]["assigned"], 5)
        self.assertTrue({"required_cases", "creators"} <= set(s["blocked"]))

    def test_denied_payloads(self):
        original = deepcopy(self.rows[1])
        for change in (
            {"note": "private-sentinel"},
            {"state": "private-sentinel"},
            {"inputs": ["private-sentinel"]},
            {"origin": "other"},
        ):
            self.rows[1] = original | change
            with self.assertRaises(ValueError):
                self.score()
        self.rows[1] = original
        self.plan["limits"]["calls"] += 1
        with self.assertRaises(ValueError):
            self.score()

    def test_cli(self):
        with tempfile.TemporaryDirectory() as tmp:

            def run(plan, results, bad_pin=False):
                args = [sys.executable, "-I", "-B", str(Path(ev.__file__).resolve())]
                for name, data in [("registration", plan), ("results", results)]:
                    path = Path(tmp) / name
                    path.write_bytes(data)
                    args.extend(
                        [
                            "--" + name,
                            str(path),
                            "--" + name + "-sha256",
                            pin("wrong") if bad_pin else sha256(data).hexdigest(),
                        ]
                    )
                r = subprocess.run(
                    args, cwd=tmp, env={}, capture_output=True, timeout=10
                )
                self.assertNotIn(b"private-sentinel", r.stderr + r.stdout)
                return r

            plan = json.dumps(self.plan).encode()
            results = json.dumps(self.results).encode()
            self.assertEqual(run(plan, results, True).returncode, 2)
            self.assertEqual(
                run(plan, b'{"freeze":"private-sentinel","freeze":1}').returncode, 2
            )
            r = run(plan, results)
            self.assertEqual(r.returncode, 0)
            self.assertNotIn(pin("sealed").encode(), r.stdout)
            self.assertEqual(
                json.loads(r.stdout)["routes"][0]["decision"], "review_required"
            )


def exercise():
    outcome = unittest.TextTestRunner(verbosity=0).run(
        unittest.defaultTestLoader.loadTestsFromTestCase(Integrity)
    )
    if not outcome.wasSuccessful():
        raise SystemExit(1)
    print(
        "PASS offline cohort integrity, replay, leakage, unsupported substitutions, interventions, retries and missing receipts"
    )


if __name__ == "__main__":
    if sys.argv[1:] in (["--example"], ["--demo"]):
        plan, results = example()
        plan["routes"][0]["origin"] = "simulated"
        for row in results["routes"][0]["attempts"]:
            row["origin"] = "simulated"
            row["route_pin"] = ev.binding([plan["freeze"], plan["routes"][0]])
        results["registration"] = ev.binding(plan)
        output = (
            ev.score(plan, results)
            if sys.argv[1] == "--demo"
            else dict(registration=plan, results=results)
        )
        print(json.dumps(output, sort_keys=True, indent=2))
    else:
        unittest.main()
