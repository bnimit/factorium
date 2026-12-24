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


def verify_module(raw, receipt, rebuild=False, *, report=None):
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
        measured = lab.build(files)
        require(measured == m["distribution"])
        frames = lab.observe(files, [0, "reload"])["frames"]
        require(len(frames) == 3 and frames[-1] == frames[-2])
        if report is not None:
            report.update(distribution=measured, origin=m["origin"])
    return blobs


def verify_evaluation(record, bundle, approved_digest, *, offline=False):
    """Validate local evidence only. No trusted live receipt issuer is configured."""
    from product_runner import canonical

    def digest(data):
        return sha(canonical(data))

    require(offline is True and record["schema"] == "module-evaluation.v1")
    require(
        set(record)
        == set(
            "schema origin approved reviewer request sent_at response provider_result receipt job checks suite artifact rebuild".split()
        )
    )
    approved = record["approved"]
    require(digest(approved) == approved_digest)
    grant = approved["grant"]
    job = record["job"]
    require(record["origin"] == approved["origin"] == "simulated_model")
    require(
        approved["schema"] == "agent.run.v1"
        and approved["state"] == "ready"
        and approved["current"] is True
    )
    require(
        approved["started"]
        <= record["sent_at"]
        < approved["approved_until"]
        <= grant["until"]
    )
    require(
        grant["provider"] == "openai"
        and grant["model"] == record["request"]["model"] == "gpt-small"
        and grant["agent"] == "frontend"
        and grant["tools"] == []
        and grant["scope"] == "offline-module.v1"
    )
    require(
        approved["request"] == record["request"]
        and digest(record["request"]) == grant["request"]
    )
    require(
        job["digest"]
        == approved["subject"]
        == digest(
            [
                approved["product"],
                approved["revision"],
                approved["run"],
                approved["parent"],
                grant,
            ]
        )
    )
    require(
        job["subject"]
        == dict(
            agent="frontend",
            grant=grant,
            attempt=approved["dispatch"],
            run=approved["run"],
        )
    )
    require(
        job["requested_by"] == "operator"
        and job["reviewer"] == record["reviewer"] == "reviewer"
    )
    require(
        job["state"] == "complete"
        and job["kind"] == "agent"
        and job["reserved_at"]
        and job["charged"] == 150 <= job["maximum"] == grant["maximum"]
    )
    result = record["provider_result"]
    require(
        result["model"] == grant["model"]
        and result["usage"] == dict(input_tokens=25, output_tokens=5)
        and re.fullmatch(r"[0-9a-f]{64}", result["id"])
    )
    require(
        job["result"]
        == dict(
            id=result["id"],
            answer=digest(record["response"]),
            input=result["usage"]["input_tokens"],
            output=result["usage"]["output_tokens"],
        )
    )
    require(record["receipt"] == digest(job["result"]))
    files = verify_module(canonical(bundle), record["artifact"])
    manifest = bundle["manifest"]
    require(
        record["response"]["kind"] == "proposal"
        and files["app.mjs"] == record["response"]["next"].encode()
    )
    require(
        manifest["proposal"]
        == dict(
            run=approved["run"],
            attempt=approved["dispatch"],
            role=grant["agent"],
            model=grant["model"],
            prompt=grant["prompt"],
            context=grant["selection"]["module"],
            receipt=record["receipt"],
            request=grant["request"],
            spent=job["charged"],
        )
    )
    checks = record["checks"]
    require(
        set(checks) == {"build", "test", "browser", "verify"}
        and all(r["ok"] is True for r in checks.values())
    )
    require(
        manifest["checks"] == digest(checks)
        and manifest["verification"] == checks["verify"]["proof"]
    )
    require(
        manifest["verification"]["suite"] == record["suite"]
        and manifest["distribution"] == record["rebuild"]
    )
    return "offline_only"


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
    parser.add_argument(
        "--module-report",
        action="store_true",
        help="Print the measured module distribution as JSON",
    )
    args = parser.parse_args()
    if args.module_report and not (args.module and args.build):
        parser.error("--module-report requires --module and --build")
    report = {}
    require(args.archive.stat().st_size <= 400000)
    files = (
        verify_module(args.archive.read_bytes(), args.sha256, args.build, report=report)
        if args.module
        else verify(args.archive.read_bytes(), args.sha256)
    )
    if args.module_report:
        print(json.dumps(report))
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
