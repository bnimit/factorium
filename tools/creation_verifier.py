"""Check a sealed offline module in a separate host process. No expected answers enter Chromium."""
import base64
import hashlib
import hmac
import json
import os
import secrets
from pathlib import Path
import sys

if __name__ == "__main__":
    sys.path.insert(0, str(Path(__file__).resolve().parent))

import creation_worker as worker
from product_runner import require, canonical, sha
import product_checks as qa


def read(data):
    require(isinstance(data, bytes) and 0 < len(data) <= 65536)
    value = json.loads(data.decode("utf-8"))
    require(isinstance(value, dict) and canonical(value) == data)
    return value


def unpack(grant, trust, sealed):
    pkg = read(sealed)
    require(set(pkg) == {"files", "build"})
    files = pkg["files"]
    require(isinstance(files, dict) and set(files) == {"app.mjs", *worker.agent.FILES})
    item = worker.authorized(grant, trust, files["app.mjs"])
    require(sha(canonical(files)) == item["source"])
    worker.validate(pkg["build"], "builder", item, trust, item["source"])
    return item, files


def actions(steps):
    require(
        isinstance(steps, list)
        and len(steps) <= 8
        and all(
            x == "reload"
            or (isinstance(x, int) and not isinstance(x, bool))
            and 0 <= x < 8
            for x in steps
        )
    )


def frames_valid(frames, steps):
    require(isinstance(frames, list) and len(frames) == len(steps) + 1)
    for frame in frames:
        require(isinstance(frame, dict) and set(frame) == {"title", "body", "actions"})
        actions = frame["actions"]
        require(isinstance(actions, list) and 1 <= len(actions) <= 8)
        require(
            all(
                isinstance(x, str) and 0 < len(x.encode()) <= 512
                for x in [frame["title"], frame["body"], *actions]
            )
        )


def observe(host, grant, sealed, steps):
    require(host.role == "verifier")
    actions(steps)
    item, files = unpack(grant, host.trust, sealed)
    entries = qa.browser_entries(
        "module-check.mjs", dict(assets=files, steps=steps, state=None)
    )
    raw, cleanup = host._run(item, entries)
    frames = json.loads(raw)["frames"]
    frames_valid(frames, steps)
    receipt = worker.receipt(
        host,
        item,
        cleanup,
        item["source"],
        package=sha(sealed),
        actions=sha(canonical(steps)),
        observed=sha(canonical(frames)),
    )
    return dict(frames=frames, receipt=receipt)


def accept(grant, trust, sealed, result, steps):
    actions(steps)
    item, _ = unpack(grant, trust, sealed)
    require(isinstance(result, dict) and set(result) == {"frames", "receipt"})
    frames = result["frames"]
    frames_valid(frames, steps)
    worker.validate(
        result["receipt"],
        "verifier",
        item,
        trust,
        item["source"],
        package=sha(sealed),
        actions=sha(canonical(steps)),
        observed=sha(canonical(frames)),
    )
    return frames


def claim_source(call, item):
    key = secrets.token_bytes(32)
    job = call("claim", commitment=sha(key), **item)
    require(
        job["target"]["candidate"] == item["candidate"]
        and job["target"]["id"] == item["id"]
        and job["revision"] == item["revision"] + 1
    )
    return job, key


def submission(job, key, report):
    signed = canonical(report)
    return dict(
        action="finish",
        id=job["target"]["id"],
        revision=job["revision"],
        candidate=job["target"]["candidate"],
        key=base64.b64encode(key).decode(),
        tag=base64.b64encode(hmac.digest(key, signed, hashlib.sha256)).decode(),
        report=json.loads(signed),
    )


def verify_sources(call, private):
    from protected_checks import source_report

    for item in call("next")["items"]:
        job, key = claim_source(call, item)
        call(**submission(job, key, source_report(job, private)))


def main():
    if sys.argv[1:] == ["source-once"]:
        from product_runner import connect
        from design_evaluator import case_directory

        path = Path(os.environ["EVALUATOR_ASSERTION_FILE"])
        call = connect(
            int(os.environ["PILOT_PORT"]),
            lambda: path.read_text().strip(),
            "/v1/products/source-evaluation",
        )
        verify_sources(call, case_directory())
        return
    root, key, *public = sys.argv[1:]
    host = worker.Host(
        root, "verifier", key, dict(zip(worker.ROLES, public, strict=True))
    )
    request = read(sys.stdin.buffer.read(65537))
    require(set(request) == {"grant", "package", "steps"})
    result = observe(
        host, request["grant"], canonical(request["package"]), request["steps"]
    )
    sys.stdout.buffer.write(canonical(result))


if __name__ == "__main__":
    try:
        main()
    except Exception:
        raise SystemExit("Verification unavailable") from None
