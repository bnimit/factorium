"""Local idea workflow. No external services."""
import time
import json
from copy import deepcopy
from verify_idea import verify, digest
from contextlib import ExitStack
import threading
from http.server import BaseHTTPRequestHandler, HTTPServer
from uuid import uuid4
import subprocess
import tempfile
from pathlib import Path
from concurrent.futures import ThreadPoolExecutor
from phase2 import cluster, request, login, sql, PROJECT
from test_phase1 import await_port, process, port as free_port

BINARY = "target/debug/factorium"
ROOT = "/v1/factory/ideas"


class Mirror(BaseHTTPRequestHandler):
    bad = False

    def do_GET(self):
        assert self.path.startswith("/library/v1?case=")
        body = Path("config/idea-research.json").read_bytes()
        if Mirror.bad:
            body = b"x" + body[1:]
        self.send_response(200)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


def drill(env):
    user = login(env, "operator")
    reviewer = login(env, "maintainer")
    for role in ["viewer", "editor", "outsider"]:
        request(env, ROOT, cookie=login(env, role), expected=403)
    note = dict(
        note="Help my parents remember paid bills",
        kind="new",
        summary="Bills",
        answers={},
    )
    body = dict(action="save", key="save", version=0, data=note)
    request(env, ROOT, body, reviewer, 403)
    request(env, ROOT, dict(body, data=dict(note, note="ghp_example")), user, 422)
    saved = request(env, ROOT, body, user)
    assert saved == request(env, ROOT, body, user)
    assert not request(env, ROOT, cookie=reviewer)["ideas"]
    assert "parents" not in sql(env, "SELECT request FROM commands WHERE key='save'")

    def race(n):
        update = dict(
            body,
            key=str(n),
            id=saved["id"],
            version=1,
            data=dict(note, answers=dict(access=str(n))),
        )
        try:
            return request(env, ROOT, update, user)["version"]
        except AssertionError as ex:
            assert ex.args[0][2] == 409
            return 0

    with ThreadPoolExecutor(2) as pool:
        assert sorted(pool.map(race, [1, 2])) == [0, 2]
    assert len(request(env, ROOT, cookie=user)["ideas"][0]["state"]["versions"]) == 2
    print(
        "PASS private drafts, denial, replay, audit minimization and racing edits",
        flush=True,
    )
    return user


def change(env, who, item, action, data=None, status=200):
    return request(
        env,
        ROOT,
        dict(
            id=item["id"],
            version=item["version"],
            key=str(uuid4()),
            action=action,
            data=data,
        ),
        who,
        status,
    )


def read(env, who, item):
    return next(
        i for i in request(env, ROOT, cookie=who)["ideas"] if i["id"] == item["id"]
    )


def discover(env, user, item, case):
    change(env, user, item, "research", {"case": case, "consent": True})
    for _ in range(90):
        current = read(env, user, item)
        if current["state"]["stage"] != "collecting":
            return current
        time.sleep(0.3)
    raise RuntimeError("worker stalled")


def decision(env, actor, item, action, choice, status=200, **extra):
    data = dict(
        reason="Examined the scope and evidence",
        subject=item["history"][-1]["digest"],
        choice=choice,
    )
    return change(env, actor, item, action, dict(data, **extra), status)


def export(env, user, item, status=200):
    return request(
        env,
        ROOT + "/export",
        dict(id=item["id"], version=item["version"]),
        user,
        status,
    )


def rejected(packet, receipt):
    try:
        verify(packet, receipt)
    except (ValueError, KeyError, TypeError):
        return
    raise AssertionError("invalid package accepted")


def planning(env, user):
    reviewer = login(env, "maintainer")
    item = request(env, ROOT, cookie=user)["ideas"][0]
    change(env, user, item, "research", {"case": "disputed"}, 422)
    Mirror.bad = True
    change(env, user, item, "research", {"case": "supported", "consent": True}, 409)
    Mirror.bad = False
    assert "Unreviewed" in verify(export(env, user, item))
    disputed = discover(env, user, item, "disputed")
    assert "versions" not in read(env, reviewer, disputed)["state"]
    assert disputed["state"]["reports"][2]["claims"][1]["status"] == "disputed"
    assert disputed["state"]["brief"]["choice"] == "investigate"
    decision(env, reviewer, disputed, "g1", "fund", 409)
    change(env, user, disputed, "withdraw")
    assert not request(env, ROOT, cookie=reviewer)["ideas"]
    outage = discover(env, user, read(env, user, item), "outage")
    assert not outage["state"]["reports"][1]["claims"]
    change(env, user, outage, "withdraw")
    existing = discover(env, user, read(env, user, item), "existing")
    assert existing["state"]["brief"]["choice"] == "keep"
    decision(env, reviewer, existing, "g1", "keep")
    closed = read(env, user, item)
    assert closed["state"]["stage"] == "closed" and "journey" not in closed["state"]
    change(env, user, closed, "withdraw")
    supported = discover(env, user, read(env, user, item), "supported")
    assert supported["state"]["brief"]["choice"] == "define"
    decision(env, user, supported, "g1", "fund", 403)
    decision(env, reviewer, supported, "g1", "fund", 409, subject="old")
    decision(env, reviewer, supported, "g1", "fund")
    decision(env, reviewer, supported, "g1", "fund", 409)
    funded = read(env, user, item)
    assert funded["state"]["stage"] == "funded"
    updated = dict(
        funded["state"]["input"], kind="change", answers={"access": "Family sharing"}
    )
    change(env, user, funded, "save", updated)
    revised = read(env, user, item)
    assert "g1" not in revised["state"]
    shared = discover(env, user, revised, "supported")
    assert (
        shared["state"]["scope"] == "shared"
        and "5–11 days" in shared["state"]["brief"]["options"]
    )
    decision(env, reviewer, shared, "g1", "fund")
    change(env, user, read(env, user, item), "preview")
    preview = read(env, user, item)
    decision(env, reviewer, preview, "waive", "skip", 409, risk="uncertain")
    sample = dict(result="fail", observation="Missed the second item")
    change(env, user, preview, "study", sample, 422)
    change(env, user, preview, "study", dict(sample, consent=True))
    failed = read(env, user, item)
    assert failed["state"]["stage"] == "revise"
    change(env, user, failed, "preview")
    second = read(env, user, item)
    assert second["state"]["journey"]["revision"] == 2
    change(
        env,
        user,
        second,
        "study",
        dict(result="pass", observation="Restored both", consent=True),
    )
    passed = read(env, user, item)
    assert (
        passed["state"]["stage"] == "validated" and len(passed["state"]["studies"]) == 2
    )
    params = dict(capacity=3, delay=2)
    change(env, user, passed, "plan", params, 403)
    change(env, user, passed, "plan", dict(params, use_fixture=True))
    short = read(env, user, item)
    p = short["state"]["technical"]
    assert p["range"] == [5, 9] and len(p["blockers"]) == 2 and p["source"]["digest"]
    change(env, user, short, "plan", dict(capacity=10, delay=0, use_fixture=True))
    planned = read(env, user, item)
    assert len(planned["state"]["technical"]["blockers"]) == 1
    admin = login(env, "admin")
    decision(env, reviewer, planned, "g2", "approve", 409, checks=True)
    decision(env, user, planned, "security", "approve", 403)
    decision(env, admin, planned, "security", "approve", checks=True)
    ready = read(env, user, item)
    decision(env, reviewer, ready, "g2", "approve", 409, checks=False)

    def approve(_):
        try:
            decision(env, reviewer, ready, "g2", "approve", checks=True)
            return 1
        except AssertionError as exc:
            assert exc.args[0][2] == 409
            return 0

    with ThreadPoolExecutor(2) as pool:
        assert sum(pool.map(approve, range(2))) == 1
    reviewed = read(env, user, item)
    packet = export(env, user, reviewed)
    receipt = reviewed["state"]["receipt"]
    assert "Reviewed" in packet["markdown"] and "reviewed" in verify(packet, receipt)
    assert "Help my parents" not in json.dumps(
        packet
    ) and "Restored both" not in json.dumps(packet)
    export(env, reviewer, reviewed, 403)
    export(env, user, ready, 409)
    rejected(packet, "wrong")
    rejected(dict(packet, markdown="changed"), receipt)
    for mutation in ("expired", "source", "task"):
        corrupt = deepcopy(packet)
        m = corrupt["manifest"]
        if mutation == "expired":
            m["decisions"]["g2"]["expires"] = 1
        if mutation == "source":
            m["reports"][2]["claims"] = []
        if mutation == "task":
            m["technical"]["tasks"][0]["after"] = ["F2"]
        corrupt["digest"] = digest(m)
        rejected(corrupt, corrupt["digest"])
    change(env, user, reviewed, "withdraw")
    export(env, user, reviewed, 409)
    assert not request(env, ROOT, cookie=reviewer)["ideas"]
    print(
        "PASS security, G2, trusted digest, redaction, expiry, missing source, stale exports",
        flush=True,
    )
    print("PASS pinned fixture, capacity, delay and security blockers", flush=True)
    print("PASS failed session, revision, waiver denial and retry", flush=True)
    print(
        "PASS evidence changes recommendation, G1 stop, funding, stale and self denial",
        flush=True,
    )
    print(
        "PASS Temporal parallel evidence, conflict, missing sources and withdrawal",
        flush=True,
    )


def main():
    with tempfile.TemporaryDirectory(dir="/tmp", prefix="f9-") as tmp, cluster(
        Path(tmp)
    ) as env:
        server = HTTPServer(("127.0.0.1", 0), Mirror)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        env["FACTORIUM_IDEA_MIRROR_PORT"] = str(server.server_port)
        grpc = free_port()
        env.update(
            FACTORIUM_TEMPORAL_PORT=str(grpc),
            FACTORIUM_FACTORY_DEMO="ephemeral",
            FACTORIUM_IDEAS=PROJECT,
        )
        for _ in range(2):
            subprocess.run([BINARY, "migrate"], env=env, check=True)
        port = int(env["FACTORIUM_PORT"])
        with process([BINARY, "serve"], env, None) as server:
            await_port(server, port)
            user = drill(env)
            draft = request(env, ROOT, cookie=user)["ideas"][0]
            change(env, user, draft, "research", {"case": "missing", "consent": True})
            change(env, user, read(env, user, draft), "pause")
        with process(
            [
                ".factorium/bin/temporal",
                "server",
                "start-dev",
                "--headless",
                "--ip",
                "127.0.0.1",
                "--port",
                str(grpc),
            ],
            env,
            subprocess.DEVNULL,
        ) as temporal, ExitStack() as stack:
            await_port(temporal, grpc)
            stack.enter_context(
                process(
                    [
                        "target/debug/factorium-experiment",
                        "worker",
                        tmp + "/effects.db",
                    ],
                    env,
                    None,
                )
            )
            server = stack.enter_context(process([BINARY, "serve"], env, None))
            await_port(server, port)
            paused = read(env, user, draft)
            assert paused["version"] == 4 and paused["state"]["stage"] == "paused"
            change(env, user, paused, "resume")
            # A worker may return between reads. Retry withdrawal with the fresh version.
            try:
                change(env, user, read(env, user, draft), "withdraw")
            except AssertionError as exc:
                assert exc.args[0][2] == 409
                change(env, user, read(env, user, draft), "withdraw")
            assert read(env, user, draft)["state"]["stage"] == "draft"
            planning(env, user)
            subprocess.run(
                ["node", "apps/console/phase9.mjs", str(port)],
                input=login(env, "admin"),
                text=True,
                check=True,
            )
        with process(
            [BINARY, "serve"], dict(env, FACTORIUM_IDEAS="off"), None
        ) as server:
            await_port(server, port)
            request(env, ROOT, cookie=user, expected=404)


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Enable assertions")
    main()
