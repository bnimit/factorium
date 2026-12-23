"""Dedicated one-shot verifier. Run as the restricted pilot_runner DB role."""
import hashlib
import json
import os
import selectors
import subprocess
import time
import uuid

IMAGE = "node@sha256:83d923b3c7447fd998cbada9d918d67f64efc7375a104f4ce681f0e8cd496400"
NODE = """
const {source,input}=JSON.parse(require("node:fs").readFileSync(0,"utf8"));
const mod={exports:{}};
new Function("module", '"use strict";\\n'+source)(mod);
const result=mod.exports(input);
if (result && typeof result.then==="function") throw Error();
process.stdout.write(JSON.stringify(result));
"""


def sha(text):
    return hashlib.sha256(text.encode()).hexdigest()


def run_case(source, value):
    name = "factorium-check-" + uuid.uuid4().hex
    docker = ["docker", "--host", "unix:///var/run/docker.sock"]
    env = {"PATH": "/usr/local/bin:/opt/homebrew/bin:/usr/bin:/bin"}
    # Only a single argument is supplied to the module. Compare outside Docker.
    job = subprocess.Popen(
        docker
        + [
            "run",
            "--rm",
            "--pull=never",
            "-i",
            "--name",
            name,
            "--network=none",
            "--cap-drop=ALL",
            "--security-opt=no-new-privileges",
            "--read-only",
            "--user=65534:65534",
            "--pids-limit=32",
            "--memory=256m",
            "--memory-swap=256m",
            "--cpus=1",
            "--log-driver=none",
            "--entrypoint=/usr/bin/timeout",
            IMAGE,
            "-k",
            "1",
            "5",
            "node",
            "-e",
            NODE,
        ],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        env=env,
    )
    try:
        end = time.monotonic() + 12
        job.stdin.write(
            json.dumps(dict(source=source, input=value), ensure_ascii=False).encode()
        )
        job.stdin.close()
        output = bytearray()
        with selectors.DefaultSelector() as sel:
            sel.register(job.stdout, selectors.EVENT_READ)
            while True:
                if time.monotonic() >= end or not sel.select(end - time.monotonic()):
                    raise TimeoutError()
                chunk = os.read(job.stdout.fileno(), 4096)
                if not chunk:
                    break
                output.extend(chunk)
                if len(output) > 4096:
                    raise ValueError("output exceeded")
        if job.wait(timeout=2) != 0:
            raise ValueError("module failed")
        return json.loads(output)
    finally:
        job.stdout.close()
        if not job.stdin.closed:
            job.stdin.close()
        if job.poll() is None:
            job.kill()
            job.wait()
            subprocess.run(
                docker + ["rm", "-f", name], env=env, capture_output=True, timeout=5
            )


def check(item):
    snapshot = item["inspection"]
    code = item["replacement"]
    inputs = snapshot["vectors"]
    proof = dict(
        image=IMAGE,
        runner=sha(NODE),
        source=snapshot["sha256"],
        tests=snapshot["tests_sha256"],
        candidate=sha(code),
    )
    if code == snapshot["content"] or not 1 <= len(inputs) <= 16:
        return dict(proof, status="blocked")

    def evaluate(module):
        verdicts = []
        for case in inputs:
            value = run_case(module, case["input"])
            verdicts.append(
                json.dumps(value, sort_keys=True, allow_nan=False)
                == json.dumps(case["expected"], sort_keys=True, allow_nan=False)
            )
        return verdicts

    try:
        baseline = evaluate(snapshot["content"])
        candidate = evaluate(code)
    except (
        ValueError,
        RecursionError,
        TimeoutError,
        subprocess.TimeoutExpired,
        BrokenPipeError,
    ):
        return dict(proof, status="blocked")
    passed = all(candidate) and not all(baseline)
    return dict(
        proof,
        baseline=baseline,
        results=candidate,
        status="passed" if passed else "failed",
    )


def sql(statement):
    return subprocess.run(
        ["psql", "-X", "-qAt", "-v", "ON_ERROR_STOP=1", "-w"],
        input=statement,
        text=True,
        capture_output=True,
        check=True,
        timeout=15,
    ).stdout.strip()


def main():
    if sql("SELECT current_user;") != "pilot_runner":
        raise RuntimeError("Use the isolated verifier identity")
    row = sql("SELECT row_to_json(p) FROM pilot_pending p ORDER BY digest LIMIT 1;")
    if not row:
        print("No eligible job")
        return
    job = json.loads(row)
    proof = check(job)
    # Pass only hex strings into SQL, never a candidate or test expression.
    key = job["digest"].encode().hex()
    evidence = json.dumps(proof).encode().hex()
    stored = sql(
        f"SELECT pilot_record_check(convert_from(decode('{key}','hex'),'UTF8'),convert_from(decode('{evidence}','hex'),'UTF8')::jsonb);"
    )
    print(job["digest"], proof["status"] if stored == "t" else "discarded")


if __name__ == "__main__":
    main()
