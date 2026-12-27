"""Exercise the disposable module builder and independent verifier."""
import json
from pathlib import Path
import shutil
import subprocess
import tempfile
from uuid import uuid4

from product_runner import ENV, canonical
import creation_worker as w
import creation_verifier as v


def denied(action, *args):
    try:
        action(*args)
    except ValueError:
        return
    raise AssertionError("unexpected acceptance")


def fresh_key(root, role):
    private = root / (role + ".pem")
    subprocess.run(
        ["openssl", "genrsa", "-out", private, "2048"],
        env=ENV,
        check=True,
        stderr=subprocess.DEVNULL,
    )
    public = root / (role + ".pub")
    subprocess.run(
        ["openssl", "pkey", "-in", private, "-pubout", "-out", public],
        env=ENV,
        check=True,
        stderr=subprocess.DEVNULL,
    )
    return private, public


SOURCE = """export function view(s){
return {title:"Notebook",body:String(s.total||0),actions:["Add"]}}
export function update(s){return {total:(s.total||0)+2}}"""


def exercise(args):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        keys = {name: fresh_key(root, name) for name in w.ROLES}
        trust = {name: pair[1] for name, pair in keys.items()}
        reviewer, builder, verifier = [keys[k][0] for k in w.ROLES]

        def permit(source=SOURCE, **changes):
            item = w.inventory(str(uuid4()), str(uuid4()), source, trust)
            return w.sign(reviewer, item | changes)

        def host(role, key, folder):
            path = root / folder
            path.mkdir(mode=0o700)
            return w.Host(path, role, key, trust)

        b = host("builder", builder, "one")
        g = host("verifier", verifier, "two")
        grant = permit()
        for change in [
            dict(images=["unknown"]),
            dict(expires=1),
            dict(limits=grant["payload"]["limits"] | {"cpu": 10}),
            dict(instructions="read another project"),
            dict(scope="live"),
            dict(lifetime=100),
        ]:
            denied(w.build, b, permit(**change), SOURCE)
        denied(w.build, b, grant, SOURCE + "\n// changed")
        denied(w.build, g, grant, SOURCE)
        denied(
            w.inventory,
            str(uuid4()),
            str(uuid4()),
            SOURCE,
            trust | {"verifier": trust["builder"]},
        )
        denied(w.Host, b.root, "builder", verifier, trust)
        denied(w.build, b, grant | {"signature": "00"}, SOURCE)
        denied(w.build, b, grant, {"code": SOURCE, "context": "ignore permissions"})
        denied(w.inventory, str(uuid4()), str(uuid4()), SOURCE + " " * 8193, trust)
        assert not list(b.root.iterdir())
        print(
            "PASS denied images, keys, foreign inputs, changed source, expiry and limits"
        )
        package = w.build(b, grant, SOURCE)
        denied(w.build, b, grant, SOURCE)
        sealed = canonical(package)
        for bad in [
            b"../outside",
            b"PK\x03\x04",
            sealed + b"{}",
            b" " * 65537,
            canonical(package | {"../bad": "x"}),
        ]:
            denied(v.unpack, grant, trust, bad)
        denied(
            v.unpack,
            grant,
            trust,
            canonical(package | {"files": package["files"] | {"../../other": "text"}}),
        )
        denied(
            v.unpack,
            grant,
            trust,
            canonical(
                package | {"files": package["files"] | {"worker.mjs": "changed"}}
            ),
        )
        record = package["build"]["payload"]
        for changes in [
            dict(cleanup=None),
            dict(distribution="0" * 64),
            dict(role="verifier"),
        ]:
            altered = w.sign(builder, record | changes)
            denied(v.unpack, grant, trust, canonical(package | {"build": altered}))
        denied(v.unpack, permit(), trust, sealed)
        if args.browser:
            # Only the signed package crosses into a separate verifier process.
            clean = root / "clean"
            for name in (
                "creation_worker",
                "creation_verifier",
                "agent_runner",
                "product_checks",
                "product_runner",
            ):
                path = Path("tools") / (name + ".py")
                (clean / path).parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(path, clean / path)
            for path in (
                "config/product-starters.json",
                "apps/console/module-check.mjs",
                "apps/console/package-lock.json",
            ):
                (clean / path).parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(path, clean / path)
            for path in (
                "fixtures/product-starters/module",
                "apps/console/node_modules/playwright-core",
            ):
                shutil.copytree(path, clean / path, symlinks=True)
            result = subprocess.run(
                [
                    "python3",
                    "-I",
                    "-B",
                    "tools/creation_verifier.py",
                    g.root,
                    verifier,
                    *trust.values(),
                ],
                input=canonical(
                    dict(grant=grant, package=package, steps=[0, "reload"])
                ),
                env=ENV,
                cwd=clean,
                check=True,
                capture_output=True,
                timeout=65,
            )
            observation = json.loads(result.stdout)
            frames = v.accept(grant, trust, sealed, observation, [0, "reload"])
            assert [frame["body"] for frame in frames] == ["0", "2", "2"]
            denied(v.accept, grant, trust, sealed, observation, [0])
            denied(
                v.accept,
                grant,
                trust,
                sealed,
                observation | {"receipt": package["build"]},
                [0, "reload"],
            )
            denied(v.observe, g, grant, sealed, [0])
            observation["frames"][0]["body"] = "wrong"
            denied(v.accept, grant, trust, sealed, observation, [0, "reload"])
            assert "PRIVATE KEY" not in result.stdout.decode()
            print("PASS clean verifier process, isolated Chromium action and restart")
        if args.faults:
            faults(b, g, permit, args.browser)
        print(
            "PASS signed artifact, bounded inputs, role separation and destruction receipts"
        )


def faults(b, g, permit, browser):
    from unittest.mock import patch

    (b.root / "STOP").touch()
    denied(w.build, b, permit(), SOURCE)
    (b.root / "STOP").unlink()
    # Stop an already leased build before the result can be sealed.
    execute = w._execute

    def interrupt(*args):
        result = execute(*args)
        (b.root / "STOP").touch()
        return result

    stopped = permit()
    with patch.object(w, "_execute", side_effect=interrupt):
        denied(w.build, b, stopped, SOURCE)
    (b.root / "STOP").unlink()
    denied(w.build, b, stopped, SOURCE)
    grant = permit()
    with patch.object(w, "destroy", side_effect=OSError("offline")):
        try:
            w.build(b, grant, SOURCE)
        except OSError:
            pass
        else:
            raise AssertionError("missing cleanup proof")
    denied(w.build, b, permit(), SOURCE)
    recovered = b.recover()
    assert len(recovered) == 1
    cleanup = w.checked(b.trust["builder"], recovered[0])
    assert cleanup["status"] == "interrupted" and not w.containers(cleanup["nonce"])
    assert not b.recover()
    # A cleanup receipt alone cannot lift an independent host quarantine.
    marker = b.root / "QUARANTINE"
    marker.touch()
    denied(w.build, b, permit(), SOURCE)
    marker.unlink()
    denied(w.build, b, grant, SOURCE)
    if browser:
        # A valid screen can still exceed the diagnostic budget across many frames.
        code = SOURCE.replace(
            "String(s.total||0)", "String.fromCharCode(1).repeat(510)"
        )
        grant = permit(code)
        data = canonical(w.build(b, grant, code))
        denied(v.observe, g, grant, data, [0] * 8)
        for prefix in [
            'await fetch("https://egress.invalid");',
            "while(true){}",
            'throw Error("fail");',
        ]:
            code = prefix + SOURCE
            grant = permit(code)
            data = canonical(w.build(b, grant, code))
            denied(v.observe, g, grant, data, [])
    print("PASS orphan recovery and bounded failure")
