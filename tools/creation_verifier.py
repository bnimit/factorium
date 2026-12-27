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


def trial_harness():
    files = [
        "tools/creation_verifier.py",
        "tools/author_worker.py",
        "tools/product_runner.py",
        "tools/product_checks.py",
        "apps/console/trial-observer.mjs",
        "apps/console/package-lock.json",
    ]
    return sha(canonical({name: sha(Path(name).read_bytes()) for name in files}))


def trial_observe(assets, suite, target):
    """Run protected actions in Chromium. Compare values only on this host."""
    import product_checks as qa

    cases = target["examples"]
    operations = {item["operation"] for item in cases}
    # Do not guess which form a check controls.
    require(len(operations) == 1)
    operation = next(iter(operations))
    entry = suite[operation]
    samples = entry["valid"].copy()
    if target["stage"] == "retest":
        change = target["change"]["request"]
        require(change in entry["changes"])
        samples.extend(entry["changes"][change])
    require(2 <= len(samples) <= 8 and len({a for a, b in samples}) == len(samples))
    require(len({b for a, b in samples}) >= 2)
    actions = (
        [entry["invalid"]] + [item["input"] for item in cases] + [a for a, b in samples]
    )
    require(all(isinstance(s, str) and len(s) <= 256 for s in actions))
    rows = qa.browser_script("trial-observer.mjs", dict(assets=assets, inputs=actions))
    require(len(rows) == 2)
    expected = [b for a, b in samples]

    def status(predicate):
        return "pass" if all(predicate(row) for row in rows) else "failed"

    checks = dict(
        behavior=status(
            lambda row: row["clean"] and row["values"][1 + len(cases) :] == expected
        ),
        negative=status(lambda row: row["values"][:1] == ["Invalid"]),
        accessibility=status(lambda row: row["accessible"]),
        responsive=status(lambda row: row["fits"]),
        storage=status(
            lambda row: row["restored"] == expected[-1]
            and row["reopened"]
            == (expected[-1] if target["storage"] == "local" else "")
        ),
        resources=status(lambda row: 0 < row["elapsed"] <= 8000),
        egress=status(lambda row: row["local"]),
    )
    for i, case in enumerate(cases, 1):
        checks[case["id"]] = status(
            lambda row: len(row["values"]) > i
            and sha(row["values"][i].encode()) == case["output"]
        )
    return checks


def migration_checks(assets, old, snapshot, change, entry):
    import product_checks as qa

    example = change["example"]
    require(
        snapshot["digest"] == change["base"] and snapshot["tree"] == change["parent"]
    )
    body = {k: v for k, v in snapshot.items() if k != "digest"}
    require(sha(canonical(body)) == snapshot["digest"])

    def observe(files, **options):
        rows = qa.browser_script(
            "trial-observer.mjs", dict(assets=files, inputs=[example], **options)
        )
        require(
            len(rows) == 2
            and all(
                row["clean"]
                and row["local"]
                and row["accessible"]
                and row["fits"]
                and len(row["values"]) == 1
                for row in rows
            )
        )
        return rows

    baseline = observe(old)
    rows = observe(assets, prior=old, prefix=snapshot["inputs"])

    def matches(v):
        return sha(v.encode()) == change["output"]

    def grade(predicate):
        return "pass" if all(predicate(row) for row in rows) else "failed"

    return dict(
        baseline="pass"
        if all(not matches(row["values"][0]) for row in baseline)
        else "failed",
        migration=grade(
            lambda r: r["before"] == r["migrated"] == snapshot["output"]
            and bool(r["original"])
        ),
        new_field=grade(
            lambda r: entry["field"] not in r["original"]
            and r["storage"].get(entry["field"]) == entry["stored"]
        ),
        change_example=grade(
            lambda r: matches(r["values"][0])
            and matches(r["restored"])
            and matches(r["reopened"])
        ),
    )


def trial_report(target, versions, suite, sign, snapshot=None):
    """Offline verifier. The signing capability and comparison data stay on the host."""
    import author_worker
    import product_checks as qa
    from time import time

    require(
        target["schema"] == "source.target.v2" and target["origin"] == "offline_control"
    )
    require(
        target["suite"] == sha(canonical(suite))
        and target["harness"] == trial_harness()
    )
    inv = versions[-1]["inventory"]
    require(
        target["until"] > time()
        and target["inventory"] == inv["digest"]
        and target["tree"] == inv["tree"]
    )
    require(target["plan"] == inv["plan"] and target["change"] == inv["change"])
    source = author_worker.trial_source(versions)
    # Two fresh locked builds. Do not use author tests, reported outcomes or bundles.
    dist, _, _ = qa.build(source)
    rebuilt, assets, _ = qa.build(source)
    require(dist == rebuilt)
    checks = trial_observe(assets, suite, target)
    if target["stage"] == "retest":
        require(snapshot is not None and len(versions) == 2)
        prior, old, _ = qa.build(author_worker.trial_source(versions[:1]))
        require(prior == snapshot["distribution"])
        checks.update(
            migration_checks(
                assets,
                old,
                snapshot,
                target["change"],
                suite[target["examples"][0]["operation"]],
            )
        )
    checks["rebuild"] = "pass"
    require(set(checks) == set(target["criteria"]) and time() < target["until"])
    report = dict(target=sha(canonical(target)), distribution=dist, checks=checks)
    digest = sha(canonical(report))
    signatures = {k: sign(["source.verdict.v2", digest, k]) for k in checks}
    return dict(report=report, signatures=signatures)


def preview_frame(target, versions, sign, snapshot=None):
    """Run a bounded fictional interaction in a fresh, offline browser."""
    from time import time
    import author_worker
    import product_checks as qa

    inv = versions[-1]["inventory"]
    require(
        target["schema"] == "trial.preview.v2"
        and target["harness"] == trial_harness()
        and target["pending"] is True
        and time() < target["until"] <= time() + 900
        and target["inventory"] == inv["digest"]
        and target["tree"] == inv["tree"]
    )
    inputs = target["inputs"]
    require(
        len(inputs) == target["revision"] + 1
        and 1 <= len(inputs) <= 8
        and all(isinstance(s, str) and len(s.encode()) <= 256 for s in inputs)
    )
    dist, assets, _ = qa.build(author_worker.trial_source(versions))
    require(dist == target["distribution"])
    options = {}
    if len(versions) == 2:
        require(
            snapshot is not None
            and target["base"] == snapshot["digest"] == inv["change"]["base"]
            and sha(canonical({k: v for k, v in snapshot.items() if k != "digest"}))
            == snapshot["digest"]
        )
        original, old, _ = qa.build(author_worker.trial_source(versions[:1]))
        require(original == snapshot["distribution"])
        options = dict(prior=old, prefix=snapshot["inputs"])
    rows = qa.browser_script(
        "trial-observer.mjs", dict(assets=assets, inputs=inputs, **options)
    )
    if options:
        require(
            all(
                r.get("before") == r.get("migrated") == snapshot["output"] for r in rows
            )
        )
    require(
        len(rows) == 2
        and all(
            row["local"]
            and row["clean"]
            and row["accessible"]
            and row["fits"]
            and len(row["values"]) == len(inputs)
            and row["values"] == rows[0]["values"]
            for row in rows
        )
    )
    require(time() < target["until"])
    report = dict(
        target=target, checks=dict(frame="pass"), output=rows[0]["values"][-1]
    )
    return dict(
        report=report,
        signatures=dict(
            frame=sign(["source.verdict.v2", sha(canonical(report)), "frame"])
        ),
    )
