"""Offline product agent integration checks. Synthetic data and loopback providers only."""
import argparse
import concurrent.futures
import http.client
import json
import os
import shutil
import subprocess
import threading
from http.server import BaseHTTPRequestHandler
from uuid import uuid4
from phase6 import APP, fixture, sql, token
from test_phase1 import process, await_port, port

CASES = """metered_turn route_limits isolated_tools original_slice note_to_intent research_rights
brief_trace design_fit task_graph source_generation parallel_merge repair_bounds protected_verdict
visible_iteration portable_delivery evaluation_integrity""".split()


class Stream(BaseHTTPRequestHandler):
    calls = []
    mode = "ok"
    arrived = threading.Event()
    release = threading.Event()

    def log_message(self, *args):
        pass

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        mode = Stream.mode
        Stream.calls.append(body)
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        result = json.dumps(dict(summary="Proposed scope", next="Confirm limits"))

        def emit(kind, **data):
            self.wfile.write(
                ("data: " + json.dumps(dict(type=kind, **data)) + "\r\n\r\n").encode()
            )

        meta = dict(
            id="fixture-" + uuid4().hex,
            model=body["model"],
            usage=dict(input_tokens=25, output_tokens=5),
        )
        if mode == "bad":
            result = '{"summary":"truncated"'
        if self.path == "/v1/responses":
            emit("response.created", sequence_number=0, response=meta)
            for _ in range(2):
                emit("response.output_text.delta", sequence_number=1, delta=result)
            if mode == "wait":
                Stream.arrived.set()
                Stream.release.wait(8)
            if mode == "lost":
                return
            output = [
                dict(
                    type="message",
                    role="assistant",
                    content=[dict(type="output_text", text=result)],
                )
            ]
            if mode == "tool":
                output = [
                    dict(
                        type="function_call",
                        name="read",
                        call_id="id",
                        arguments='{"path":"README.md"}',
                    )
                ]
            emit(
                "response.completed",
                sequence_number=2,
                response=dict(meta, status="completed", output=output),
            )
        else:
            emit("message_start", message=meta)
            emit(
                "content_block_start", index=0, content_block=dict(type="text", text="")
            )
            emit(
                "content_block_delta",
                index=0,
                delta=dict(type="text_delta", text=result),
            )
            emit("content_block_stop", index=0)
            emit(
                "message_delta",
                delta=dict(stop_reason="end_turn"),
                usage=dict(output_tokens=5),
            )
            emit("message_stop")


def uid():
    return str(uuid4())


class Trial:
    def __init__(self, tmp, cfg, pg, policy):
        self.tmp, self.cfg, self.pg, self.policy = tmp, cfg, pg, policy
        self.port = int(cfg["PILOT_PORT"])
        self.server = None
        policy["discovery"] = dict(live=False, cap_micros=70000)
        policy["products"] = dict(workspace=True)
        Stream.calls.clear()
        Stream.mode = "ok"

    def restart(self):
        self.close()
        (self.tmp / "policy.json").write_text(json.dumps(self.policy))
        for _ in range(2):
            subprocess.run([APP, "migrate"], env=self.cfg, check=True)
        self.server = process([APP, "serve"], self.cfg, None)
        await_port(self.server.__enter__(), self.port)

    def close(self):
        if self.server:
            self.server.__exit__(None, None, None)
            self.server = None

    def api(self, path, body=None, role="operator", status=200):
        c = http.client.HTTPConnection("127.0.0.1", self.port, timeout=12)
        c.request(
            "GET" if body is None else "POST",
            path,
            None if body is None else json.dumps(body),
            {
                "Content-Type": "application/json",
                "X-Factorium": "pilot",
                "Authorization": "Bearer " + token(self.tmp, role),
            },
        )
        r = c.getresponse()
        data = r.read()
        c.close()
        assert r.status == status, (path, r.status, status)
        return json.loads(data) if data else None

    def prepare(self):
        self.restart()
        self.api("/v1/agent-prompts/intake", role="admin", status=404)
        self.policy["products"]["agents"] = dict(
            worker="turn-worker", live=False, day=70000, evaluation=70000, run=70000
        )
        self.restart()
        self.api("/v1/agent-prompts/intake", role="admin")
        self.root = (
            "/v1/products/"
            + self.api(
                "/v1/products",
                dict(
                    action="create",
                    note="Synthetic note sentinel",
                    goal="Sort books",
                    excluded="No sync",
                    command_id=uid(),
                    expected_revision=0,
                ),
            )["id"]
        )
        self.revision = self.api(self.root)["revision"]

    def propose(self, provider="openai", status=200, **extra):
        body = dict(
            command_id=uid(),
            expected_revision=self.revision,
            consent=True,
            agent="intake",
            provider=provider,
        )
        body.update(extra)
        path = self.root + "/agent-runs"
        r = self.api(path, body, status=status)
        if status == 200:
            assert self.api(path, body) == r
            assert self.api(path + "/" + r["run"])["subject"] == r["subject"]
        return r

    def path(self, r):
        return self.root + "/agent-runs/" + r["run"]

    def command(self, r, action, role="operator", status=200, **fields):
        body = dict(
            command_id=uid(),
            expected_revision=self.revision,
            sequence=r["sequence"],
            subject=r["subject"],
            action=action,
            **fields,
        )
        path = self.path(r) + "/commands"
        result = self.api(path, body, role, status)
        if status == 200:
            assert result == self.api(path, body, role)
        return result

    def worker(self, action="next", status=200, **kw):
        return self.api(
            "/v1/products/agent-worker",
            dict(action=action, **kw),
            "turn-worker",
            status,
        )

    def send(self):
        return self.worker("dispatch", run=self.worker()["run"])


def metered_turn(t):
    t.prepare()
    p = t.propose()
    t.command(p, "approve", status=403)
    t.command(p, "approve", "reviewer")
    t.restart()
    assert t.send()["state"] == "complete"
    assert t.api(t.path(p))["proposal"]["summary"] == "Proposed scope"
    assert len(Stream.calls) == 1
    assert Stream.calls[0]["stream"] and "Synthetic note sentinel" not in json.dumps(
        Stream.calls
    )
    info = t.api(t.path(p))
    assert info["held"] == 0 and info["spent"] == 150 and info["grant"]["tools"] == []
    events = t.api(t.path(p) + "/events?after=1")
    assert [e["sequence"] for e in events["events"]] == list(
        range(2, info["sequence"] + 1)
    )
    assert "Sort books" not in json.dumps(events)
    t.command(info, "accept")
    a = t.propose("anthropic", parent=p["run"])
    t.command(a, "approve", "reviewer")
    assert t.send()["state"] == "complete"
    assert "Proposed scope" in Stream.calls[-1]["messages"][0]["content"]
    assert t.worker()["run"] is None

    # Conflict, stale authority and review transitions.
    t.propose(command_id=p["run"], provider="anthropic", status=409)
    t.propose(consent=False, status=409)
    b = t.propose()
    t.api(t.path(b), role="turn-worker", status=403)
    paused = t.command(b, "pause")
    t.command(b, "approve", "reviewer", 409)
    reviewed = t.command(paused, "resume")
    t.command(reviewed, "decline", "reviewer")
    assert not t.worker()["run"]
    prompt = "/v1/agent-prompts/intake"
    active = t.api(prompt, role="admin")
    custom = "Test internal instructions. Identify the customer goal and clarify one missing requirement in plain English."

    def edit(action, role="admin", version=1, status=200, **extra):
        nonlocal active
        r = t.api(
            prompt,
            dict(action=action, revision=active["revision"], version=version, **extra),
            role,
            status,
        )
        if status == 200:
            active = r

    stale = t.propose()
    t.command(stale, "approve", "reviewer")
    edit("draft", version=0, text=custom)
    edit("activate", status=409)
    edit("approve", "reviewer", status=409)
    edit("test")
    edit("approve", status=403)
    edit("approve", "reviewer")
    edit("activate")
    assert t.send()["state"] == "blocked"
    assert len(Stream.calls) == 2
    new = t.propose()
    assert custom in t.api(t.path(new), role="reviewer")["request"]["instructions"]
    edit("rollback", version=0)
    t.command(new, "approve", "reviewer", 409)
    assert custom not in sql(t.pg, "SELECT sealed::text FROM agent_prompts")
    assert "Sort books" not in sql(t.pg, "SELECT row_to_json(r) FROM agent_runs r")
    assert "Proposed scope" not in sql(t.pg, "SELECT row_to_json(j) FROM pilot_jobs j")

    for mode, expected in [("tool", "tool_denied"), ("bad", "held"), ("lost", "held")]:
        Stream.mode = mode
        item = t.propose()
        t.command(item, "approve", "reviewer")
        dispatch = t.worker()["run"]
        assert t.worker("dispatch", run=dispatch)["state"] == expected
        t.worker("dispatch", run=dispatch, status=409)
        result = t.api(t.path(item))
        assert "proposal" not in result
        if expected == "held":
            assert result["held"] == result["grant"]["maximum"]
            t.propose(status=409)
            t.command(result, "reconcile", "admin", charged=150, proof="b" * 64)
            assert t.api(t.path(item))["held"] == 0

    # Two authorized requests race the last affordable reservation.
    Stream.mode = "wait"
    Stream.arrived.clear()
    Stream.release.clear()
    items = [t.propose(), t.propose()]
    for i in items:
        t.command(i, "approve", "reviewer")
    with concurrent.futures.ThreadPoolExecutor() as pool:
        first = pool.submit(t.send)
        try:
            assert Stream.arrived.wait(4)
            assert t.send()["state"] == "blocked"
            running = next(
                r for r in (t.api(t.path(i)) for i in items) if r["state"] == "running"
            )
            assert running["held"] == 60672
            cancel = t.command(running, "cancel")
            t.command(cancel, "reconcile", "admin", 409, charged=0, proof="a" * 64)
        finally:
            Stream.release.set()
        assert first.result()["state"] == "cancelled"
        stopped = t.api(t.path(running))
        assert stopped["spent"] == 150 and "proposal" not in stopped
    assert len(Stream.calls) == 6
    Stream.mode = "ok"
    if t.args.faults:
        interrupted(t)
    if t.args.browser:
        browser(t, "prompt")
    temporal_turn(t)
    item = t.propose()
    t.command(item, "approve", "reviewer")
    before = len(Stream.calls)
    sql(
        t.pg,
        "UPDATE agent_runs SET snapshot=jsonb_set(snapshot,'{approved_until}','0') WHERE snapshot->>'state'='ready'",
    )
    assert t.send()["state"] == "blocked" and len(Stream.calls) == before
    item = t.propose()
    t.command(item, "approve", "reviewer")
    t.api(
        t.root + "/commands",
        dict(
            action="edit",
            command_id=uid(),
            expected_revision=1,
            note="Changed",
            goal="Changed",
            excluded="",
            confirmed=False,
        ),
    )
    assert t.send()["state"] == "blocked" and len(Stream.calls) == before
    assert not t.api(t.path(item))["current"]
    assert not sql(t.pg, "SELECT run FROM agent_runs", "pilot_api")
    print(
        "PASS streaming vendors, consent, prompt approval, rollback, duplicate sends, held spend, concurrent budget and cancellation"
    )


def interrupted(t):
    # A lost dispatch acknowledgement must never be retried on restart.
    item = t.propose()
    t.command(item, "approve", "reviewer")
    Stream.mode = "wait"
    Stream.arrived.clear()
    Stream.release.clear()
    with concurrent.futures.ThreadPoolExecutor() as pool:
        attempt = pool.submit(t.send)
        try:
            assert Stream.arrived.wait(4)
            t.close()
        finally:
            Stream.release.set()
        try:
            attempt.result()
        except (OSError, http.client.HTTPException):
            pass
    sql(
        t.pg,
        "UPDATE agent_runs SET sent=now()-interval '120 seconds' WHERE snapshot->>'state'='running'",
    )
    t.restart()
    assert not t.worker()["run"]
    held = t.api(t.path(item))
    assert held["state"] == "held" and held["held"] > 0
    t.command(held, "reconcile", "admin", charged=150, proof="c" * 64)
    Stream.mode = "ok"
    print("PASS interrupted dispatch holds one charge across restart")


def browser(t, stage):
    subprocess.run(
        ["node", "apps/console/agent-test.mjs"],
        check=True,
        input=json.dumps(
            dict(
                stage=stage,
                origin=f"http://127.0.0.1:{t.port}",
                token=token(t.tmp, "admin"),
            )
        ).encode(),
    )


def temporal_turn(t):
    import product_runner

    p = port()
    item = t.propose()
    t.command(item, "approve", "reviewer")
    with process(
        [
            shutil.which("temporal") or ".factorium/bin/temporal",
            "server",
            "start-dev",
            "--headless",
            "--ip",
            "127.0.0.1",
            "--port",
            str(p),
        ],
        dict(os.environ),
        subprocess.DEVNULL,
    ) as temporal:
        await_port(temporal, p)
        assert (
            product_runner.once(
                t.worker, p, "target/debug/factorium-experiment", agent=True
            )
            == "complete"
        )
    assert t.api(t.path(item))["state"] == "complete"
    print("PASS Temporal advisory workflow")


def main():
    parser = argparse.ArgumentParser()
    g = parser.add_mutually_exclusive_group(required=True)
    g.add_argument("--case", choices=CASES)
    g.add_argument("--through", choices=["F68", "F72", "F76", "F79"])
    g.add_argument("--all", action="store_true")
    parser.add_argument("--browser", action="store_true")
    parser.add_argument("--faults", action="store_true")
    args = parser.parse_args()
    pending = False
    for case in (
        [args.case]
        if args.case
        else CASES[: int(args.through[1:]) - 64 if args.through else None]
    ):
        if case not in globals():
            print("PENDING", case)
            pending = True
            continue
        with fixture(remote=Stream) as f:
            trial = Trial(*f)
            trial.args = args
            try:
                globals()[case](trial)
            finally:
                trial.close()
    if pending:
        raise SystemExit(1)


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Enable assertions")
    main()
