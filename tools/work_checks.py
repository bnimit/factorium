"""Offline reviewed work plans for fictional one-record products."""
import json
import os
from pathlib import Path
import subprocess
import tempfile
from agent_flow import Stream, uid
from creator_checks import BASE, create, change, turn
from design_evaluator import observe
from phase6 import token, sql


def configure(t):
    t.policy["products"].update(
        creator=True,
        engineering_lead="engineer",
        design_evaluator="case-worker",
        trial_build_cap_micros=0,
    )
    t.prepare()
    t.policy["cap_micros"] = 4000000
    t.policy["products"]["agents"].update(day=4000000, evaluation=4000000, run=3000000)
    t.policy["products"]["work_model"] = "gpt-test"
    t.restart()


def approved(t, note, label="Plant", sample="Iris", private=None):
    d = create(t, note)
    job = "Save a " + label.lower()
    intent = d["creator"]["intent"] | dict(
        audience="One person",
        job=job,
        outcome="See my entry on reload",
        devices="Laptop",
        platform="Browser",
        data=label,
        exclusions="Upload",
    )
    change(t, "intent", intent=intent, confirm=True, resolve=False)
    scope = dict(
        requirement=job,
        example="Enter " + sample,
        success="Entry survives reload",
        lifecycle="Clear browser data to erase",
        deferred="Photos",
        alternative="Paper",
        validation="Do you remember the last one?",
        risk="Data loss",
    )
    proposal = change(t, "release", scope=scope)
    change(
        t,
        "decide",
        choice="approve",
        subject=proposal["release"]["subject"],
        acknowledge=True,
    )
    count = sample.isdigit()
    sketch = dict(
        title=label + " journal",
        navigation="tabs",
        field=label,
        action="Save",
        records="Entries",
        empty="None yet",
        error="Invalid",
    )
    model = dict(
        entity="Record",
        property="value",
        format="count" if count else "text",
        storage="indexeddb",
        write="add",
        read="list",
    )
    test = dict(
        id="AC1",
        requirement="R1",
        method="save_reload",
        severity="critical",
        owner="qa",
        input=sample,
        expected=sample,
        boundary="0" if count else "A",
        negative="-1" if count else "",
        error="Invalid",
    )
    c = change(t, "design", plan=dict(sketch=sketch, model=model, criteria=[test]))
    change(t, "choose_design", digest=c["walkthrough"]["digest"], confirmed=True)
    path = BASE + "/design-evaluation"
    (job,) = t.api(path, dict(action="next"), "case-worker")["items"]
    if private:
        run_evaluator(t, private, "case-worker", "design_evaluator.py")
        loaded = t.api(t.root)
        assert loaded["creator"]["walkthrough"]["state"] == "pending"
        t.revision = loaded["revision"]
    else:
        with tempfile.TemporaryDirectory() as tmp:
            receipt = observe(job, tmp)
        t.revision = t.api(path, receipt, "case-worker")["revision"]
    w = t.api(t.root)["creator"]["walkthrough"]
    t.revision = t.api(
        BASE + "/design-review",
        dict(
            id=d["id"],
            expected_revision=t.revision,
            action="decide",
            command_id=uid(),
            review=w["review"],
            reason="One local value",
            approve=True,
        ),
        "engineer",
    )["revision"]
    return d["id"]


def run_evaluator(t, private, actor, script):
    with tempfile.TemporaryDirectory() as tmp:
        assertion = Path(tmp) / "assertion"
        assertion.write_text(token(t.tmp, actor))
        subprocess.run(
            ["python3", "-B", "tools/" + script, "source-once"],
            env=dict(
                PILOT_PORT=str(t.port),
                DESIGN_CASE_DIR=private,
                EVALUATOR_ASSERTION_FILE=str(assertion),
                PATH=os.environ["PATH"],
                HOME=os.environ["HOME"],
            ),
            check=True,
        )


def proposal(label="Plant"):
    def node(name, role, objective, paths, after):
        return dict(
            id=name,
            role=role,
            objective=objective,
            write=["src/" + p for p in paths],
            after=after,
            tool="sandbox.assemble" if role == "integration" else "sandbox.patch",
            checks=["AC1"],
            complexity="One local record",
        )

    return [
        node(
            "logic",
            "backend",
            "Validate and store " + label,
            ["domain.mjs", "storage.mjs", "domain.test.mjs"],
            [],
        ),
        node("view", "frontend", "Edit " + label, ["View.tsx", "style.css"], ["logic"]),
        node("join", "integration", "Mount the app", ["main.tsx"], ["logic", "view"]),
    ]


def approve(t, w):
    return change(t, "approve_work", digest=w["digest"], confirmed=True)["work"]


def planned_work(t):
    configure(t)
    ids = []
    for note, label, sample in [
        ("Log my plants", "Plant", "Iris"),
        ("Keep the last flower I saw", "Plant", "Iris"),
        ("Remember a daily step count", "Steps", "12"),
    ]:
        id = approved(t, note, label, sample)
        tasks = proposal(label)
        w = turn(t, "lead", tasks)["work"]
        assert w["state"] == "planned" and w["subject"]["cost"]["calls"] == 18
        assert all(v["model"] == "gpt-test" for v in w["subject"]["routes"].values())
        assert "cases" not in Stream.calls[-1]["input"]
        assert [n["task"]["write"] for n in w["subject"]["nodes"]] == [
            n["write"] for n in tasks
        ]
        ids.append(w["digest"])
    assert len(set(ids)) == 3
    for patch in [
        dict(after=["join"]),
        dict(checks=[]),
        dict(tool="shell"),
        dict(write=tasks[1]["write"]),
        dict(role="other"),
    ]:
        change(t, "plan_work", 422, tasks=[tasks[0] | patch, *tasks[1:]])
    change(t, "approve_work", 409, digest=w["digest"], confirmed=False)
    if t.args.browser:
        subprocess.run(
            ["node", "apps/console/work-test.mjs"],
            input=json.dumps(
                dict(
                    origin=f"http://127.0.0.1:{t.port}",
                    owner=token(t.tmp, "operator"),
                    admin=token(t.tmp, "admin"),
                    id=id,
                )
            ).encode(),
            check=True,
        )
        t.revision = t.api(t.root)["revision"]
    else:
        approve(t, w)
    t.restart()
    assert t.api(t.root)["creator"]["work"]["state"] == "approved"
    tasks[1]["after"] = []
    changed = change(t, "plan_work", tasks=tasks)["work"]
    assert changed["digest"] != w["digest"] and changed["state"] == "planned"
    change(t, "approve_work", 409, digest=w["digest"], confirmed=True)
    approve(t, changed)
    prompt = "/v1/agent-prompts/backend"
    active = t.api(prompt, role="admin")
    instruction = active["versions"][0]["text"]
    for action in ["draft", "test", "approve", "activate"]:
        active = t.api(
            prompt,
            dict(
                action=action,
                revision=active["revision"],
                version=0 if action == "draft" else 1,
                **(dict(text=instruction) if action == "draft" else {}),
            ),
            role="reviewer" if action == "approve" else "admin",
        )
    stale = t.api(t.root)["creator"]["work"]
    assert stale["state"] == "blocked" and not stale.get("approved_by")
    renewed = change(t, "plan_work", tasks=tasks)["work"]
    assert (
        renewed["subject"]["routes"]["backend"]["prompt"]
        != changed["subject"]["routes"]["backend"]["prompt"]
    )
    approve(t, renewed)

    def revise(cap, agents):
        s = t.api("/pilot", dict(action="settings"), "admin")
        return t.api(
            "/pilot",
            dict(
                action="configure",
                generation=s["generation"],
                keys={},
                agents=agents,
                cap=cap,
            ),
            "admin",
        )

    revise(700000, {})
    old = t.api(t.root)["creator"]
    assert (old.get("work") or {}).get("state") != "approved"
    approved(t, "Keep my plant log")
    blocked = change(t, "plan_work", tasks=tasks)["work"]
    assert (
        blocked["state"] == "blocked"
        and blocked["subject"]["cost"]["initial"]
        < 700000
        < blocked["subject"]["cost"]["maximum"]
    )
    change(t, "approve_work", 409, digest=blocked["digest"], confirmed=True)
    revise(4000000, {"docs": dict(model="gpt-small", provider=None, limit=None)})
    approved(t, "Record my plant")
    unpriced = change(t, "plan_work", tasks=tasks)["work"]
    assert unpriced["state"] == "blocked" and "docs" in str(unpriced["blocked"])
    assert not sql(t.pg, "SELECT digest FROM pilot_jobs WHERE kind!='agent'")
    print(
        "PASS reviewed work, coverage, ownership, change allowance, stale choices and pinned model"
    )
