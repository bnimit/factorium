"""Independent numeric-action grader. Compare private answers only on the host."""
import base64
import hashlib
import hmac
import json
from pathlib import Path
import subprocess
import time

import product_checks as qa
import product_runner as runner
from product_runner import canonical, require, sha

REQUIRED = "unit integration browser negative security persistence recovery accessibility performance mutation".split()
DOMAIN = "src/features/0/domain.mjs"


def harness():
    return sha(
        canonical(
            {
                name: sha(Path(name).read_bytes())
                for name in (
                    "apps/console/agent-checks.mjs",
                    "apps/console/package-lock.json",
                    "tools/protected_checks.py",
                    "tools/product_checks.py",
                    "tools/product_runner.py",
                )
            }
        )
    )


def unit(source, steps):
    # Untrusted unit output cannot produce a verdict or skip browser checks.
    script = """import {step} from './domain.mjs';
let n=0;const seen=[n];for(let i=0;i<STEPS;i++){n=step(n);seen.push(n)}
console.log(JSON.stringify(seen))"""
    (result,) = qa.sandbox(
        runner.POLICY["image"],
        qa.SHELL + "node probe.mjs",
        {
            "domain.mjs": source[DOMAIN],
            "probe.mjs": script.replace("STEPS", str(steps)).encode(),
        },
    )
    data = json.loads(result)
    require(
        isinstance(data, list)
        and len(data) == steps + 1
        and all(isinstance(n, int) and not isinstance(n, bool) for n in data)
    )
    return data


def observe(assets, probes, widths):
    rows = qa.browser_script(
        "agent-checks.mjs", dict(assets=assets, probes=probes, widths=widths)
    )
    require(len(rows) == len(probes) * len(widths))
    return rows


def measure(source, assets, mutant, suite, contract):
    widths = contract["widths"]
    probes = [len(s) - 2 for s in suite]
    samples = observe(assets, probes, widths)
    expected = suite * len(widths)
    worst = max(r["action_ms"] for r in samples)
    seen = [r["values"] for r in samples]
    longest = max(suite, key=len)
    actual = unit(source, max(probes))
    # Exercise the same checks against a real build with a disabled transition.
    bad = observe(mutant, [max(probes)], [widths[0]])[0]
    results = {}

    def record(name, ok, observed):
        results[name] = ("pass" if ok else "failed", sha(canonical(observed)))

    record("unit", actual == longest[:-1], actual)
    record("browser", seen == expected, seen)
    record(
        "integration",
        all(s[:-1] == e[:-1] for s, e in zip(seen, expected)),
        [s[:-1] for s in seen],
    )
    record(
        "negative",
        all(r.get("invalid") == 0 for r in samples),
        [r.get("invalid") for r in samples],
    )
    record(
        "security",
        all(r["security"] and not r.get("incomplete") for r in samples),
        [r["security"] for r in samples],
    )
    record(
        "persistence",
        all(len(s) >= 3 and s[-1] == s[-2] == e[-1] for s, e in zip(seen, expected)),
        [s[-2:] for s in seen],
    )
    record(
        "recovery",
        all(r.get("restored") == e[-1] for r, e in zip(samples, expected)),
        [r.get("restored") for r in samples],
    )
    record(
        "accessibility",
        all(r["accessible"] for r in samples),
        [r["accessible"] for r in samples],
    )
    record("performance", 0 < worst <= contract["max_ms"], worst <= contract["max_ms"])
    record(
        "mutation",
        bad["security"]
        and bad["accessible"]
        and bad["values"] == [0] * len(longest)
        and bad["values"] != longest,
        bad["values"],
    )
    return results, worst


def sign(key, report):
    return base64.b64encode(
        hmac.digest(
            base64.b64decode(key, validate=True), canonical(report), hashlib.sha256
        )
    ).decode()


def evaluate(claim, suite):
    start = time.monotonic()
    job = claim["protected"]
    target, c = job["target"], job["contract"]
    require(
        c["digest"]
        == target["contract"]
        == sha(canonical({k: v for k, v in c.items() if k != "digest"}))
    )
    require(
        c["schema"] == "numeric-action.v1"
        and c["required"] == REQUIRED
        and c["browser"] == qa.BROWSER
        and c["image"] == runner.POLICY["image"]
    )
    require(
        c["harness"] == harness()
        and c["suite"] == sha(canonical(suite))
        and claim["digest"] == target["input"]
    )
    require(isinstance(suite, list) and 2 <= len(suite) <= 4)
    for row in suite:
        require(
            isinstance(row, list)
            and 3 <= len(row) <= 10
            and row[0] == 0
            and row[-1] == row[-2]
            and all(isinstance(x, int) and not isinstance(x, bool) for x in row)
        )
    longest = max(suite, key=len)
    require(
        any(longest)
        and len({len(r) for r in suite}) == len(suite)
        and all(r[:-1] == longest[: len(r) - 1] for r in suite)
    )
    source = runner.materialize(claim)
    require(runner.git_tree(source)[1] == target["tree"])
    checks = {}
    worst = 0
    try:
        dist, assets, _ = qa.build(runner.git_tree(source, checkout=True))
        require(dist == target["distribution"] == claim["distribution"])
        broken = source | {DOMAIN: b"export function step(value){return value}"}
        bad, mutant, _ = qa.build(runner.git_tree(broken, checkout=True))
        require(bad != dist)
        first, a = measure(source, assets, mutant, suite, c)
        second, b = measure(source, assets, mutant, suite, c)
        worst = max(a, b)
        for k in REQUIRED:
            state, observed = first[k]
            checks[k] = dict(
                state=state if second[k][0] == state else "inconclusive",
                observed=observed,
                repeated=second[k][1],
            )
    except (ValueError, KeyError, TypeError, OSError, subprocess.SubprocessError):
        checks = {
            k: dict(state="inconclusive", observed=sha(b""), repeated=sha(b""))
            for k in REQUIRED
        }
    report = dict(
        target=target,
        checks=checks,
        action_ms=worst,
        elapsed_ms=max(1, int((time.monotonic() - start) * 1000)),
    )
    return dict(report=report, tag=sign(job["key"], report))
