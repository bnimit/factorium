"""Fictional creator examples with deliberately inadequate author tests."""
from copy import deepcopy
import tempfile
import subprocess
import json
from phase6 import token
from author_checks import request, replies
from creator_checks import BASE, change, turn
from work_checks import configure, approved, proposal, approve, run_evaluator
import author_worker
import creation_verifier as verifier
import protected_checks as grader

VIEW = "src/View.tsx"
GOOD = replies("Steps")[VIEW].replace(
    ".then(show)", ".then(show).catch(()=>warn('Invalid'))"
)
LOST = GOOD.replace("record(null)", "Promise.resolve('')")


def false_green(t):
    configure(t)
    t.policy["products"].update(
        generation=True, build_broker="builder", evaluator="judge", preview=True
    )
    t.restart()
    with tempfile.TemporaryDirectory() as private:
        exercise(t, private)


def exercise(t, private):
    path = BASE + "/source-evaluation"
    t.api(path, dict(action="next"), "builder", 403)
    t.api(path, dict(action="next"), "operator", 403)
    id = approved(t, "Remember a whole number of steps", "Steps", "12", private)
    tasks = proposal("Steps")
    approve(t, turn(t, "lead", tasks)["work"])
    files = replies("Steps") | {VIEW: LOST}
    # Open the store on the first read/write so the UI can handle a denied
    # request before a rejected promise escapes to the browser.
    files["src/storage.mjs"] = (
        files["src/storage.mjs"]
        .replace("const db=new", "const db=()=>new")
        .replace("await db;", "await db();")
    )
    for task in tasks:
        request(t, task, [dict(path=p, source=files[p]) for p in task["write"]])

    def console(state):
        if t.args.browser:
            subprocess.run(
                ["node", "apps/console/author-test.mjs"],
                input=json.dumps(
                    dict(
                        evaluation=state,
                        id=id,
                        token=token(t.tmp, "operator"),
                        origin=f"http://127.0.0.1:{t.port}",
                    )
                ).encode(),
                check=True,
            )

    def worker(action, **kw):
        return t.api(path, dict(action=action, **kw), "judge")

    def read():
        doc = t.api(t.root)
        t.revision = doc["revision"]
        return doc["creator"]["work"]

    def build():
        change(t, "build_work", digest=read()["inventory"]["digest"], confirmed=True)
        author_worker.once(
            lambda action, **kw: t.api(
                BASE + "/source-builder", dict(action=action, **kw), "builder"
            )
        )
        assert read()["build"]["state"] == "unverified"
        assert not worker("next")["items"]

    def critique(i):
        return request(
            t,
            dict(role="review", id=f":critique{i}"),
            dict(finding="clear", reason="The form appears to save whole counts"),
        )

    build()
    critique(0)
    (item,) = worker("next")["items"]
    job, key = verifier.claim_source(worker, item)
    assert not worker("next")["items"]
    assert "key" not in read()["evaluation"]
    t.restart()
    assert not worker("next")["items"]
    with tempfile.TemporaryDirectory() as empty:
        assert grader.source_report(job, empty)["checks"]["persistence"] == "unknown"
    report = grader.source_report(job, private)
    assert report["checks"]["persistence"] == "failed", report["checks"]
    assert report["checks"]["console"] == "pass", report["checks"]
    print("PASS independent grader caught lost data despite passing author tests")
    if t.args.faults:
        for field in ("tree", "image", "suite", "distribution"):
            invalid = deepcopy(report)
            invalid["target"][field] = "a" * 64
            t.api(path, verifier.submission(job, key, invalid), "judge", 409)
        t.api(path, verifier.submission(job, bytes(32), report), "judge", 409)
        missing = deepcopy(report)
        del missing["checks"]["privacy"]
        t.api(path, verifier.submission(job, key, missing), "judge", 409)
        fake = verifier.submission(job, key, report)
        fake["report"]["checks"]["persistence"] = "pass"
        t.api(path, fake, "judge", 409)
    submit = verifier.submission(job, key, report)
    result = t.api(path, submit, "judge")
    assert result == t.api(path, submit, "judge")
    w = read()
    assert w["evaluation"]["state"] == "repair" and not w["evaluation"]["verified"]
    assert w["evaluation"]["path"] == VIEW
    assert not t.api(t.root)["creator"].get("last_verified")
    for route in ("preview", "export"):
        t.api(t.root + "/" + route, status=409)
    console("repair")
    repair = dict(role="frontend", id=":repair1")
    fixed = request(t, repair, dict(path=VIEW, source=GOOD))
    assert not fixed.get("build") and not fixed.get("evaluation")
    assert fixed["inventory"]["origins"][VIEW]["kind"] == "agent_repair"
    t.api(path, submit, "judge", 409)
    build()
    critique(1)
    fixed_job = job | dict(inventory=fixed["inventory"], edits=fixed["edits"])
    run_evaluator(t, private, "judge", "creation_verifier.py")
    verified = read()["evaluation"]
    assert verified["verified"] and verified["state"] == "verified", verified["checks"]
    assert verified["target"]["tree"] == fixed["inventory"]["tree"]
    assert verified["target"]["distribution"] != report["target"]["distribution"]
    assert t.api(t.root)["creator"]["last_verified"]["receipt"] == verified["receipt"]
    assert not worker("next")["items"]
    assert id == verified["target"]["id"]
    console("verified")
    replanned = change(t, "plan_work", tasks=tasks)
    assert not replanned["work"].get("evaluation")
    assert replanned["last_verified"]["receipt"] == verified["receipt"]
    if t.args.faults:
        mutations(fixed_job, private)
    print(
        "PASS author-green data loss, independent rejection, scoped repair and repeated verification"
    )


def mutations(job, private):
    source = author_worker.materialize(job)
    probes = grader.source_inputs(job, private)
    for category, path, old, new in [
        ("persistence", VIEW, GOOD, LOST),
        ("negative", "src/domain.mjs", "=>", "=>s==='12.34'||"),
        ("negative", "src/domain.mjs", "=>", "=>s===''||"),
        ("exclusions", VIEW, "<output>", "<canvas/><output>"),
        ("accessibility", VIEW, "<button ", "<button tabIndex={-1} "),
        ("storage", VIEW, ".catch(()=>warn('Invalid'))", ".catch(()=>{})"),
    ]:
        modified = source[path].decode().replace(old, new)
        assert modified.encode() != source[path]
        # Unchanged author tests must succeed in the locked worker for every mutation.
        _, assets = author_worker.run_source(source | {path: modified.encode()})
        result = grader.browser_results(job, assets, probes)
        assert result[category] == "failed", (category, result)
    print(
        "PASS cents, empty value, exclusions, keyboard, storage denial and restart mutations"
    )
