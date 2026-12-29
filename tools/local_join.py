"""Two concurrent, fixed-source offline builds and an owner-scoped preview."""
import base64
from concurrent.futures import ThreadPoolExecutor, as_completed
from datetime import date
import json
from pathlib import Path
import subprocess
import tempfile
import threading
import time
import visual_checks
from uuid import uuid4

import local_worker as worker
from local_app import Workspace
import product_checks as checks
import product_runner as runner
from product_runner import canonical, require, sha

ENDPOINT = "/v1/products/local-builder"


def render(recipe):
    return json.loads(worker.helper("render", canonical(recipe)))


def sources(job):
    require(
        job["schema"] == "local.build.v1"
        and job["id"] == sha(canonical({k: v for k, v in job.items() if k != "id"}))
    )
    require(
        job["path"]
        == {"expense": "/items", "journal": "/entries"}[job["recipe"]["kind"]]
    )
    bundle = render(job["recipe"])
    lock = Path("fixtures/local-demo/contract.json").read_bytes()
    worker.helper("verify", lock)
    require(
        sha(lock) == bundle["starter"] == job["starter"]
        and job["catalog"] == bundle["catalog"]
    )
    c = json.loads(lock)
    require(
        c["runtime"]["toolchain"] == [runner.POLICY["image"], worker.RUST, worker.PG]
    )
    starter = worker.pinned(runner.ROOT / "browser-local-v1", c["web"])
    starter.update(worker.pinned(runner.ROOT / c["profile"], c["starter"]))
    owned = {key: v.encode() for key, v in bundle["files"].items()}
    require(not set(starter).intersection(owned))
    paths = [path for paths in job["files"].values() for path in paths]
    require(len(paths) == len(set(paths)) and set(paths) == set(owned))
    for files in job["files"].values():
        require(all(sha(owned[path]) == digest for path, digest in files.items()))
    return starter, owned


# Typecheck and exercise the view before accepting the integration entry point.
CLIENT_TEST = """npm ci --offline --ignore-scripts --no-fund --no-audit
node node_modules/typescript/bin/tsc --noEmit
node node_modules/esbuild/bin/esbuild src/view.test.tsx --platform=node --format=esm --packages=external --bundle --outfile=view.mjs
node view.mjs
"""


def client(web, assemble=False):
    entries = {"app/" + p: b for p, b in web.items()}
    entries.update(runner.cache(web))
    if not assemble:
        checks.sandbox(
            runner.POLICY["image"],
            checks.SHELL + "cd app\n(" + CLIENT_TEST + ") >&2",
            entries,
        )
        return
    script = checks.BUILD.replace(
        "sh ci.sh >&2",
        "(" + CLIENT_TEST + "node node_modules/vite/bin/vite.js build\n) >&2",
    )
    _, assets = checks.sandbox(runner.POLICY["image"], script, entries)
    return {
        p: base64.b64decode(b, validate=True) for p, b in json.loads(assets).items()
    }


class LaneFailure(RuntimeError):
    def __init__(self, role):
        super().__init__(role)
        self.role = role


def generate(job, report):
    starter, owned = sources(job)

    def lane(role):
        files = {p: owned[p] for p in job["files"][role]}
        if role == "frontend":
            client(
                {
                    p: b
                    for p, b in (starter | files).items()
                    if not p.startswith("server/")
                }
            )
        else:
            api = {
                p[7:]: b
                for p, b in (starter | files).items()
                if p.startswith("server/")
            }
            return worker.local_binary(api)

    outcomes = {}
    with ThreadPoolExecutor(2) as pool:
        pending = {pool.submit(lane, r): r for r in ("frontend", "backend")}
        for task in as_completed(pending):
            role = pending[task]
            try:
                outcomes[role] = task.result()
            except Exception as exc:
                raise LaneFailure(role) from exc
            report("lane", role=role, files=job["files"][role], passed=True)
    tree = runner.git_tree(starter | owned, checkout=True)
    assets = client(
        {p: b for p, b in tree.items() if not p.startswith("server/")}, True
    )
    table = "check_ins" if job["recipe"]["kind"] == "journal" else "line_items"
    return dict(
        tree=job["id"],
        assets=assets,
        binary=outcomes["backend"],
        migration=tree["server/migrations/001.sql"],
        **(
            {"upgrade": tree["server/migrations/002.sql"]}
            if job["recipe"].get("tags")
            else {}
        ),
        path=job["path"],
        table=table,
        limit=job["recipe"]["amount"],
    )


def verify_service(runtime):
    """Run negative, replay and competing write checks before releasing a link."""
    journal = runtime.table == "check_ins"
    if journal:
        first = dict(
            day=date.today().isoformat(), note="Morning", mood="Okay", revision=0
        )
        other = first | dict(mood="Good")
        bad = first | dict(mood="unknown")
    else:
        first = dict(
            id=str(uuid4()),
            label="Lunch",
            amount_cents=1201,
            people=runtime.package["limit"],
        )
        other = first | dict(amount_cents=1202)
        bad = first | dict(people=first["people"] + 1)

    def send(item):
        return runtime.request(canonical(item))[0]

    require(send(bad) == 422 and runtime.count() == 0)
    with ThreadPoolExecutor(2) as pool:
        results = list(pool.map(send, [first, other]))
    require(sorted(results) == [200, 409])
    winner = [first, other][results.index(200)]
    require(send(winner) == 200 and runtime.count() == 1)
    value = json.loads(runtime.request(None)[1])
    if journal:
        expected = winner | dict(revision=1)
        tagged = "upgrade" in runtime.package
        if tagged:
            expected["tag"] = None
        require(value == [expected])
        probe = winner | dict(revision=1, tag="Walk")
        # The old API must reject the new field, not silently ignore it.
        require(send(probe) == (200 if tagged else 422))
        require(
            runtime.rows() == ([probe | dict(revision=2)] if tagged else [expected])
        )
    else:
        require(
            value["items"] == [winner]
            and sum(value["shares_cents"]) == winner["amount_cents"]
        )
    require(
        runtime.sql("SELECT has_schema_privilege('journal','public','CREATE')") == b"f"
    )
    service = dict(
        invalid=422,
        conflict=sorted(results),
        api=sha(canonical(value)),
        stored=sha(canonical(runtime.rows())),
        schema=2 if "upgrade" in runtime.package else 1,
    )
    runtime.sql(f"TRUNCATE {runtime.table} RESTART IDENTITY")
    require(runtime.count() == 0)
    return service


def once(call, stop, evaluate, critique, probes=False):
    job = call("claim", command=str(uuid4()))
    if not job:
        return

    lanes = {}

    def report(action, role="", **fields):
        if action in ("lane", "publish"):
            fields.update(parent=job["id"], interface=job["interface"])
        if action == "lane":
            lanes[role] = fields
        if action == "publish":
            fields["lanes"] = sha(canonical(lanes))
        actor = {"observe": evaluate, "review": critique}.get(action, call)
        return actor(
            action,
            command=str(uuid4()),
            product=job["product"],
            run=job["run"],
            id=job["id"],
            role=role,
            evidence=fields,
        )

    def current():
        return not stop.is_set() and report("check").get("active") is True

    owner = "integration"
    try:
        require(current())
        start = time.monotonic()
        package = generate(job, report)
        metrics = dict(build_ms=visual_checks.elapsed(start))
        require(current())
        with tempfile.TemporaryDirectory() as tmp, Workspace(Path(tmp), package) as app:
            owner = "backend"
            start = time.monotonic()
            app.open()
            metrics["migration_ms"] = visual_checks.elapsed(start)
            service = verify_service(app.worker)
            owner = "integration"
            require(current())
            package["guard"] = current
            receipt = report(
                "publish",
                files=job["files"]["integration"],
                passed=True,
                binary=sha(package["binary"]),
                assets=sha(
                    canonical({p: sha(b) for p, b in package["assets"].items()})
                ),
                url=app.app_link,
                remaining=int(app.status()["remaining"]),
            )
            observation = visual_checks.observe(
                job, app, receipt["seal"], metrics, probes
            )
            receipt = report("observe", **observation)
            if receipt["state"] != "reviewing":
                return
            review = visual_checks.critique(job, observation, receipt)
            receipt = report("review", **review)
            if receipt["state"] != "verified":
                return
            require(current())
            restored = {}
            if "base" in job:
                ticket, until = app.ticket, app.until
                rows = report("seed")["rows"]
                app.close()
                app.store.save(rows)
                package["migrating"] = job["operation"] == "request_tags"
                app.open()
                app.ticket, app.until = ticket, until
                restored["restored"] = sha(canonical(app.worker.rows()))
            release = {}

            def checkpoint(rows):
                reply = report("checkpoint", before=release["data"], rows=rows)
                release["data"] = reply["data"]

            with app.lock:
                package["checkpoint"] = checkpoint
                release.update(
                    report(
                        "release",
                        seal=receipt["seal"],
                        url=app.app_link,
                        service=service,
                        **restored,
                    )
                )
            while not stop.wait(1) and current():
                with app.lock:
                    app.tick()
                    if not app.worker:
                        break
    except runner.Fenced:
        return
    except Exception as exc:
        report("failed", role=exc.role if isinstance(exc, LaneFailure) else owner)
        raise


def start(stack, port, token, probes=False):
    stop = threading.Event()

    def client(role):
        return runner.connect(port, lambda: token(role), ENDPOINT)

    call, evaluate, critique = map(client, ("builder", "evaluator", "case-worker"))

    def run():
        while not stop.wait(1):
            try:
                once(call, stop, evaluate, critique, probes)
            except (
                RuntimeError,
                ValueError,
                KeyError,
                subprocess.SubprocessError,
                OSError,
                runner.Fenced,
            ):
                if stop.wait(2):
                    break

    thread = threading.Thread(target=run, daemon=True)
    thread.start()
    stack.callback(thread.join, 130)
    stack.callback(stop.set)
