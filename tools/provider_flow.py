"""Offline provider boundary checks with disposable PostgreSQL and loopback services."""
import argparse
import base64
import hashlib
import os
from urllib.parse import parse_qs, urlparse
from concurrent.futures import ThreadPoolExecutor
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
            response_headers=None,
            bearer=None,
            **data,
        ):
            conn = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
            conn.request(
                "POST",
                path,
                json.dumps(dict(action=action, **data)),
                {
                    "Authorization": "Bearer "
                    + (bearer or token(folder, who, **(claims or {}))),
                    "X-Factorium": "pilot",
                    "Content-Type": "application/json",
                    **(headers or {}),
                },
            )
            response = conn.getresponse()
            raw = response.read()
            conn.close()
            if response_headers is not None:
                response_headers.update(
                    {k.lower(): v for k, v in response.getheaders()}
                )
            assert response.status in (
                status if isinstance(status, tuple) else (status,)
            ), (action, response.status, status)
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
            assert state["billing"] == dict(held=123, settled=0)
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


PATH = "/v1/connections"


class Exchange(Remote):
    challenge = ""
    count = 0
    broken = False

    def do_POST(self):
        assert self.path == "/api/v1/auth/keys"
        payload = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        assert payload["code"] == "fixture-private-code"
        assert payload["code_challenge_method"] == "S256"
        digest = hashlib.sha256(payload["code_verifier"].encode()).digest()
        assert base64.urlsafe_b64encode(digest).decode().rstrip("=") == self.challenge
        Exchange.count += 1
        self.reply({} if self.broken else {"key": "fixture-private-oauth"})


def connections(faults, browser=False):
    with fixture(remote=Exchange) as (folder, cfg, pg, profile):
        origin = "http://127.0.0.1:" + cfg["PILOT_PORT"]
        key = folder / "connections-1.key"
        material = os.urandom(32)
        key.write_bytes(material)
        log = folder / "service.log"
        with service(folder, cfg) as call:
            call("list", 404, path=PATH)
        cfg.update(PILOT_CONNECTIONS_ORIGIN=origin, PILOT_CONNECTIONS_VERSION="1")

        def request(action, status=200, who="operator", **kw):
            return call(action, status, who, path=PATH, **kw)

        with log.open("wb") as stream, service(folder, cfg, stream) as call:
            assert request("list")["connections"] == []
            for claims, status in [
                ({"tenant": "other"}, 403),
                ({"project": "wrong"}, 403),
                ({"exp": 1}, 401),
                ({"amr": []}, 401),
            ]:
                request("list", status, claims=claims)
            request("list", 403, headers={"Origin": "https://other.test"})
            request("list", 403, "reviewer")
            request("list", 403, headers={"Sec-Fetch-Site": "cross-site"})
            initial = call("settings")
            data = dict(provider="openai", key="fixture-private-direct")
            request("create", 403, scope="project", **data)
            project = request("create", who="admin", scope="project", **data)
            mine = request("create", scope="personal", **data)
            assert not mine["dispatch"] and mine["revision"] == 1
            request("create", 409, scope="personal", **data)
            request(
                "create",
                422,
                scope="personal",
                provider="other",
                key="fixture-private-invalid",
            )
            call(
                "request",
                409,
                who="operator",
                agent="backend",
                provider=mine["id"],
                test=True,
            )
            assert request("list", 200, "admin")["connections"] == [project]
            target = dict(id=mine["id"], revision=1)
            request("verify", 404, "admin", **target)
            request("disable", 404, id=project["id"], revision=1)
            request("verify", 404, id="openai", revision=1)
            assert request("verify", **target)["verification"] == "local"
            rotated = request("rotate", key="fixture-private-replacement", **target)
            assert rotated["revision"] == 2
            request("rotate", 409, key="fixture-private-stale", **target)
            assert call("settings")["generation"] == initial["generation"]
            assert call("settings")["keys"] == initial["keys"]
            if browser:
                subprocess.run(
                    ["node", "apps/console/connections-test.mjs"],
                    check=True,
                    input=json.dumps(
                        dict(origin=origin, bearer=token(folder, "operator"))
                    ),
                    text=True,
                )
            oauth(folder, cfg, pg, request, origin, faults)
        if faults:
            for bad in (None, bytes(32)):
                if bad is None:
                    key.unlink()
                else:
                    key.write_bytes(bad)
                with service(folder, cfg) as call:
                    request("verify", 503, id=mine["id"], revision=2)
                    request(
                        "create",
                        503,
                        scope="personal",
                        provider="anthropic",
                        key="fixture-private-new",
                    )
            key.write_bytes(material)
            # Authenticated scope and revision must survive even a database mix-up.
            sql(
                pg,
                "UPDATE pilot_connections SET secret=(SELECT secret FROM pilot_connections WHERE scope='project') WHERE scope='personal' AND provider='openai'",
            )
            with service(folder, cfg) as call:
                request("verify", 503, id=mine["id"], revision=2)
        if faults:
            with service(folder, cfg) as call:
                assert request("list")["revoke_upstream"]
                request("begin", 409)
                sql(pg, "UPDATE pilot_oauth SET expires=now()-interval '1 second'")
                request("confirm_revocation")
        (folder / "connections-2.key").write_bytes(os.urandom(32))
        cfg["PILOT_CONNECTIONS_VERSION"] = "2"
        with service(folder, cfg) as call:
            request("verify", 409, **target)
            call(
                "request",
                409,
                who="operator",
                agent="backend",
                provider=mine["id"],
                test=True,
            )
            request("verify", who="admin", id=project["id"], revision=1)
            new = request(
                "rotate",
                who="admin",
                id=project["id"],
                revision=1,
                key="fixture-private-fresh",
            )
            assert new["key_version"] == 2
            disabled = request("disable", id=mine["id"], revision=2)
            assert disabled["state"] == "disabled"
            request("verify", 409, id=mine["id"], revision=3)
            assert (
                request("disconnect", id=mine["id"], revision=3)["state"]
                == "disconnected"
            )
            assert (
                sql(
                    pg,
                    "SELECT bool_and(secret IS NULL) FROM pilot_connections WHERE state='disconnected'",
                )
                == "t"
            )
            assert call("settings")["keys"] == initial["keys"]
        key.unlink()
        with service(folder, cfg) as call:
            request("verify", who="admin", id=project["id"], revision=2)
        assert "fixture-private" not in log.read_text()
        for table in ("pilot_audit", "pilot_connections", "pilot_oauth"):
            assert "fixture-private" not in sql(
                pg, f"SELECT row_to_json(t) FROM {table} t"
            )
        with service(folder, cfg) as call:
            request(
                "create",
                scope="personal",
                provider="anthropic",
                key="fixture-private-departing",
            )
        migrate(cfg, "restore-direct", False)
        profile["operator"] = "new-operator"
        (folder / "policy.json").write_text(json.dumps(profile))
        migrate(cfg)
        assert (
            sql(
                pg,
                "SELECT count(*) FROM pilot_connections WHERE scope='personal' AND secret IS NOT NULL",
            )
            == "0"
        )


def oauth(folder, cfg, pg, request, origin, faults):
    session = {"Authorization": "Bearer " + token(folder, "operator")}

    def start():
        meta = {}
        data = request("begin", headers=session, response_headers=meta)
        params = parse_qs(urlparse(data["authorization_url"]).query)
        Exchange.challenge = params["code_challenge"][0]
        assert params["callback_url"] == [origin + PATH + "/callback"]
        assert params["code_challenge_method"] == ["S256"]
        cookie = meta["set-cookie"]
        assert "HttpOnly" in cookie and "SameSite=Lax" in cookie
        return {**session, "Cookie": cookie.split(";")[0]}

    def callback(headers, expected):
        c = http.client.HTTPConnection("127.0.0.1", int(cfg["PILOT_PORT"]))
        c.request(
            "GET",
            PATH + "/callback?code=fixture-private-code",
            headers={"Cookie": headers.get("Cookie", "")},
        )
        r = c.getresponse()
        assert r.status == expected, (r.status, expected)
        if expected == 303:
            assert r.getheader("Location") == "/settings"
        assert (
            r.getheader("Cache-Control") == "no-store"
            and r.getheader("Referrer-Policy") == "no-referrer"
        )
        assert b"fixture-private" not in r.read()
        c.close()

    h = start()
    callback({}, 403)
    callback(h, 303)
    callback(h, 409)
    request(
        "finish",
        403,
        headers={
            "Cookie": h["Cookie"],
            "Authorization": "Bearer " + token(folder, "operator", jti="another"),
        },
    )
    request("finish", 403, "admin", headers={"Cookie": h["Cookie"]})

    def finish(_):
        return request("finish", (200, 409), headers=h)

    with ThreadPoolExecutor(2) as pool:
        results = list(pool.map(finish, range(2)))
    assert sum(bool(r) for r in results) == 1 and Exchange.count == 1
    request("finish", 409, headers=h)
    linked = next(r for r in results if r)
    assert linked["provider"] == "openrouter"
    if faults:
        request("disconnect", id=linked["id"], revision=1)
        cancelled = start()
        request("cancel", headers=cancelled)
        callback(cancelled, 409)
        expired = start()
        sql(pg, "UPDATE pilot_oauth SET expires=now()-interval '1 second'")
        callback(expired, 409)
        lost = start()
        callback(lost, 303)
        Exchange.broken = True
        result = request("finish", 502, headers=lost)
        assert result["revoke_upstream"]
        request("finish", 409, headers=lost)
        request("begin", 409, headers=session)
        assert Exchange.count == 2
        request(
            "create",
            409,
            scope="personal",
            provider="openrouter",
            key="fixture-private-unsafe",
        )
        request("confirm_revocation", 409)
        sql(pg, "UPDATE pilot_oauth SET expires=now()-interval '1 second'")
        request("confirm_revocation")
        Exchange.broken = False
        lost = start()
        callback(lost, 303)
        sql(pg, "REVOKE INSERT ON pilot_connections FROM pilot_api")
        assert request("finish", 502, headers=lost)["revoke_upstream"]
        sql(pg, "GRANT INSERT ON pilot_connections TO pilot_api")
        request("finish", 409, headers=lost)
        assert Exchange.count == 3
        assert request("list")["revoke_upstream"]


def settings(faults, browser):
    import time
    from provider_endpoints import Inference

    with fixture(remote=Inference) as (folder, cfg, pg, _):
        origin = "http://127.0.0.1:" + cfg["PILOT_PORT"]
        (folder / "connections-1.key").write_bytes(os.urandom(32))
        cfg.update(PILOT_CONNECTIONS_ORIGIN=origin, PILOT_CONNECTIONS_VERSION="1")
        (folder / "endpoints.json").write_text(
            json.dumps(
                [
                    dict(
                        id="local",
                        kind="ollama",
                        model="gpt-small",
                        base="http://127.0.0.1:" + cfg["PILOT_TEST_PORT"] + "/v1",
                        ip="127.0.0.1",
                        network="fixture",
                        features=["text"],
                        daily_calls=1,
                        timeout_ms=1200,
                        valid_until=int(time.time()) + 600,
                        cloud_disabled=True,
                        isolated=True,
                        billing={"mode": "unmetered"},
                    )
                ]
            )
        )
        with service(folder, cfg) as call:
            data = call("settings")
            call(
                "configure",
                generation=data["generation"],
                cap=data["cap"],
                agents={},
                keys={p: "" for p in data["keys"]},
            )
            if browser:
                subprocess.run(
                    ["node", "apps/console/settings-test.mjs"],
                    input=json.dumps(
                        dict(
                            origin=origin,
                            admin=token(folder, "admin"),
                            operator=token(folder, "operator"),
                        )
                    ),
                    text=True,
                    check=True,
                )
            state = call("settings")
            target = dict(
                agent="intake", provider="openai", generation=state["generation"]
            )
            call("preview", 403, "operator", **target)
            assert call("preview", **target)["blocked"]
            assert state["billing"] == dict(held=0, settled=0)
            if faults:
                call("preview", 409, **{**target, "generation": -1})
            assert sql(pg, "SELECT count(*) FROM pilot_jobs") == "0"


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
    import provider_evaluation
    import provider_handoff
    import provider_routing
    import provider_router
    import provider_endpoints

    cases = {
        "gateway": gateway,
        "evaluation": lambda f: provider_evaluation.exercise(migrate, f),
        "handoff": lambda f: provider_handoff.exercise(service, PATH, f),
        "routing": lambda f: provider_routing.exercise(
            service, migrate, f, args.browser, Exchange, oauth, PATH
        ),
        "settings": lambda f: settings(f, args.browser),
        "endpoints": lambda f: provider_endpoints.exercise(service, PATH, f),
        "openrouter": lambda f: provider_router.exercise(
            Exchange, service, oauth, PATH, f
        ),
        "connections": lambda f: connections(f, args.browser),
    }
    for name in selected:
        if name not in cases:
            raise SystemExit(f"Incomplete case {name}")
        cases[name](args.faults)
        print("PASS", name)
    if args.browser:
        subprocess.run(["python3", "-B", "tools/phase6.py", "--browser"], check=True)


if __name__ == "__main__":
    main()
