"""Standalone project launcher, format 1."""
import argparse
import base64
import fcntl
import hashlib
import json
import mimetypes
import os
import platform
import secrets
import signal
import time
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

from local_runtime import (
    Worker,
    PG,
    RUST,
    archive,
    canonical,
    docker,
    require,
    sandbox_limits,
)

DATA = Path(".data")
STORE = DATA / "current.json"
NODE = "node@sha256:83d923b3c7447fd998cbada9d918d67f64efc7375a104f4ce681f0e8cd496400"


def digest(data):
    return hashlib.sha256(data).hexdigest()


def verify():
    m = json.loads(Path("manifest.json").read_bytes())
    require(m["format"] == 1 and m["images"] == [NODE, RUST, PG])
    for name, pin in m["files"].items():
        path = Path(name)
        require(path.resolve().is_relative_to(Path.cwd()) and not path.is_symlink())
        require(digest(path.read_bytes()) == pin)
    paths = {
        p: h
        for p, h in m["files"].items()
        if p
        not in {
            "README.md",
            "project.py",
            "seed.json",
            "local_runtime.py",
            "LICENSE.txt",
        }
    }
    require(digest(canonical(paths)) == m["tree"])
    require("src/style.css" in paths and "server/migrations/001.sql" in paths)
    require(("server/migrations/002.sql" in paths) == bool(m["app"].get("tags")))
    return m, {name: Path(name).read_bytes() for name in paths}


def locked_cache(dep, source):
    cache = dep / "product-cache"
    arch = {"arm64": "arm64", "aarch64": "arm64", "x86_64": "x64"}[platform.machine()]
    entries = {}
    for name, p in json.loads(source["package-lock.json"])["packages"].items():
        if (
            not name
            or "linux" not in p.get("os", ["linux"])
            or arch not in p.get("cpu", [arch])
            or "musl" not in p.get("libc", ["musl"])
        ):
            continue
        algo, value = p["integrity"].split("-", 1)
        require(algo == "sha512")
        pin = base64.b64decode(value, validate=True).hex()
        key = Path("_cacache/content-v2/sha512") / pin[:2] / pin[2:4] / pin[4:]
        data = (cache / key).read_bytes()
        require(hashlib.sha512(data).hexdigest() == pin)
        entries["cache/" + str(key)] = data
    return entries


def compile_in(image, inputs, script):
    limits = [s.replace("768m", "1536m") for s in sandbox_limits()]
    limits[-1] = "/tmp:rw,exec,nosuid,nodev,size=1024m"
    return docker(
        "run",
        "--rm",
        "-i",
        "--pull=never",
        *limits,
        "--entrypoint=/usr/bin/timeout",
        image,
        "-k",
        "1",
        "115",
        "sh",
        "-ec",
        "export HOME=/tmp/home npm_config_cache=/tmp/cache\ncd /tmp\ntar --no-same-owner -xf -\ncd app\n"
        + script,
        data=archive(inputs),
        timeout=120,
    )


def build(m, files, dep):
    web = {"app/" + p: v for p, v in files.items() if not p.startswith("server/")}
    assets = compile_in(
        NODE,
        web | locked_cache(dep, files),
        """npm ci --offline --ignore-scripts --no-fund --no-audit >&2
node node_modules/typescript/bin/tsc --noEmit >&2
node node_modules/esbuild/bin/esbuild src/view.test.tsx --platform=node --format=esm --packages=external --bundle --outfile=view.mjs >&2
node view.mjs >&2
node node_modules/vite/bin/vite.js build >&2
node -e 'const fs=require("fs");console.log(JSON.stringify(Object.fromEntries(fs.readdirSync("dist",{recursive:true}).filter(f=>fs.statSync("dist/"+f).isFile()).map(f=>["/"+f,fs.readFileSync("dist/"+f).toString("base64")]))))'
""",
    )
    vendor = dep / "local-vendor"
    require(vendor.is_dir() and not vendor.is_symlink())
    api = {
        "vendor/" + f.relative_to(vendor).as_posix(): f.read_bytes()
        for f in vendor.rglob("*")
        if f.is_file() and not f.is_symlink()
    }
    api.update({"app/" + p[7:]: v for p, v in files.items() if p.startswith("server/")})
    binary = compile_in(
        RUST,
        api,
        """export CARGO_HOME=/tmp/cargo CARGO_BUILD_JOBS=2
mkdir .cargo
printf '%s\\n' '[source.crates-io]' 'replace-with="vendor"' '[source.vendor]' 'directory="/tmp/vendor"' > .cargo/config.toml
cargo test --offline --locked >&2
cargo build --offline --locked >&2
cat target/debug/local-web
""",
    )
    journal = m["app"]["kind"] == "journal"
    package = dict(
        binary=binary,
        assets={
            k: base64.b64decode(v, validate=True) for k, v in json.loads(assets).items()
        },
        table="check_ins" if journal else "line_items",
        path="/entries" if journal else "/items",
        migration=files["server/migrations/001.sql"],
        limit=m["app"]["amount"],
    )
    if m["app"].get("tags"):
        package["upgrade"] = files["server/migrations/002.sql"]
    return package


def write(path, data):
    with path.open("xb") as f:
        f.write(data)
        f.flush()
        os.fsync(f.fileno())


def checkpoint(tree, rows):
    payload = {"tree": tree, "rows": rows}
    pending = DATA / secrets.token_hex(16)
    write(pending, canonical(payload | {"digest": digest(canonical(payload))}))
    os.replace(pending, STORE)


def read(path, tree):
    require(not path.is_symlink() and path.stat().st_size <= 500000)
    payload = json.loads(path.read_bytes())
    checksum = payload.pop("digest")
    require(
        digest(canonical(payload)) == checksum
        and payload["tree"] == tree
        and isinstance(payload["rows"], list)
    )
    return payload["rows"]


def serve(runtime, tree):
    token = secrets.token_hex(32)
    package = runtime.package

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def reply(self, status, body=b"", mime="application/json"):
            self.send_response(status)
            self.send_header("Cache-Control", "no-store")
            self.send_header("Content-Type", mime)
            self.send_header("Content-Length", str(len(body)))
            self.send_header(
                "Content-Security-Policy",
                "default-src 'self'; frame-ancestors 'none'; base-uri 'none'; object-src 'none'",
            )
            self.send_header("Referrer-Policy", "no-referrer")
            self.end_headers()
            self.wfile.write(body)

        def do_GET(self):
            if (
                "http://" + self.headers.get("Host", "") != origin
                or self.headers.get("Origin", origin) != origin
            ):
                return self.reply(403)
            path = "/index.html" if self.path == "/" else self.path
            if self.command == "GET" and path in package["assets"]:
                return self.reply(
                    200,
                    package["assets"][path],
                    mimetypes.guess_type(path)[0] or "application/octet-stream",
                )
            if path != package["path"] or not secrets.compare_digest(
                self.headers.get("Authorization", ""), "Bearer " + token
            ):
                return self.reply(403)
            data = None
            if self.command == "POST":
                size = self.headers.get("Content-Length", "")
                if not size.isdecimal() or len(size) > 4 or not 0 < int(size) <= 4096:
                    return self.reply(400)
                data = self.rfile.read(int(size))
                if len(data) != int(size):
                    return self.reply(400)
            try:
                status, result = runtime.request(data)
                if status == 200 and data is not None:
                    checkpoint(tree, runtime.rows())
            except Exception:
                server.failed = True
                return self.reply(503)
            self.reply(status, result)

        do_POST = do_GET

    class Loopback(HTTPServer):
        def get_request(self):
            sock, addr = super().get_request()
            sock.settimeout(5)
            return sock, addr

    with Loopback(("127.0.0.1", 0), Handler) as server:
        server.timeout = 1
        server.failed = False
        origin = "http://127.0.0.1:" + str(server.server_port)
        until = time.monotonic() + 900
        print(origin + "/#" + token, flush=True)
        while not server.failed and time.monotonic() < until:
            server.handle_request()
        require(not server.failed)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("command", choices=["run", "backup", "restore"])
    parser.add_argument("path", type=Path)
    args = parser.parse_args()
    os.umask(0o077)
    m, files = verify()
    tree = m["tree"]
    DATA.mkdir(mode=0o700, exist_ok=True)
    require(
        not DATA.is_symlink()
        and DATA.stat().st_uid == os.getuid()
        and not DATA.stat().st_mode & 0o077
    )
    with (DATA / "lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        if args.command == "backup":
            read(STORE, tree)
            write(args.path, STORE.read_bytes())
            return
        if args.command == "restore":
            rows = read(args.path, tree)
            if STORE.exists():
                write(
                    DATA / ("previous-" + secrets.token_hex(8) + ".json"),
                    STORE.read_bytes(),
                )
            checkpoint(tree, rows)
            return
        rows = read(STORE, tree) if STORE.exists() else []
        runtime = Worker(build(m, files, args.path))
        try:
            runtime.start(rows)
            serve(runtime, tree)
        finally:
            runtime.cleanup()


if __name__ == "__main__":
    signal.signal(signal.SIGTERM, signal.default_int_handler)
    try:
        main()
    except KeyboardInterrupt:
        pass
