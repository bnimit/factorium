"""Accepted source, offline handoff and read-only recovery after lost writes."""
import base64
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
from uuid import uuid4

import verify_product as v
import product_runner as runner


def fresh(raw, digest, pin):
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        shutil.copyfile(v.__file__, root / "verify.py")
        (root / "product.tar").write_bytes(raw)
        cmd = [
            sys.executable,
            "-I",
            "-B",
            "verify.py",
            "product.tar",
            "--sha256",
            digest,
            "--extract",
            "app",
            "--acceptance",
        ]
        assert (
            subprocess.run(
                cmd + ["0" * 64 + "." + pin.split(".", 1)[1]],
                cwd=root,
                env={},
                capture_output=True,
            ).returncode
            != 0
        )
        assert not (root / "app").exists()
        subprocess.run(cmd + [pin], cwd=root, env={}, check=True)
        files = {
            p.relative_to(root / "app").as_posix(): p.read_bytes()
            for p in (root / "app").rglob("*")
            if p.is_file()
        }
    assert files == v.verify(raw, digest, pin)
    assert all(
        s not in raw
        for s in (
            b"Synthetic note sentinel",
            b"sealed_cases",
            b'"prompt"',
            b'"attempt"',
            b'"tokens":',
        )
    )

    def denied(packet, acceptance=pin):
        try:
            v.verify(packet, v.sha(packet), acceptance)
        except ValueError:
            return
        raise AssertionError("accepted invalid download")

    denied(raw, None)
    denied(raw + b"\0" * 512)
    first = 512 + ((int(raw[124:135], 8) + 511) // 512) * 512
    denied(raw[:first] + raw)
    for pos, data in [(0, b"../"), (100, b"0004755"), (156, b"2")]:
        denied(raw[:pos] + data + raw[pos + len(data) :])
    for name, body in [
        ("LICENSE", None),
        ("DEPENDENCIES.json", b"[]"),
        ("app/extra", b"extra"),
        ("app/src/main.tsx", b"changed"),
        ("app/src/project.json", b'{"owner":"person@example.test"}'),
    ]:
        bad = dict(files)
        if body is None:
            del bad[name]
        else:
            bad[name] = body
        m = json.loads(bad.pop("manifest.json"))
        m["files"] = {k: v.sha(val) for k, val in bad.items()}
        bad["manifest.json"] = runner.canonical(m)
        denied(v.pack(bad))
    if set(files) == v.NUMERIC:
        # Exercise screening even when an altered project has matching tree hashes.
        for path, value in [
            ("app/src/main.tsx", b"// github_pat_fictional"),
            (
                "app/src/project.json",
                runner.canonical(
                    dict(
                        json.loads(files["app/src/project.json"]),
                        title="person@example.test",
                    )
                ),
            ),
        ]:
            bad = files | {path: value}
            m = json.loads(bad.pop("manifest.json"))
            m["tree"] = v.tree_hash(v.sources_of(bad))
            m["files"][path] = v.sha(value)
            bad["manifest.json"] = runner.canonical(m)
            denied(
                v.pack(bad), ".".join(m[k] for k in ("receipt", "tree", "distribution"))
            )
    return v.clean_build(files, pin)


def accepted(t, b, action):
    import product_preview
    from guided_flow import browser

    path = b.path + "/export"

    def read():
        return t.api(b.path + "/iteration?after=0")

    result = read()["batch"]["result"]
    t.api(path, status=409)
    op = dict(receipt=result["receipt"])
    b.submit("trial_open", op)

    def worker(action, status=200, **kw):
        return t.api(
            b.path + "/source-render", dict(action=action, **kw), "evaluator", status
        )

    assert product_preview.source_once(worker, read()["preview"]["job"]) == "ready"
    assert read()["preview"]["screen"]["label"] == action
    b.submit("trial_accept", op)
    info = t.api(path)
    assert info["acceptance"] == ".".join(
        [op["receipt"], result["tree"], info["distribution"]]
    )
    assert not info["exported"]
    t.api(path, role="courier", status=403)
    cmd = dict(
        command_id=str(uuid4()),
        action="download",
        expected_revision=b.d["revision"],
        consent=True,
        digest=info["digest"],
    )
    t.api(path, dict(cmd, digest="stale"), status=409)
    browser(t, "portable", b.d)
    packet = t.api(path, cmd)
    assert t.api(path, cmd) == packet
    t.restart()
    raw = base64.b64decode(packet["archive"], validate=True)
    return info, raw


def browser_product(t):
    from engineering_flow import verified_source
    from product_flow import forge_handoff

    t.policy["products"].update(
        preview=True,
        evaluator="evaluator",
        generation=True,
        engineering_lead="engineer",
        trial_build_cap_micros=0,
        build_broker="builder",
    )
    t.policy["products"]["delivery"] = dict(
        account="example",
        owner_id=81,
        app_id=82,
        installation=83,
        maintainer="maintainer",
        broker="courier",
        live=False,
    )

    b, _ = verified_source(t)
    info, raw = accepted(t, b, "Advance the kiln")
    original = v.verify(raw, info["digest"], info["acceptance"])
    if t.args.faults:
        # Retain the accepted package and take a reviewed change into a new project.
        task = next(n for n in b.nodes if n["role"] == "frontend")
        receipt = info["acceptance"].split(".")[0]
        b.submit(
            "trial_plan",
            dict(
                receipt=receipt,
                note="Advance the kiln with a Rotation label",
                task=task["id"],
                data="preserve",
            ),
        )
        delta = t.api(b.path + "/iteration?after=0")["preview"]["delta"]
        assert delta["parent"] == info["tree"]
        b.submit("trial_stop", dict(receipt=receipt))
        t.source_models[0].coding = False
        child, _ = verified_source(t, requested_action=delta["scope"])
        new, packet = accepted(t, child, delta["scope"])
        assert child.path != b.path and new["tree"] != delta["parent"]
        revised = v.verify(packet, new["digest"], new["acceptance"])
        changes = {
            k for k, val in v.sources_of(revised).items() if val != original["app/" + k]
        }
        assert changes == set(delta["files"]) | {"src/project.json"}
        assert delta["scope"].encode() in revised["GUIDE.md"]
        view = "app/src/features/0/View.tsx"
        assert b"Position {v}" in original[view]
        assert revised[view] == original[view].replace(b"Position {v}", b"Rotation {v}")
        for path in delta["files"]:
            row = json.loads(revised["TRACE.json"])[path]
            assert (
                row["role"] == task["role"]
                and row["requirement"] in delta["requirements"]
            )
        fresh(packet, new["digest"], new["acceptance"])
        print(
            "PASS separately approved follow-up, changed-file trace and new verified tree"
        )
    report = fresh(raw, info["digest"], info["acceptance"])
    assert report["tree"] == info["tree"]
    forge_handoff(t.api, b.path, info, report)
    assert t.api(b.path + "/iteration?after=0")["delivery"] == {
        "state": "complete",
        "draft": 7,
    }
    print(
        "PASS accepted source, isolated extraction, rebuilt numeric action and optional local delivery"
    )


def service():
    import booking_handoff as handoff

    snapshot, pin = handoff.review()
    try:
        handoff.export(snapshot, pin, "stale")
    except ValueError:
        pass
    else:
        raise AssertionError("stale owner decision")
    raw = handoff.export(snapshot, pin, pin)
    report = fresh(raw, v.sha(raw), pin)
    assert report["tree"] == pin.split(".")[1]
    print(
        "PASS portable service, fresh credentials, isolated restore and matching rebuild"
    )
