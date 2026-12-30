"""Offline full-stack worker. No provider connection or workspace credentials."""
import contextlib
import json
from http.server import ThreadingHTTPServer
import os
from pathlib import Path
import re
import queue
import secrets
import signal
import subprocess
import sys
import tempfile
import threading
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
sys.path.insert(0, str(HERE))
if not (HERE / "project.py").exists():
    sys.path.insert(1, str(ROOT / "fixtures/local-build/portable"))
from local_runtime import (  # noqa: E402
    Worker,
    DOCKER,
    ENV,
    PG,
    RUST,
    restricted,
    docker,
    archive,
    canonical,
    require,
)
import project  # noqa: E402


def tables(migration):
    names = []
    require(
        len(migration) <= 12000
        and not any(x in migration for x in ("\\", "--", "/*", "$", ":"))
    )
    for stmt in migration.split(";"):
        stmt = stmt.strip()
        if not stmt:
            continue
        match = re.fullmatch(
            r"(?i:CREATE TABLE) ([a-z][a-z0-9_]{0,47})\s*\(.+\)", stmt, re.S
        )
        if match:
            names.append(match[1])
        else:
            require(
                bool(
                    re.fullmatch(
                        r"(?is)CREATE (UNIQUE )?INDEX [a-z0-9_]+ ON [a-z0-9_]+\s*\(.+",
                        stmt,
                    )
                )
            )
    require(0 < len(names) <= 16 and len(set(names)) == len(names))
    return names


def starter():
    files = {}
    pins = json.loads((ROOT / "fixtures/local-demo/contract.json").read_bytes())
    for key, name in (("web", "browser-local-v1"), ("starter", "local-web-v1")):
        for path, pin in pins[key].items():
            if path not in ("src/main.tsx", "ci.sh", "imports.mjs"):
                data = (ROOT / "fixtures/product-starters" / name / path).read_bytes()
                require(project.digest(data) == pin)
                files[path] = data
    files["src/transport.ts"] = (
        ROOT / "fixtures/workspace-web/transport.ts"
    ).read_bytes()
    return files


def sources(tree):
    files = starter()
    for key, value in tree.items():
        require(
            key not in files
            and re.fullmatch(
                r"(src/[a-zA-Z0-9_.-]+\.(tsx?|css)|server/src/[a-zA-Z0-9_.-]+\.rs|server/migrations/001.sql)",
                key,
            )
        )
        files[key] = value.encode()
    return files


class App(Worker):
    def __init__(self, package):
        super().__init__(package)
        self.names = tables(package["migration"].decode())
        self.package["path"] = "/entries"

    def rows(self):
        result = []
        for name in self.names:
            data = self.sql(
                f"SELECT coalesce(json_agg(t ORDER BY to_jsonb(t)::text),'[]') FROM {name} t"
            )
            result.append([name, json.loads(data)])
        require(len(canonical(result)) < 400000)
        return result

    def start(self, rows):
        docker("network", "create", "--internal", self.prefix)
        require(json.loads(docker("network", "inspect", self.prefix))[0]["Internal"])
        for name, image, uid, alias in [
            (self.db, PG, "70:70", "db"),
            (self.api, RUST, "65534:65534", "api"),
        ]:
            args = restricted(self.prefix, name, image, uid)
            if name == self.db:
                args += [
                    "--tmpfs",
                    "/var/lib/postgresql/data:rw,noexec,nosuid,nodev,size=1m",
                ]
            docker(
                *args,
                "--network-alias",
                alias,
                "-d",
                "--entrypoint",
                "sleep",
                image,
                "1020",
            )
            meta = json.loads(docker("inspect", name))[0]
            require(
                not meta["HostConfig"]["PortBindings"]
                and all(m["Type"] == "tmpfs" for m in meta["Mounts"])
            )
        self.run(
            self.db,
            """umask 077
cat > password
initdb -D pg --auth-local=trust --auth-host=scram-sha-256 --pwfile=password >/dev/null
echo "host demo journal 0.0.0.0/0 scram-sha-256" >> pg/pg_hba.conf
pg_ctl -D pg -l /tmp/log -o "-k /tmp -h '*' -c max_connections=16 -c shared_buffers=16MB" -w start >/dev/null
createdb -h /tmp demo""",
            secrets.token_hex(32).encode(),
        )
        pwd = secrets.token_hex(32)
        self.sql(
            f"CREATE ROLE journal LOGIN PASSWORD '{pwd}'; CREATE ROLE builder LOGIN; GRANT CREATE ON SCHEMA public TO builder;"
        )
        # The schema connection has no database administration rights.
        self.run(
            self.db,
            "psql -U builder -XAtq -v ON_ERROR_STOP=1 -h /tmp -d demo",
            self.package["migration"]
            + b"\nGRANT SELECT,INSERT,UPDATE,DELETE ON ALL TABLES IN SCHEMA public TO journal;",
        )
        if rows:
            require([row[0] for row in rows] == self.names[: len(rows)])
            for name, data in rows:
                payload = canonical(data).hex()
                self.sql(
                    f"INSERT INTO {name} SELECT * FROM json_populate_recordset(NULL::{name},convert_from(decode('{payload}','hex'),'UTF8')::json)"
                )
            require(self.rows()[: len(rows)] == rows)
        self.run(
            self.api,
            "umask 077; tar --no-same-owner -xf -; chmod 700 api",
            archive(
                {
                    "api": self.package["binary"],
                    "connection": f"postgres://journal:{pwd}@db/demo?sslmode=disable".encode(),
                }
            ),
        )
        docker("exec", "-d", self.api, "sh", "-ec", "cd /tmp; exec ./api")
        for _ in range(30):
            try:
                if self.request(None)[0] == 200:
                    return
            except (ValueError, RuntimeError):
                pass
            time.sleep(0.15)
        raise RuntimeError("readiness")


@contextlib.contextmanager
def running(package, rows):
    app = App(package)
    try:
        app.start(rows)
        yield app
    finally:
        app.cleanup()


def compiler_location(stderr, web):
    # Send only a recognized tool diagnostic code and relative project location.
    source = stderr[-32768:].decode("utf8", "replace")
    if web:
        hit = re.search(
            r"(?m)^(src/[\w.-]+\.tsx?)\((\d{1,6}),(\d{1,6})\): error (TS\d{4,5})",
            source,
        )
        if hit:
            return dict(
                operation="frontend",
                file=hit[1],
                line=int(hit[2]),
                column=int(hit[3]),
                code=hit[4],
            )
    else:
        hit = re.search(
            r"(?m)^error(?:\[(E\d{4})\])?:[^\n]*\n\s*--> (src/[\w.-]+\.rs):(\d{1,6}):(\d{1,6})",
            source,
        )
        if hit:
            return dict(
                operation="backend",
                file="server/" + hit[2],
                line=int(hit[3]),
                column=int(hit[4]),
                code=hit[1] or "syntax",
            )
    return None


class CompilationError(RuntimeError):
    pass


def compile_container(*args, data, timeout):
    require(args[:2] == ("run", "--rm") and "--network=none" in args)
    name = "factorium-compile-" + secrets.token_hex(12)
    try:
        result = subprocess.run(
            DOCKER + ["run", "--name", name, *args[1:]],
            env=ENV,
            input=data,
            timeout=timeout,
            capture_output=True,
        )
    except (KeyboardInterrupt, subprocess.TimeoutExpired):
        with contextlib.suppress(RuntimeError):
            docker("rm", "-f", name)
        raise
    if result.returncode:
        problem = compiler_location(result.stderr, project.NODE in args)
        if problem:
            raise CompilationError(problem)
        raise RuntimeError("Build unavailable")
    return result.stdout


def build(files, deps):
    tables(files["server/migrations/001.sql"].decode())
    original = project.docker
    project.docker = compile_container
    try:
        package = project.build(
            {"app": {"kind": "collection", "amount": 100}}, files, deps
        )
    finally:
        project.docker = original
    package.update(table="entries", path="/entries")
    return package


def verify(data):
    stage = "build"
    try:
        files = sources(data["files"])
        package = build(files, ROOT / ".factorium")
        stage = "migration"
        if data.get("rows"):
            with running(package, data["rows"]) as migrated:
                require(migrated.rows()[: len(data["rows"])] == data["rows"])
        stage = "startup"
        with running(package, []) as app:
            before = app.rows()
            stage = "browser"
            checks = browser(app, data)
            if "failure" in checks:
                return dict(passed=False, tree=data["tree"], stage="browser", **checks)
            rows = app.rows()
            require(before != rows)
            public = app.request(None)
        stage = "restart"
        with running(package, rows) as app:
            require(app.request(None) == public and app.rows() == rows)
        return {
            "passed": True,
            "checks": checks,
            "restart": True,
            "tree": data["tree"],
            "rows": sum(len(r[1]) for r in rows),
        }
    except CompilationError as error:
        return dict(
            passed=False, stage="compiler", failure=error.args[0], tree=data["tree"]
        )
    except (
        RuntimeError,
        ValueError,
        KeyError,
        subprocess.SubprocessError,
        OSError,
    ) as error:
        return {
            "passed": False,
            "stage": stage,
            "problem": type(error).__name__,
            "tree": data["tree"],
        }


def browser(app, data):
    # Browser requests use the same loopback relay as the standalone preview.
    with tempfile.TemporaryDirectory() as dest:
        project.DATA = Path(dest)
        project.STORE = project.DATA / "current.json"
        result = []

        def run_check(url):
            try:
                launch(url)
            except (subprocess.SubprocessError, OSError):
                result.append(subprocess.CompletedProcess([], 1))

        def launch(url):
            result.append(
                subprocess.run(
                    [
                        "node",
                        str(
                            HERE / "workspace-test.mjs"
                            if (HERE / "workspace-test.mjs").is_file()
                            else ROOT / "apps/console/workspace-test.mjs"
                        ),
                    ],
                    input=canonical({"url": url, "checks": data["checks"]}),
                    capture_output=True,
                    timeout=90,
                )
            )

        # Pass the lease directly to the verifier. Never emit a private URL in logs.
        class Capture:
            def write(self, value):
                if value.startswith("http"):
                    thread = threading.Thread(
                        target=run_check, args=(value,), daemon=True
                    )
                    thread.start()

            def flush(self):
                pass

        original = project.HTTPServer

        class VerifyServer(ThreadingHTTPServer):
            def handle_request(self):
                if result:
                    raise StopIteration
                super().handle_request()

        project.HTTPServer = VerifyServer
        try:
            with contextlib.redirect_stdout(Capture()), contextlib.suppress(
                StopIteration
            ):
                project.serve(app, data["tree"])
        finally:
            project.HTTPServer = original
        require(len(result) == 1 and result[0].returncode == 0)
        report = json.loads(result[0].stdout)
        require("failure" in report or report["completed"] == len(data["checks"]) > 0)
        return report


def confirm_snapshot(rows, output, acks):
    encoded = canonical({"snapshot": rows})
    require(len(encoded) <= 125000)
    print(encoded.decode(), file=output, flush=True)
    require(acks.get(timeout=5) == "saved")


def preview():
    data = json.loads(sys.stdin.readline())

    acks = queue.Queue()

    def closed():
        for ack in sys.stdin:
            acks.put(ack.strip())
        acks.put("closed")
        os.kill(os.getpid(), signal.SIGINT)

    threading.Thread(target=closed, daemon=True).start()

    def snapshot(tree, rows):
        confirm_snapshot(rows, sys.stdout, acks)

    project.checkpoint = snapshot
    with running(
        build(sources(data["files"]), ROOT / ".factorium"), data["rows"]
    ) as app:
        project.serve(app, data["tree"])


if __name__ == "__main__":
    os.umask(0o077)
    signal.signal(signal.SIGTERM, signal.default_int_handler)
    if sys.argv[1:] == ["preview"]:
        try:
            preview()
        except KeyboardInterrupt:
            pass
    else:
        data = json.loads(sys.stdin.readline())

        def cancel():
            if os.read(0, 5).strip() in (b"stop", b""):
                os.kill(os.getpid(), signal.SIGINT)

        if data.get("controlled"):
            threading.Thread(target=cancel, daemon=True).start()
        try:
            print(json.dumps(verify(data)))
        except KeyboardInterrupt:
            pass
