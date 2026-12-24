"""Offline provider boundary checks with disposable PostgreSQL and loopback services."""
import argparse
import http.client
import json
import subprocess
from contextlib import contextmanager

from phase6 import APP, Remote, fixture, sql, token
from test_phase1 import process, await_port

CASES = (
    "gateway",
    "connections",
    "openrouter",
    "endpoints",
    "settings",
    "routing",
    "handoff",
    "evaluation",
)


@contextmanager
def service(folder, cfg, log=None):
    with process([APP, "serve"], cfg, log) as child:
        port = int(cfg["PILOT_PORT"])
        await_port(child, port)

        def call(
            action,
            status=200,
            who="admin",
            path="/pilot",
            claims=None,
            headers=None,
            **data,
        ):
            conn = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
            conn.request(
                "POST",
                path,
                json.dumps(dict(action=action, **data)),
                {
                    "Authorization": "Bearer " + token(folder, who, **(claims or {})),
                    "X-Factorium": "pilot",
                    "Content-Type": "application/json",
                    **(headers or {}),
                },
            )
            response = conn.getresponse()
            raw = response.read()
            conn.close()
            assert response.status == status, (action, response.status, status)
            assert b"fixture-private" not in raw
            return json.loads(raw) if raw else None

        yield call


def migrate(cfg, mode="migrate", success=True):
    result = subprocess.run([APP, mode], env=cfg, capture_output=True)
    assert (result.returncode == 0) == success, (mode, result.returncode)


def gateway(faults):
    with fixture() as (folder, cfg, pg, profile):
        with service(folder, cfg) as call:
            before = call("settings")
            saved = call(
                "configure",
                generation=before["generation"],
                cap=65000,
                agents={"backend": {"model": "gpt-small", "limit": 61000}},
                keys={"openai": "fixture-private-value"},
            )
            assert saved["keys"] == {"openai": "saved", "anthropic": "mounted"}
            assert (
                len({m.get("route_id") for m in saved["models"]}) == 3
            ), "missing scoped model references"
        # Recreate the old settings representation with an authenticated key.
        migrate(cfg, "restore-direct")
        sql(
            pg,
            """INSERT INTO pilot_jobs(digest,subject,requested_by,maximum,state)
            VALUES ('held','{"agent":"backend"}','operator',123,'uncertain');
            INSERT INTO discovery_versions(tenant,project,owner,id,revision,content)
            SELECT tenant,project,'operator','sample',1,settings#>'{keys,openai}' FROM pilot_control;
            INSERT INTO agent_labs(tenant,project,owner,product,revision,generation,sealed)
            SELECT tenant,project,'operator','sample',1,generation,settings#>'{keys,openai}' FROM pilot_control""",
        )
        snapshot = "SELECT jsonb_build_array(generation,settings->'agents',(SELECT sealed FROM agent_labs),(SELECT row_to_json(j) FROM pilot_jobs j WHERE digest='held')) FROM pilot_control"
        legacy = sql(pg, snapshot)
        archive = folder / "backup.sql"
        subprocess.run(
            [
                "pg_dump",
                "-h",
                pg["FACTORIUM_SOCKET"],
                "-U",
                "postgres",
                "-d",
                "postgres",
                "-f",
                str(archive),
            ],
            check=True,
        )
        assert "fixture-private" not in archive.read_text()
        if faults:
            sql(pg, "CREATE DATABASE rehearsal")
            psql = [
                "psql",
                "-XAtq",
                "-v",
                "ON_ERROR_STOP=1",
                "-h",
                pg["FACTORIUM_SOCKET"],
                "-U",
                "postgres",
                "-d",
                "rehearsal",
            ]
            subprocess.run(
                [*psql, "-f", str(archive)], check=True, stdout=subprocess.DEVNULL
            )
            assert (
                subprocess.check_output([*psql, "-c", snapshot], text=True).strip()
                == legacy
            )
        key = folder / "settings.key"
        material = key.read_bytes()
        key.write_bytes(bytes(32))
        migrate(cfg, success=False)
        assert sql(pg, snapshot) == legacy
        key.write_bytes(material)
        migrate(cfg)
        ciphertext = sql(pg, "SELECT settings->'keys' FROM pilot_control")
        assert json.loads(ciphertext)["openai"] != json.loads(legacy)[2]
        migrate(cfg)
        assert sql(pg, "SELECT settings->'keys' FROM pilot_control") == ciphertext
        migrate(cfg, "restore-direct", False)
        assert sql(pg, snapshot) == legacy
        with service(folder, cfg) as call:
            state = call("settings")
            assert state["spent"]["backend"] == 123
            for k in ("keys", "generation", "models", "agents", "cap"):
                assert state[k] == saved[k], k
            assert (
                call(
                    "request",
                    who="operator",
                    provider="openai",
                    agent="backend",
                    test=True,
                )["tariff"]["model"]
                == "gpt-small"
            )
            if faults:
                sql(pg, "UPDATE pilot_control SET direct_catalog='{}'")
                call(
                    "request",
                    503,
                    who="operator",
                    provider="openai",
                    agent="backend",
                    test=True,
                )
        assert not Remote.calls
        if faults:
            for change in (dict(provider="unknown"), dict()):
                other = {**profile["tariffs"][0], **change}
                (folder / "policy.json").write_text(
                    json.dumps({**profile, "tariffs": [*profile["tariffs"], other]})
                )
                migrate(cfg, success=False)
            (folder / "policy.json").write_text(json.dumps(profile))
            migrate(cfg)
        sql(pg, "UPDATE pilot_jobs SET state='rejected' WHERE digest='held'")
        migrate(cfg, "restore-direct")
        assert json.loads(sql(pg, snapshot))[:3] == json.loads(legacy)[:3]
        migrate(cfg)
        with service(folder, cfg) as call:
            assert call("settings")["keys"] == saved["keys"]


def main():
    if not __debug__:
        raise RuntimeError("Enable assertions")
    parser = argparse.ArgumentParser()
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--case", choices=CASES)
    group.add_argument(
        "--through", choices=[f"P{i:02}" for i in range(1, len(CASES) + 1)]
    )
    group.add_argument("--all", action="store_true")
    parser.add_argument("--browser", action="store_true")
    parser.add_argument("--faults", action="store_true")
    args = parser.parse_args()
    selected = (
        [args.case]
        if args.case
        else CASES[: int(args.through[1:]) if args.through else len(CASES)]
    )
    cases = {"gateway": gateway}
    for name in selected:
        if name not in cases:
            raise SystemExit(f"Incomplete case {name}")
        cases[name](args.faults)
        print("PASS", name)
    if args.browser:
        subprocess.run(["python3", "-B", "tools/phase6.py", "--browser"], check=True)


if __name__ == "__main__":
    main()
