"""One fenced offline module action. Never run supplied code on the host."""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
from uuid import UUID, uuid4

import product_checks as qa
import product_runner as runner
from product_runner import require, sha

SHELL = Path("fixtures/product-starters/module")
FILES = ("index.html", "shell.mjs", "worker.mjs")


def assets(source):
    require(isinstance(source, str) and 0 < len(source.encode()) <= 8192)
    result = {"app.mjs": source}
    for name in FILES:
        path = SHELL / name
        require(path.is_file() and path.resolve() == path.absolute())
        result[name] = path.read_text()
    return result


def isolated(entries, image, script):
    job = "factorium-module-" + uuid4().hex
    output = runner.isolated(job, entries, image, script, limited=True)
    require(output.returncode == 0 and len(output.stdout) <= 32768)
    return output.stdout


def leftovers():
    return subprocess.check_output(
        runner.DOCKER + ["ps", "-aq", "--filter", "name=^/factorium-module-"],
        env=runner.ENV,
        timeout=5,
    ).strip()


# Copy only the distributable files to a clean directory and measure the
# resulting bytes inside the container. Never import candidate JavaScript in Node.
ASSEMBLE = b"""
const fs = require('node:fs'), crypto = require('node:crypto');
fs.mkdirSync('dist');
const dist={};
for(const name of ['app.mjs','index.html','shell.mjs','worker.mjs']){
    fs.copyFileSync(name,'dist/'+name);
    dist[name]=fs.readFileSync('dist/'+name,'utf8');
    if (!dist[name].length) process.exit(1);
}
process.stdout.write(crypto.createHash('sha256').update(JSON.stringify(dist)).digest('hex'));
"""


def build(files):
    require(set(files) == {"app.mjs", *FILES})
    entries = {k: v.encode() for k, v in files.items()}
    entries["assemble.cjs"] = ASSEMBLE
    measured = isolated(
        entries,
        runner.POLICY["image"],
        qa.SHELL
        + '\nfor f in app.mjs worker.mjs shell.mjs; do node --check "$f" || exit 1; done\nnode assemble.cjs',
    ).decode("ascii")
    require(measured == sha(runner.canonical(files)))
    return measured


def observe(files, steps=(), state=None):
    require(
        len(steps) <= 8
        and all(
            v == "reload"
            or (isinstance(v, int) and not isinstance(v, bool) and 0 <= v < 8)
            for v in steps
        )
    )
    entries = qa.browser_entries(
        "module-check.mjs", dict(assets=files, steps=steps, state=state)
    )
    return json.loads(isolated(entries, qa.BROWSER, qa.CHROME))


def observe_source(claim, distribution):
    """Rebuild and run the offline rotation probe outside the builder."""
    files = runner.materialize(claim)
    dist, assets, _ = qa.build(files)
    require(dist == distribution)
    return qa.browser_script("source-test.mjs", dict(assets=assets))


def execute(kind, source):
    try:
        files = assets(source)
        if kind == "build":
            build(files)
        elif kind == "test":
            first, clicked, restored = observe(files, [0, "reload"])["frames"]
            require(clicked == restored and first["actions"])
        elif kind == "browser":
            return dict(ok=True, view=observe(files)["frames"][0])
        else:
            raise ValueError()
        return dict(ok=True)
    except (KeyError, ValueError, OSError, subprocess.SubprocessError, TypeError):
        return dict(ok=False)


def once(call, ticket, suite=None):
    require(re.fullmatch("[0-9a-f]{64}", ticket))
    grant = call("claim", ticket=ticket)
    require(sha(grant["source"].encode()) == grant["base"])
    try:
        lab = sys.modules[__name__]
        if grant["kind"] == "verify":
            result = dict(ok=True, proof=qa.module_proof(grant, suite, lab))
        elif grant["kind"] in ("interact", "browser"):
            import product_preview

            result = product_preview.module_view(grant, lab)
        else:
            result = execute(grant["kind"], grant["source"])
    except (
        KeyError,
        ValueError,
        OSError,
        subprocess.SubprocessError,
        TypeError,
        IndexError,
    ):
        result = dict(ok=False)
    return call("finish", ticket=ticket, lease=grant["lease"], result=result)


def task_check(claim):
    job = claim["input"]
    require(sha(runner.canonical(job)) == claim["digest"])
    node, part = job["node"], job["part"]
    work = job["starter"]
    require("patch" not in work)
    source = runner.materialize(dict(input=work, digest=sha(runner.canonical(work))))
    require(runner.git_tree(source)[1] == node["base"])
    fresh = runner.git_tree(source, checkout=True)
    require(node["id"] == part["task"] and node["role"] == part["role"])
    require(
        set(node["write"]) == part["files"].keys()
        and set(job["reads"]) <= set(node["read"])
    )
    require(
        job["before"]
        == part["preimages"]
        == {k: sha(fresh.get(k, b"")) for k in node["write"]}
    )
    changes = job["reads"] | part["files"]
    for path, data in changes.items():
        require(
            path == "src/main.tsx"
            or re.fullmatch(
                r"src/features/[0-4]/(View\.tsx|(domain|domain\.test|storage)\.mjs)",
                path,
            )
        )
        fresh[path] = data.encode()
    entries = {"app/" + k: v for k, v in fresh.items()}
    entries.update(runner.cache(fresh))
    entries["app/paths.json"] = runner.canonical(sorted(changes))
    entries["app/contract.mjs"] = Path("tools/source_contract.mjs").read_bytes()

    def compile_contract():
        return runner.isolated(
            "factorium-module-" + uuid4().hex,
            entries,
            runner.POLICY["image"],
            qa.SHELL
            + """
cd app
npm ci --offline --ignore-scripts --no-fund --no-audit >/dev/null
node contract.mjs
""",
            limited=True,
        )

    result = compile_contract()
    if result.returncode == 22:
        return "compiler" if compile_contract().returncode == 22 else "inconclusive"
    if result.returncode:
        return {20: "interface", 21: "conflict"}.get(result.returncode, "inconclusive")
    if node["role"] in ("backend", "integration"):
        smoke(fresh)
    if node["role"] == "integration":
        qa.build(fresh)
    return "pass"


def smoke(source):
    tests = {
        "app/" + k: v
        for k, v in source.items()
        if k.startswith("src/features/") and k.endswith(".mjs")
    }
    isolated(
        tests,
        runner.POLICY["image"],
        qa.SHELL
        + "cd app; timeout 12 node --test src/features/*/domain.test.mjs >/dev/null 2>&1",
    )


def task_once(call, run, claim=None):
    from concurrent.futures import ThreadPoolExecutor, wait

    claim = claim or call("claim", run=run)
    receipt = dict(run=run, lease=claim["lease"], fence=claim["fence"])
    with ThreadPoolExecutor(1) as pool:
        work = pool.submit(task_check, claim)
        while not wait([work], timeout=3).done:
            call("heartbeat", **receipt)
        try:
            outcome = work.result()
        except (ValueError, OSError, subprocess.SubprocessError):
            outcome = "inconclusive"
    return call("complete", **receipt, digest=claim["digest"], outcome=outcome)


def source_once(call, run, suite):
    pin = sha(runner.canonical(suite))
    claim = call("inspect", run=run, suite=pin)
    if "protected" in claim:
        import protected_checks

        return call(
            "attest", run=run, suite=pin, **protected_checks.evaluate(claim, suite)
        )
    try:
        smoke(runner.materialize(claim))
        outcome, signal = qa.source_suite(claim, suite)
    except (ValueError, OSError, subprocess.SubprocessError):
        outcome, signal = "inconclusive", ""
    return call(
        "report",
        run=run,
        suite=pin,
        digest=claim["digest"],
        outcome=outcome,
        signal=signal,
    )


if __name__ == "__main__":
    if len(sys.argv) == 4 and sys.argv[1] in ("task", "checks"):
        mode, product, run = sys.argv[1:]
        require(str(UUID(product)) == product and str(UUID(run)) == run)
        endpoint = "source-worker" if mode == "task" else "source-checks"
        path = Path(os.environ["LAB_ASSERTION_FILE"])
        call = runner.connect(
            int(os.environ["PILOT_PORT"]),
            lambda: path.read_text().strip(),
            f"/v1/products/{product}/{endpoint}",
        )
        if mode == "task":
            print(task_once(call, run)["state"])
        else:
            suite = Path(os.environ["LAB_SUITE_FILE"])
            require(suite.stat().st_size <= 8192)
            print(source_once(call, run, json.loads(suite.read_bytes()))["outcome"])
        sys.exit(0)
    product, ticket = sys.argv[1:]
    require(str(UUID(product)) == product)
    path = Path(os.environ["LAB_ASSERTION_FILE"])
    call = runner.connect(
        int(os.environ["PILOT_PORT"]),
        lambda: path.read_text().strip(),
        f"/v1/products/{product}/lab",
    )
    if ticket == "next":
        ticket = call("next").get("ticket")
        if not ticket:
            sys.exit("idle")
    suite = None
    if os.environ.get("LAB_SUITE_FILE"):
        checks = Path(os.environ["LAB_SUITE_FILE"])
        require(checks.stat().st_size <= 8192)
        suite = json.loads(checks.read_bytes())
    print("passed" if once(call, ticket, suite)["ok"] else "failed")
