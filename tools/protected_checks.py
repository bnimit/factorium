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


SOURCE_CHECKS = (
    "rebuild dependencies behavior negative persistence storage accessibility "
    "privacy console performance regression imports exclusions"
).split()


def source_harness():
    return sha(
        b"".join(
            Path(name).read_bytes()
            for name in (
                "apps/console/source-observer.mjs",
                "apps/console/creator-preview.mjs",
                "tools/product_preview.py",
                "apps/console/package-lock.json",
                "tools/creation_verifier.py",
                "tools/protected_checks.py",
                "tools/product_checks.py",
                "tools/product_runner.py",
                "tools/author_worker.py",
            )
        )
    )


def source_inputs(job, private):
    controls = job["controls"]
    (test,) = job["plan"]["criteria"]
    require(
        test["id"] == "AC1"
        and test["severity"] == "critical"
        and test["method"] == "save_reload"
        and test["expected"] == test["input"]
    )
    for path in Path(private).iterdir():
        if path.is_symlink() or not path.is_file() or path.stat().st_size > 4096:
            continue
        opening = json.loads(path.read_bytes())
        if opening["subject"] != controls["subject"]:
            continue
        values = opening["inputs"]
        require(
            len(values) == 3
            and controls["cases"]
            == [
                sha(canonical([opening["salt"], controls["subject"], "AC1", i, v]))
                for i, v in enumerate(values)
            ]
        )
        extra = (
            ["", "12.34", "01", "1000000"]
            if job["plan"]["model"]["format"] == "count"
            else [" "]
        )
        return [[test["input"], test["boundary"], test["negative"], *extra], values]
    raise ValueError("Private examples unavailable")


def browser_results(job, assets, probes):
    sketch = job["plan"]["sketch"]
    rows = qa.browser_script(
        "source-observer.mjs",
        dict(
            assets=assets,
            field=sketch["field"],
            action=sketch["action"],
            sets=probes,
            increment=bool(job.get("change")),
            saved=job.get("saved"),
        ),
    )
    require(len(rows) == 2)
    expected = [v for sample, boundary, *_ in probes for v in [boundary, sample]]
    negatives = [
        dict(message=sketch["error"], unchanged=True)
        for _, _, *invalid in probes
        for _ in invalid
    ]
    results = {}

    def record(name, predicate):
        states = [predicate(row) for row in rows]
        results[name] = (
            "pass" if all(states) else "unknown" if any(states) else "failed"
        )

    if job.get("change"):
        record(
            "increment",
            lambda r: r.get("increments")
            == [str(min(999999, int(expected[-1]) + 1)), "999999"],
        )
    record("privacy", lambda r: r["privacy"])
    record("console", lambda r: r["console"])
    record("exclusions", lambda r: r["exclusions"])
    record("behavior", lambda r: r["values"] == expected)
    record("negative", lambda r: r["negative"] == negatives)
    record(
        "persistence",
        lambda r: r["restored"] == expected
        and r.get("database")
        and r.get("restart") == expected[-1],
    )
    record(
        "storage",
        lambda r: r.get("storage") == dict(message=sketch["error"], output="")
        and r.get("quota") == dict(message=sketch["error"], unchanged=True),
    )
    record("accessibility", lambda r: r["accessible"] and not r.get("incomplete"))
    record("performance", lambda r: 0 < r["ms"] <= 2000)
    record(
        "regression",
        lambda r: (not job.get("saved") or r.get("initial") == job["saved"])
        and r["values"][:2] == expected[:2]
        and r["restored"][:2] == expected[:2]
        and not r.get("incomplete"),
    )
    return results


def source_report(job, private):
    import author_worker

    checks = dict.fromkeys(SOURCE_CHECKS, "unknown")
    if job.get("change"):
        checks["increment"] = "unknown"
    target = job["target"]
    try:
        inv = job["inventory"]
        env = dict(
            image=runner.POLICY["image"],
            browser=qa.BROWSER,
            starter=sha(runner.PINS),
            harness=source_harness(),
            seconds=180,
            action_ms=2000,
        )
        require(
            job["harness"] == env["harness"]
            and job["browser"] == qa.BROWSER
            and target["environment"] == sha(canonical(env))
            and target["criterion"] == "AC1"
            and target["candidate"] == inv["digest"]
            and target["tree"] == inv["tree"]
            and target["image"] == env["image"]
            and target["suite"]
            == sha(
                canonical(
                    [job["review"], job["controls"], job["plan"], job["change"], env]
                )
            )
        )
        probes = source_inputs(job, private)
        source = author_worker.materialize(job)
        # Fresh containers and integrity-checked offline dependencies. No use
        # of author output, logs, caches from a build or reported test counts.
        dist, assets = author_worker.run_source(source)
        checks.update(dependencies="pass", imports="pass")
        checks["rebuild"] = "failed"
        require(dist == target["distribution"])
        checks["rebuild"] = "pass"
        checks.update(browser_results(job, assets, probes))
    except (
        KeyError,
        TypeError,
        ValueError,
        RuntimeError,
        OSError,
        subprocess.SubprocessError,
    ):
        # No raw application or private case data in reports or worker logs.
        pass
    return dict(target=target, checks=checks)
