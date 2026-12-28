"""Ephemeral service verification only. No shared databases or published ports."""
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path
import secrets
import subprocess
from uuid import uuid4

import product_checks as checks
import product_runner as runner
from product_runner import require

POSTGRES = (
    "postgres@sha256:8b91ad9fee480dd9c050dd82285299bd6922db2a7cf19afb00fdb936ec561ce5"
)
RUST = "rust@sha256:77237dd363a0b127bb5ef532c2d64c0deb380b738e43a9c4bdac73398d6d0a08"
UI = b"""import React from "react";
import {createRoot} from "react-dom/client";
function Slots(){
 const [token,auth]=React.useState(""),[result,show]=React.useState("");
 return <section><label>Trial identity<input type="password" onChange={e=>auth(e.target.value)}/></label>
 <button onClick={async()=>{const r=await fetch('/slot',{headers:{Authorization:'Bearer '+token}});
 show(r.ok?(await r.text())+' booking':'Unavailable')}}>My slots</button><output>{result}</output></section>
}
createRoot(document.getElementById("app")).render(<Slots/>);"""


def docker(*args, data=b"", timeout=20):
    result = subprocess.run(
        runner.DOCKER + list(args),
        env=runner.ENV,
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
        *(
            ["--tmpfs", "/var/lib/postgresql:rw,nosuid,nodev,size=32m"]
            if image == POSTGRES
            else []
        ),
    ]


MIGRATION = b"""CREATE TABLE bookings(tenant text DEFAULT current_user NOT NULL,slot int NOT NULL,PRIMARY KEY(tenant,slot));
INSERT INTO bookings VALUES('postgres',1);
ALTER TABLE bookings ENABLE ROW LEVEL SECURITY;
CREATE POLICY members ON bookings USING(tenant=current_user) WITH CHECK(tenant=current_user);
GRANT SELECT,INSERT ON bookings TO red,blue;
BEGIN;
ALTER TABLE bookings ADD COLUMN revision int NOT NULL DEFAULT 1;
COMMIT;"""
CHECK = b"""import {readFileSync} from "node:fs";
import assert from "node:assert/strict";
const [red,blue]=readFileSync("tokens","utf8").trim().split("\\n");
const get = async token => fetch("http://api:8080/slot", {headers:{Authorization:"Bearer "+token}});
assert.equal((await get("invalid")).status,401);
for(const token of [red,blue]){
 const result=await get(token);
 assert.equal(result.status,200);
 assert.equal(await result.text(),"1");
}
"""


def source():
    client = runner.files("compact")
    client["src/main.tsx"] = UI
    client["src/project.json"] = runner.canonical(
        dict(store="trial", screens=[dict(requirement="slot")])
    )
    return client | {
        "service/main.rs": Path("tools/booking_trial.rs").read_bytes(),
        "service/001.sql": MIGRATION,
        "service/check.mjs": CHECK,
        "service/images.json": runner.canonical(
            dict(postgres=POSTGRES, rust=RUST, node=runner.POLICY["image"])
        ),
    }


def packages(prefix, repair, snapshot):
    client = {k: v for k, v in snapshot.items() if not k.startswith("service/")}
    server = snapshot["service/main.rs"]
    if repair:
        # Two synthetic source proposals in disposable checkouts. The UI
        # remains fixed across the service-only repair.
        client["src/main.tsx"] = UI.replace(b"My slots", b"Show bookings")
        malformed = server.replace(b"fn main()", b"fn main(,)")
        require(malformed != server)
        with ThreadPoolExecutor(2) as pool:
            browser = pool.submit(checks.build, runner.git_tree(client, checkout=True))
            results = [compile_api(prefix, malformed) for _ in range(2)]
            require(all(r.returncode == 1 and b"error" in r.stderr for r in results))
            require(runner.sha(results[0].stderr) == runner.sha(results[1].stderr))
            before = browser.result()[0]
        # Hypothesis: invalid entry signature. Only the failed file changes.
        server = malformed.replace(b"fn main(,)", b"fn main()\n")
        require(server != malformed)
    with ThreadPoolExecutor(2) as pool:
        browser = pool.submit(checks.build, runner.git_tree(client, checkout=True))
        binary = compile_api(prefix, server)
        dist, assets, _ = browser.result()
    if repair:
        require(before == dist)
    require(
        binary.returncode == 0
        and binary.stdout.startswith(b"\x7fELF")
        and len(binary.stdout) < 2000000
    )
    return assets, binary.stdout


def compile_api(prefix, source):
    return runner.isolated(
        prefix + "-compile",
        runner.git_tree({"main.rs": source}, checkout=True),
        RUST,
        checks.SHELL
        + "rustc --edition=2024 -C strip=symbols main.rs -o api && cat api",
    )


class RecoveryDenied(Exception):
    pass


def trial(fault=False, *, repair=False, preview=None, snapshot=None):
    if snapshot is None:
        snapshot = source()
    else:
        # Only the fixed booking example is authorized to use internal networks.
        require(snapshot == source() and not repair and preview is None)
    prefix = "factorium-service-" + uuid4().hex
    backend, web = prefix + "-private", prefix + "-client"
    db, api, chrome = prefix + "-db", prefix + "-api", prefix + "-chrome"
    red, blue, owner, *tokens = [secrets.token_hex(24) for _ in range(5)]

    def run(name, script, data=b""):
        return docker("exec", "-i", name, "sh", "-ec", "cd /tmp; " + script, data=data)

    def sql(stmt):
        return run(
            db, "psql -XAtq -v ON_ERROR_STOP=1 -h /tmp -d trial", stmt.encode()
        ).strip()

    try:
        assets, binary = packages(prefix, repair, snapshot)
        for net in (backend, web):
            docker("network", "create", "--internal", net)
            status = json.loads(docker("network", "inspect", net))[0]
            require(status["Internal"] and status["Driver"] == "bridge")
        for net, name, alias in [(backend, db, "db"), (web, api, "api")]:
            docker(
                *restricted(net, name, POSTGRES, "70:70"),
                "--network-alias",
                alias,
                "-d",
                "--entrypoint",
                "sleep",
                POSTGRES,
                "240" if preview is not None else "110",
            )
        docker("network", "connect", backend, api)
        for name, nets in [(db, {backend}), (api, {backend, web})]:
            meta = json.loads(docker("inspect", name))[0]
            require(
                set(meta["NetworkSettings"]["Networks"]) == nets
                and not meta["HostConfig"]["PortBindings"]
                and not any(m["Type"] in ("bind", "volume") for m in meta["Mounts"])
            )
        run(
            db,
            """umask 077
cat > password
initdb -D pg --auth-local=trust --auth-host=scram-sha-256 --pwfile=password >/dev/null
echo 'host trial red,blue 0.0.0.0/0 scram-sha-256' >> pg/pg_hba.conf
pg_ctl -D pg -l /tmp/log -o "-k /tmp -h '*' -c max_connections=16" -w start >/dev/null
createdb -h /tmp trial""",
            owner.encode(),
        )
        sql(
            f"""CREATE ROLE red LOGIN PASSWORD '{red}';
CREATE ROLE blue LOGIN PASSWORD '{blue}';"""
            + snapshot["service/001.sql"].decode()
        )
        require(sql("SELECT revision FROM bookings WHERE slot=1") == b"1")
        require(
            sql(
                "BEGIN;ALTER TABLE bookings DROP COLUMN revision;ROLLBACK;SELECT revision FROM bookings"
            )
            == b"1"
        )
        run(
            api,
            "umask 077; tar --no-same-owner -xf -; chmod 700 api",
            runner.archive(
                {
                    "api": binary,
                    "tokens": "\n".join(tokens).encode(),
                    "red": red.encode(),
                    "blue": blue.encode(),
                }
            ),
        )
        docker("exec", "-d", api, "sh", "-ec", "cd /tmp; exec ./api")

        def render(action=None):
            entries = checks.browser_entries(
                "service-test.mjs",
                dict(
                    tokens=tokens if action is None else tokens[:1],
                    preview=action,
                    repair=repair,
                    assets=assets,
                    host=meta["NetworkSettings"]["Networks"][web]["IPAddress"],
                ),
            )
            return docker(
                *restricted(web, chrome, checks.BROWSER, "65534:65534"),
                "-i",
                "--entrypoint",
                "timeout",
                checks.BROWSER,
                "35",
                "sh",
                "-ec",
                checks.CHROME,
                data=runner.archive(entries),
                timeout=42,
            )

        result = render()
        require(result.strip() == b"passed")
        docker(
            *restricted(web, chrome, runner.POLICY["image"], "1000:1000"),
            "-i",
            "--entrypoint",
            "sh",
            runner.POLICY["image"],
            "-ec",
            checks.SHELL + "node check.mjs",
            data=runner.archive(
                {
                    "check.mjs": snapshot["service/check.mjs"],
                    "tokens": "\n".join(tokens).encode(),
                }
            ),
        )
        query = "SELECT tenant,slot,revision FROM bookings ORDER BY tenant"
        before = sql(query)
        require(before == b"blue|9|1\npostgres|1|1\nred|9|1")
        run(
            db,
            "pg_dump -h /tmp -Fc -f backup trial; dropdb -h /tmp trial; createdb -h /tmp trial",
        )
        if fault:
            run(db, "printf damaged > backup")
        try:
            run(db, "pg_restore -h /tmp --exit-on-error -d trial backup")
        except RuntimeError:
            if not fault:
                raise
            require(sql("SELECT to_regclass('bookings') IS NULL") == b"t")
            raise RecoveryDenied() from None
        require(
            sql(query) == before
            and sql("SET ROLE red; SELECT count(*) FROM bookings") == b"1"
        )
        if preview is not None:
            # Only after the independent browser and restore controls pass.
            sql("DELETE FROM bookings WHERE tenant='red'")
            code = runner.sha(binary + runner.canonical(assets))

            def backup():
                run(db, "pg_dump -h /tmp -Fc -f copy trial")
                return runner.sha(code.encode() + run(db, "sha256sum copy"))

            def recover(digest, migrate):
                require(digest == runner.sha(code.encode() + run(db, "sha256sum copy")))
                main = sql(query)
                run(
                    db,
                    "dropdb --if-exists -h /tmp recovery; createdb -h /tmp recovery; pg_restore -h /tmp --exit-on-error -d recovery copy",
                )
                if migrate:
                    try:
                        run(
                            db,
                            'psql -h /tmp -d recovery -v ON_ERROR_STOP=1 -c "BEGIN; ALTER TABLE bookings DROP COLUMN revision; SELECT revision FROM bookings; COMMIT"',
                        )
                    except RuntimeError:
                        pass
                    else:
                        raise RecoveryDenied()
                rows = run(
                    db,
                    'psql -XAtq -v ON_ERROR_STOP=1 -h /tmp -d recovery -c "SET ROLE red; SELECT count(revision) FROM bookings"',
                ).strip()
                require(rows in (b"0", b"1") and main == sql(query))
                return "Recovery copy · " + rows.decode() + " booking"

            preview_session(preview, render, backup, recover)
        run(db, "dropdb -h /tmp trial; pg_ctl -D pg -m fast -w stop")
    finally:
        for name in (chrome, api, db, prefix + "-compile"):
            subprocess.run(
                runner.DOCKER + ["rm", "-fv", name],
                env=runner.ENV,
                capture_output=True,
                timeout=8,
            )
        for net in (web, backend):
            subprocess.run(
                runner.DOCKER + ["network", "rm", net],
                env=runner.ENV,
                capture_output=True,
                timeout=8,
            )
        require(
            not docker("ps", "-aq", "--filter", "name=" + prefix)
            and not docker("network", "ls", "-q", "--filter", "name=" + prefix)
        )
    print(
        "PASS private React/Rust/PostgreSQL trial, booking race, tenant isolation, upgrade, restore and cleanup"
    )
    return runner.sha(binary + runner.canonical(assets))


def actions():
    import select
    import sys
    import time

    until = time.monotonic() + 90
    print(
        "Private booking trial · show, book, backup, restore, migrate, pause, resume, stop or revoke",
        flush=True,
    )
    while time.monotonic() < until:
        if not select.select([sys.stdin], [], [], max(0, until - time.monotonic()))[0]:
            return
        command = sys.stdin.readline(80)
        if not command:
            return
        yield command.strip()


def preview_session(commands, render, backup, recover):
    saved = None
    paused = False
    for i, action in enumerate(commands):
        if i >= 20 or action in ("stop", "revoke"):
            print("Closed", flush=True)
            return
        if action in ("pause", "resume"):
            paused = action == "pause"
            message = "Paused" if paused else "Ready"
        elif paused:
            message = "Paused"
        elif action in ("show", "book"):
            result = render(action).strip()
            require(result in (b"0 booking", b"1 booking"))
            message = result.decode()
        elif action == "backup":
            saved = backup()
            message = "Saved code and data reference"
        elif saved and action in ("restore", "migrate"):
            message = recover(saved, action == "migrate")
        else:
            message = "Unavailable"
        print(message, flush=True)


def visible():
    import contextlib
    import io

    with contextlib.redirect_stdout(io.StringIO()) as output:
        trial(
            preview=[
                "show",
                "backup",
                "pause",
                "book",
                "resume",
                "show",
                "book",
                "migrate",
                "restore",
                "show",
                "revoke",
                "book",
            ]
        )
    require(
        output.getvalue().splitlines()[:-1]
        == [
            "0 booking",
            "Saved code and data reference",
            "Paused",
            "Paused",
            "Ready",
            "0 booking",
            "1 booking",
            "Recovery copy · 0 booking",
            "Recovery copy · 0 booking",
            "1 booking",
            "Closed",
        ]
    )
    print(
        "PASS isolated booking preview, pause, failed migration, separate recovery, newer data and revocation"
    )


def verify(faults):
    trial()
    if faults:
        try:
            trial(True)
        except RecoveryDenied:
            print("PASS corrupted backup denied and disposable resources removed")
        else:
            raise RuntimeError("invalid recovery accepted")


if __name__ == "__main__":
    verify(True)


def local_binary(source):
    """Compile and test the sealed Rust service without mounts or network."""
    vendor = Path(".factorium/local-vendor")
    require(vendor.is_dir() and not vendor.is_symlink())
    entries = {
        "vendor/" + f.relative_to(vendor).as_posix(): f.read_bytes()
        for f in vendor.rglob("*")
        if f.is_file() and not f.is_symlink()
    }
    entries.update({"app/" + k: v for k, v in source.items()})
    limits = runner.sandbox_limits()
    limits[-1] = "/tmp:rw,exec,nosuid,nodev,size=1024m"
    limits = [s.replace("768m", "1536m") for s in limits]
    result = docker(
        "run",
        "--rm",
        "-i",
        "--pull=never",
        *limits,
        "--entrypoint=/usr/bin/timeout",
        RUST,
        "-k",
        "1",
        "115",
        "sh",
        "-ec",
        checks.SHELL
        + """
cd app
export CARGO_HOME=/tmp/cargo CARGO_BUILD_JOBS=2
mkdir .cargo
printf '%s\\n' '[source.crates-io]' 'replace-with="vendor"' '[source.vendor]' 'directory="/tmp/vendor"' > .cargo/config.toml
cargo test --offline --locked >&2
cargo build --offline --locked >&2
cat target/debug/local-web
""",
        data=runner.archive(entries),
        timeout=120,
    )
    require(result.startswith(b"\x7fELF") and len(result) < 32000000)
    return result
