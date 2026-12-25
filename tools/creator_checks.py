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
    with fixture(remote=Stream) as f:
        t = Trial(*f)
        t.args = args
        try:
            voice_control(t)
        finally:
            t.close()
