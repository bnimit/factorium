"""Private loopback service drill. No credentials or real project data."""
import os
import sys
import base64
import http.client
import json
import subprocess
import tempfile
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from phase2 import cluster, sql
from test_phase1 import port, process, await_port

APP = "target/debug/factorium-pilot"


class Remote(BaseHTTPRequestHandler):
    title = "Slow search"
    visible = 42
    calls = []
    broken = False
    hang = False
    sent = threading.Event()
    release = threading.Event()

    def log_message(self, *args):
        pass

    def reply(self, data, status=200):
        raw = json.dumps(data).encode()
        self.send_response(status)
        self.send_header("Content-Length", str(len(raw)))
        self.end_headers()
        self.wfile.write(raw)

    def do_GET(self):
        assert self.headers["Authorization"] == "Bearer selected"
        if self.path.startswith("/installation/repositories"):
            self.reply(
                dict(
                    total_count=1,
                    repositories=[
                        dict(
                            id=self.visible,
                            full_name="team/widgets",
                            archived=False,
                            disabled=False,
                            default_branch="main",
                        )
                    ],
                )
            )
        elif self.path == "/repos/team/widgets/issues/7":
            self.reply(
                dict(
                    number=7,
                    id=701,
                    title=self.title,
                    updated_at="2026-02-04T00:00:00Z",
                    body="PRIVATE BODY",
                    state="open",
                    repository_url="https://api.github.com/repos/team/widgets",
                )
            )
        elif self.path == "/repos/team/widgets/commits/main":
            self.reply(dict(sha="a" * 40))
        else:
            self.reply({}, 404)

    def do_POST(self):
        data = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if self.path == "/app/installations/77/access_tokens":
            assert data == dict(
                repository_ids=[42], permissions=dict(contents="read", issues="read")
            )
            self.reply(
                dict(
                    token="selected",
                    permissions=dict(metadata="read", **data["permissions"]),
                ),
                201,
            )
            return
        assert "PRIVATE BODY" not in str(data) and self.title in str(data)
        self.calls.append(self.path)
        if self.hang:
            self.sent.set()
            self.release.wait(12)
            return
        if self.broken:
            return self.reply({"error": "SENSITIVE"}, 502)
        usage = dict(input_tokens=25, output_tokens=18)
        if self.path == "/v1/messages":
            assert (
                self.headers["x-api-key"] == "test-only"
                and not self.headers["Authorization"]
            )
            self.reply(
                dict(
                    type="message",
                    id="msg_12",
                    model="claude-test",
                    role="assistant",
                    stop_reason="end_turn",
                    usage=usage,
                    content=[
                        dict(
                            type="text",
                            text=json.dumps(
                                dict(problem="Slow search", criterion="100ms")
                            ),
                        )
                    ],
                )
            )
        elif self.path == "/v1/responses":
            assert (
                data["store"] is False
                and self.headers["Authorization"] == "Bearer test-only"
                and not self.headers["x-api-key"]
            )
            self.reply(
                dict(
                    object="response",
                    id="resp_12",
                    model="gpt-test",
                    status="completed",
                    usage=usage,
                    output=[
                        dict(
                            type="message",
                            role="assistant",
                            status="completed",
                            content=[
                                dict(
                                    type="output_text",
                                    text=json.dumps(
                                        dict(approach="Profile", risk="No baseline")
                                    ),
                                )
                            ],
                        )
                    ],
                )
            )
        else:
            self.reply({}, 404)


def token(folder, actor, **overrides):
    def encode(v):
        return base64.urlsafe_b64encode(v).rstrip(b"=")

    now = int(time.time())
    claims = dict(
        iss="https://identity.test",
        aud="pilot",
        sub=actor,
        exp=now + 240,
        iat=now,
        auth_time=now,
        amr=["mfa"],
        tenant="team",
    )
    claims.update(overrides)
    message = b".".join(
        encode(json.dumps(v).encode()) for v in [dict(alg="RS256", typ="JWT"), claims]
    )
    signature = subprocess.check_output(
        ["openssl", "dgst", "-sha256", "-sign", str(folder / "identity.pem")],
        input=message,
    )
    return (message + b"." + encode(signature)).decode()


def exercise(folder, env, pg):
    def call(action, who="operator", expected=200, claims=None, forged=False, **fields):
        conn = http.client.HTTPConnection(
            "127.0.0.1", int(env["PILOT_PORT"]), timeout=12
        )
        conn.request(
            "POST",
            "/pilot",
            json.dumps(dict(action=action, **fields)),
            {
                "Authorization": "Bearer "
                + token(folder, who, **(claims or {}))
                + ("x" if forged else ""),
                "X-Factorium": "pilot",
                "Content-Type": "application/json",
            },
        )
        r = conn.getresponse()
        raw = r.read()
        conn.close()
        assert r.status == expected, (action, r.status, raw[:200])
        assert b"PRIVATE BODY" not in raw and b"SENSITIVE" not in raw
        return json.loads(raw) if raw else None

    for invalid in [
        {"amr": []},
        {"aud": "wrong"},
        {"iss": "wrong"},
        {"exp": 1},
        {"auth_time": 1},
        {"iat": int(time.time()) + 90},
    ]:
        call("list", expected=401, claims=invalid)
    call("list", "unknown", 403)
    call("stop", expected=403)
    call("list", expected=401, forged=True)

    def get(path, expected):
        conn = http.client.HTTPConnection(
            "127.0.0.1", int(env["PILOT_PORT"]), timeout=3
        )
        conn.request("GET", path)
        r = conn.getresponse()
        assert r.status == expected and r.getheader("Cache-Control") == "no-store", (
            path,
            r.status,
            r.getheaders(),
        )
        conn.close()

    for path in ["/readyz", "/healthz"]:
        get(path, 200)
    sql(pg, "REVOKE INSERT(actor,event,subject) ON pilot_audit FROM pilot_api")
    call("request", expected=503, agent="intake", provider="anthropic")
    assert not call("list")["jobs"]
    get("/readyz", 503)
    sql(pg, "GRANT INSERT(actor,event,subject) ON pilot_audit TO pilot_api")
    assert (
        sql(
            pg,
            "SELECT has_table_privilege('pilot_api','pilot_audit','UPDATE,DELETE,TRUNCATE')",
        )
        == "f"
    )
    print("PASS assertion checks, probes, missing audit privileges and rollback")
    call("list", expected=403, claims={"tenant": "other"})
    call("request", "reviewer", 403, agent="intake", provider="anthropic")
    stale = call("request", agent="intake", provider="anthropic")
    sql(pg, "UPDATE pilot_jobs SET expires=now()-interval '1 second'")
    call("approve", "reviewer", 409, digest=stale["digest"])
    stale = call("request", agent="feasibility", provider="openai")
    call("stop", "admin")
    call("resume", "admin")
    call("approve", "reviewer", 409, digest=stale["digest"])
    Remote.visible = 43
    call("request", expected=409, agent="intake", provider="anthropic")
    Remote.visible = 42
    a = call("request", agent="intake", provider="anthropic")
    assert (
        a["state"] == "review" and a["evidence"] == "Slow search" and not Remote.calls
    )
    assert (
        call("request", agent="intake", provider="anthropic")["digest"] == a["digest"]
    )
    call("approve", "operator", 403, digest=a["digest"])
    Remote.title = "changed"
    call("approve", "reviewer", 409, digest=a["digest"])
    Remote.title = "Slow search"
    assert not Remote.calls
    with ThreadPoolExecutor(3) as pool:
        results = list(
            pool.map(
                lambda _: call("approve", "reviewer", digest=a["digest"]), range(3)
            )
        )
    assert len(Remote.calls) == 1 and any(v["state"] == "complete" for v in results)
    assert call("approve", "reviewer", digest=a["digest"])["result"]["micros"] == 345
    other = call("request", agent="feasibility", provider="openai")
    answer = call("approve", "reviewer", digest=other["digest"])
    assert answer["result"]["answer"]["approach"] == "Profile"
    Remote.broken = True
    Remote.title = "New request"
    bad = call("request", agent="intake", provider="anthropic")
    for _ in range(2):
        assert call("approve", "reviewer", digest=bad["digest"])["state"] == "uncertain"
    Remote.title = "Budget probe"
    extra = call("request", agent="intake", provider="anthropic")
    call("approve", "reviewer", 409, digest=extra["digest"])
    assert Remote.calls == ["/v1/messages", "/v1/responses", "/v1/messages"]
    assert call("list")["committed"] == 61362
    call("stop", "admin")
    call("request", expected=409, agent="intake", provider="anthropic")
    print(
        "PASS pilot scope, approval races, stale evidence, both providers, held charge, cap and stop",
        flush=True,
    )

    return call


def main():
    with tempfile.TemporaryDirectory(dir="/tmp", prefix="pilot-") as tmp, cluster(
        Path(tmp)
    ) as env, ThreadingHTTPServer(("127.0.0.1", 0), Remote) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        folder = Path(tmp)
        for name in ["identity", "github"]:
            subprocess.run(
                ["openssl", "genrsa", "-out", str(folder / (name + ".pem")), "2048"],
                check=True,
                stderr=subprocess.DEVNULL,
            )
        subprocess.run(
            [
                "openssl",
                "rsa",
                "-pubout",
                "-in",
                str(folder / "identity.pem"),
                "-out",
                str(folder / "identity.pub"),
            ],
            check=True,
            stderr=subprocess.DEVNULL,
        )
        profile = dict(
            tenant="team",
            project="widgets",
            owner="owner",
            on_call="ops",
            region="test",
            issuer="https://identity.test",
            audience="pilot",
            operator="operator",
            reviewer="reviewer",
            admin="admin",
            app_id=123,
            installation=77,
            repository=42,
            name="team/widgets",
            issue=7,
            share_body=False,
            cap_micros=70000,
            tariffs=[
                dict(
                    provider=k,
                    model=m,
                    input_micros_per_million=3000000,
                    output_micros_per_million=15000000,
                )
                for k, m in [("anthropic", "claude-test"), ("openai", "gpt-test")]
            ],
        )
        (folder / "policy.json").write_text(json.dumps(profile))
        cfg = dict(
            PILOT_DIR=tmp,
            PILOT_PORT=str(port()),
            PILOT_TEST_PORT=str(server.server_port),
            PATH=env["PATH"],
        )
        sql(env, "CREATE ROLE pilot_api LOGIN NOSUPERUSER NOBYPASSRLS")
        for _ in range(2):
            subprocess.run([APP, "migrate"], env=cfg, check=True)
        with process([APP, "serve"], cfg, None) as app:
            await_port(app, int(cfg["PILOT_PORT"]))
            call = exercise(folder, cfg, env)
            Remote.title = "Inspect <img src=x>"
            if "--browser" in sys.argv:
                browser = os.environ.copy()
                browser["PATH"] = env["PATH"]
                subprocess.run(
                    ["node", "apps/console/pilot.mjs"],
                    env=browser,
                    input=json.dumps(
                        dict(
                            origin=f"http://127.0.0.1:{cfg['PILOT_PORT']}",
                            **{
                                role: token(folder, role)
                                for role in ["operator", "reviewer", "admin"]
                            },
                        )
                    ),
                    text=True,
                    check=True,
                )
            else:
                call("resume", "admin")
            # Rotate a policy while the old process is still serving.
            profile["cap_micros"] = 200000
            (folder / "policy.json").write_text(json.dumps(profile))
            subprocess.run([APP, "migrate"], env=cfg, check=True)
            call("list", expected=503)
        with process([APP, "serve"], cfg, None) as child:
            await_port(child, int(cfg["PILOT_PORT"]))
            Remote.title = "Interrupted response"
            Remote.hang = True
            item = call("request", agent="intake", provider="anthropic")
            with ThreadPoolExecutor(1) as pool:
                pending = pool.submit(
                    call, "approve", "reviewer", digest=item["digest"]
                )
                assert Remote.sent.wait(8)
                child.kill()
                child.wait(timeout=5)
                Remote.release.set()
                assert isinstance(pending.exception(timeout=3), OSError)
        with process([APP, "serve"], cfg, None) as child:
            await_port(child, int(cfg["PILOT_PORT"]))
            count = len(Remote.calls)
            assert (
                call("approve", "reviewer", digest=item["digest"])["state"] == "sending"
            )
            assert call("list")["committed"] == 122034 and len(Remote.calls) == count
            assert (
                sql(env, "SELECT count(*) FROM pilot_audit WHERE event='sending'")
                == "4"
            )
            print(
                "PASS policy rotation, crash after dispatch, held spend and no replay"
            )


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Enable assertions")
    main()
