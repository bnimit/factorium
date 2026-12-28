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

MAX_SOURCE = 8192
MAX_REQUEST = 32768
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
    require(isinstance(source, str) and 0 < len(source.encode()) <= MAX_SOURCE)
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
    result = container(host, payload, SCRIPT, cancel)
    validate_frame(result)
    return result


class CodeRejected(ValueError):
    """Only the local parser can produce a candidate diagnostic."""


def trace(source, labels, clock, cancel=None):
    require(isinstance(source, str) and 0 < len(source.encode()) <= MAX_SOURCE)
    require(isinstance(labels, list) and len(labels) <= 32)
    require(
        all(isinstance(a, str) and a.strip() and len(a.encode()) <= 64 for a in labels)
    )
    require(isinstance(clock, int) and not isinstance(clock, bool) and clock in (0, 1))
    profile = Path(__file__).with_name("sandbox_profile.mjs")
    admitted = subprocess.run(
        ["node", "--max-old-space-size=128", str(profile)],
        input=source.encode(),
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        env={"PATH": os.environ["PATH"]},
        timeout=3,
    )
    if admitted.returncode == 2 and 0 < len(admitted.stdout) <= 128:
        raise CodeRejected(admitted.stdout)
    require(admitted.returncode == 0 and not admitted.stdout)
    payload = archive(
        {
            "app.mjs": source.encode(),
            "steps.json": json.dumps({"labels": labels, "clock": clock}).encode(),
            "run.mjs": Path(__file__).with_name("sandbox_trace.mjs").read_bytes(),
        }
    )
    script = SCRIPT.replace("node --max", "node --experimental-vm-modules --max")
    result = container(LOCAL, payload, script, cancel)
    require(isinstance(result, dict) and set(result) == {"steps", "frame", "error"})
    steps = result["steps"]
    require(isinstance(steps, list) and len(steps) <= len(labels) + 1)
    require(all(isinstance(x, str) and re.fullmatch("[a-f0-9]{64}", x) for x in steps))
    if result["error"] is None:
        require(len(steps) == len(labels) + 1)
        validate_frame(result["frame"])
    else:
        require(
            result["error"] in ("state", "view", "action") and result["frame"] is None
        )
        require(len(steps) <= len(labels) and (steps or result["error"] == "view"))
    return result


def container(host, payload, script, cancel):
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
            script,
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
    return result


def validate_frame(result):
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


if __name__ == "__main__":
    try:
        stream = sys.stdin.buffer
        mode = sys.argv[2:]
        if mode == ["--trace"]:
            require(sys.argv[1] == LOCAL)
            req = json.loads(stream.readline(MAX_REQUEST))
            require(set(req) == {"source", "labels", "clock"})
            frame = trace(req["source"], req["labels"], req["clock"], stream)
        else:
            require(mode in ([], ["--managed"]))
            request = json.loads(
                stream.readline(MAX_REQUEST) if mode else stream.read(MAX_REQUEST)
            )
            frame = run(
                sys.argv[1],
                request["source"],
                request["steps"],
                stream if mode else None,
            )
        print(json.dumps(frame, ensure_ascii=False, separators=(",", ":")))
    except CodeRejected as rejection:
        sys.stdout.buffer.write(rejection.args[0])
        sys.exit(2)
    except Exception:
        sys.exit(1)
