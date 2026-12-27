"""Offline-only module execution. No transport, models, host mounts or arbitrary scripts."""
import base64
from contextlib import contextmanager
import fcntl
from pathlib import Path
import re
import sqlite3
import subprocess
import tempfile
import time
from uuid import UUID, uuid4

import agent_runner as agent
import product_checks as qa
import product_runner as runner
from product_runner import ENV, canonical, require, sha

ROLES = ("reviewer", "builder", "verifier")
IMAGES = {"builder": runner.POLICY["image"], "verifier": qa.BROWSER}
LIMIT = 16384
LIFETIME = 120


def openssl(args, data=b""):
    proc = subprocess.run(
        ["openssl", *args],
        input=data,
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        env=ENV,
        timeout=5,
    )
    require(proc.returncode == 0)
    return proc.stdout


def key_id(path, public=True):
    return sha(
        openssl(
            [
                "pkey",
                *(["-pubin"] if public else []),
                "-in",
                path,
                "-pubout",
                "-outform",
                "DER",
            ]
        )
    )


def identities(trust):
    require(set(trust) == set(ROLES))
    keys = {role: key_id(trust[role]) for role in ROLES}
    require(len(set(keys.values())) == len(ROLES))
    return keys


def sign(key, payload):
    sig = openssl(["dgst", "-sha256", "-sign", key], canonical(payload))
    return dict(payload=payload, signature=base64.b64encode(sig).decode("ascii"))


def checked(public, record):
    require(isinstance(record, dict) and set(record) == {"payload", "signature"})
    payload = record["payload"]
    require(isinstance(payload, dict) and len(canonical(payload)) <= 8192)
    require(isinstance(record["signature"], str) and len(record["signature"]) <= 1024)
    sig = base64.b64decode(record["signature"], validate=True)
    with tempfile.NamedTemporaryFile() as fp:
        fp.write(sig)
        fp.flush()
        openssl(
            ["dgst", "-sha256", "-verify", public, "-signature", fp.name],
            canonical(payload),
        )
    return payload


def recipe():
    # Bind executable helpers, locked browser dependencies and the shared container policy.
    paths = [
        "tools/creation_worker.py",
        "tools/creation_verifier.py",
        "tools/agent_runner.py",
        "tools/product_runner.py",
        "tools/product_checks.py",
        "apps/console/package-lock.json",
        "apps/console/module-check.mjs",
    ]
    return sha(canonical({path: sha(Path(path).read_bytes()) for path in paths}))


def inventory(trial, run, source, trust, issued=None):
    require(all(isinstance(x, str) and str(UUID(x)) == x for x in [trial, run]))
    issued = int(time.time()) if issued is None else issued
    require(isinstance(issued, int) and not isinstance(issued, bool))
    files = agent.assets(source)
    require(
        all(re.fullmatch(r"[a-z./-]+@sha256:[0-9a-f]{64}", v) for v in IMAGES.values())
    )
    return dict(
        schema="creation.inventory.v1",
        scope="offline",
        trial=trial,
        run=run,
        issued=issued,
        expires=issued + LIFETIME,
        identities=identities(trust),
        images=IMAGES.copy(),
        source=sha(canonical(files)),
        recipe=recipe(),
        limits=dict(
            cpu=2,
            memory_mib=768,
            processes=96,
            tmp_mib=384,
            seconds=18,
            output=LIMIT,
            network="none",
        ),
    )


def authorized(grant, trust, source):
    item = checked(trust["reviewer"], grant)
    require({"issued", "run", "trial"} <= item.keys())
    expected = inventory(item["trial"], item["run"], source, trust, item["issued"])
    require(
        canonical(item) == canonical(expected)
        and item["issued"] <= time.time() < item["expires"]
    )
    return item


def docker(args, data=b"", timeout=8):
    # Suppress ambient Docker CLI proxy settings and auth configuration.
    with tempfile.TemporaryDirectory() as config:
        result = subprocess.run(
            [*runner.DOCKER, "--config", config, *args],
            input=data,
            env=ENV,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            timeout=timeout,
        )
    require(result.returncode == 0)
    return result.stdout


def containers(nonce):
    require(re.fullmatch("[0-9a-f]{32}", nonce))
    ids = (
        docker(
            [
                "ps",
                "-aq",
                "--no-trunc",
                "--filter",
                "label=org.factorium.creation=" + nonce,
                "--filter",
                "name=^/factorium-creation-" + nonce + "$",
            ]
        )
        .decode()
        .split()
    )
    require(len(ids) <= 1 and all(re.fullmatch("[0-9a-f]{64}", i) for i in ids))
    return ids


def destroy(nonce):
    # Never remove by prefix. Both the exact name and private job label must match.
    for cid in containers(nonce):
        docker(["rm", "-f", cid])
    require(not containers(nonce))


# Validate effective isolation inside the image too. Never return environment content.
PREFLIGHT = """test "$(id -u)" = 65534
test ! -e /var/run/docker.sock
test ! -e /run/secrets
test "$(wc -l < /proc/net/route)" -eq 1
for iface in /sys/class/net/*/operstate; do
  case "$iface" in */lo/operstate) continue;; esac
  test "$(cat "$iface")" = down
done
test -z "$(env | grep -Ei 'token|secret|password|api_key|proxy|pilot_' || true)"
test ! -w /etc
test "$(cat /sys/fs/cgroup/pids.max)" -le 96
test "$(cat /sys/fs/cgroup/memory.max)" -le 805306368
"""


def available(stop):
    # A dangling marker also fences the host. Only absence means clear.
    for path in (stop, stop.with_name("QUARANTINE")):
        try:
            path.lstat()
        except FileNotFoundError:
            continue
        return False
    return True


def _execute(nonce, role, entries, expires, stop):
    # Host constructs a new archive from allowlisted values. No caller-supplied tar.
    if role == "builder":
        script = (
            qa.SHELL
            + '\nfor f in app.mjs worker.mjs shell.mjs; do node --check "$f" || exit 1; done\nnode assemble.cjs'
        )
    else:
        require(role == "verifier")
        script = qa.CHROME
    wrapped = (
        "( "
        + PREFLIGHT
        + script
        + "\n) > /tmp/result\ntest $(wc -c </tmp/result) -le "
        + str(LIMIT)
        + " && cat /tmp/result"
    )
    cid = (
        docker(
            [
                "create",
                "-i",
                "--pull=never",
                "--name",
                "factorium-creation-" + nonce,
                "--label",
                "org.factorium.creation=" + nonce,
                *runner.sandbox_limits(),
                "--entrypoint=/usr/bin/timeout",
                IMAGES[role],
                "-k",
                "1",
                "18",
                "env",
                "-i",
                "PATH=/usr/local/bin:/usr/bin:/bin",
                "sh",
                "-ec",
                wrapped,
            ]
        )
        .decode()
        .strip()
    )
    require(containers(nonce) == [cid])
    require(
        docker(
            [
                "inspect",
                "--format",
                "{{.HostConfig.NetworkMode}} {{.HostConfig.ReadonlyRootfs}} {{len .Mounts}}",
                cid,
            ]
        ).strip()
        == b"none true 0"
    )
    # Inspect and create can themselves take time. Never start a stale lease.
    require(time.time() + 26 < expires and available(stop))
    output = docker(["start", "-ai", cid], runner.archive(entries), timeout=26)
    require(len(output) <= LIMIT)
    return output


class Host:
    """One trusted operator directory per role. Fail closed across process crashes."""

    def __init__(self, root, role, key, trust):
        self.root = Path(root)
        require(
            self.root.is_dir()
            and not self.root.is_symlink()
            and self.root.stat().st_mode & 0o077 == 0
        )
        require(role in IMAGES and key_id(key, False) == identities(trust)[role])
        self.role, self.key, self.trust = role, key, trust.copy()

    @contextmanager
    def locked(self):
        # Kernel releases the lock on worker loss. A committed unfinished row
        # blocks all new work until explicit cleanup under this same lock.
        with (self.root / "worker.lock").open("ab") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            db = sqlite3.connect(self.root / "leases.sqlite")
            try:
                db.execute(
                    "CREATE TABLE IF NOT EXISTS leases (job TEXT PRIMARY KEY,nonce TEXT NOT NULL UNIQUE,lease TEXT NOT NULL,receipt BLOB)"
                )
                yield db
            finally:
                db.close()

    def finish(self, db, job, nonce, lease, status):
        destroy(nonce)
        cleanup = sign(
            self.key,
            dict(
                schema="creation.cleanup.v1",
                job=job,
                lease=lease,
                role=self.role,
                nonce=nonce,
                status=status,
                removed=True,
                at=int(time.time()),
            ),
        )
        db.execute(
            "UPDATE leases SET receipt=? WHERE job=? AND receipt IS NULL",
            (canonical(cleanup), job),
        )
        db.commit()
        return cleanup

    def recover(self):
        with self.locked() as db:
            pending = db.execute(
                "SELECT job,nonce,lease FROM leases WHERE receipt IS NULL"
            ).fetchall()
            return [
                self.finish(db, job, nonce, lease, "interrupted")
                for job, nonce, lease in pending
            ]

    def _run(self, item, entries):
        require(
            item["identities"] == identities(self.trust)
            and key_id(self.key, False) == item["identities"][self.role]
        )
        require(item["recipe"] == recipe())
        job = sha(canonical([item["trial"], item["run"], self.role]))
        nonce = uuid4().hex
        with self.locked() as db:
            stop = self.root / "STOP"
            require(available(stop))
            require(
                not db.execute(
                    "SELECT 1 FROM leases WHERE job=? OR receipt IS NULL", (job,)
                ).fetchone()
            )
            require(
                item["issued"] <= time.time() and time.time() + 30 < item["expires"]
            )
            lease = sha(canonical(item))
            db.execute("INSERT INTO leases VALUES(?,?,?,NULL)", (job, nonce, lease))
            db.commit()
            status = "failed"
            try:
                output = _execute(nonce, self.role, entries, item["expires"], stop)
                require(available(stop))
                status = "completed"
            finally:
                cleanup = self.finish(db, job, nonce, lease, status)
            require(available(stop) and time.time() < item["expires"])
            return output, cleanup


def receipt(host, item, cleanup, distribution, **fields):
    return sign(
        host.key,
        dict(
            schema="creation.receipt.v1",
            role=host.role,
            lease=sha(canonical(item)),
            distribution=distribution,
            cleanup=cleanup,
            **fields,
        ),
    )


def validate(record, role, item, trust, distribution, **fields):
    p = checked(trust[role], record)
    cleanup = p.get("cleanup")
    c = checked(trust[role], cleanup)
    require(
        c.get("job") == sha(canonical([item["trial"], item["run"], role]))
        and c.get("role") == role
        and c.get("lease") == sha(canonical(item))
    )
    require(
        c.get("schema") == "creation.cleanup.v1"
        and c.get("status") == "completed"
        and c.get("removed") is True
    )
    require(
        (isinstance(c.get("at"), int) and not isinstance(c.get("at"), bool))
        and item["issued"] <= c["at"] < item["expires"]
    )
    require(
        set(c) == {"job", "lease", "role", "schema", "status", "removed", "at", "nonce"}
    )
    require(isinstance(c["nonce"], str) and re.fullmatch("[a-f0-9]{32}", c["nonce"]))
    expected = dict(
        schema="creation.receipt.v1",
        role=role,
        lease=sha(canonical(item)),
        distribution=distribution,
        cleanup=cleanup,
        **fields,
    )
    require(canonical(p) == canonical(expected))


def build(host, grant, source):
    require(host.role == "builder")
    item = authorized(grant, host.trust, source)
    files = agent.assets(source)
    entries = {name: text.encode() for name, text in files.items()}
    entries["assemble.cjs"] = agent.ASSEMBLE
    require(sha(canonical(files)) == item["source"])
    output, cleanup = host._run(item, entries)
    require(output == item["source"].encode())
    return dict(files=files, build=receipt(host, item, cleanup, item["source"]))
