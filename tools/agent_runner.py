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


if __name__ == "__main__":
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
