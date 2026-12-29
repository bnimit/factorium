"""Bounded runtime shared by the offline studio and portable projects."""
import io
import json
import secrets
import subprocess
import tarfile
import time
from uuid import uuid4

ENV = {"PATH": "/usr/local/bin:/opt/homebrew/bin:/usr/bin:/bin"}
PG = "postgres@sha256:84962f84a57fd2e6333de040999ad81cb6497e10bbf428579955fec06c5db325"
RUST = "rust@sha256:77237dd363a0b127bb5ef532c2d64c0deb380b738e43a9c4bdac73398d6d0a08"


def canonical(value):
    return json.dumps(
        value,
        sort_keys=True,
        ensure_ascii=False,
        separators=(",", ":"),
        allow_nan=False,
    ).encode()


def require(condition):
    if not condition:
        raise ValueError("Invalid project or data")


def docker(*args, data=b"", timeout=20):
    result = subprocess.run(
        DOCKER + list(args),
        env=ENV,
        input=data,
        capture_output=True,
        timeout=timeout,
    )
    if result.returncode:
        raise RuntimeError("Trial failed during " + args[0] + " " + args[1][:32])
    return result.stdout


def restricted(net, name, image, uid):
    return [
        "run",
        "--rm",
        "--pull=never",
        "--name",
        name,
        "--network",
        net,
        "--user",
        uid,
        "--read-only",
        "--cap-drop=ALL",
        "--security-opt=no-new-privileges",
        "--pids-limit=96",
        "--memory=768m",
        "--memory-swap=768m",
        "--cpus=2",
        "--log-driver=none",
        "--tmpfs",
        "/tmp:rw,exec,nosuid,nodev,size=256m",
    ]


DOCKER = ["docker", "--host", "unix:///var/run/docker.sock"]


def archive(entries):
    buf = io.BytesIO()
    with tarfile.open(fileobj=buf, mode="w") as tar:
        for name, data in sorted(entries.items()):
            require(not name.startswith("/") and ".." not in name.split("/"))
            item = tarfile.TarInfo(name)
            item.size = len(data)
            tar.addfile(item, io.BytesIO(data))
    return buf.getvalue()


def sandbox_limits():
    return [
        "--network=none",
        "--cap-drop=ALL",
        "--security-opt=no-new-privileges",
        "--read-only",
        "--user=65534:65534",
        "--pids-limit=96",
        "--memory=768m",
        "--memory-swap=768m",
        "--cpus=2",
        "--log-driver=none",
        "--tmpfs",
        "/tmp:rw,exec,nosuid,nodev,size=384m",
    ]


class Worker:
    def __init__(self, package):
        self.package = package
        self.table = package.get("table", "entries")
        require(self.table in ("entries", "check_ins", "line_items"))
        self.prefix = "factorium-local-" + uuid4().hex
        self.db = self.prefix + "-db"
        self.api = self.prefix + "-api"

    def run(self, name, script, data=b""):
        return docker("exec", "-i", name, "sh", "-ec", "cd /tmp; " + script, data=data)

    def sql(self, stmt):
        return self.run(
            self.db, "psql -XAtq -v ON_ERROR_STOP=1 -h /tmp -d demo", stmt.encode()
        ).strip()

    def start(self, rows):
        docker("network", "create", "--internal", self.prefix)
        net = json.loads(docker("network", "inspect", self.prefix))[0]
        require(net["Internal"] and net["Driver"] == "bridge")
        for name, image, user, alias in [
            (self.db, PG, "70:70", "db"),
            (self.api, RUST, "65534:65534", "api"),
        ]:
            args = restricted(self.prefix, name, image, user)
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
                "960",
            )
            meta = json.loads(docker("inspect", name))[0]
            require(
                not meta["HostConfig"]["PortBindings"]
                and set(meta["NetworkSettings"]["Networks"]) == {self.prefix}
                and all(m["Type"] == "tmpfs" for m in meta["Mounts"])
            )
        self.run(
            self.db,
            """umask 077
cat > password
initdb -D pg --auth-local=trust --auth-host=scram-sha-256 --pwfile=password >/dev/null
echo 'host demo journal 0.0.0.0/0 scram-sha-256' >> pg/pg_hba.conf
pg_ctl -D pg -l /tmp/log -o "-k /tmp -h '*' -c max_connections=16 -c shared_buffers=16MB" -w start >/dev/null
createdb -h /tmp demo""",
            secrets.token_hex(32).encode(),
        )
        password = secrets.token_hex(32)
        self.sql(
            f"CREATE ROLE journal LOGIN PASSWORD '{password}';"
            + "CREATE ROLE schema_owner NOLOGIN; REVOKE CREATE ON SCHEMA public FROM PUBLIC; GRANT CREATE ON SCHEMA public TO schema_owner;"
            + "BEGIN; SET LOCAL ROLE schema_owner;"
            + self.package["migration"].decode()
            + "\nCOMMIT;"
        )
        tagged = "upgrade" in self.package
        migrating = self.package.get("migrating", False)
        if tagged and not migrating:
            self.upgrade()
        encoded = canonical(rows).hex()
        cols = "(id,label,amount_cents,people)" if self.table == "line_items" else ""
        selection = "id,label,amount_cents,people" if cols else "*"
        self.sql(
            f"INSERT INTO {self.table}{cols} SELECT {selection} FROM json_populate_recordset(NULL::{self.table},"
            f"convert_from(decode('{encoded}','hex'),'UTF8')::json)"
        )
        require(self.rows() == rows)
        if migrating:
            require(tagged and all("tag" not in row for row in rows))
            self.upgrade()
            rows = [row | dict(tag=None) for row in rows]
            require(self.rows() == rows)
        self.run(
            self.api,
            "umask 077; tar --no-same-owner -xf -; chmod 700 api",
            archive(
                {
                    "api": self.package["binary"],
                    "connection": f"postgres://journal:{password}@db/demo?sslmode=disable".encode(),
                }
            ),
        )
        docker(
            "exec", "-d", self.api, "sh", "-ec", "cd /tmp; echo $$ > pid; exec ./api"
        )
        for _ in range(20):
            try:
                status, body = self.request(None)
                if status == 200 and (
                    json.loads(body)["items"] == rows[::-1]
                    if self.table == "line_items"
                    else json.loads(body) == rows[: self.package.get("limit", 366)]
                ):
                    return
            except (ValueError, RuntimeError):
                pass
            time.sleep(0.15)
        raise RuntimeError("Local API failed readiness")

    def upgrade(self):
        require(self.table == "check_ins")
        self.sql(
            "BEGIN; SET LOCAL ROLE schema_owner;\n"
            + self.package["upgrade"].decode()
            + "\nCOMMIT;"
        )
        require(
            self.sql(
                "SELECT count(*) FROM information_schema.columns WHERE table_name='check_ins' AND column_name='tag'"
            )
            == b"1"
        )

    def request(self, body):
        method = "POST" if body is not None else "GET"
        body = body or b""
        request = (
            f"{method} {self.package.get('path','/entries')} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n"
            f"Content-Type: application/json\r\nContent-Length: {len(body)}\r\n\r\n"
        )
        reply = self.run(self.api, "./api relay", request.encode() + body)
        header, body = reply.split(b"\r\n\r\n", 1)
        status = int(header.split()[1])
        require(status in (200, 400, 409, 422, 503))
        if status == 200:
            json.loads(body)
        return status, body

    def count(self):
        return int(self.sql(f"SELECT count(*) FROM {self.table}"))

    def rows(self):
        if self.table == "line_items":
            return json.loads(
                self.sql(
                    "SELECT coalesce(json_agg(to_jsonb(e)-'added' ORDER BY added),'[]') FROM line_items e"
                )
            )
        return json.loads(
            self.sql(
                f"SELECT coalesce(json_agg(e ORDER BY day DESC),'[]') FROM {self.table} e"
            )
        )

    def stop_api(self):
        self.run(self.api, 'kill "$(cat pid)"')

    def cleanup(self):
        # Discover partial startup too. Never remove resources by a shared prefix.
        for name in (self.api, self.db):
            if self.exists("container", name):
                docker("rm", "-f", name)
            require(not self.exists("container", name))
        if self.exists("network", self.prefix):
            docker("network", "rm", self.prefix)
        require(not self.exists("network", self.prefix))

    @staticmethod
    def exists(kind, name):
        args = [
            "ls",
            "--filter",
            "name=" + name,
            "--format",
            "{{.Names}}" if kind == "container" else "{{.Name}}",
        ]
        if kind == "container":
            args.append("-a")
        return name in docker(kind, *args).decode().splitlines()
