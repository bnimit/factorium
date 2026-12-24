"""Disposable, reviewed workspace discovery checks."""
import json
import time
import subprocess
from uuid import uuid4

from discovery_pilot import Models
from phase6 import guided_reply, token

ROOT = "/v1/products"
API = "/v1/discoveries"


def setup(t):
    t.policy["cap_micros"] = 500000
    t.policy["discovery"] = dict(live=False, cap_micros=500000, sessions=True)
    t.restart()


def create(t, note):
    receipt = t.api(
        ROOT,
        dict(
            command_id=str(uuid4()),
            action="create",
            note=note,
            goal="",
            excluded="",
            expected_revision=0,
        ),
    )
    return t.api(ROOT + "/" + receipt["id"])


def change(t, d, action, status=200, **fields):
    path = ROOT + "/" + d["id"]
    body = dict(
        command_id=str(uuid4()),
        action=action,
        expected_revision=d["revision"],
        **fields,
    )
    r = t.api(path + "/commands", body, status=status)
    if status == 200:
        assert r == t.api(path + "/commands", body)
        return t.api(path)


def book(t, d, op, status=200, **fields):
    cmd = dict(id=d["id"], revision=d["revision"], op=op, **fields)
    return t.api(API, dict(action="book", command=cmd), status=status)


def ask(t, d, task="intake", session=False, missing=False):
    fields = dict(
        workspace=True,
        key=str(uuid4()),
        provider="openai",
        task=task,
        mode="session" if session else "exact",
        grant=d.get("grant", "") if session else "",
        refs=[],
        text=d["note" if task == "intake" else "goal"],
    )
    count = len(Models.calls)
    preview = book(t, d, "preview", **fields)
    assert fields["text"] in str(preview["envelope"])
    digest = preview["digest"]
    book(t, d, "send", 409, consent=False, digest=digest, **fields)
    for _ in range(2):
        assert (
            book(t, d, "send", consent=True, digest=digest, **fields)["digest"]
            == digest
        )
    if not fields["grant"]:
        assert len(Models.calls) == count
        assert book(t, d, "suggestion", task=task)["state"] == "review"
        t.api(API, dict(action="approve", digest=digest), "reviewer")
    for _ in range(60):
        r = book(t, d, "suggestion", task=task)
        if r.get("candidate") or (missing and r.get("state") == "check source"):
            assert r["digest"] == digest and len(Models.calls) == count + 1
            return r
        time.sleep(0.1)
    raise AssertionError(("No approved suggestion", r.get("state")))


def browser(t, stage, doc=None):
    if t.args.browser:
        subprocess.run(
            ["node", "apps/console/guidance-test.mjs"],
            input=json.dumps(
                dict(
                    stage=stage,
                    origin=f"http://127.0.0.1:{t.port}",
                    token=token(t.tmp, "operator"),
                    product=doc and doc["id"],
                )
            ).encode(),
            check=True,
            timeout=60,
        )


def note_to_intent(t):
    setup(t)
    voice = "Android voice journal with automatic labels and grouping. No sharing."
    notes = [
        voice,
        "Keep spoken diary entries on Android. Group and tag them, never publish.",
        "Help my club split shared purchases, but exclude anyone who opted out.",
    ]
    for i, note in enumerate(notes):
        d = create(t, note)

        def reply(data):
            v = guided_reply(data)
            v.update(
                audience="Club members" if i == 2 else "Journal owner",
                constraints="Offline",
                exclusions="Opted out members" if i == 2 else "Sharing",
                confidence="medium",
            )
            if i == 2:
                v["questions"][0].update(
                    field="outcome", question="How should we split uneven cents?"
                )
                v["questions"] = v["questions"][:1]
            return v

        Models.guided = staticmethod(reply)
        book(
            t,
            d,
            "preview",
            409,
            workspace=True,
            key=str(uuid4()),
            task="intake",
            mode="exact",
            text="Unrelated note",
            provider="openai",
            grant="",
        )
        if not i:
            browser(t, "preview", d)
            assert not Models.calls
        result = ask(t, d, session=True)
        v = result["candidate"]
        assert len(v["questions"]) == 1
        assert v["grounded"] and v["outcome"] == note and v["confidence"] == "medium"
        assert v["exclusions"] == ("Opted out members" if i == 2 else "Sharing")
        if i == 2:
            assert "uneven cents" in v["questions"][0]["question"]
        if not i:
            browser(t, "suggestion", d)
            source = result["digest"]
            d = change(t, d, "answer", source=source, field="privacy", value="No cloud")
            assert d["grant"] == source
            result = ask(t, d, session=True)
            assert "No cloud" in str(Models.calls[-1])
            assert all(
                q["field"] != "privacy" for q in result["candidate"]["questions"]
            )
            t.restart()
            assert t.api(ROOT + "/" + d["id"])["answers"] == dict(privacy="No cloud")
            updated = change(
                t,
                d,
                "edit",
                note="Typed entries only. No recordings.",
                goal="",
                excluded="",
                confirmed=False,
            )
            change(t, d, "clarify", 409, field="privacy", value="old")
            assert not updated["answers"] and not updated["grant"]
            assert not book(t, updated, "suggestion", task="intake")
            change(
                t,
                updated,
                "answer",
                409,
                source=result["digest"],
                field="audience",
                value="owner",
            )
    if t.args.faults:
        d = create(t, "A notebook for local trips")
        Models.guided = staticmethod(
            lambda data: dict(guided_reply(data), quote="Unrelated evidence")
        )
        q = ask(t, d, missing=True)
        assert not q.get("candidate") and q["state"] == "check source"
        change(
            t, d, "answer", 409, source=q["digest"], field="privacy", value="Private"
        )
    Models.guided = staticmethod(guided_reply)
    settings = t.api("/pilot", dict(action="settings"), "admin")
    t.api(
        "/pilot",
        dict(
            action="configure",
            generation=settings["generation"],
            keys=dict(openai="", anthropic=""),
            agents={},
            cap=500000,
        ),
        "admin",
    )
    count = len(Models.calls)
    d = create(t, voice)
    for k in ("audience", "outcome", "privacy"):
        d = change(t, d, "clarify", field=k, value="Unsure")
    change(t, d, "clarify", 409, field="scope", value="Skipped")
    brief = dict(
        outcome=voice,
        audience="",
        constraints="Offline",
        exclusions="Sharing",
        unknowns="Audience",
    )
    d = change(t, d, "review_intent", brief=brief, confirmed=False)
    assert not d["confirmed"] and d["intent"] == brief and not d["goal"]
    change(t, d, "review_intent", 409, brief=brief, confirmed=True)
    d = change(t, d, "review_intent", brief=brief, confirmed=True, accept=True)
    assert d["confirmed"] and d["goal"] == voice and d["excluded"] == "Sharing"
    browser(t, "manual")
    assert len(Models.calls) == count
    print(
        "PASS reviewed note, paraphrase, exclusions, session, stale answer, correction and manual brief"
    )
