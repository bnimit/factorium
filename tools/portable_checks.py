"""Rehearse an accepted creator handoff without publishing or provider access."""
import base64
import json
import shutil
import subprocess
import sys

from agent_flow import uid
from iteration_checks import stale_copy
import verify_product as check


def portable_build(t):
    subprocess.run(
        [
            "openssl",
            "genpkey",
            "-algorithm",
            "ED25519",
            "-outform",
            "DER",
            "-out",
            t.tmp / "creator-export.der",
        ],
        check=True,
    )
    stale_copy(t, download)


def download(t, activity, op):
    path = t.root + "/creator-export"
    info = t.api(path)
    assert info["schema"] == "creator-browser.v1" and info["independent"] == "pending"
    assert info["version"] == activity()["version"]
    body = dict(
        expected_revision=activity()["revision"],
        version=info["version"],
        digest=info["digest"],
        command_id=uid(),
        consent=True,
        action="download",
    )
    t.api(path, body | dict(consent=False), status=409)
    t.api(path, body | dict(digest="0" * 64), status=409)
    t.api(path, body, "judge", 403)
    data = t.api(path, body)
    assert t.api(path, body) == data
    backup = body | dict(action="backup")
    t.api(path, backup, status=409)
    backup["command_id"] = uid()
    t.api(path, backup | dict(consent=False), status=409)
    saved = t.api(path, backup)
    assert saved["value"] == "54" and saved["schema"] == "counter-backup.v1"
    raw = base64.b64decode(data["archive"], validate=True)
    assert data["digest"] == check.sha(raw) == info["digest"]
    key = t.tmp / "public.pem"
    subprocess.run(
        [
            "openssl",
            "pkey",
            "-in",
            t.tmp / "creator-export.der",
            "-inform",
            "DER",
            "-pubout",
            "-out",
            key,
        ],
        check=True,
    )
    pin = info["acceptance"]
    files = check.verify(raw, info["digest"], pin, key)
    assert (
        b'"value":"47831"' not in raw
        and b'"value":"54"' not in raw
        and b"Add one to the current step count" not in raw
    )
    public = t.tmp / "fresh"
    public.mkdir()
    shutil.copyfile(check.__file__, public / "verify.py")
    (public / "app.tar").write_bytes(raw)
    shutil.copyfile(key, public / "public.pem")
    verify = [
        sys.executable,
        "-I",
        "-B",
        "verify.py",
        "app.tar",
        "--sha256",
        info["digest"],
        "--creator-key",
        "public.pem",
        "--acceptance",
        pin,
        "--extract",
        "snapshot",
    ]
    subprocess.run(verify, cwd=public, check=True)
    assert all((public / "snapshot" / k).read_bytes() == v for k, v in files.items())
    if t.args.faults:
        mutations(files, pin, key, t.tmp)
    print(
        "PASS separate backup consent, signature, standalone extraction and archive mutations"
    )
    measure = public / "measurement.json"
    subprocess.run(
        [
            sys.executable,
            "-B",
            check.__file__,
            public / "app.tar",
            "--sha256",
            info["digest"],
            "--creator-key",
            key,
            "--acceptance",
            pin,
            "--build",
            "--creator-report",
            measure,
        ],
        check=True,
    )
    report = json.loads(measure.read_bytes())
    assert report["independent"] == "pending" and report["tree"] == info["tree"]
    assert report["replay"] == "passed" and report["archive"] == info["digest"]
    if t.args.browser:
        from phase6 import token

        subprocess.run(
            ["node", "apps/console/creator-export-test.mjs"],
            check=True,
            input=json.dumps(
                dict(
                    token=token(t.tmp, "operator"),
                    origin=f"http://127.0.0.1:{t.port}",
                    id=t.root.rsplit("/", 1)[1],
                    digest=info["digest"],
                )
            ).encode(),
        )
    if t.args.faults:
        attestations(t, path, info, report)
    op("pause")
    t.api(path, body, status=409)
    op("resume")
    t.api(path, body, status=409)
    print(
        "PASS clean offline rebuild, public tests, loopback replay and stale download"
    )


def attestations(t, path, info, report, confirm=None):
    # Exercise only fictional, temporary trust roots. A replay never signs itself.
    statement = t.tmp / "statement"
    statement.write_bytes(info["statement"].encode())
    claim = json.loads(statement.read_bytes())
    assert all(
        claim[k] == report[k]
        for k in ("archive", "tree", "distribution", "manifest", "receipt")
    )

    def install(who, identity):
        secret = t.tmp / (identity + ".pem")
        if not secret.exists():
            subprocess.run(
                ["openssl", "genpkey", "-algorithm", "ED25519", "-out", secret],
                check=True,
            )
        subprocess.run(
            [
                "openssl",
                "pkey",
                "-in",
                secret,
                "-pubout",
                "-outform",
                "DER",
                "-out",
                t.tmp / ("creator-" + who + ".pub.der"),
            ],
            check=True,
        )
        subprocess.run(
            [
                "openssl",
                "pkeyutl",
                "-sign",
                "-rawin",
                "-inkey",
                secret,
                "-in",
                statement,
                "-out",
                t.tmp / ("creator-" + who + ".sig"),
            ],
            check=True,
        )

    def state():
        t.restart()
        status = t.api(path)
        assert status["digest"] == info["digest"]
        return status["independent"]

    install("reproducer", "test-one")
    install("host", "test-one")
    assert state() == "pending"
    install("host", "test-two")
    assert state() == "attested"
    if confirm:
        confirm()
    statement.write_bytes(b"different archive")
    install("reproducer", "test-one")
    assert state() == "pending"
    print(
        "PASS synthetic separate operator and host signatures, identity reuse and mismatch"
    )


def mutations(files, pin, key, tmp):
    def refused(data, acceptance=pin, public=key):
        try:
            check.verify(data, check.sha(data), acceptance, public)
        except ValueError:
            return
        raise AssertionError("accepted an invalid handoff")

    raw = check.pack(files)
    refused(raw, "0" * 64 + pin[64:])
    refused(raw, public=None)
    refused(raw + bytes(400000))
    refused(raw[:512] + raw)
    refused(raw[:156] + b"2" + raw[157:])
    refused(raw[:124] + b"77777777777" + raw[135:])
    refused(check.pack(files | {"manifest.sig": b"A" * 86 + b"=="}))
    for name in ("../app", "/tmp/app", "backup.json", "tests/private.json", ".env"):
        refused(check.pack(files | {name: b"private"}))

    # Even re-signed invalid contents must fail structural checks.
    def resign(m, updated, expected=pin):
        encoded = check.canonical(m)
        path = tmp / "bad-manifest"
        path.write_bytes(encoded)
        proof = subprocess.check_output(
            [
                "openssl",
                "pkeyutl",
                "-sign",
                "-rawin",
                "-inkey",
                tmp / "creator-export.der",
                "-keyform",
                "DER",
                "-in",
                path,
            ]
        )
        refused(
            check.pack(
                updated
                | {"manifest.json": encoded, "manifest.sig": base64.b64encode(proof)}
            ),
            expected,
        )

    manifest = json.loads(files["manifest.json"])
    for field, value in (
        ("schema", "future.v4"),
        ("receipt", "0" * 64),
        ("distribution", "0" * 64),
        ("files", manifest["files"] | {"../app": "0" * 64}),
    ):
        resign(manifest | {field: value}, files)
    for name, content in (
        ("README.md", files["README.md"].replace(b"sh verify.sh", b"sh other.sh")),
        (
            "app/package-lock.json",
            files["app/package-lock.json"].replace(b"19.3.1", b"19.3.0"),
        ),
        ("app/src/main.tsx", b"// bearer example"),
    ):
        assert files[name] != content
        updated = files | {name: content}
        inventory = manifest["files"] | {name: check.sha(content)}
        tree = check.sha(
            check.canonical(
                {k: check.sha(v) for k, v in check.sources_of(updated).items()}
            )
        )
        # Align the supplied tree pin too. Rejection must come from the
        # independent command, dependency or content checks.
        resign(
            manifest | {"files": inventory, "tree": tree},
            updated,
            pin.replace(manifest["tree"], tree),
        )
