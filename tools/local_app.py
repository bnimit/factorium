"""Owner-only loopback workspace and short-lived app preview. No provider bindings."""
import fcntl
import hashlib
import hmac
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import mimetypes
import os
from pathlib import Path
import secrets
import signal
import sys
import threading
import time

from local_worker import Worker, build, helper
from product_runner import canonical, require

WEEK = 7 * 86400
ROOT = Path(".factorium/local-app")
DIST = Path("apps/console/dist")
SHELL = b"""<!doctype html><html lang="en" data-demo="local"><head>
<meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Local creator workspace</title><link rel="stylesheet" href="/products.css"></head>
<body><div id="root"></div><script src="/products.js" defer></script></body></html>"""


def write_private(path, data):
    tmp = path.with_suffix(".pending")
    with open(tmp, "wb", opener=lambda p, f: os.open(p, f | os.O_NOFOLLOW, 0o600)) as f:
        f.write(data)
        f.flush()
        os.fsync(f.fileno())
    os.replace(tmp, path)


class Store:
    def __init__(self, root, tree):
        root.mkdir(mode=0o700, parents=True, exist_ok=True)
        require(
            not root.is_symlink()
            and root.stat().st_uid == os.getuid()
            and not root.stat().st_mode & 0o077
        )
        self.lock = (root / "owner.lock").open("a")
        fcntl.flock(self.lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        self.key = root / "journal.key"
        self.snapshot = root / "journal.sealed"
        self.dirty = root / "unconfirmed"
        self.context = hashlib.sha256(
            canonical(["local-web-v1", os.getuid(), "journal", tree])
        ).digest()
        self.expires = 0
        self.version = 0
        # Recover the original retention deadline even if nobody opens the app.
        if self.snapshot.exists() or self.key.exists():
            try:
                self.expires = self.bundle()["until"]
            except Exception:
                if not self.dirty.exists():
                    write_private(self.dirty, b"snapshot")
        self.expire()

    def bundle(self):
        require(self.snapshot.is_file() and not self.snapshot.is_symlink())
        data = json.loads(self.crypt("restore", self.snapshot.read_bytes()))
        require(data["schema"] == 1 and data["version"] > 0)
        return data

    def expire(self):
        if (
            self.snapshot.exists()
            and time.time() >= self.snapshot.stat().st_mtime + WEEK
        ):
            self.delete()
        if self.expires and time.time() >= self.expires:
            self.delete()

    def crypt(self, mode, data):
        require(self.key.stat().st_mode & 0o077 == 0 and not self.key.is_symlink())
        key = self.key.read_bytes()
        require(len(key) == 32)
        return helper(mode, key + self.context + data)

    def restore(self):
        self.expire()
        require(not self.dirty.exists())
        if not self.snapshot.exists():
            require(not self.key.exists())
            self.expires = int(time.time()) + WEEK
            self.version = 0
            return []
        bundle = self.bundle()
        self.expires = bundle["until"]
        if time.time() >= self.expires:
            self.delete()
            return self.restore()
        self.version = bundle["version"]
        return bundle["rows"]

    def save(self, rows):
        require(time.time() < self.expires)
        if not self.key.exists():
            require(not self.snapshot.exists())
            write_private(self.key, secrets.token_bytes(32))
        self.version += 1
        payload = canonical(
            dict(schema=1, version=self.version, until=self.expires, rows=rows)
        )
        sealed = self.crypt("seal", payload)
        write_private(self.snapshot, sealed)
        require(self.crypt("restore", self.snapshot.read_bytes()) == payload)

    def delete(self):
        for path in [self.key, self.snapshot, self.key.with_suffix(".pending")]:
            path.unlink(missing_ok=True)
        self.expires = 0
        self.version = 0


class Workspace:
    def __init__(self, root, package):
        self.store = Store(root, package["tree"])
        self.package = package
        self.lock = threading.RLock()
        self.worker = None
        self.until = 0
        self.owner = secrets.token_urlsafe(32)
        self.ticket = None
        self.control = self.server(False)
        self.preview = self.server(True)
        self.link = self.control.origin + "/#" + self.owner
        self.stop = threading.Event()

    def server(self, preview):
        workspace = self

        class Handler(BaseHTTPRequestHandler):
            def log_message(self, *args):
                pass

            def reply(self, code, data=b"", mime="application/json"):
                self.send_response(code)
                self.send_header("Cache-Control", "no-store")
                self.send_header("Content-Type", mime)
                self.send_header("Content-Length", str(len(data)))
                self.send_header("X-Content-Type-Options", "nosniff")
                self.send_header("Referrer-Policy", "no-referrer")
                self.send_header(
                    "Content-Security-Policy",
                    "default-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'; object-src 'none'",
                )
                self.end_headers()
                self.wfile.write(data)

            def do_GET(self):
                self.connection.settimeout(10)
                if (
                    "http://" + self.headers.get("Host", "") != self.server.origin
                    or self.headers.get("Origin", self.server.origin)
                    != self.server.origin
                ):
                    return self.reply(403)
                path = self.path
                post = self.command == "POST"
                if not post:
                    if preview:
                        name = "/index.html" if path == "/" else path
                        assets = workspace.package["assets"]
                        if name in assets:
                            return self.reply(
                                200,
                                assets[name],
                                mimetypes.guess_type(name)[0]
                                or "application/octet-stream",
                            )
                    elif path == "/":
                        return self.reply(200, SHELL, "text/html")
                    elif path in ("/products.js", "/products.css"):
                        return self.reply(
                            200,
                            (DIST / path[1:]).read_bytes(),
                            mimetypes.guess_type(path)[0],
                        )
                body = None
                if post:
                    length = self.headers.get("Content-Length", "")
                    if not length.isdecimal() or len(length) > 4 or int(length) > 4096:
                        return self.reply(400)
                    body = self.rfile.read(int(length))
                    if len(body) != int(length):
                        return self.reply(400)
                with workspace.lock:
                    try:
                        workspace.tick()
                        token = workspace.ticket if preview else workspace.owner
                        if not token or not secrets.compare_digest(
                            self.headers.get("Authorization", ""), "Bearer " + token
                        ):
                            return self.reply(403)
                        if preview and path == workspace.package.get(
                            "path", "/entries"
                        ):
                            return self.reply(*workspace.forward(body))
                        if not preview:
                            if post and path == "/open" and not workspace.worker:
                                workspace.open()
                            elif post and path == "/close":
                                workspace.close()
                            elif post and path == "/delete" and not workspace.worker:
                                workspace.delete()
                            elif post or path != "/status":
                                return self.reply(409 if post else 404)
                            return self.reply(200, canonical(workspace.status()))
                        return self.reply(404)
                    except (BrokenPipeError, ConnectionResetError):
                        return
                    except Exception:
                        return self.reply(503)

            do_POST = do_GET

        server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        server.origin = "http://127.0.0.1:" + str(server.server_port)
        return server

    def __enter__(self):
        for server in (self.control, self.preview):
            threading.Thread(target=server.serve_forever, daemon=True).start()
        return self

    @property
    def app_link(self):
        return self.preview.origin + "/#" + self.ticket if self.ticket else None

    def status(self):
        return dict(
            url=self.app_link,
            remaining=max(0, int(self.until - time.monotonic())),
            saved=self.store.snapshot.exists(),
            blocked=not self.worker and self.store.dirty.exists(),
        )

    def open(self):
        with self.lock:
            require(not self.worker and not self.store.dirty.exists())
            worker = Worker(self.package)
            try:
                rows = self.store.restore()
            except Exception:
                write_private(self.store.dirty, b"snapshot")
                raise
            write_private(self.store.dirty, worker.prefix.encode())
            try:
                worker.start(rows)
            except Exception:
                worker.cleanup()
                # No request has been accepted. Permit retry only after verified cleanup.
                self.store.dirty.unlink()
                raise
            self.worker = worker
            self.ticket = hmac.digest(
                self.owner.encode(),
                self.store.context + secrets.token_bytes(32),
                "sha256",
            ).hex()
            self.until = time.monotonic() + min(900, self.store.expires - time.time())

    def forward(self, body):
        worker = self.worker
        guard = self.package.get("guard")
        if guard and not guard():
            self.close()
            return 403, b""
        status, data = worker.request(body)
        if body is not None and status == 200:
            try:
                rows = worker.rows()
                self.store.save(rows)
                if checkpoint := self.package.get("checkpoint"):
                    checkpoint(rows)
            except Exception:
                self.close()
                raise
        require(time.monotonic() < self.until)
        return status, data

    def close(self):
        with self.lock:
            self.ticket = None
            self.until = 0
            worker, self.worker = self.worker, None
            if worker:
                try:
                    if time.time() < self.store.expires:
                        self.store.save(worker.rows())
                    else:
                        self.store.delete()
                finally:
                    worker.cleanup()
                self.store.dirty.unlink()

    def delete(self):
        require(not self.worker)
        if self.store.dirty.exists():
            import re

            prefix = self.store.dirty.read_text()
            if prefix != "snapshot":
                require(re.fullmatch("factorium-local-[a-f0-9]{32}", prefix))
                require(
                    not Worker.exists("network", prefix)
                    and not any(
                        Worker.exists("container", prefix + suffix)
                        for suffix in ("-db", "-api")
                    )
                )
            self.store.dirty.unlink()
        self.store.delete()

    def tick(self):
        if self.worker and (
            time.monotonic() >= self.until or time.time() >= self.store.expires
        ):
            self.close()
        self.store.expire()

    def __exit__(self, *exc):
        for server in (self.control, self.preview):
            server.shutdown()
            server.server_close()
        try:
            self.close()
        finally:
            self.store.lock.close()


def main():
    os.umask(0o077)
    if not (DIST / "products.js").is_file():
        sys.exit("Build the console first with npm --prefix apps/console run build.")
    print("Building the offline example…", flush=True)
    try:
        package = build()
    except Exception:
        sys.exit(
            "Build unavailable. Start Docker Desktop, check the pinned images and run the setup in docs/products.md."
        )
    with Workspace(ROOT, package) as demo:
        signal.signal(signal.SIGTERM, lambda *_: demo.stop.set())
        signal.signal(signal.SIGINT, lambda *_: demo.stop.set())
        print("Private creator link (keep local):", demo.link, flush=True)
        while not demo.stop.wait(0.5):
            with demo.lock:
                demo.tick()


if __name__ == "__main__":
    main()
