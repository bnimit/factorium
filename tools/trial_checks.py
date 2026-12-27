"""Private planning sessions on disposable workspaces only."""
from contextlib import contextmanager
import json
import subprocess

from agent_flow import Trial, Stream, uid
from creator_checks import create, NOTES, turn
from phase6 import fixture, sql, token


@contextmanager
def workspace():
    with fixture(remote=Stream) as f:
        t = Trial(*f)
        try:
            t.policy["products"]["creator"] = True
            t.policy["products"]["trials"] = True
            t.restart()
            yield t
        finally:
            t.close()


def start(t, note, mode="manual"):
    d = create(t, note)
    root = t.root + "/trials"
    data = dict(
        command_id=uid(),
        expected_revision=d["revision"],
        note_ref=d["id"],
        confirmed=True,
        mode=mode,
    )
    receipt = t.api(root, data)
    assert receipt == t.api(root, data)
    t.api(root, data | {"confirmed": False}, status=409)
    t.run = root + "/" + receipt["run"]
    view = t.api(t.run)
    assert view == t.api(root)["current"]
    assert view["dispatch"] is False and view["note"] == note
    return view


def send(t, view, action, status=200, **payload):
    body = dict(
        command_id=uid(),
        expected_seq=view["seq"],
        subject_digest=view["subject_digest"],
        action=action,
        payload=payload,
    )
    path = t.run + "/commands"
    receipt = t.api(path, body, status=status)
    if receipt:
        assert receipt == t.api(path, body)
        t.api(
            path,
            body | {"action": "pause" if action != "pause" else "resume"},
            status=409,
        )
        assert receipt["seq"] == view["seq"] + 1
        if action not in ("delete", "withdraw"):
            return t.api(t.run)


def browser(t, stage):
    subprocess.run(
        ["node", "apps/console/trial-test.mjs"],
        input=json.dumps(
            dict(
                origin=f"http://127.0.0.1:{t.port}",
                token=token(t.tmp, "operator"),
                stage=stage,
                path=t.root,
            )
        ).encode(),
        check=True,
    )


def intent_continuity(args):
    with workspace() as t:
        create(t, "  ", 422)
        d = start(t, NOTES[0], "live")
        assert (
            d["origin"] == "manual"
            and d["blocked"]
            and "offline" in d["question"].lower()
        )
        assert len(d["unknowns"]) >= 4 and d["confidence"] == "unconfirmed"
        t.api(t.run, role="reviewer", status=403)
        t.api(t.root + "/trials/" + uid(), status=404)
        t.api(t.run + "/events?after=90", status=409)
        t.api(t.run + "/events?after=a", status=422)
        import http.client

        for claims, header, status in [
            ({"tenant": "foreign"}, {}, 403),
            ({"project": "foreign"}, {}, 403),
            ({}, {"Origin": "https://other.invalid"}, 403),
            ({}, {"X-Factorium": "other"}, 403),
            ({}, {"Sec-Fetch-Site": "cross-site"}, 403),
        ]:
            c = http.client.HTTPConnection("127.0.0.1", t.port)
            c.request(
                "GET",
                t.run,
                headers={
                    "Authorization": "Bearer " + token(t.tmp, "operator", **claims),
                    "X-Factorium": "pilot",
                }
                | header,
            )
            r = c.getresponse()
            assert r.status == status and not r.read()
            c.close()
        send(t, d, "dispatch", 422)
        send(t, d, "answer", 422, text="  ")
        send(t, d | {"subject_digest": "0" * 64}, "skip", 409)
        first = d
        for word in ("offline", "transcri", "private"):
            assert word in d["question"].lower()
            d = send(t, d, "skip")
        assert (
            d["state"] == "provisional"
            and not d["question"]
            and len(d["unknowns"]) >= 4
        )
        send(t, first, "answer", 409, text="stale")
        send(t, d, "confirm", 409)
        d = send(t, d, "resolve", text="Offline only")
        assert d["question"]
        d = send(
            t, d, "correct", text="No transcription or cloud upload. Group by topic."
        )
        assert d["note"] == NOTES[0] and d["summary"].startswith("No transcription")
        assert d["answers"] == [] and d["planning_only"]
        d = send(t, d, "pause")
        send(t, d, "skip", 409)
        t.restart()
        assert t.api(t.run) == d
        d = send(t, d, "resume")
        events = t.api(t.run + "/events?after=1")
        assert events["cursor"] == d["seq"] and len(events["events"]) == d["seq"] - 1
        assert "transcription" not in json.dumps(events)
        assert "transcription" not in sql(
            t.pg, "SELECT row_to_json(t) FROM trial_revisions t"
        )
        send(t, d, "withdraw")
        t.api(t.run, status=404)
        assert t.api(t.root)["note"] == NOTES[0]
        assert (
            sql(t.pg, "SELECT count(*) FROM trial_revisions WHERE sealed IS NOT NULL")
            == "0"
        )
        for note in NOTES[1:]:
            d = start(t, note)
            assert d["quotes"] == [dict(text=note, start=0, end=len(note))]
            assert d["summary"] == note and d["planning_only"]
            send(t, d, "delete")
            t.api(t.run, status=404)
        d = start(t, "Sort deliveries by 03/04")
        assert "date" in d["question"].lower()
        d = send(t, d, "answer", text="April 3")
        assert d["answers"][0] == "April 3"
        d = send(t, d, "answer", text="unsure")
        assert d["answers"][-1] is None
        send(t, d, "resolve", 422, text="unsure")
        d = send(t, d, "resolve", text="Store manager")
        while d["question"]:
            d = send(t, d, "answer", text="Only local inventory")
        d = send(t, d, "confirm")
        assert d["confidence"] == "owner_confirmed" and not d["dispatch"]
        from creator_checks import change

        change(t, "delete")
        t.api(t.run, status=404)
        assert (
            sql(t.pg, "SELECT count(*) FROM trial_revisions WHERE sealed IS NOT NULL")
            == "0"
        )
        assert not Stream.calls
        if args.browser:
            create(t, NOTES[0])
            browser(t, "intent")
        print(
            "PASS private planning, original note, controls, correction, stale tab, restart, withdrawal and erasure"
        )
        t.prepare()
        create(t, NOTES[2])
        ask = dict(
            summary="Organize recorded diaries",
            question="Should the recording stay offline?",
            why="This affects privacy.",
            conflict="",
            quotes=[dict(start=0, end=1, text="🎧")],
        )
        turn(t, "intake", ask)
        root = t.root + "/trials"
        body = dict(
            command_id=uid(),
            expected_revision=t.revision,
            note_ref=t.root.split("/")[-1],
            confirmed=True,
            mode="simulated",
        )
        t.run = root + "/" + t.api(root, body)["run"]
        draft = t.api(t.run)
        assert (
            draft["origin"] == "simulated"
            and draft["question"] == ask["question"]
            and draft["quotes"] == ask["quotes"]
        )
        assert len(Stream.calls) == 1 and draft["dispatch"] is False
        print("PASS independently reviewed loopback suggestion and no extra call")
