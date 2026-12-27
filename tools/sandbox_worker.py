"""Send a module and button indices to a disposable Node container."""
import json
import os
from pathlib import Path
import re
import signal
import selectors
import time
import subprocess
import sys
import tempfile
import uuid

if __name__ == "__main__":
    sys.path.insert(0, str(Path(__file__).resolve().parent))
from product_runner import archive, require

LOCAL = "unix:///var/run/docker.sock"
IMAGE = "node@sha256:83d923b3c7447fd998cbada9d918d67f64efc7375a104f4ce681f0e8cd496400"
RUNNER = b"""
import { view, update } from './app.mjs'
import { readFileSync } from 'node:fs'
const steps = JSON.parse(readFileSync('steps.json','utf8'))
let state = {}
for(const i of steps){
  const action = view(structuredClone(state)).actions[i]
  if(typeof action !== 'string') throw Error()
  state = JSON.parse(JSON.stringify(update(state,action)))
  if(!state || typeof state !== 'object' || Array.isArray(state) || JSON.stringify(state).length>4096) throw Error()
}
process.stdout.write(JSON.stringify(view(structuredClone(state))))
"""
SCRIPT = """cd /tmp
tar -xf -
node --max-old-space-size=64 run.mjs > /tmp/frame
test "$(wc -c </tmp/frame)" -le 8192
cat /tmp/frame
"""


def execute(command, payload, env, cancel=None):
    # Bound both directions even if the worker produces arbitrary output.
    with subprocess.Popen(
        command,
        env=env,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        start_new_session=True,
        bufsize=0,
    ) as proc, selectors.DefaultSelector() as poll:
        deadline = time.monotonic() + 20
        poll.register(proc.stdout, selectors.EVENT_READ)
        poll.register(proc.stdin, selectors.EVENT_WRITE)
        if cancel is not None:
            poll.register(cancel, selectors.EVENT_READ)
        data = bytearray()
        try:
            while len(poll.get_map()) > int(cancel is not None):
                events = poll.select(max(0, deadline - time.monotonic()))
                if not events or time.monotonic() >= deadline:
                    raise subprocess.TimeoutExpired(command, 20)
                for key, kind in events:
                    if key.fileobj is cancel:
                        raise InterruptedError("worker owner stopped")
                    if kind == selectors.EVENT_WRITE:
                        payload = payload[os.write(key.fd, payload[:512]) :]
                        if not payload:
                            poll.unregister(proc.stdin)
                            proc.stdin.close()
                    else:
                        chunk = os.read(key.fd, 8192)
                        if not chunk:
                            poll.unregister(proc.stdout)
                        data.extend(chunk)
                        if len(data) > 8192:
                            raise subprocess.TimeoutExpired(command, 20)
            proc.wait(timeout=max(0, deadline - time.monotonic()))
        except (subprocess.TimeoutExpired, OSError):
            if proc.poll() is None:
                os.killpg(proc.pid, signal.SIGKILL)
            proc.wait()
            raise
        require(proc.returncode == 0 and data)
        return json.loads(data)


def run(host, source, steps, cancel=None):
    require(cancel is None or host == LOCAL)
    require(
        host == LOCAL
        or re.fullmatch(
            r"ssh://[a-zA-Z0-9_][a-zA-Z0-9_-]{0,63}@[a-zA-Z0-9][a-zA-Z0-9.-]{0,190}",
            host,
        )
    )
    require(isinstance(source, str) and 0 < len(source.encode()) <= 1024)
    require(
        isinstance(steps, list)
        and len(steps) <= 32
        and all(
            isinstance(i, int) and not isinstance(i, bool) and 0 <= i < 8 for i in steps
        )
    )
    payload = archive(
        {
            "app.mjs": source.encode(),
            "steps.json": json.dumps(steps).encode(),
            "run.mjs": RUNNER,
        }
    )
    # Ignore ambient Docker contexts, client proxy settings and registry credentials.
    with tempfile.TemporaryDirectory() as config:
        env = {
            k: os.environ[k]
            for k in ("HOME", "PATH", "SSH_AUTH_SOCK")
            if k in os.environ
        }
        env["DOCKER_CONFIG"] = config
        docker = ["docker", "--host", host]
        name = "factorium-sandbox-" + uuid.uuid4().hex
        command = docker + [
            "run",
            "--rm",
            "--init",
            "-i",
            "--name",
            name,
            "--pull=never",
            "--network=none",
            "--read-only",
            "--user=65534:65534",
            "--cap-drop=ALL",
            "--security-opt=no-new-privileges",
            "--pids-limit=32",
            "--cpus=1",
            "--memory=192m",
            "--memory-swap=192m",
            "--log-driver=none",
            "--tmpfs=/tmp:rw,nosuid,nodev,noexec,size=4m",
            "--entrypoint=/usr/bin/timeout",
            IMAGE,
            "-k",
            "1",
            "4",
            "sh",
            "-ec",
            SCRIPT,
        ]
        try:
            result = execute(command, payload, env, cancel=cancel)
        except (subprocess.TimeoutExpired, OSError):
            subprocess.run(
                docker + ["rm", "-f", name],
                env=env,
                timeout=8,
                stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
            raise
    require(isinstance(result, dict) and set(result) == {"title", "body", "actions"})

    def valid(s, limit):
        return isinstance(s, str) and s.strip() and len(s.encode()) <= limit

    require(valid(result["title"], 96) and valid(result["body"], 512))
    actions = result["actions"]
    require(
        isinstance(actions, list)
        and 1 <= len(actions) <= 8
        and all(valid(a, 64) for a in actions)
        and len(set(actions)) == len(actions)
    )
    return result


if __name__ == "__main__":
    try:
        managed = sys.argv[2:] == ["--managed"]
        stream = sys.stdin.buffer
        request = json.loads(stream.readline(8192) if managed else stream.read(8192))
        frame = run(sys.argv[1], request["source"], request["steps"], stream if managed else None)
        print(json.dumps(frame))
    except Exception:
        sys.exit(1)
