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


def critiqued(t, d, finding="clear"):
    from trial_checks import signed_control, send

    stage = "critique" if len(d["tasks"]["versions"]) == 1 else "change_critique"
    inv = d["tasks"]["versions"][-1]["inventory"]
    data = dict(tree=inv["tree"], inventory=inv["digest"], stage=stage)
    proof = signed_control(t, d, stage, "review", data, dict(finding=finding))
    return send(t, d, "critique", proof=proof, finding=finding)


def signed_report(t, d):
    from trial_checks import control_signature

    return verifier.trial_report(
        d["verification_target"],
        d["tasks"]["versions"],
        t.suite,
        lambda message: control_signature(t, "judge", message),
        d["tasks"].get("accepted"),
    )


def evaluated(t, d):
    from trial_checks import send

    d = critiqued(t, d)
    d = send(t, d, "evaluate_source", **signed_report(t, d))
    assert d["tasks"]["verdict"]["outcome"] == "pass", d["tasks"]["verdict"]["failed"]
    return d


def check_trial(t, d, args):
    from trial_checks import send, browser, control_signature
    from author_checks import rejected
    import product_checks as qa
    from product_runner import browser_starter

    assert not d["verification_target"]
    send(t, d, "evaluate_source", 409, report={}, signatures={})
    d = critiqued(t, d)
    target = d["verification_target"]
    assert target and target["finding"] == "clear"
    versions = d["tasks"]["versions"]
    assert "13:101" not in json.dumps(d)
    proof = signed_report(t, d)
    assert set(proof["report"]["checks"].values()) == {"pass"}, proof["report"][
        "checks"
    ]
    if args.faults:
        broken = deepcopy(versions)
        broken[-1]["proposals"]["backend"]["batch"]["patches"][0]["content"] += "bad"
        rejected(verifier.trial_report, target, broken, t.suite, lambda v: None)
        rejected(verifier.trial_report, target, versions, {}, lambda v: None)
        for field in (
            "target",
            "distribution",
            "missing",
            "extra",
            "unknown",
            "wrong-key",
        ):
            altered = deepcopy(proof)
            report = altered["report"]
            if field == "missing":
                del report["checks"]["egress"]
            elif field == "extra":
                report["checks"]["other"] = "pass"
            elif field == "unknown":
                report["checks"]["storage"] = "skipped"
            elif field == "wrong-key":
                altered["signatures"]["storage"] = control_signature(
                    t,
                    "gateway",
                    [
                        "source.verdict.v2",
                        verifier.sha(verifier.canonical(report)),
                        "storage",
                    ],
                )
            else:
                report[field] = "a" * 64
            send(t, d, "evaluate_source", 409, **altered)
        _, blank, _ = qa.build(browser_starter())
        assert verifier.trial_observe(blank, t.suite, target)["behavior"] == "failed"
        source = author_worker.trial_source(versions)
        # Author tests still pass for a useless UI and an incorrect allocation.
        constant = (
            source[VIEW]
            .replace(b"show(v)", b"show('6,5,0')")
            .replace(b"useState(load())", b"useState('')")
            .replace(b"<label>", b'<img src="/unexpected"/><div>')
            .replace(b"</label>", b"</div>")
        )
        for files, failures in [
            (
                {VIEW: constant, "src/style.css": b"section{min-width:900px}"},
                ["behavior", "storage", "accessibility", "responsive", "egress"],
            ),
            (
                {
                    "src/domain.mjs": source["src/domain.mjs"].replace(
                        b"const n=", b"if(mask.length>3)return '0'; const n="
                    )
                },
                ["behavior"],
            ),
        ]:
            _, assets = author_worker.run_source(source | files)
            seen = verifier.trial_observe(assets, t.suite, target)
            assert all(seen[k] == "failed" for k in failures), seen
    d = send(t, d, "evaluate_source", **proof)
    assert d["tasks"]["verdict"]["outcome"] == "pass" and not d["verification_target"]
    send(t, d, "evaluate_source", 409, **proof)
    t.restart()
    assert t.api(t.run)["tasks"]["verdict"] == d["tasks"]["verdict"]
    if args.browser:
        browser(t, "verdict")
    print(
        "PASS independent rebuild, alternate cases, inaccessible controls, lost storage, tampering and signed criteria"
    )
