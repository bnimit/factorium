"""Check a downloaded archive against a separately obtained SHA-256 receipt."""
import argparse
from hashlib import sha256
import io
import json
from pathlib import Path
import re
import tarfile

REQUIRED = set(
    """AGENTS.md README.md LICENSE GUIDE.md ARCHITECTURE.md DEPENDENCIES.json verify.sh manifest.json
app/README.md app/ci.sh app/index.html app/migrations/001.mjs app/package-lock.json app/package.json
app/settings.example.json app/tests/store.test.mjs app/src/Layout.tsx app/src/main.tsx app/src/Entry.tsx
app/src/records.mjs app/src/project.json app/src/rules.mjs app/src/examples.test.mjs""".split()
)


def require(ok):
    if not ok:
        raise ValueError("Unverified package")


def sha(data):
    return sha256(data).hexdigest()


def check_files(files):
    require(set(files) == REQUIRED)
    manifest = json.loads(files["manifest.json"])
    require(
        manifest["schema"] == "private-browser.v1"
        and manifest["files"]
        == {k: sha(v) for k, v in files.items() if k != "manifest.json"}
    )
    require(
        files["LICENSE"].startswith(b"Private-use terms")
        and files["app/migrations/001.mjs"].strip()
    )
    project = json.loads(files["app/src/project.json"])
    require(
        set(project)
        == {"record", "title", "store", "screens", "entities", "rules", "requirements"}
    )
    require(re.fullmatch(r"private-[a-f0-9]{64}", project.pop("store")))
    require(
        not re.search(
            r"(?i)@|https?://|password|private key|[0-9]{7,}|github_pat_|ghp_|\bsk-|bearer\s|access_token|authorization:|api_key",
            json.dumps(project, ensure_ascii=False),
        )
    )
    lock = json.loads(files["app/package-lock.json"])["packages"]
    inventory = json.loads(files["DEPENDENCIES.json"])
    require(
        len(inventory) == len(lock) - 1
        and {item["path"] for item in inventory} == set(lock) - {""}
    )
    for item in inventory:
        package = lock[item["path"]]
        require(package["license"] in {"MIT", "BSD-3-Clause", "ISC", "Apache-2.0"})
        require(
            package["resolved"].startswith("https://registry.npmjs.org/")
            and package["integrity"].startswith("sha512-")
        )
        require(all(package[k] == item[k] for k in ("license", "version", "integrity")))
    return manifest


def verify(archive, expected):
    require(len(archive) <= 400000 and sha(archive) == expected)
    files = {}
    with tarfile.open(fileobj=io.BytesIO(archive), mode="r:") as tar:
        for entry in tar:
            require(
                entry.name in REQUIRED
                and entry.name not in files
                and entry.isreg()
                and entry.mode == 0o644
                and 0 < entry.size < 100000
                and not entry.pax_headers
            )
            files[entry.name] = tar.extractfile(entry).read()
    check_files(files)
    return files


def clean_build(files):
    # Only use the local supervisor with operator-approved packages. No host execution.
    import product_runner as runner
    from uuid import uuid4

    manifest = check_files(files)
    sources = {k[4:]: v for k, v in files.items() if k.startswith("app/")}
    require(runner.git_tree(sources)[1] == manifest["tree"])
    script = r"""
export HOME=/tmp/home npm_config_cache=/tmp/cache
cd /tmp
tar --no-same-owner -xf -
sh verify.sh >&2
cd app
find dist -type f -exec sha256sum {} \; | LC_ALL=C sort | sha256sum | cut -d' ' -f1
"""
    result = runner.isolated(
        "factorium-handoff-" + uuid4().hex,
        {**files, **runner.cache(sources)},
        runner.POLICY["image"],
        script,
    )
    require(
        result.returncode == 0
        and result.stdout.decode().strip() == manifest["distribution"]
    )
    return dict(
        tree=manifest["tree"],
        distribution=manifest["distribution"],
        files=len(files),
        state="verified",
    )


def verify_module(raw, receipt, rebuild=False):
    # Check the external receipt first. Never trust file paths or commands
    # supplied by an archive, even when its own hashes agree.
    import agent_runner as lab
    import product_runner as runner
    import product_checks as qa

    require(len(raw) <= 65536 and sha(raw) == receipt)
    data = json.loads(raw)
    require(runner.canonical(data) == raw and set(data) == {"manifest", "files"})
    files = data["files"]
    require(files == lab.assets(files["app.mjs"]))
    m = data["manifest"]
    require(
        m["schema"] == "candidate.v2"
        and m["profile"] == "offline-module.v1"
        and m["origin"] == "simulated_model"
        and m["recipe"] == "node-check-static.v1"
        and m["image"] == runner.POLICY["image"]
        and m["browser"] == qa.BROWSER
        and m["dependencies"] == []
        and m["state_schema"] == 1
    )
    blobs = {k: v.encode() for k, v in files.items()}
    inventory = {
        k: dict(
            sha256=sha(v),
            bytes=len(v),
            mode="0644",
            origin="simulated_model" if k == "app.mjs" else "platform",
        )
        for k, v in blobs.items()
    }
    require(m["files"] == inventory and m["tree"] == sha(runner.canonical(inventory)))
    require(
        m["distribution"]
        == sha(runner.canonical(files))
        == m["verification"]["distribution"]
    )
    require(m["verification"]["negative"] is True and m["proposal"]["receipt"])
    if rebuild:
        require(lab.build(files) == m["distribution"])
        frames = lab.observe(files, [0, "reload"])["frames"]
        require(len(frames) == 3 and frames[-1] == frames[-2])
    return blobs


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("--sha256", required=True)
    parser.add_argument(
        "--module", action="store_true", help="Verify a sealed offline module bundle"
    )
    parser.add_argument(
        "--build",
        action="store_true",
        help="Rebuild with the local Docker supervisor and locked cache",
    )
    parser.add_argument("--extract", type=Path, help="Create a new private directory")
    args = parser.parse_args()
    require(args.archive.stat().st_size <= 400000)
    files = (
        verify_module(args.archive.read_bytes(), args.sha256, args.build)
        if args.module
        else verify(args.archive.read_bytes(), args.sha256)
    )
    if args.build and not args.module:
        print(json.dumps(clean_build(files)))
    if args.extract:
        args.extract.mkdir(mode=0o700)
        for path, data in files.items():
            dest = args.extract / path
            dest.parent.mkdir(parents=True, exist_ok=True)
            with dest.open("xb") as f:
                f.write(data)
    print("Verified archive and file inventory", args.sha256)
