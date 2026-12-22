"""Run the F02 black-box drill against an isolated Temporal development server."""
import argparse
import json
import os
from pathlib import Path
import socket
import sqlite3
import subprocess
import tempfile
import time
import urllib.request
from contextlib import contextmanager


def port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


@contextmanager
def process(command, env, log):
    child = subprocess.Popen(command, env=env, stdout=log, stderr=log)
    try:
        yield child
    finally:
        if child.poll() is None:
            child.terminate()
            try:
                child.wait(timeout=5)
            except subprocess.TimeoutExpired:
                child.kill()
                child.wait()


def await_port(child, number):
    deadline = time.monotonic() + 20
    while time.monotonic() < deadline and child.poll() is None:
        try:
            with socket.create_connection(("127.0.0.1", number), timeout=1):
                return
        except OSError:
            time.sleep(0.1)
    raise RuntimeError(f"process failed to listen on port {number}")


def exercise(binary, cli, folder, log):
    db = folder / "effects.db"
    grpc = port()
    env = dict(os.environ, FACTORIUM_TEMPORAL_PORT=str(grpc))
    server = [cli, "server", "start-dev", "--headless", "--ip", "127.0.0.1",
              "--port", str(grpc), "--db-filename", folder / "history.db"]
    worker = [binary, "worker", db]

    def call(*args):
        return subprocess.check_output([binary, *args], env=env, text=True, timeout=45).strip()

    def snapshot(run):
        state = json.loads(call("status", run))
        assert state["id"] == run and state["simulation"] is True
        return state

    def wait_review(run):
        deadline = time.monotonic() + 35
        while time.monotonic() < deadline:
            state = snapshot(run)
            if state["phase"] == "waiting":
                assert state["receipt"] is None
                assert state.get("criterion") == "AC3" and state.get("documentation_impact")
                assert state.get("rules") == ["C1", "C2", "C3", "C4", "C5", "C6"]
                assert state.get("budget_usd_micros") == 15_000_000
                assert [x["role"] for x in state["patches"]] == ["backend", "frontend"]
                return state
            time.sleep(0.15)
        raise RuntimeError(f"missing decision for {run}")

    def finish(run, before):
        digest = before["subject"]
        assert call("decide", run, "approve", "stale") == "denied"
        assert call("decide", run, "approve", digest) == "accepted"
        result = json.loads(call("result", run))
        assert result["phase"] == "completed"
        assert result["receipt"]["subject"] == digest
        assert [e["kind"] for e in result["events"]] == [
            "admitted", "building", "checked", "checked", "waiting", "denied", "recording", "completed"
        ]
        assert result["patches"] == before["patches"]
        restored = snapshot(run)
        assert restored == result, (run, {k: (restored.get(k), v) for k, v in result.items()
                                          if restored.get(k) != v})
        assert call("replay", run) == "compatible"
        with sqlite3.connect(db) as sql:
            rows = sql.execute("SELECT operation FROM effects WHERE run=? ORDER BY operation", (run,))
            assert rows.fetchall() == [("backend",), ("frontend",), ("receipt",)]
        return result

    with process(server, env, log) as temporal:
        await_port(temporal, grpc)
        run = "restart"
        with process(worker, env, log) as child:
            assert call("start", run) == run, "start must return the durable run ID"
            before = wait_review(run)
            if os.name == "posix":
                rss = subprocess.check_output(["ps", "-o", "rss=", "-p", str(child.pid)], text=True)
                print("Worker resident KiB at review", rss.strip(), flush=True)
            child.kill()
        with process(worker, env, log):
            assert snapshot(run) == before
            web = port()
            with process([binary, "serve", run, str(web)], env, log) as stream:
                await_port(stream, web)
                url = f"http://127.0.0.1:{web}/events"
                with urllib.request.urlopen(url, timeout=15) as response:
                    assert response.headers.get_content_type() == "text/event-stream"
                    assert response.readline().strip() == b"id: 1"
                result = finish(run, before)
                request = urllib.request.Request(url, headers={"Last-Event-ID": "1"})
                with urllib.request.urlopen(request, timeout=15) as response:
                    received = [json.loads(line[5:]) for line in response if line.startswith(b"data:")]
                assert received == result["events"][1:] and received[-1]["kind"] == "completed"
            print("PASS restart during review, stale decision, SSE resume and history replay", flush=True)
            for scenario, final in [("missing", "blocked"), ("budget", "blocked"),
                                    ("timeout", "blocked"), ("cancel", "cancelled")]:
                call("start", scenario, scenario if scenario != "cancel" else "ok")
                if scenario == "cancel":
                    choice = wait_review(scenario)
                    assert call("decide", scenario, "cancel", choice["subject"]) == "accepted"
                outcome = json.loads(call("result", scenario))
                assert outcome["phase"] == final and outcome["receipt"] is None
                if scenario == "budget":
                    assert outcome["budget_usd_micros"] == 500_000
                    assert not outcome["patches"]
                    with sqlite3.connect(db) as sql:
                        assert not sql.execute("SELECT 1 FROM effects WHERE run='budget'").fetchone()
                assert call("replay", scenario) == "compatible"
                with sqlite3.connect(db) as sql:
                    assert not sql.execute("SELECT 1 FROM effects WHERE run=? AND operation='receipt'",
                                           (scenario,)).fetchone()
                print("PASS", scenario, final, flush=True)

        for operation in ("backend", "frontend", "receipt"):
            for where in ("before", "after"):
                run = f"{where}-{operation}"
                started = time.monotonic()
                with process([*worker, run], env, log) as child:
                    call("start", run)
                    if operation == "receipt":
                        before = wait_review(run)
                        assert call("decide", run, "approve", before["subject"]) == "accepted"
                    assert child.wait(timeout=25) == 70, "expected injected worker exit"
                with sqlite3.connect(db) as sql:
                    row = sql.execute("SELECT 1 FROM effects WHERE run=? AND operation=?", (run, operation))
                    assert bool(row.fetchone()) == (where == "after")
                with process(worker, env, log):
                    if operation == "receipt":
                        completed = json.loads(call("result", run))
                        assert completed["phase"] == "completed"
                        assert snapshot(run) == completed
                        assert completed["receipt"]["subject"] == before["subject"]
                        assert call("replay", run) == "compatible"
                    else:
                        finish(run, wait_review(run))
                with sqlite3.connect(db) as sql:
                    assert sql.execute("SELECT COUNT(*) FROM effects WHERE run=?", (run,)).fetchone() == (3,)
                print(f"PASS {run} recovered in {time.monotonic()-started:.2f}s including startup", flush=True)


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Run the drill with Python assertions enabled")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--temporal", default="temporal")
    parser.add_argument("--binary", default="target/debug/factorium-experiment")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as directory, tempfile.TemporaryFile() as output:
        try:
            exercise(args.binary, args.temporal, Path(directory), output)
        except BaseException:
            output.seek(0)
            print(output.read().decode(errors="replace")[-1800:])
            raise
