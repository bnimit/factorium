"""Check a downloaded archive against a separately obtained SHA-256 receipt."""
import argparse
from hashlib import sha256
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


BASE = REQUIRED - {
    "app/src/" + name
    for name in ("records.mjs", "Entry.tsx", "rules.mjs", "examples.test.mjs")
}
FEATURE = {"app/src/main.tsx"} | {
    "app/src/features/0/" + name
    for name in ("domain.mjs", "domain.test.mjs", "storage.mjs", "View.tsx")
}
NUMERIC = BASE | FEATURE | {"TRACE.json", "RELEASE.md"}
BOOKING = BASE | {
    "TRACE.json",
    "RELEASE.md",
    "app/service/main.rs",
    "app/service/001.sql",
    "app/service/images.json",
    "app/service/check.mjs",
}
PROFILES = {
    "private-browser.v1": REQUIRED,
    "numeric-browser.v1": NUMERIC,
    "booking-service.v1": BOOKING,
}


def tree_hash(sources):
    """Compute Git SHA-256 tree IDs without a checkout or a Git installation."""

    def oid(kind, body):
        return sha256(f"{kind} {len(body)}\0".encode() + body).digest()

    def walk(folder):
        items = []
        for key, value in folder.items():
            directory = isinstance(value, dict)
            name = key.encode("ascii")
            entry = (b"40000 " if directory else b"100644 ") + name + b"\0"
            items.append(
                (
                    name + (b"/" if directory else b""),
                    entry + (walk(value) if directory else oid("blob", value)),
                )
            )
        return oid("tree", b"".join(v for _, v in sorted(items)))

    root = {}
    for path, body in sources.items():
        *dirs, name = path.split("/")
        folder = root
        for key in dirs:
            folder = folder.setdefault(key, {})
        folder[name] = body
    return walk(root).hex()


def sources_of(files):
    return {k[4:]: v for k, v in files.items() if k.startswith("app/")}


def unique(pairs):
    data = dict(pairs)
    require(len(data) == len(pairs))
    return data


def check_files(files, acceptance=None):
    manifest = json.loads(files["manifest.json"], object_pairs_hook=unique)
    profile = manifest["schema"]
    require(PROFILES.get(profile) == set(files))
    keys = {"schema", "files", "tree", "distribution"}
    if profile != "private-browser.v1":
        keys.add("receipt")
        require(
            isinstance(acceptance, str)
            and re.fullmatch(r"[a-f0-9]{64}(\.[a-f0-9]{64}){2}", acceptance)
        )
        require(
            acceptance
            == ".".join(manifest[k] for k in ("receipt", "tree", "distribution"))
        )
    else:
        require(acceptance is None)
    require(
        set(manifest) == keys
        and manifest["files"]
        == {k: sha(v) for k, v in files.items() if k != "manifest.json"}
    )
    require(
        files["LICENSE"].startswith(b"Private-use terms")
        and files["app/migrations/001.mjs"].strip()
    )
    project = json.loads(files["app/src/project.json"], object_pairs_hook=unique)
    if profile == "booking-service.v1":
        require(project == {"store": "trial", "screens": [{"requirement": "slot"}]})
        require(
            json.loads(files["TRACE.json"], object_pairs_hook=unique)
            == {
                "slot": [
                    "src/main.tsx",
                    "service/main.rs",
                    "service/001.sql",
                    "service/check.mjs",
                ]
            }
        )
    else:
        fields = {"title", "store", "screens", "entities", "rules", "requirements"}
        require(
            set(project)
            == (fields if profile == "numeric-browser.v1" else fields | {"record"})
        )
        require(re.fullmatch(r"private-[a-f0-9]{64}", project.pop("store")))
        sensitive = r"(?i)@|https?://|password|private key|[0-9]{7,}|github_pat_|ghp_|\bsk-|bearer\s|access_token|authorization:|api[_-]key|-----begin|AKIA"
        require(not re.search(sensitive, json.dumps(project, ensure_ascii=False)))
        if profile == "numeric-browser.v1":
            trace = json.loads(files["TRACE.json"], object_pairs_hook=unique)
            require(
                set(trace) == {k[4:] for k in FEATURE}
                and len(project["requirements"]) == 1
            )
            roles = {
                "app/src/main.tsx": "integration",
                "app/src/features/0/View.tsx": "frontend",
            }
            for k in FEATURE:
                item = trace[k[4:]]
                require(
                    set(item) == {"requirement", "role", "task"}
                    and item["requirement"] == project["requirements"][0]["id"]
                    and item["role"] == roles.get(k, "backend")
                    and re.fullmatch(
                        r"[a-f0-9]{8}-[a-f0-9]{4}-8[a-f0-9]{3}-a[a-f0-9]{3}-[a-f0-9]{12}",
                        item["task"],
                    )
                )
                require(
                    not re.search(sensitive + r"|\\[xu]|prompt:", files[k].decode())
                )
    lock = json.loads(files["app/package-lock.json"], object_pairs_hook=unique)[
        "packages"
    ]
    inventory = json.loads(files["DEPENDENCIES.json"], object_pairs_hook=unique)
    require(
        len(inventory) == len(lock) - 1
        and {item["path"] for item in inventory} == set(lock) - {""}
    )
    for item in inventory:
        require(set(item) == {"path", "license", "version", "integrity"})
        package = lock[item["path"]]
        require(package["license"] in {"MIT", "BSD-3-Clause", "ISC", "Apache-2.0"})
        require(
            package["resolved"].startswith("https://registry.npmjs.org/")
            and package["integrity"].startswith("sha512-")
        )
        require(all(package[k] == item[k] for k in ("license", "version", "integrity")))
    require(tree_hash(sources_of(files)) == manifest["tree"])
    return manifest


def pack(files):
    """The same fixed-mode, zero-owner USTAR subset as the download endpoint."""
    data = bytearray()
    for name, body in sorted(files.items()):
        require(len(name) < 100 and 0 < len(body) < 100000)
        header = tarfile.TarInfo(name)
        header.size = len(body)
        raw = bytearray(header.tobuf(format=tarfile.USTAR_FORMAT))
        # The Rust writer leaves the two device-number fields entirely empty.
        raw[329:345] = bytes(16)
        raw[148:156] = b" " * 8
        raw[148:156] = f"{sum(raw):06o}\0 ".encode()
        data.extend(raw + body + bytes(-len(body) % 512))
    return bytes(data) + bytes(1024)


def verify(archive, expected, acceptance=None):
    require(len(archive) <= 400000 and sha(archive) == expected)
    files = {}
    allowed = set.union(*PROFILES.values())
    # Parse only plain headers. Never follow links, extension records or paths.
    pos = 0
    while pos < len(archive) - 1024:
        header = archive[pos : pos + 512]
        name = header[:100].split(b"\0")[0].decode("ascii")
        require(name in allowed and name not in files and header[156:157] == b"0")
        size = int(header[124:135], 8)
        require(0 < size < 100000)
        pos += 512
        files[name] = archive[pos : pos + size]
        pos += (size + 511) // 512 * 512
    require(archive == pack(files))
    check_files(files, acceptance)
    return files


def clean_build(files, acceptance=None):
    # Only use the local supervisor with operator-approved packages. No host execution.
    import product_runner as runner
    from uuid import uuid4

    manifest = check_files(files, acceptance)
    sources = sources_of(files)
    if manifest["schema"] == "booking-service.v1":
        import service_trial

        distribution = service_trial.trial(snapshot=sources)
        require(distribution == manifest["distribution"])
        return dict(
            tree=manifest["tree"],
            distribution=distribution,
            state="verified",
            files=len(files),
        )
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
    if manifest["schema"] == "numeric-browser.v1":
        import product_checks as qa
        import protected_checks as checks

        dist, assets, _ = qa.build(sources)
        require(dist == manifest["distribution"])
        steps = checks.unit(sources, 3)
        rows = checks.observe(assets, [1, 3], [320, 1280])
        require(
            all(
                r["security"]
                and r["accessible"]
                and r.get("invalid") == 0
                and not r.get("incomplete")
                for r in rows
            )
        )
        require(
            [r["values"] for r in rows]
            == [steps[:2] + [steps[1]], steps + [steps[-1]]] * 2
        )
    return dict(
        tree=manifest["tree"],
        distribution=manifest["distribution"],
        files=len(files),
        state="verified",
    )


def trial_export(scope, origin, files, event):
    """A single-file proposal in the exact fixed shell. No archive extraction."""
    import agent_runner
    from product_runner import canonical

    require(
        origin in ("loopback", "live")
        and event["origin"] == origin
        and event["scope"] == scope
    )
    require(
        files == agent_runner.assets(files["app.mjs"])
        and sha(canonical(files)) == event["tree"]
    )
    require(sha(files["app.mjs"].encode()) == event["source"])
    ledger = {
        name: dict(
            sha256=sha(content.encode()),
            bytes=len(content.encode()),
            origin=("model" if origin == "live" else "fixture")
            if name == "app.mjs"
            else "platform",
        )
        for name, content in files.items()
    }
    return dict(
        schema="module.export.v1",
        scope=scope,
        origin=origin,
        files=files,
        inventory=ledger,
        tree=event["tree"],
        lease=event["lease"],
        response=event["response"],
    )


def verify_trial_export(bundle, scope, origin, files, event):
    from product_runner import canonical

    expected = trial_export(scope, origin, files, event)
    require(canonical(bundle) == canonical(expected))
    return expected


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
        "--acceptance",
        help="Independent receipt.tree.distribution pin for generated apps",
    )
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
        else verify(args.archive.read_bytes(), args.sha256, args.acceptance)
    )
    if args.module_report:
        print(json.dumps(report))
    if args.build and not args.module:
        print(json.dumps(clean_build(files, args.acceptance)))
    if args.extract:
        args.extract.mkdir(mode=0o700)
        for path, data in files.items():
            dest = args.extract / path
            dest.parent.mkdir(parents=True, exist_ok=True)
            with dest.open("xb") as f:
                f.write(data)
    print("Verified archive and file inventory", args.sha256)
