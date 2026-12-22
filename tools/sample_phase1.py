"""Measure 100 waiting fixture runs on one local worker, including client startup."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import tempfile
import time

from test_phase1 import await_port, port, process


def sample(binary, cli, folder, log):
    grpc = port()
    env = dict(os.environ, FACTORIUM_TEMPORAL_PORT=str(grpc))
    server = [cli, "server", "start-dev", "--headless", "--ip", "127.0.0.1",
              "--port", str(grpc), "--db-filename", folder / "history.db"]
    db = folder / "effects.db"

    def call(*args):
        return subprocess.check_output([binary, *args], text=True, env=env, timeout=60).strip()

    def query(run):
        start = time.monotonic()
        state = json.loads(call("status", run))
        elapsed = time.monotonic() - start
        assert state["id"] == run and state["phase"] == "waiting"
        return run, state["subject"], elapsed

    def complete(item):
        run, subject, _ = item
        assert call("decide", run, "approve", subject) == "accepted"
        result = json.loads(call("result", run))
        assert result["phase"] == "completed" and result["receipt"]["subject"] == subject

    with process(server, env, log) as temporal:
        await_port(temporal, grpc)
        with process([binary, "worker", db], env, log) as worker, ThreadPoolExecutor(4) as pool:
            runs = [f"sample-{i}" for i in range(100)]
            started = time.monotonic()
            assert list(pool.map(lambda r: call("start", r), runs)) == runs
            deadline = time.monotonic() + 60
            for run in runs:
                while json.loads(call("status", run))["phase"] != "waiting":
                    if time.monotonic() > deadline:
                        raise RuntimeError(f"waiting too long for {run}")
                    time.sleep(0.1)
            pending = list(pool.map(query, runs))
            assert len({subject for _, subject, _ in pending}) == 100
            p95 = sorted(item[2] for item in pending)[94]
            print(f"100 pending runs, 4 CLI clients, status p95 {p95 * 1000:.1f} ms")
            if os.name == "posix":
                subprocess.run(["ps", "-o", "rss,time", "-p", str(worker.pid)], check=True)
            list(pool.map(complete, pending))
            with sqlite3.connect(db) as sql:
                counts = dict(sql.execute("SELECT operation, COUNT(*) FROM effects GROUP BY operation"))
            assert counts == {"backend": 100, "frontend": 100, "receipt": 100}
            print(f"100 runs completed in {time.monotonic() - started:.2f} s including queries")


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Run with Python assertions enabled")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--temporal", default="temporal")
    parser.add_argument("--binary", default="target/debug/factorium-experiment")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as directory, tempfile.TemporaryFile() as output:
        sample(args.binary, args.temporal, Path(directory), output)
