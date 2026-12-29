"""Check a local studio download against an independently retained receipt."""
import argparse
import json
import os
import select
import signal
from tempfile import TemporaryDirectory
from pathlib import Path
import re
import subprocess
import sys

if __name__ == "__main__":
    # Load only the separately supplied verifier, never modules in the archive.
    sys.path.insert(0, str(Path(__file__).resolve().parent))

from verify_product import canonical, require, sha, unique, unpack

SOURCE = set(
    """ci.sh index.html package.json package-lock.json tsconfig.json
src/main.tsx src/View.tsx src/api.ts src/view.test.tsx src/style.css
server/Cargo.lock server/Cargo.toml server/src/main.rs server/src/app.rs
server/tests/api.rs server/migrations/001.sql""".split()
)
UPGRADE = "server/migrations/002.sql"
GUIDES = {"README.md", "LICENSE.txt", "seed.json", "project.py", "local_runtime.py"}
# Only the reviewed launcher and runtime may run on the operator's machine.
HOST = {
    "project.py": "bdd9933c5edb8d0e9497dadf8966046b1b67123730334db9d702c8dd5932d560",
    "local_runtime.py": "fc7735d75325d34eabedd307ce79fe64182a9267a7aefba4e03b23a143d4122f",
}
IMAGES = [
    "node@sha256:83d923b3c7447fd998cbada9d918d67f64efc7375a104f4ce681f0e8cd496400",
    "rust@sha256:77237dd363a0b127bb5ef532c2d64c0deb380b738e43a9c4bdac73398d6d0a08",
    "postgres@sha256:84962f84a57fd2e6333de040999ad81cb6497e10bbf428579955fec06c5db325",
]


def verify(raw, receipt, expected):
    require(sha(canonical(receipt)) == expected)
    require(
        set(receipt)
        == {"schema", "profile", "seal", "tree", "manifest", "archive", "bytes"}
    )
    require(receipt["schema"] == "local.export.v1" and receipt["profile"] == "offline")
    require(re.fullmatch("[0-9a-f]{64}", receipt["seal"]))
    require(
        isinstance(receipt["bytes"], int) and receipt["bytes"] == len(raw) <= 400000
    )
    require(sha(raw) == receipt["archive"])
    files = unpack(raw, SOURCE | GUIDES | {UPGRADE, "manifest.json"})
    manifest = files.pop("manifest.json")
    require(sha(manifest) == receipt["manifest"])
    m = json.loads(manifest, object_pairs_hook=unique)
    app = m["app"]
    journal = app["kind"] == "journal"
    require(journal or app["kind"] == "expense")
    require(app["layout"] in ("task-first", "summary-first"))
    require(
        isinstance(app["amount"], int) and 2 <= app["amount"] <= (31 if journal else 12)
    )
    tags = "tags" in app
    require(not tags or (journal and app["tags"] is True))
    require(set(app) == {"kind", "amount", "layout"} | ({"tags"} if tags else set()))
    sources = SOURCE | ({UPGRADE} if tags else set())
    require(set(files) == sources | GUIDES)
    hashes = {name: sha(body) for name, body in files.items()}
    require(all(hashes[name] == pin for name, pin in HOST.items()))
    tree = sha(canonical({name: hashes[name] for name in sources}))
    require(tree == receipt["tree"])
    require(
        manifest
        == canonical(dict(format=1, app=app, images=IMAGES, files=hashes, tree=tree))
    )
    return files | {"manifest.json": manifest}, app


BROWSER = "664eb447d417176771087b4f481d48e68f6246c08bdd16ab4c753984d7dbb2fc"
JOURNEYS = [
    "two_days",
    "trend",
    "tag_filter",
    "clear_filter",
    "reload",
    "backup",
    "restore",
    "restart",
]


def check_report(receipt, report, expected):
    require(sha(canonical(report)) == expected)
    require(report["dispatch"] is False and report["first"] == report["second"])
    for key in ("first", "backup"):
        require(re.fullmatch("[a-f0-9]{64}", report[key]))
    require(
        report
        == {
            "schema": "local.replay.v1",
            "profile": "offline",
            "dispatch": False,
            "status": "offline_replayed",
            "receipt": sha(canonical(receipt)),
            "browser": BROWSER,
            "journeys": JOURNEYS,
            **{key: receipt[key] for key in ("tree", "manifest", "seal", "archive")},
            **{key: report[key] for key in ("first", "second", "backup")},
        }
    )


def replay(root, deps, files, receipt, expected):
    browser = Path(__file__).resolve().with_name("portable-test.mjs")
    require(sha(browser.read_bytes()) == BROWSER)
    require(deps.is_dir())
    for name, data in files.items():
        path = root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
    env = {"PATH": os.environ["PATH"]}
    cmd = [sys.executable, "-E", "-s", "-B", "project.py"]
    store = root / ".data/current.json"

    def play(restart):
        with subprocess.Popen(
            cmd + ["run", deps],
            cwd=root,
            env=env,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
        ) as proc:
            try:
                require(select.select([proc.stdout], [], [], 285)[0])
                url = proc.stdout.readline(160).decode().strip()
                require(
                    re.fullmatch(r"http://127\.0\.0\.1:[0-9]{1,5}/#[a-f0-9]{64}", url)
                )
                measured = subprocess.run(
                    ["node", browser],
                    env=env,
                    cwd=root,
                    input=canonical(dict(url=url, restart=restart)),
                    capture_output=True,
                    timeout=65,
                    check=True,
                )
                rows = json.loads(measured.stdout)
                require(isinstance(rows, list) and len(rows) == 2)
                payload = dict(tree=receipt["tree"], rows=rows)
                require(
                    store.read_bytes()
                    == canonical(payload | dict(digest=sha(canonical(payload))))
                )
                return sha(canonical(rows))
            finally:
                if proc.poll() is None:
                    proc.send_signal(signal.SIGINT)
                try:
                    require(proc.wait(timeout=40) == 0)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    raise

    backup = root / "snapshot.json"

    def op(action):
        subprocess.run(
            cmd + [action, backup],
            cwd=root,
            env=env,
            capture_output=True,
            timeout=10,
            check=True,
        )

    first = play(False)
    op("backup")
    saved = backup.read_bytes()
    require(saved == store.read_bytes())
    # Simulate loss inside this disposable replay only. A no-op restore must fail.
    store.rename(root / "before.json")
    op("restore")
    require(saved == store.read_bytes())
    op("restore")
    previous = list(store.parent.glob("previous-*.json"))
    require(len(previous) == 1 and previous[0].read_bytes() == saved)
    second = play(True)
    require(first == second and saved == store.read_bytes())
    return dict(
        schema="local.replay.v1",
        profile="offline",
        dispatch=False,
        status="offline_replayed",
        receipt=expected,
        archive=receipt["archive"],
        manifest=receipt["manifest"],
        tree=receipt["tree"],
        seal=receipt["seal"],
        browser=BROWSER,
        journeys=JOURNEYS,
        backup=sha(saved),
        first=first,
        second=second,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("receipt", type=Path)
    parser.add_argument("--receipt-sha256", required=True)
    parser.add_argument(
        "--replay",
        type=Path,
        metavar="DEPENDENCIES",
        help="Run the tagged journal in disposable local Docker containers",
    )
    parser.add_argument(
        "--report", type=Path, help="Write replay measurements to a new file"
    )
    parser.add_argument(
        "--compare",
        type=Path,
        help="Check an existing offline replay report without running the project",
    )
    parser.add_argument("--report-sha256")
    args = parser.parse_args()
    if bool(args.compare) != bool(args.report_sha256) or (args.compare and args.replay):
        parser.error(
            "Use --compare with --report-sha256 only, separately from --replay"
        )
    if bool(args.replay) != bool(args.report):
        parser.error("--replay and --report must be supplied together")
    require(
        args.archive.stat().st_size <= 400000 and args.receipt.stat().st_size <= 1024
    )
    raw = args.receipt.read_bytes()
    require(sha(raw) == args.receipt_sha256)
    receipt = json.loads(raw, object_pairs_hook=unique)
    files, app = verify(args.archive.read_bytes(), receipt, args.receipt_sha256)
    if args.compare:
        require(app.get("tags") is True and args.compare.stat().st_size <= 4096)
        raw = args.compare.read_bytes()
        require(sha(raw) == args.report_sha256)
        report = json.loads(raw, object_pairs_hook=unique)
        check_report(receipt, report, args.report_sha256)
        print(
            json.dumps(
                dict(
                    status="offline_report_matched",
                    tree=receipt["tree"],
                    dispatch=False,
                )
            )
        )
        return
    if args.replay:
        require(
            app.get("tags") is True
            and not args.report.exists()
            and not args.report.is_symlink()
        )
        os.umask(0o077)
        with TemporaryDirectory() as tmp:
            report = replay(
                Path(tmp), args.replay.resolve(), files, receipt, args.receipt_sha256
            )
        body = canonical(report)
        check_report(receipt, report, sha(body))
        with args.report.open("xb") as handle:
            handle.write(body)
        print(
            json.dumps(
                dict(status=report["status"], report_sha256=sha(body), dispatch=False)
            )
        )
        return
    print(
        json.dumps(
            dict(
                status="archive_verified",
                dispatch=False,
                profile="offline",
                tree=receipt["tree"],
            )
        )
    )


if __name__ == "__main__":
    try:
        main()
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        IndexError,
        RecursionError,
        subprocess.SubprocessError,
    ):
        sys.exit(
            "Verification stopped. Check the receipt, archive and digest. Replay also needs the tagged journal, prepared tools, dependencies and a new report path."
        )
