"""Fictional notes and disposable, explicitly reviewed loopback turns."""
import json
import subprocess
from agent_flow import Trial, Stream, uid
from phase6 import fixture, sql, token

NOTES = [
    "Make an Android journal using only voice notes. Group and label each recording automatically.",
    "A voice note app for Android to journal each day.",
    "🎧 Speak my diary into my Android phone and organize recordings by topic.",
    "Correction. Keep the Android recordings on this device only.",
    "Do not transcribe my spoken diary or upload any recordings.",
]
BASE = "/v1/products"


def create(t, note, status=200, **extra):
    data = dict(
        action="start_product",
        command_id=uid(),
        expected_revision=0,
        note=note,
        **extra,
    )
    r = t.api(BASE, data, status=status)
    if r:
        assert t.api(BASE, data) == r
        t.root = BASE + "/" + r["id"]
        t.revision = r["revision"]
        return t.api(t.root)


def change(t, op, status=200, **payload):
    data = dict(
        command_id=uid(),
        expected_revision=t.revision,
        action="creator",
        payload=dict(op=op, **payload),
    )
    old = t.revision
    r = t.api(t.root + "/commands", data, status=status)
    if r:
        assert t.api(t.root + "/commands", data) == r
        assert r["revision"] == old + 1
        t.revision = r["revision"]
        if op != "delete":
            return t.api(t.root)["creator"]


def turn(t, agent, proposal, status=200):
    route = dict(agent=agent, provider="openai", expected_revision=t.revision)
    preview = t.api(t.root + "/agent-route", route)
    assert preview["body"] and preview["maximum"] > 0
    calls = len(Stream.calls)
    t.propose(agent=agent, consent=False, quote=preview["quote"], status=409)
    t.propose(agent=agent, quote="0" * 64, status=409)
    assert len(Stream.calls) == calls
    r = t.propose(agent=agent, quote=preview["quote"])
    assert t.api(t.root)["creator"]["runs"][agent] == r["run"]
    t.propose(agent=agent, quote=preview["quote"], status=409)
    t.command(r, "approve", "reviewer")
    Stream.proposal = json.dumps(proposal, ensure_ascii=False)
    t.send()
    assert Stream.calls[-1] == preview["body"]
    if agent in ("market", "research", "feasibility", "product"):
        assert "Garden tally" not in Stream.calls[-1]["input"]
        assert "five packets." not in Stream.calls[-1]["input"]
        assert "We counted" in Stream.calls[-1]["input"]
    done = t.api(t.path(r))
    assert done["state"] == "complete", done["state"]
    t.command(done, "accept")
    return change(t, "use_turn", status, run=r["run"])


def browser(t, stage):
    subprocess.run(
        ["node", "apps/console/creator-test.mjs"],
        input=json.dumps(
            dict(
                origin=f"http://127.0.0.1:{t.port}",
                token=token(t.tmp, "operator"),
                stage=stage,
            )
        ).encode(),
        check=True,
    )


def voice_control(t):
    t.restart()
    create(t, NOTES[0], 404)
    t.policy["products"]["creator"] = True
    t.restart()
    for note in NOTES:
        d = create(t, note)
        c = d["creator"]
        assert c["phase"] == "draft" and not c.get("suggestion")
        assert c["intent"]["quotes"][0] == dict(start=0, end=len(note), text=note)
        assert not c["intent"]["devices"] and not d["confirmed"]
    change(t, "pause")
    t.restart()
    assert t.api(t.root)["creator"]["phase"] == "paused"
    change(t, "resume")
    t.api(
        t.root + "/commands",
        dict(
            action="creator",
            payload=dict(op="pause"),
            command_id=uid(),
            expected_revision=t.revision - 1,
        ),
        status=409,
    )
    change(t, "delete")
    t.api(t.root, status=404)
    if t.args.browser:
        browser(t, "voice_control")
    assert not Stream.calls
    t.prepare()
    old = t.api(t.root)
    source = dict(id=old["id"], revision=old["revision"], permission=False)
    create(t, old["note"], 409, source=source)
    source["permission"] = True
    create(t, "replacement", 409, source=source)
    assert create(t, old["note"], source=source)["creator"]["origin"] == "import"
    d = create(t, NOTES[2])
    ask = dict(
        summary="Group private audio notes",
        question="Must recording work offline?",
        why="This changes storage.",
        conflict="",
        quotes=[dict(start=0, end=1, text="🎧")],
    )
    edited = d["creator"]["intent"] | dict(audience="Only me", exclusions="No cloud")
    change(t, "intent", intent=edited, confirm=False, resolve=False)
    turn(t, "intake", ask | dict(quotes=[dict(start=0, end=1, text="S")]), 422)
    turn(t, "intake", ask | dict(quotes=[dict(start=0, end=999, text="🎧")]), 422)
    c = turn(
        t,
        "intake",
        ask
        | dict(
            question="Should audio ever leave the phone?",
            conflict="Check cloud access against local privacy",
        ),
    )
    assert c["conflict"] and c["intent"] == edited
    c = change(t, "respond", answer="Local processing only")
    for i in range(3):
        q = [
            "Must recording work offline?",
            "Should audio stay on device?",
            "Is local transcription acceptable?",
        ][i]
        c = turn(t, "intake", ask | dict(question=q))
        assert "Local processing only" in Stream.calls[-1]["input"]
        assert c["suggestion"]["question"] == q and c["intent"] == edited
        if i:
            assert "unsure" in Stream.calls[-1]["input"]
        t.api(
            t.root + "/agent-route",
            dict(agent="intake", provider="openai", expected_revision=t.revision),
            status=409,
        )
        c = change(t, "respond", answer="unsure")
    assert c["phase"] == "provisional"
    intent = c["intent"] | dict(
        audience="Journal owners",
        job="Group and label recordings automatically",
        devices="Android phone",
        outcome="Find voice notes",
        data="Private audio",
        exclusions="No typing",
        uncertainties="Offline privacy",
        platform="Android",
        needs=dict(
            native=True,
            shared=False,
            offline=True,
            transcription=True,
            microphone=True,
            external=False,
        ),
    )
    c = change(t, "intent", intent=intent, confirm=False, resolve=False)
    change(t, "intent", 409, intent=intent, confirm=True, resolve=False)
    c = change(t, "intent", intent=intent, confirm=True, resolve=True)
    assert c["phase"] == "planning_only" and c["intent"] == intent
    assert not t.api(t.root)["confirmed"]
    t.api(
        t.root + "/commands",
        dict(
            action="edit",
            note="replacement",
            goal="other",
            excluded="",
            confirmed=True,
            expected_revision=t.revision,
            command_id=uid(),
        ),
        status=409,
    )
    assert not sql(t.pg, "SELECT digest FROM pilot_jobs WHERE kind!='agent'")
    print(
        "PASS voice constraints, Unicode spans, refusal, import, restart, stale tabs, reviewed questions and planning boundary"
    )


def exercise(case, args):
    from work_checks import planned_work
    from author_checks import original_app
    from verification_checks import false_green
    from iteration_checks import stale_copy
    from portable_checks import portable_build

    with fixture(remote=Stream) as f:
        t = Trial(*f)
        t.args = args
        try:
            {
                "voice_control": voice_control,
                "grounded_scope": grounded_scope,
                "design_contract": design_contract,
                "planned_work": planned_work,
                "original_app": original_app,
                "false_green": false_green,
                "stale_copy": stale_copy,
                "portable_build": portable_build,
            }[case](t)
        finally:
            t.close()


def grounded_scope(t):
    t.policy["products"]["creator"] = True
    t.prepare()
    d = create(t, "Keep a private count of seed packets in my garden shed")
    intent = d["creator"]["intent"]
    intent.update(
        audience="Gardener",
        job="Count seed packets",
        outcome="Avoid duplicate purchases",
        devices="One laptop",
        platform="Browser",
        data="Packet totals",
        exclusions="Upload inventory",
        uncertainties="Would anyone use it?",
    )

    def confirm(i):
        return change(t, "intent", intent=i, confirm=True, resolve=False)

    spec = dict(
        requirement="Count packets",
        example="Adding two to three gives five",
        success="Five packets remain on reload",
        lifecycle="Save on device and delete on request",
        deferred="Charts",
        alternative="Paper tally",
        validation="How do you count stock?",
        risk="Local loss",
    )

    def draft(status=200, **fields):
        return change(t, "release", status, scope=spec | fields)

    def decide(c, status=200, choice="approve", ack=True, subject=None):
        return change(
            t,
            "decide",
            status,
            choice=choice,
            subject=subject or c["release"]["subject"],
            acknowledge=ack,
        )

    assert (
        confirm(intent | dict(needs=intent["needs"] | dict(shared=True)))["phase"]
        == "planning_only"
    )
    draft(409)
    assert confirm(intent)["phase"] == "confirmed"
    draft(409, requirement=" Upload INVENTORY ")
    draft(409, deferred="count packets")
    proposal = draft()
    assert proposal["release"]["basis"] == "hypothesis"
    decide(proposal, 409, ack=False)
    assert decide(proposal, choice="decline")["release"]["decision"] == "declined"
    decide(proposal, 409)
    narrower = draft(requirement="Count one packet type")
    decide(narrower, 409, subject=proposal["release"]["subject"])
    assert decide(narrower)["release"]["decision"] == "approved"
    assert not t.api(t.root)["confirmed"]
    text = "🌱 We counted five packets."
    span = dict(start=2, end=12, text="We counted")
    evidence = dict(
        source="Garden tally",
        excerpt=text,
        quote=span,
        uncertainty="One synthetic example",
        permission=True,
    )
    change(t, "supply", 409, evidence=evidence | dict(permission=False))
    change(t, "supply", 422, evidence=evidence | dict(quote=span | dict(text="Fake")))
    c = change(t, "supply", evidence=evidence)
    assert not c.get("release") and c["evidence"]["retrieved"]
    t.api(
        t.root + "/agent-route",
        dict(agent="product", provider="openai", expected_revision=t.revision),
        status=409,
    )
    citation = dict(quote=span, uncertainty="Check against a real interview")
    turn(
        t,
        "market",
        citation | dict(proposal="Paper", quote=span | dict(text="Fabricated")),
        422,
    )
    for role, key in (
        ("market", "alternative"),
        ("research", "validation"),
        ("feasibility", "risk"),
    ):
        c = turn(t, role, citation | dict(proposal=spec[key]))
        assert c["advice"][role]["proposal"] == spec[key]
    c = turn(
        t,
        "product",
        citation
        | dict(
            proposal={
                k: spec[k]
                for k in ("requirement", "example", "success", "lifecycle", "deferred")
            }
        ),
    )
    assert c["advice"]["product"]["proposal"]["requirement"] == spec["requirement"]
    reviewed = draft()
    assert (
        reviewed["release"]["basis"] == "excerpt"
        and reviewed["release"]["intent"] == intent
    )
    approved = decide(reviewed)
    assert approved["release"]["decision"] == "approved"
    # Withdraw while the release is still current, then verify old actions cannot revive it.
    cleared = change(t, "withdraw")
    assert not any(cleared.get(k) for k in ["release", "advice", "evidence"])
    decide(approved, 409)
    change(t, "supply", evidence=evidence)
    turn(t, "market", citation | dict(proposal=spec["alternative"]))
    approved = decide(draft())
    prompt = "/v1/agent-prompts/market"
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
    stale = t.api(t.root)["creator"]
    assert stale["stale_advice"] and not stale["release"] and not stale["advice"]
    draft(409)
    cleared = change(t, "withdraw")
    assert not any(cleared.get(k) for k in ["release", "advice", "evidence"])
    assert text not in json.dumps(cleared, ensure_ascii=False)
    decide(approved, 409)
    assert not sql(
        t.pg,
        "SELECT run FROM agent_runs WHERE product='"
        + t.root.split("/")[-1]
        + "' AND (result IS NOT NULL OR payload IS NOT NULL)",
    )
    assert not sql(t.pg, "SELECT digest FROM pilot_jobs WHERE kind!='agent'")
    if t.args.browser:
        browser(t, "grounded_scope")
    print(
        "PASS exact evidence, ordered reviewed proposals, conflicts, hypothesis acknowledgement, G1, revocation and no build"
    )


def design_contract(t):
    t.policy["products"].update(
        creator=True,
        engineering_lead="engineer",
        design_evaluator="case-worker",
        trial_build_cap_micros=0,
    )
    t.prepare()
    d = create(t, "Remember the name of each plant in a private garden log.")
    intent = d["creator"]["intent"] | dict(
        audience="Gardener",
        job="Record a plant",
        outcome="See the name after reload",
        devices="Laptop",
        platform="Browser",
        data="Names",
        exclusions="Upload",
    )
    change(t, "intent", intent=intent, confirm=True, resolve=False)
    scope = dict(
        requirement="Save a plant name",
        example="Save Iris and reload to see Iris",
        success="Name survives reload",
        lifecycle="Browser storage, clear to erase",
        deferred="Pictures",
        alternative="Paper",
        validation="Can you recall the last plant?",
        risk="Local data loss",
    )
    proposal = change(t, "release", scope=scope)
    c = change(
        t,
        "decide",
        choice="approve",
        subject=proposal["release"]["subject"],
        acknowledge=True,
    )
    sketch = dict(
        title="Garden notebook",
        navigation="tabs",
        field="Plant name",
        action="Add plant",
        records="My garden",
        empty="No plants yet",
        error="Enter a plant name",
    )
    model = dict(
        entity="Plant",
        property="name",
        format="text",
        storage="indexeddb",
        write="add",
        read="list",
    )
    criterion = dict(
        id="AC1",
        requirement="R1",
        method="save_reload",
        severity="critical",
        owner="qa",
        input="Iris",
        expected="Iris",
        boundary="A",
        negative="",
        error=sketch["error"],
    )
    plan = dict(sketch=sketch, model=model, criteria=[criterion])

    def design(status=200, **edits):
        return change(t, "design", status, plan=plan | edits)

    design(422, criteria=[])
    design(422, sketch=sketch | dict(title="<script>bad</script>"))
    design(422, sketch=sketch | dict(action="Upload"))
    design(422, sketch=sketch | dict(action="Upload file"))
    design(422, sketch=sketch | dict(records="Pictures"))
    design(422, sketch=sketch | dict(field=" "))
    design(422, sketch=sketch | dict(action="alert(1)"))
    design(422, sketch=sketch | dict(navigation="javascript:go"))
    design(422, model=model | dict(property="constructor"))
    design(422, criteria=[criterion | dict(error="wrong")])
    design(422, model=model | dict(storage="remote"))
    design(422, criteria=[criterion | dict(method="manual")])
    design(422, criteria=[criterion | dict(requirement="R2")])
    design(422, criteria=[criterion | dict(expected="different")])
    design(422, criteria=[criterion, criterion])
    for role in ("lead", "qa"):
        t.api(
            t.root + "/agent-route",
            dict(agent=role, provider="openai", expected_revision=t.revision),
            status=409,
        )
    turn(t, "design", sketch)
    turn(t, "lead", model)
    c = turn(t, "qa", [criterion])
    assert c["components"]["qa"]["proposal"] == [criterion]
    c = design()
    assert c["walkthrough"]["state"] == "draft"
    import tempfile
    from pathlib import Path
    from design_evaluator import observe

    evaluation = BASE + "/design-evaluation"
    review = BASE + "/design-review"
    worker = "case-worker"
    lead = "engineer"

    def queue(path, actor):
        return t.api(path, dict(action="next"), actor)["items"]

    def current():
        data = t.api(t.root)
        t.revision = data["revision"]
        assert not data["confirmed"]
        return data["creator"]["walkthrough"]

    def post(path, actor, cmd):
        saved = t.api(path, cmd, actor)
        assert saved == t.api(path, cmd, actor)
        return current()

    for endpoint, other in [(evaluation, lead), (review, worker)]:
        for role in ["operator", "reviewer", other]:
            t.api(endpoint, dict(action="next"), role, 403)
    digest = c["walkthrough"]["digest"]
    change(t, "choose_design", 409, confirmed=False, digest=digest)
    change(t, "choose_design", 409, confirmed=True, digest="0" * 64)
    assert not queue(evaluation, worker)
    change(t, "choose_design", confirmed=True, digest=digest)
    t.restart()
    assert not queue(review, lead)
    (job,) = queue(evaluation, worker)
    assert "Garden notebook" not in json.dumps(job)
    with tempfile.TemporaryDirectory() as private:
        receipt = observe(job, private)
        opening = json.loads(next(Path(private).iterdir()).read_bytes())
    controls = receipt["controls"]
    from product_runner import sha, canonical

    assert controls["cases"] == [
        sha(canonical([opening["salt"], job["digest"], "AC1", i, value]))
        for i, value in enumerate(opening["inputs"])
    ]
    for patch in [
        dict(starter="a" * 64),
        dict(subject="0" * 64),
        dict(harness="b" * 64),
        dict(cases=["a" * 64] * 3),
        dict(mutant="passed"),
        dict(blank="passed"),
        dict(reference="failed"),
    ]:
        t.api(evaluation, receipt | dict(controls=controls | patch), worker, 409)
    t.api(evaluation, receipt, "operator", 403)
    w = post(evaluation, worker, receipt)
    assert w["state"] == "pending" and not queue(evaluation, worker)
    inbox = queue(review, lead)
    assert inbox[0]["walkthrough"] == w
    visible = json.dumps([t.api(t.root), inbox, Stream.calls])
    assert opening["salt"] not in visible and opening["inputs"][0] not in visible
    decision = dict(
        action="decide",
        id=job["id"],
        command_id=uid(),
        expected_revision=t.revision,
        review=w["review"],
        approve=True,
        reason="Local input and reload cover this release",
    )
    t.api(review, decision, "operator", 403)
    t.api(review, decision | dict(review=digest), lead, 409)
    assert post(review, lead, decision)["state"] == "approved"
    t.restart()
    assert current()["state"] == "approved"
    t.api(review, decision | dict(approve=False), lead, 409)
    assert not queue(review, lead)
    assert not queue(evaluation, worker)
    edited = design(sketch=sketch | dict(field="Flower name"))["walkthrough"]
    assert (
        edited["state"] == "draft"
        and edited["digest"] != digest
        and not edited.get("controls")
    )
    t.api(
        review,
        decision | dict(command_id=uid(), expected_revision=t.revision),
        lead,
        409,
    )
    change(t, "choose_design", confirmed=True, digest=edited["digest"])
    t.api(
        evaluation,
        receipt | dict(command_id=uid(), expected_revision=t.revision),
        worker,
        409,
    )
    assert not queue(review, lead)
    (new_job,) = queue(evaluation, worker)
    with tempfile.TemporaryDirectory() as private:
        second = observe(new_job, private)
    pending = post(evaluation, worker, second)
    t.api(
        review,
        decision | dict(command_id=uid(), expected_revision=t.revision),
        lead,
        409,
    )
    declined = post(
        review,
        lead,
        decision
        | dict(
            command_id=uid(),
            expected_revision=t.revision,
            review=pending["review"],
            approve=False,
            reason="Narrow this further",
        ),
    )
    assert declined["state"] == "declined"
    change(t, "pause")
    resumed = change(t, "resume")
    assert resumed["walkthrough"]["state"] == "stale"
    assert not sql(t.pg, "SELECT digest FROM pilot_jobs WHERE kind!='agent'")
    print(
        "PASS bounded design, reviewed components, protected controls, independent approval and stale decisions"
    )
    if t.args.browser:
        from contextlib import ExitStack
        from design_evaluator import start

        d = create(t, "Remember one count after I reload.")
        intent = (
            d["creator"]["intent"]
            | intent
            | dict(
                job="Record a count",
                outcome="See the count after reload",
                data="Counts",
                quotes=d["creator"]["intent"]["quotes"],
            )
        )
        change(t, "intent", intent=intent, confirm=True, resolve=False)
        proposed = change(
            t,
            "release",
            scope=scope
            | dict(
                requirement="Save one plant count",
                example="Save twelve and see twelve after reload",
                success="Count survives reload",
            ),
        )
        change(
            t,
            "decide",
            choice="approve",
            subject=proposed["release"]["subject"],
            acknowledge=True,
        )
        with ExitStack() as stack:
            start(stack, t.port, lambda: token(t.tmp, worker))
            subprocess.run(
                ["node", "apps/console/design-test.mjs"],
                input=json.dumps(
                    dict(
                        origin=f"http://127.0.0.1:{t.port}",
                        owner=token(t.tmp, "operator"),
                        lead=token(t.tmp, lead),
                        id=d["id"],
                    )
                ).encode(),
                check=True,
            )
        assert current()["state"] == "approved"
        assert not sql(t.pg, "SELECT digest FROM pilot_jobs WHERE kind!='agent'")
