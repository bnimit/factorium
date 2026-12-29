"""Build a private record app from bounded data. No model credentials."""
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import signal
import sys
import threading

ROOT = Path(__file__).resolve().parents[1]
DEPS = Path(".factorium").resolve()
ASSETS = ROOT / "fixtures/personal"
sys.path[:0] = [str(ROOT / "tools"), str(ROOT / "fixtures/local-build/portable")]
import project  # noqa: E402
from local_runtime import Worker, canonical, require, docker  # noqa: E402


def check():
    require(
        (DEPS / "local-vendor").is_dir() and not (DEPS / "local-vendor").is_symlink()
    )
    docker("image", "inspect", project.NODE, project.RUST, project.PG)
    pins = json.loads((ROOT / "fixtures/local-demo/contract.json").read_bytes())
    files = {}
    for key, name in (("web", "browser-local-v1"), ("starter", "local-web-v1")):
        for path, pin in pins[key].items():
            data = (ROOT / "fixtures/product-starters" / name / path).read_bytes()
            require(project.digest(data) == pin)
            files[path] = data
    project.locked_cache(DEPS, files)
    # Check the pinned lockfile against cargo vendor --versioned-dirs before
    # requesting a paid design. Cargo checks file contents during compilation.
    lock = files["server/Cargo.lock"].decode()
    packages = re.findall(
        r'name = "([^"]+)"\nversion = "([^"]+)"\nsource = "[^"]+"\nchecksum = "([^"]+)"',
        lock,
    )
    require(len(packages) == lock.count("checksum =") > 0)
    for name, version, expected in packages:
        folder = DEPS / "local-vendor" / f"{name}-{version}"
        require(not folder.is_symlink() and (folder / "Cargo.toml").is_file())
        require(
            json.loads((folder / ".cargo-checksum.json").read_bytes())["package"]
            == expected
        )
    for name in ("View.tsx", "main.tsx", "style.css", "view.test.tsx", "app.rs"):
        require((ASSETS / name).is_file())
    return files


def render(files, design):
    fields = design["fields"]
    require(design["supported"] is True and 2 <= len(fields) <= 6)
    # JSON encoding here produces string literals, never identifiers or markup.
    rules = []
    for f in fields:
        require(
            f["kind"] in ("number", "date", "text", "note", "choice")
            and isinstance(f["required"], bool)
        )
        options = ",".join(
            json.dumps(o, ensure_ascii=False)
            for o in f["options"]
            if isinstance(o, str)
        )
        rules.append(
            "("
            + json.dumps(f["kind"])
            + ","
            + json.dumps(f["required"])
            + ",&["
            + options
            + "])"
        )
    files["server/src/app/fields.rs"] = (
        "pub const RULES: &[(&str,bool,&[&str])] = &[\n    "
        + ",\n    ".join(rules)
        + "\n];\n"
    ).encode()
    files["server/src/app.rs"] = (ASSETS / "app.rs").read_bytes()
    files["server/migrations/001.sql"] = f"""CREATE TABLE entries (
    day text PRIMARY KEY, revision integer NOT NULL CHECK (revision > 0),
    cells text[] NOT NULL CHECK (cardinality(cells) = {len(fields)})
);
GRANT SELECT, INSERT, UPDATE, DELETE ON entries TO journal;
""".encode()
    for name in ("View.tsx", "style.css", "view.test.tsx", "main.tsx"):
        files["src/" + name] = (ASSETS / name).read_bytes()
    files["src/design.ts"] = b"export const design = " + canonical(design) + b";\n"
    return files


def save_source(root, files):
    source = root / "source"
    if source.exists():
        require(not source.is_symlink())
        for path, value in files.items():
            require((source / path).read_bytes() == value)
        return
    import tempfile

    with tempfile.TemporaryDirectory(dir=root) as tmp:
        staged = Path(tmp) / "source"
        for path, data in files.items():
            dest = staged / path
            dest.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
            dest.write_bytes(data)
        staged.rename(source)


def launch(root):
    print("Checking Docker", flush=True)
    files = check()
    spec = (root / "spec.json").read_bytes()
    require(hashlib.sha256(spec).hexdigest() == root.name)
    design = json.loads(spec)
    print("Generating files", flush=True)
    files = render(files, design)
    save_source(root, files)
    os.chdir(root)
    project.DATA.mkdir(mode=0o700, exist_ok=True)
    require(not project.DATA.is_symlink() and not project.DATA.stat().st_mode & 0o077)
    with (project.DATA / "lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        rows = project.read(project.STORE, root.name) if project.STORE.exists() else []
        print("Building and testing", flush=True)
        package = project.build(
            {"app": {"kind": "collection", "amount": 100}}, files, DEPS
        )
        package.update(table="entries", path="/entries")
        worker = Worker(package)
        try:
            print("Starting PostgreSQL", flush=True)
            worker.start(rows)
            project.serve(worker, root.name)
        finally:
            signal.signal(signal.SIGINT, signal.SIG_IGN)
            worker.cleanup()


def watch_parent():
    # Stop on loss of the sandbox process or an explicit close.
    os.read(0, 1)
    os.kill(os.getpid(), signal.SIGINT)


if __name__ == "__main__":
    os.umask(0o077)
    if sys.argv[1:] == ["check"]:
        check()
    else:
        require(len(sys.argv) == 3 and sys.argv[1] == "run")
        root = Path(sys.argv[2]).resolve()
        require(root.parent.name == "apps" and root.is_dir())
        threading.Thread(target=watch_parent, daemon=True).start()
        try:
            launch(root)
        except KeyboardInterrupt:
            pass
