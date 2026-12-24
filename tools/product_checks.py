"""Independent private record evaluation. Candidate execution stays in Docker."""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time
from uuid import uuid4
import product_runner as runner
from product_runner import canonical, require, sha

BROWSER = "mcr.microsoft.com/playwright@sha256:6446946a1d9fd62d9ae501312a2d76a43ee688542b21622056a372959b65d63d"
SHELL = """export HOME=/tmp/home npm_config_cache=/tmp/cache
cd /tmp
tar --no-same-owner -xf -
"""
BUILD = (
    SHELL
    + """cd app
sh ci.sh >&2
for file in src/*.mjs; do test -f "$file" || continue; node --check "$file" >&2; done
find dist -type f -exec sha256sum {} \\; | LC_ALL=C sort | sha256sum | cut -d' ' -f1
node -e 'const fs=require("fs");console.log(JSON.stringify(Object.fromEntries(fs.readdirSync("dist",{recursive:true}).filter(f=>fs.statSync("dist/"+f).isFile()).map(f=>["/"+f,fs.readFileSync("dist/"+f).toString("base64")]))))'
if test -f qa.mjs; then node qa.mjs; fi
"""
)
CHROME = (
    SHELL
    + """export CHROME=$(find /ms-playwright -type f -name chrome-headless-shell -o -name headless_shell | head -1)
test -x "$CHROME" || exit 125
node product-checks.mjs
"""
)


def sandbox(image, script, entries):
    result = runner.isolated("factorium-check-" + uuid4().hex, entries, image, script)
    if result.returncode in (124, 137):
        raise TimeoutError()
    if result.returncode in (125, 126, 127):
        raise OSError()
    if result.returncode or len(result.stdout) > 1500000:
        raise ValueError("evaluation failed")
    return result.stdout.splitlines()


def build(source, cases=None):
    entries = {"app/" + k: v for k, v in source.items()}
    entries.update(runner.cache(source))
    if cases:
        entries.update(
            {
                "app/qa.mjs": Path("tools/record_checks.mjs").read_bytes(),
                "app/cases.json": canonical(cases),
            }
        )
    dist, assets, *extra = sandbox(runner.POLICY["image"], BUILD, entries)
    return (
        dist.decode("ascii"),
        json.loads(assets),
        json.loads(extra[0]) if cases else {},
    )


def browser(previous, current, record):
    return browser_script(
        "product-checks.mjs", dict(previous=previous, current=current, record=record)
    )


def browser_entries(script, payload):
    core = Path("apps/console/node_modules/playwright-core")
    entries = {
        "input.json": canonical(payload),
        "product-checks.mjs": (Path("apps/console") / script).read_bytes(),
    }
    for p in core.rglob("*"):
        if p.is_file():
            require(p.resolve() == p.absolute())
            entries[
                "node_modules/playwright-core/" + p.relative_to(core).as_posix()
            ] = p.read_bytes()
    return entries


def browser_script(script, payload):
    (result,) = sandbox(BROWSER, CHROME, browser_entries(script, payload))
    return json.loads(result)


def source_suite(claim, suite):
    require(isinstance(suite, list) and 1 <= len(suite) <= 8)
    dist, assets, _ = build(runner.git_tree(runner.materialize(claim), checkout=True))
    require(dist == claim["distribution"])
    failures = []
    for expected in suite:
        require(
            isinstance(expected, list)
            and 3 <= len(expected) <= 18
            and all(isinstance(n, int) and not isinstance(n, bool) for n in expected)
        )
        seen = browser_script(
            "source-test.mjs", dict(assets=assets, steps=len(expected) - 2)
        )
        if seen != expected:
            failures.append((len(expected) - 2, seen))
    if not failures:
        return "pass", ""
    for steps, seen in failures:
        again = browser_script("source-test.mjs", dict(assets=assets, steps=steps))
        if seen != again:
            return "flaky", ""
    return "logic", sha(canonical(failures))


def observe(job):
    start = time.monotonic()
    plan = job["plan"]
    target = job["target"]
    require(
        plan["verification"]["browser"] == BROWSER
        and plan["verification"]["version"] == "records.qa.v1"
    )
    rows = {}

    def put(name, passed=True, ms=None, detail=None, state=None, reason=None):
        if name not in job["required"]:
            return
        state = state or ("pass" if passed else "fail")
        ms = ms if ms is not None else round((time.monotonic() - start) * 1000)
        digest = sha(canonical([target, name, state, ms, detail]))
        rows[name] = dict(
            id=name,
            input=target,
            state=state,
            observed=reason or ("matched" if passed else "mismatch"),
            duration_ms=ms,
            artifact=digest,
            measurement=ms if name == "performance" else None,
        )

    def missing(state, reason):
        for key in job["required"]:
            if key not in rows:
                put(key, state=state, reason=reason)

    stage = "compile"
    try:
        require(sha(canonical(job["cases"])) == plan["held_out"])
        source = runner.materialize(job)
        require(runner.git_tree(source)[:2] == (job["commit"], job["tree"]))
        work = job["input"]
        old = runner.files(work["profile"])
        old["src/project.json"] = canonical(work["project"])
        require(runner.git_tree(old)[1] == work["patch"]["base"])
        files = [source[p].decode() for p in work["patch"]["files"]]
        put(
            "format",
            all(
                f.endswith("\n") and "\r" not in f and not re.search(r"[ \t]+\n", f)
                for f in files
            ),
        )
        put(
            "secrets",
            not any(
                re.search(
                    rb"(?i)(?:BEGIN [A-Z ]*PRIVATE KEY|sk-[a-z0-9_-]{16,}|gh[pousr]_[a-z0-9]{20,}|bearer\s+[a-z0-9._-]{16,})",
                    f,
                )
                for f in source.values()
            ),
        )
        stage = "dependencies"
        runner.cache(source)
        put(stage)
        stage = "restore"
        _, previous, _ = build(old)
        stage = "compile"
        first, current, tests = build(source, job["cases"])
        second, _, repeat = build(source, job["cases"])
        put(stage, first == second == job["dist"], detail=[first, second])
        imports = set(re.findall(r'(?:from|import)\s+"([^"]+)"', "\n".join(files)))
        put(
            "static",
            imports
            <= {
                "react",
                "react-dom/client",
                "fake-indexeddb/auto",
                "node:assert/strict",
                "./records.mjs",
                "./rules.mjs",
                "./project.json",
                "./Entry",
                "../migrations/001.mjs",
            },
        )
        for key, (passed, ms) in tests.items():
            put(key, passed and repeat[key][0], ms + repeat[key][1])
        stage = "journey"
        observed = browser(previous, current, work["project"]["record"])
        for key, (passed, ms) in observed["results"].items():
            put(key, passed, ms, observed["snapshots"] if key == "visual" else None)
        baseline = plan["baseline"]
        if (
            baseline["metric"].lower() != "save latency"
            or baseline["unit"] != "seconds"
            or not re.fullmatch(r"\d{1,5}(\.\d{1,3})?", baseline["target"])
        ):
            put("performance", state="untested", reason="unsupported")
        else:
            ms = rows["performance"]["measurement"]
            put("performance", ms <= min(2000, float(baseline["target"]) * 1000), ms)
        # Only the explicit record examples are executable. Never infer a prose pass.
        mapped = {
            "success": ("Saved", "keyboard"),
            "failure": ("No space", "quota recovery"),
            "recovery": ("Retry", "quota recovery"),
        }
        for item in plan["examples"]:
            label, key = mapped[item["kind"]]
            if item["example"] == label and key in rows:
                put(item["id"], rows[key]["state"] == "pass", rows[key]["duration_ms"])
            else:
                put(item["id"], state="untested", reason="unsupported")
        missing("untested", "unsupported")
    except (TimeoutError, subprocess.TimeoutExpired):
        missing("blocked", "timeout")
    except (OSError, subprocess.CalledProcessError):
        missing("blocked", "unavailable")
    except (ValueError, KeyError, RuntimeError, IndexError):
        put(stage, False)
        missing("skipped", "dependency")
    return list(rows.values())


def module_proof(grant, suite, lab):
    """Only send gestures to the page. The expected screens stay with the evaluator."""
    require(
        isinstance(suite, dict)
        and set(suite) == {"steps", "title", "actions", "bodies"}
    )
    require(sha(canonical(suite)) == grant["suite"])
    steps = suite["steps"]
    require(isinstance(steps, list) and 2 <= len(steps) <= 8 and steps[-1] == "reload")
    expected = [
        dict(title=suite["title"], actions=suite["actions"], body=b)
        for b in suite["bodies"]
    ]
    require(
        len(expected) == len(steps) + 1
        and expected[-1] == expected[-2]
        and len(set(suite["bodies"])) > 1
    )
    before = grant["before"]
    blank = 'export function view(){return {title:"Empty shell",body:"Empty",actions:Array.from({length:8},(_,i)=>"Button "+i)}};export function update(){return {}}'
    baseline = lab.observe(lab.assets(before or blank), steps)["frames"]
    require(baseline != expected)
    files = lab.assets(grant["source"])
    distribution = lab.build(files)
    actual = lab.observe(files, steps)["frames"]
    require(actual == expected)
    return dict(
        suite=grant["suite"],
        distribution=distribution,
        negative=True,
        observed=sha(canonical(actual)),
        baseline=sha(before.encode()),
    )


def once(call, product):
    job = call("inspect", id=product)
    return call("submit", id=product, target=job["target"], checks=observe(job))[
        "state"
    ]


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit("Supply the product ID")
    token = Path(os.environ["EVALUATOR_ASSERTION_FILE"])
    call = runner.connect(
        int(os.environ["PILOT_PORT"]),
        lambda: token.read_text().strip(),
        "/v1/products/evaluation",
    )
    print(once(call, sys.argv[1]))
