"""Offline acceptance exercise against two real, independently rebuilt versions."""
import json
import subprocess
import tempfile
import time
from agent_flow import Stream, uid
from phase6 import token
from creator_checks import BASE, change, turn
from work_checks import configure, approved, proposal, approve, run_evaluator
from author_checks import request, replies
from verification_checks import GOOD, VIEW
import author_worker
import product_preview

ADDED = GOOD.replace(
    "<output>",
    """<button onClick={()=>{const n=String(+row+1);if(valid(n))record(n).then(show).catch(()=>warn('Invalid'))}}>Add one</button><output>""",
)


def stale_copy(t, handoff=None):
    configure(t)
    t.policy["products"].update(
        generation=True, build_broker="builder", evaluator="judge", preview=True
    )
    t.restart()
    with tempfile.TemporaryDirectory() as private:
        exercise(t, private, handoff)


def exercise(t, private, handoff=None):
    id = approved(t, "Remember a whole number of steps", "Steps", "12", private)

    if handoff:
        t.api(t.root + "/creator-export", status=409)

    def activity(after=0):
        return t.api(t.root + "/iteration?after=" + str(after))

    def preview():
        return activity()["preview"]

    def work():
        doc = t.api(t.root)
        t.revision = doc["revision"]
        return doc["creator"]["work"]

    def op(action, status=200, version=None, **kw):
        payload = dict(
            action=action,
            version=version or activity()["version"],
            command_id=uid(),
            confirmed=True,
            **kw,
        )
        return t.api(t.root + "/creator-preview", payload, status=status)

    def render(action, status=200, **kw):
        return t.api(
            BASE + "/creator-render", dict(action=action, **kw), "judge", status
        )

    def run(action, **kw):
        op(action, **kw)
        assert product_preview.creator_once(render, private) == "ready", preview()[
            "state"
        ]
        return preview()

    def build():
        change(t, "build_work", digest=work()["inventory"]["digest"], confirmed=True)
        author_worker.once(
            lambda action, **kw: t.api(
                BASE + "/source-builder", dict(action=action, **kw), "builder"
            )
        )
        assert work()["build"]["state"] == "unverified"
        request(
            t,
            dict(role="review", id=":critique0"),
            dict(finding="clear", reason="Local record controls"),
        )
        run_evaluator(t, private, "judge", "creation_verifier.py")
        w = work()
        assert w["evaluation"]["verified"], w["evaluation"]["checks"]
        return w

    assert len(activity()["roles"]) == 20
    op("open", 409)
    tasks = proposal("Steps")
    approve(t, turn(t, "lead", tasks)["work"])
    files = replies("Steps") | {VIEW: GOOD}
    files["src/storage.mjs"] = (
        files["src/storage.mjs"]
        .replace("const db=new", "const db=()=>new")
        .replace("await db;", "await db();")
    )
    for task in tasks:
        request(t, task, [dict(path=p, source=files[p]) for p in task["write"]])
    parent = build()
    receipt = parent["evaluation"]["receipt"]
    assert activity(99999)["reset"]
    assert not activity(activity()["cursor"])["events"]
    t.api(BASE + "/creator-render", dict(action="next"), "operator", 403)
    if t.args.faults and not handoff:
        op("open", seconds=3)
        op("save", value="8")
        early = render("claim", **render("next")["items"][0])
        time.sleep(3.1)
        render(
            "complete", 409, id=id, job=early["job"], token=early["token"], value="8"
        )
        assert preview()["state"] == "expired"
        op("save", 409, value="8")
    op("open")
    old = activity()["version"]
    assert run("save", value="47831")["value"] == "47831"
    op("save", 409, old, value="11")
    t.restart()
    assert run("reload")["value"] == "47831"
    op("pause")
    op("save", 409, value="11")
    op("resume")
    op("reload")
    interrupted = render("claim", **render("next")["items"][0])
    op("cancel")
    op("reload")
    render(
        "complete",
        409,
        id=id,
        job=interrupted["job"],
        token=interrupted["token"],
        value="47831",
    )
    op("cancel")
    change(t, "pause")
    assert preview()["state"] == "unavailable"
    t.api(
        t.root + "/agent-route",
        dict(agent="lead", provider="openai", expected_revision=t.revision),
        status=409,
    )
    change(t, "resume")
    op("open")
    assert preview()["value"] == "47831"
    print("PASS preview lease, fenced tab, pause and persisted record")

    def branch(parent):
        return change(
            t,
            "propose_change",
            parent=parent,
            note="Add one to the current step count",
            confirmed=True,
        )["work"]

    change(
        t,
        "propose_change",
        409,
        parent="a" * 64,
        note="Add one to this count",
        confirmed=True,
    )
    branch(receipt)
    change(t, "reject_change", parent=receipt)
    assert work()["evaluation"]["receipt"] == receipt and preview()["value"] == "47831"
    child = branch(receipt)
    approve(t, child)
    request(t, dict(role="frontend", id=":change"), dict(path=VIEW, source=ADDED))
    changed = build()
    assert changed["inventory"]["tree"] != parent["inventory"]["tree"]
    assert changed["evaluation"]["checks"]["increment"] == "pass"
    assert '"47831"' not in json.dumps(Stream.calls)
    assert '"47831"' not in json.dumps(activity()["events"])
    assert '"47831"' not in json.dumps(t.api(t.root)["creator"])
    if t.args.faults and not handoff:
        op("migrate")
        job = render("claim", **render("next")["items"][0])
        from protected_checks import browser_results, source_inputs

        # A lookalike control with no effect must not satisfy AC2.
        modified = author_worker.materialize(job)
        modified[VIEW] = GOOD.replace(
            "<output>", "<button>Add one</button><output>"
        ).encode()
        _, assets = author_worker.run_source(modified)
        assert (
            browser_results(job, assets, source_inputs(job, private))["increment"]
            == "failed"
        )
        render(
            "complete", 409, token=job["token"], job=job["job"], id=id, value="47831"
        )
        render("fail", token=job["token"], job=job["job"], id=id)
        assert preview()["value"] == "47831"
        op("promote", 409)
    first = run("migrate")
    assert first["copy"] == "47831" and first["checked_copy"]
    assert run("save", value="53")["conflict"]
    op("promote", 409)
    assert preview()["copy"] == "47831" and preview()["value"] == "53"
    assert run("migrate")["copy"] == "53"
    if t.args.faults:
        op("promote")
        task = render("claim", **render("next")["items"][0])
        op("cancel")
        render("complete", 409, token=task["token"], job=task["job"], id=id, value="53")
        assert preview()["branch"] == "original"
    if t.args.browser and not handoff:
        subprocess.run(
            ["node", "apps/console/creator-iteration-test.mjs"],
            input=json.dumps(
                dict(
                    token=token(t.tmp, "operator"),
                    origin=f"http://127.0.0.1:{t.port}",
                    id=id,
                )
            ).encode(),
            check=True,
        )
    assert run("promote")["branch"] == "changed"
    print("PASS copied-state regression, storage quota and approved change")
    assert run("increment")["value"] == "54"
    if handoff:
        handoff(t, activity, op)
    assert run("undo")["branch"] == "original"
    if handoff:
        t.api(t.root + "/creator-export", status=409)
    assert run("reload")["value"] == "54"
    op("increment", 409)
    op("revoke")
    op("open", 409)
    assert preview()["state"] == "revoked" and not preview().get("value")
    print(
        "PASS reviewed functional edit, verified migration, stale copy, cancellation, undo and revocation"
    )
