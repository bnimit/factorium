"""Local app version, data and portable distribution checks."""
import json
from trial_checks import workspace, send
from test_local_quality import (
    begin,
    assemble,
    observe,
    evidence,
    review,
    submit,
    release,
)
from test_local_join import run_browser


def local_revision(args):
    with workspace() as t:
        job = begin(t)
        b = assemble(t, job)
        ev = evidence(job, b)
        observe(t, job, ev)
        submit(t, job, "review", actor="case-worker", **review(job, ev))
        release(t, job, b)
        d = send(t, t.api(t.run), "accept_local", digest=b["seal"])
        accepted = d["local"]["accepted"]
        assert "data" in accepted, "Acceptance has no versioned data snapshot"
        row = dict(day="2026-01-02", mood="Okay", revision=1, note="Private canary")
        submit(t, job, "checkpoint", before=accepted["data"], rows=[row])
        submit(t, job, "checkpoint", status=409, before=accepted["data"], rows=[])
        d = t.api(t.run)
        assert row["note"] not in json.dumps(d)
        current = d["local"]["accepted"]
        assert current["data"] != accepted["data"] and current["count"] == 1
        submit(t, job, "checkpoint", status=409, before=current["data"], rows=[])
        send(t, d, "request_tags", 409, digest=accepted["version"])
        d = send(t, d, "request_tags", digest=current["version"])
        t.restart()
        assert t.api(t.run) == d
        submit(t, job, "checkpoint", status=409, before=current["data"], rows=[row])
        t.api(t.run + "/package", status=409)
        assert d["local"]["build"]["job"]["recipe"]["tags"]
        send(t, d, "request_tags", 409, digest=current["version"])
        send(t, d, "export_local", 409, digest=current["seal"], consent=False)
        d = send(t, d, "export_local", digest=current["seal"], consent=True)
        import base64

        packet = t.api(t.run + "/package")
        raw = base64.b64decode(packet["archive"], validate=True)
        assert b"Private canary" not in raw and b"BEGIN PRIVATE" not in raw
        assert (
            b"manifest.json" in raw and b"def main(" in raw
        ), "Missing standalone launcher"
        check_promotion(t, current, row)
        print(
            "PASS stale data, missing rows, restart, stale preview and unapproved export"
        )
    if args.faults:
        migration_faults()
    if args.browser:
        result = run_browser(("build-revision-timeline",), after=recover)
        verify_portable(*result)


def check_promotion(t, parent, row):
    from test_local_join import ROOT
    from trial_checks import uid
    from trial_evidence import pin

    job = t.api(ROOT, dict(action="claim", command=uid()), "builder")
    b = assemble(t, job)
    ev = evidence(job, b)
    observe(t, job, ev)
    submit(t, job, "review", actor="case-worker", **review(job, ev))
    submit(t, job, "seed", actor="judge", status=403)
    assert submit(t, job, "seed") == {"rows": [row]}
    service = dict(
        schema=2, stored="c" * 64, api="d" * 64, conflict=[200, 409], invalid=422
    )
    output = dict(
        seal=b["seal"], url="http://127.0.0.1:43567/#" + "f" * 64, service=service
    )
    submit(t, job, "release", status=409, restored=pin([]), **output)
    original = pin([row | dict(tag=None)])
    submit(t, job, "release", restored=original, **output)
    d = t.api(t.run)
    proposal = dict(digest=b["seal"], parent=parent["version"], data=original)
    updated = [row | dict(tag="Walk", revision=2)]
    submit(t, job, "checkpoint", before=original, rows=updated)
    send(t, d, "accept_tags", 409, **proposal)
    d = t.api(t.run)
    send(t, d, "accept_tags", 409, **proposal)
    send(
        t,
        d,
        "accept_tags",
        409,
        **(proposal | dict(data=pin(updated), parent="0" * 64)),
    )
    d = send(t, d, "accept_tags", **(proposal | dict(data=pin(updated))))
    t.api(t.run + "/package", status=409)
    assert d["local"]["recovery"] == parent
    assert d["local"]["accepted"]["data"] == pin(updated)
    restore = dict(
        digest=d["local"]["accepted"]["version"],
        restore=parent["version"],
        keep_newer=True,
    )
    submit(
        t,
        job,
        "checkpoint",
        before=pin(updated),
        rows=[row | dict(tag="Read", revision=3)],
    )
    send(t, t.api(t.run), "restore_local", 409, **restore)
    print(
        "PASS stale promotion, stale recovery, incomplete migration and consent reset"
    )


def recover(t):
    base = "/v1/products"
    [product] = t.api(base)["items"]
    root = base + "/" + product["id"] + "/trials"
    d = t.api(root)["current"]
    t.run = root + "/" + d["run"]
    t.restart()
    assert d == t.api(t.run)
    local = d["local"]
    a, other = local["accepted"], local["recovery"]
    assert other["source"]["recipe"]["tags"] and "tags" not in a["source"]["recipe"]
    assert a["count"] == other["count"] == 2
    send(
        t,
        d,
        "restore_local",
        409,
        digest=a["version"],
        restore=other["version"],
        keep_newer=False,
    )
    d = send(
        t,
        d,
        "restore_local",
        digest=a["version"],
        restore=other["version"],
        keep_newer=True,
    )
    t.restart()
    assert t.api(t.run)["local"]["accepted"]["data"] == other["data"]
    t.api(t.run + "/package", status=409)
    d = send(t, d, "export_local", digest=other["seal"], consent=True)
    packet = t.api(t.run + "/package")
    events = t.api(t.run + "/events?after=0")["events"]
    print("PASS restart preserves rollback and the newer tagged copy")
    return d, packet, events


def verify_portable(d, packet, events):
    import base64
    import copy
    import shutil
    from pathlib import Path
    from tempfile import TemporaryDirectory
    from trial_evidence import pin, local_evidence
    from verify_product import unpack, sha
    import local_join

    raw = base64.b64decode(packet["archive"], validate=True)
    assert sha(raw) == packet["digest"] == d["local"]["delivery"]
    assert b"After acceptance" not in raw and b"Rainy morning" not in raw
    job = d["local"]["accepted"]["source"]
    starter, owned = local_join.sources(job)
    sources = starter | owned
    files = unpack(
        raw,
        set(sources)
        | {
            "README.md",
            "LICENSE.txt",
            "local_runtime.py",
            "project.py",
            "seed.json",
            "manifest.json",
        },
    )
    assert all(files[p] == b for p, b in sources.items())
    assert pin({p: sha(b) for p, b in sources.items()}) == packet["tree"]
    with TemporaryDirectory() as temp:
        root = Path(temp) / "project"
        deps = Path(temp) / "deps"
        for sub in ("product-cache", "local-vendor"):
            shutil.copytree(Path(".factorium") / sub, deps / sub)
        for name, data in files.items():
            p = root / name
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_bytes(data)
        replay = clean_rebuild(root, deps)
    record = dict(
        profile="offline",
        draft=d,
        events=events,
        package={k: v for k, v in packet.items() if k != "archive"},
        replay=replay,
    )
    assert local_evidence(record, pin(record)) == "offline_verified"
    for key in ("profile", "replay", "package", "events"):
        bad = copy.deepcopy(record)
        bad[key] = "live" if key == "profile" else None
        try:
            local_evidence(bad, pin(bad))
        except ValueError:
            continue
        raise AssertionError(key)
    for key in ("observation", "service", "assembly", "critique"):
        bad = copy.deepcopy(record)
        bad["draft"]["local"]["accepted"]["proof"][key] = bad["draft"]["local"][
            "recovery"
        ]["proof"][key]
        try:
            local_evidence(bad, pin(bad))
        except ValueError:
            continue
        raise AssertionError(key)
    print("PASS offline evidence chain, substitution and live-claim rejection")


def clean_rebuild(root, deps):
    import signal
    import os
    import subprocess
    import sys
    from trial_evidence import pin
    from verify_product import canonical

    cmd = [sys.executable, "-E", "-s", "-B", "project.py"]
    env = {"PATH": os.environ["PATH"]}

    def op(*args):
        subprocess.run(cmd + list(args), cwd=root, env=env, check=True, timeout=10)

    def play(restart):
        proc = subprocess.Popen(
            cmd + ["run", deps], cwd=root, env=env, stdout=subprocess.PIPE
        )
        try:
            import select

            assert select.select([proc.stdout], [], [], 180)[
                0
            ], "portable build timeout"
            url = proc.stdout.readline().decode().strip()
            assert url.startswith("http://127.0.0.1:")
            result = subprocess.run(
                ["node", "apps/console/portable-test.mjs"],
                input=canonical(dict(url=url, restart=restart)),
                capture_output=True,
                timeout=65,
            )
            if result.returncode:
                raise AssertionError(
                    "standalone browser failed: "
                    + result.stderr.decode().replace(url, "private link")[:420]
                )
            rows = json.loads(result.stdout)
            assert (
                rows == json.loads((root / ".data/current.json").read_bytes())["rows"]
            )
            return pin(rows)
        finally:
            if proc.poll() is None:
                proc.send_signal(signal.SIGINT)
            assert proc.wait(timeout=40) == 0

    for relative in ("src/style.css", "server/migrations/002.sql"):
        path = root / relative
        good = path.read_bytes()
        path.unlink()
        assert (
            subprocess.run(
                cmd + ["run", deps], cwd=root, env=env, capture_output=True, timeout=10
            ).returncode
            != 0
        )
        path.write_bytes(good)
    first = play(False)
    backup = root.parent / "copy.json"
    op("backup", backup)
    op("restore", backup)
    assert list((root / ".data").glob("previous-*"))
    second = play(True)
    assert first == second
    print(
        "PASS clean standalone rebuild, browser journeys, backup, restore and restart"
    )
    return dict(
        tree=json.loads((root / "manifest.json").read_bytes())["tree"],
        first=first,
        second=second,
    )


def migration_faults():
    from local_join import render
    from local_runtime import Worker

    source = render(dict(kind="journal", amount=7, layout="task-first", tags=True))[
        "files"
    ]
    upgrade = source["server/migrations/002.sql"].encode()
    rows = [dict(day="2026-01-01", revision=1, mood="Good", note="Walk")]
    # Stop before launching any service. Inspect the isolated database directly.
    w = Worker(
        dict(
            table="check_ins",
            migration=source["server/migrations/001.sql"].encode(),
            upgrade=upgrade + b"\nSELECT 1/0;",
            migrating=True,
            binary=b"",
        )
    )
    try:
        try:
            w.start(rows)
        except RuntimeError:
            pass
        else:
            raise AssertionError("Interrupted migration unexpectedly completed")
        assert w.rows() == rows
        w.package["upgrade"] = upgrade
        w.upgrade()
        assert w.rows() == [rows[0] | dict(tag=None)]
        try:
            w.upgrade()
        except RuntimeError:
            pass
        else:
            raise AssertionError("Double migration accepted")
        assert w.rows() == [rows[0] | dict(tag=None)]
    finally:
        w.cleanup()
    print("PASS interrupted upgrade rollback and double migration refusal")
