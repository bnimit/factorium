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


def starter():
    pins = json.loads((ROOT / "fixtures/local-demo/contract.json").read_bytes())
    files = {}
    for key, name in (("web", "browser-local-v1"), ("starter", "local-web-v1")):
        for path, pin in pins[key].items():
            data = (ROOT / "fixtures/product-starters" / name / path).read_bytes()
            require(project.digest(data) == pin)
            files[path] = data
    return files


def check():
    require(
        (DEPS / "local-vendor").is_dir() and not (DEPS / "local-vendor").is_symlink()
    )
    docker("image", "inspect", project.NODE, project.RUST, project.PG)
    files = starter()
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


def client(files, c, ui):
    """Only trusted template fragments and validated ordinals enter source."""
    fields = c["fields"]
    require(c["schema"] == "collection.v1" and c["migration"] == "001")
    require(2 <= len(fields) <= 6)
    require(set(ui) == {"binding", "headline", "filter", "total"})
    require(ui["binding"] == project.digest(canonical(c)))
    ids = [f"f{i + 1}" for i in range(len(fields))]
    require([f["id"] for f in fields] == ids)
    require(all(f["kind"] in ("text", "number", "date") for f in fields))

    def position(key):
        return -1 if key == "none" else ids.index(key)

    total = position(ui["total"])
    require(total < 0 or fields[total]["kind"] == "number")
    accent = {
        "green": "forest",
        "orange": "ember",
        "violet": "iris",
        "blue": "ocean",
        "pink": "pink",
    }[c["accent"]]
    design = dict(
        title=c["title"],
        description=c["scope"],
        collection=c["populated"],
        action=c["action"],
        loading=c["loading"],
        error=c["error"],
        empty=c["empty"],
        accent=accent,
        layout={"grid": "cards", "list": "list"}[c["layout"]],
        supported=True,
        total=total,
        filter=position(ui["filter"]),
        headline=ids.index(ui["headline"]),
        fields=[dict(f, required=True, options=[]) for f in fields],
    )
    render(files, design)
    files["src/View.tsx"] = (ASSETS / "Collection.tsx").read_bytes()
    files["src/style.css"] += (ASSETS / "collection.css").read_bytes()
    files[
        "src/style.css"
    ] += f"\n.{accent} .record strong {{color:var(--accent)}}\n".encode()
    files["src/view.test.tsx"] += b"""
import { design } from "./design";
for (const f of design.fields) {
  if (!html.includes('type="' + f.kind + '"')) throw Error("Missing input");
}
if (design.filter >= 0 && !html.includes("<select")) throw Error("Missing filter");
"""
    return files


def collection(files, spec):
    require(set(spec) == {"contract", "frontend", "backend"})
    c, ui, db = spec["contract"], spec["frontend"], spec["backend"]
    fields = c["fields"]
    require(set(db) == {"binding", "index", "rules"})
    require(db["binding"] == ui["binding"])
    require(db["rules"] == [{"id": f["id"], "kind": f["kind"]} for f in fields])
    client(files, c, ui)
    # Generate test data as byte arrays. No string from the model becomes Rust.
    sample = ",".join(
        "String::from_utf8(vec!["
        + ",".join(map(str, f["sample"].encode()))
        + "]).unwrap()"
        for f in fields
    )
    app = files["server/src/app.rs"].replace(
        b"s.chars().count() <= 120", b"s.encode_utf16().count() <= 120"
    )
    files["server/src/app.rs"] = (
        app
        + f"""
#[test]
fn contract_example() {{
    let cells = vec![{sample}];
    assert!(valid(&cells));
    for i in 0..cells.len() {{
        let mut invalid = cells.clone();
        invalid[i].clear();
        assert!(!valid(&invalid));
    }}
}}
""".encode()
    )
    migration = "server/migrations/001.sql"
    for i, rule in enumerate(db["rules"], 1):
        limit = {"text": 120, "date": 10, "number": 800}[rule["kind"]]
        files[migration] += (
            f"ALTER TABLE entries ADD CONSTRAINT f{i}_{rule['kind']} "
            f"CHECK (cells[{i}] IS NOT NULL AND length(cells[{i}]) BETWEEN 1 AND {limit});\n"
        ).encode()
    index = (
        -1 if db["index"] == "none" else [f["id"] for f in fields].index(db["index"])
    )
    if index >= 0:
        files[
            migration
        ] += f"CREATE INDEX lookup ON entries ((cells[{index+1}]));\n".encode()
    return files


def fingerprint(files, prefix=""):
    return project.digest(
        canonical(
            {k: project.digest(v) for k, v in files.items() if k.startswith(prefix)}
        )
    )


def assemble(root, identity):
    raw = (root / "spec.json").read_bytes()
    require(project.digest(raw) == identity)
    files = collection(starter(), json.loads(raw))
    save_source(root, files, exact=True)
    print(fingerprint(files), fingerprint(files, "src/"))


def save_source(root, files, *, exact):
    source = root / "source"
    if source.exists():
        require(not source.is_symlink())
        if exact:
            paths = list(source.rglob("*"))
            require(not any(p.is_symlink() for p in paths))
            require(
                {str(p.relative_to(source)) for p in paths if not p.is_dir()}
                == set(files)
            )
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


def launch(root, expected=None):
    print("Checking Docker", flush=True)
    files = check()
    spec = (root / "spec.json").read_bytes()
    require(hashlib.sha256(spec).hexdigest() == root.name)
    design = json.loads(spec)
    print("Generating files", flush=True)
    files = collection(files, design) if "contract" in design else render(files, design)
    if expected is not None:
        require("contract" in design and fingerprint(files) == expected)
        require((root / "source").is_dir())
    save_source(root, files, exact="contract" in design)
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
            if expected is not None:
                require(worker.rows() == rows)
                # Inspect PostgreSQL independently of the HTTP implementation.
                require(
                    len(rows) <= 100
                    and all(
                        len(r["cells"]) == len(design["contract"]["fields"])
                        and r["revision"] > 0
                        for r in rows
                    )
                )
                count = worker.sql("SELECT count(*) FROM entries")
                require(int(count) == len(rows))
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
    elif sys.argv[1:] == ["client"]:
        spec = json.load(sys.stdin)
        files = client(starter(), spec["contract"], spec["frontend"])
        print(fingerprint(files, "src/"))
    elif len(sys.argv) == 4 and sys.argv[1] == "assemble":
        root = Path(sys.argv[2]).resolve()
        require(root.parent.name == "apps" and root.name.startswith(".stage-"))
        assemble(root, sys.argv[3])
    else:
        require(len(sys.argv) in (3, 4) and sys.argv[1] == "run")
        root = Path(sys.argv[2]).resolve()
        require(root.parent.name == "apps" and root.is_dir())
        threading.Thread(target=watch_parent, daemon=True).start()
        try:
            launch(root, sys.argv[3] if len(sys.argv) == 4 else None)
        except KeyboardInterrupt:
            pass
