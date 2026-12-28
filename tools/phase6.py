"""Private loopback service drill. No credentials or real project data."""
from contextlib import contextmanager, ExitStack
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
from phase2 import PROJECT, cluster, sql
from test_phase1 import port, process, await_port

APP = "target/debug/factorium-pilot"


def guided_reply(data):
    src = json.loads(data.get("input") or data["messages"][0]["content"])
    note = src["untrusted_note"]
    if "instruction" in src:
        return dict(
            layout="overview",
            palette="ocean",
            control="field",
            title="Daily entries",
            rationale="Scripted compact list",
            navigation="Tab to the entry and press Enter to save",
            error_state="Retain the example and let the user retry",
        )
    if src.get("draft_release"):
        return dict(
            persona="Device owner",
            journey="Enter, save and reopen",
            value="Remember an entry",
            rules="Keep entries separate",
            entities="Entries",
            data="Device only",
            access="Device owner",
            offline="Allow offline saves",
            accessibility="Keyboard",
            metric="Save latency",
            target="2",
            unit="seconds",
            estimates="Two days",
            owner="Creator",
            platform="Web",
            critical="none",
            risk="Local data loss",
            measure="One successful save",
            sequence="Save then organize",
            conflicts="none",
            action=note[:200],
            benefit="Review the entry",
            assumption="One device is sufficient",
            success="Saved",
            failure="No space",
            recovery="Retry",
            later="Organize saved entries",
            later_benefit="Find older entries",
            later_assumption="Grouping is useful",
            needs="offline",
        )
    if "profiles" in src:
        return dict(
            profile=src["profiles"][0]["id"],
            comparison="Scripted comparison",
            sequence="backend-first",
            stack=src["profiles"][0]["setup"],
            schema="Local records keyed by ID",
            migration="Abort a failed version change",
            api="Records v1 add and read",
            simpler="Keep current process",
            effort="Small local trial",
            operating_cost="Verify capacity",
            risks="Test recovery",
        )
    if "reports" in src:
        return dict.fromkeys(
            [
                "recommendation",
                "alternative",
                "tradeoff",
                "counter",
                "experiment",
                "stop",
                "estimates",
                "steps",
                "excluded",
            ],
            "Compare with the current approach",
        )
    if "branch" in src:
        role = src["branch"]
        card = next(iter(src["cards"]), {})
        fields = {
            "market": ["workaround", "competitors"],
            "research": ["reported", "observed"],
            "feasibility": ["assumptions", "risks"],
        }[role]
        return dict(
            query=role + " public comparison",
            confidence="low",
            **{
                "market": dict(monetization="Pricing unverified"),
                "research": dict(
                    experiment="Test one task and stop if it cannot be completed"
                ),
                "feasibility": dict(
                    integrations="Check interfaces",
                    operating_cost="Unknown",
                    privacy="Review storage",
                ),
            }[role],
            claim=role + " needs verification",
            opposition="Check contrary observations",
            limitation="Example only",
            method="Observe a fictional trial",
            reference=card.get("id", "unknown"),
            quote=card.get("excerpt", "unknown"),
            **dict.fromkeys(fields, "Unknown"),
        )
    return dict(
        understanding=note[:180],
        outcome=note[:350],
        audience=src["answers"].get("audience", "Unknown"),
        constraints="Unknown",
        confidence="low",
        quote=note[:80],
        exclusions="Check wording",
        capabilities="Unconfirmed",
        alternatives="Manual process",
        unknowns="Audience",
        conflicts="Check with creator",
        change="Review a real example",
        complexity="Policy applies",
        questions=[
            dict(
                field=k,
                kind="requirement",
                question=q,
                why="Clarify scope",
                decision=k,
                recommendation="Start small",
                consequence="Limits initial scope",
                alternatives="Decide later",
            )
            for k, q in [
                ("audience", "Who needs this?"),
                ("privacy", "What must remain private?"),
            ]
        ],
    )


class Remote(BaseHTTPRequestHandler):
    title = "Slow search"
    visible = 42
    calls = []
    broken = False
    demo = False
    delay_studio = False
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
        suggestion = None
        if self.demo and "untrusted_note" in str(data):
            evidence = json.loads(data.get("input") or data["messages"][0]["content"])
            assert "untrusted_note" in evidence
            suggestion = (
                guided_reply(data)
                if "Discovery v2" in str(data)
                else dict(
                    understanding="Simulation · " + evidence["untrusted_note"][:200],
                    question="What would a successful first attempt look like?",
                )
            )
        studio = "Suggest the first screen" in str(data)
        if studio:
            prompt = data.get("input") or data["messages"][0]["content"]
            assert json.loads(prompt) == dict(mode="loan", goal="monitor")
            if self.delay_studio:
                self.sent.set()
                self.release.wait(10)
        assert (
            suggestion
            or studio
            or "PRIVATE BODY" not in str(data)
            and (self.title in str(data) or "Synthetic exercise." in str(data))
        )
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
                self.headers["x-api-key"] == "test-only" or self.demo
            ) and not self.headers["Authorization"]
            self.reply(
                dict(
                    type="message",
                    id="msg_12",
                    model=data["model"],
                    role="assistant",
                    stop_reason="end_turn",
                    usage=usage,
                    content=[
                        dict(
                            type="text",
                            text=json.dumps(
                                suggestion or dict(first="filtered")
                                if studio or suggestion
                                else dict(problem="Slow search", criterion="100ms")
                                if "problem"
                                in data["output_config"]["format"]["schema"][
                                    "properties"
                                ]
                                else dict(approach="Profile", risk="No baseline")
                            ),
                        )
                    ],
                )
            )
        elif self.path == "/v1/responses":
            assert (
                data["store"] is False
                and (
                    self.headers["Authorization"] == "Bearer fixture-private-value"
                    or self.demo
                )
                and not self.headers["x-api-key"]
            )
            self.reply(
                dict(
                    object="response",
                    id="resp_12",
                    model=data["model"],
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
                                        suggestion or dict(first="filtered")
                                        if studio or suggestion
                                        else dict(
                                            approach="Profile", risk="No baseline"
                                        )
                                        if "approach"
                                        in data["text"]["format"]["schema"][
                                            "properties"
                                        ]
                                        else dict(
                                            problem="Slow search", criterion="100ms"
                                        )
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
        project="widgets",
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

    call("settings", expected=403)
    call("settings", "reviewer", 403)
    call("settings", "admin", 403, claims={"tenant": "other"})
    settings = call("settings", "admin")
    assert len(settings["catalog"]) == 20 and settings["cap"] == 70000
    assert len(settings["models"]) == 3 and settings["can_store_keys"]

    def configure(expected=200, **options):
        changes = dict(
            generation=settings["generation"],
            cap=65000,
            agents={"backend": {"model": "gpt-small", "limit": 61000}},
            keys={},
        )
        changes.update(options)
        return call("configure", "admin", expected, **changes)

    configure(422, cap=70001)
    configure(422, agents={"backend": {"model": "unknown", "limit": 12}})
    configure(422, agents={"unknown": {"model": "gpt-test", "limit": 12}})
    configure(422, keys={"openai": "invalid"})
    key = "fixture-private-value"
    saved = configure(keys={"openai": key})
    assert key not in json.dumps(saved)
    assert key not in sql(pg, "SELECT row_to_json(c)::text FROM pilot_control c")
    assert key not in sql(pg, "SELECT row_to_json(a)::text FROM pilot_audit a")
    configure(409)
    settings = saved
    assert (
        settings["agents"]["backend"]["model"] == "gpt-small"
        and settings["keys"]["openai"] == "saved"
    )
    call("request", expected=409, agent="backend", provider="anthropic", test=True)
    call("request", expected=400, agent="backend", provider="openai")
    pending = call("request", agent="backend", provider="openai", test=True)
    assert pending["tariff"]["model"] == "gpt-small"
    settings = configure(keys={"openai": ""})
    assert settings["keys"]["openai"] == "removed"
    call("approve", "reviewer", 409, digest=pending["digest"])
    call("request", expected=409, agent="backend", provider="openai", test=True)
    settings = configure(
        keys={"openai": key}, agents={"backend": {"model": "gpt-small", "limit": 1}}
    )
    trial = call("request", agent="backend", provider="openai", test=True)
    call("approve", "reviewer", 409, digest=trial["digest"])
    settings = configure(cap=70000, agents={})
    assert not Remote.calls
    print(
        "PASS administrator settings, encrypted write-only keys, pinned models and per-agent cap"
    )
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
    assert len(call("list")["jobs"]) == 2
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


@contextmanager
def fixture(demo=False, remote=Remote, engineering=None):
    with tempfile.TemporaryDirectory(dir="/tmp", prefix="pilot-") as tmp, cluster(
        Path(tmp)
    ) as env, ThreadingHTTPServer(("127.0.0.1", 0), remote) as server:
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
            allow_agent_tests=True,
            cap_micros=70000,
            model_classes={
                "gpt-small": "quick",
                "gpt-test": "advanced",
                "claude-test": "standard",
            },
            tariffs=[
                dict(
                    provider=k,
                    model=m,
                    input_micros_per_million=3000000,
                    output_micros_per_million=15000000,
                )
                for k, m in [
                    ("anthropic", "claude-test"),
                    ("openai", "gpt-test"),
                    ("openai", "gpt-small"),
                ]
            ],
        )
        if not engineering:
            profile["studio_operator"] = "operator"
        if engineering:
            profile["engineering"] = engineering
        if demo:
            profile["cap_micros"] = 5000000
            if os.environ.get("FACTORIUM_DISCOVERY") == PROJECT:
                profile["discovery"] = dict(
                    cap_micros=500000, live=False, sessions=True
                )
            if os.environ.get("FACTORIUM_PRODUCTS") == PROJECT:
                profile["discovery"] = dict(
                    cap_micros=500000, live=False, sessions=True
                )
                profile["products"] = dict(
                    workspace=True,
                    creator=True,
                    trials=True,
                    design_evaluator="case-worker",
                    engineering_lead="engineer",
                    trial_build_cap_micros=0,
                )
                if os.environ.get("FACTORIUM_GENERATION") == PROJECT:
                    profile["products"].update(generation=True, build_broker="builder")
                    if os.environ.get("FACTORIUM_EVALUATION") == PROJECT:
                        profile["products"]["evaluator"] = "evaluator"
                        if os.environ.get("FACTORIUM_PREVIEW") == PROJECT:
                            profile["products"]["preview"] = True
            Remote.demo = True
        (folder / "policy.json").write_text(json.dumps(profile))
        (folder / "settings.key").write_bytes(os.urandom(32))
        cfg = dict(
            PILOT_DIR=tmp,
            PILOT_PORT=str(port()),
            PILOT_TEST_PORT=str(server.server_port),
            PATH=env["PATH"],
        )
        sql(env, "CREATE ROLE pilot_api LOGIN NOSUPERUSER NOBYPASSRLS")
        for _ in range(2):
            subprocess.run([APP, "migrate"], env=cfg, check=True)
        yield folder, cfg, env, profile


@contextmanager
def preview(engineering=False, temporal_port=None):
    """Three loopback identities for the disposable debug pilot only."""
    if engineering:
        from phase8 import Forge, scope, verifier

        Forge.lose = False
        launch = fixture(demo=True, remote=Forge, engineering=scope)
    else:
        launch = fixture(demo=True)
    with launch as (folder, cfg, pg, _), process(
        [APP, "serve"], cfg, None
    ) as child, ExitStack() as stack:
        port_number = int(cfg["PILOT_PORT"])
        await_port(child, port_number)

        if engineering:
            stack.enter_context(verifier(folder, pg))

        if os.environ.get("FACTORIUM_PRODUCTS") == PROJECT:
            import design_evaluator

            design_evaluator.start(stack, port_number, lambda: token(folder, "case-worker"))
            if (os.environ.get("FACTORIUM_GENERATION") == PROJECT
                    and os.environ.get("FACTORIUM_EVALUATION") == PROJECT):
                import local_join

                local_join.start(stack, port_number, lambda role: token(folder, role))

        class Gateway(BaseHTTPRequestHandler):
            def log_message(self, *args):
                pass

            def forward(self):
                expected = f"127.0.0.1:{self.server.server_port}"
                resource = self.path.split("?")[0]
                product = resource == "/v1/products" or resource.startswith(
                    "/v1/products/"
                )
                if (
                    self.headers.get("Host") != expected
                    or not product
                    and resource
                    not in (
                        "/products",
                        "/products.js",
                        "/products.css",
                        "/",
                        "/settings",
                        "/pilot",
                        "/pilot.css",
                        "/pilot.js",
                        "/settings.css",
                        "/settings.js",
                        "/discovery",
                        "/discovery.js",
                        "/v1/discoveries",
                    )
                ):
                    return self.send_error(404)
                headers = {}
                body = None
                if self.command == "POST":
                    if (
                        self.headers.get("Origin") != "http://" + expected
                        or self.headers.get("X-Factorium") != "pilot"
                        or not product
                        and self.path not in ("/pilot", "/v1/discoveries")
                    ):
                        return self.send_error(403)
                    size = int(self.headers.get("Content-Length", "0"))
                    if not 0 < size <= (65536 if product else 16384):
                        return self.send_error(400)
                    body = self.rfile.read(size)
                    headers = {
                        "Authorization": "Bearer " + token(folder, self.server.actor),
                        "X-Factorium": "pilot",
                        "Content-Type": "application/json",
                    }
                if product:
                    if self.headers.get("X-Factorium") != "pilot":
                        return self.send_error(403)
                    headers.update(
                        {
                            "X-Factorium": "pilot",
                            "Authorization": "Bearer "
                            + token(folder, self.server.actor),
                        }
                    )
                conn = http.client.HTTPConnection("127.0.0.1", port_number, timeout=10)
                try:
                    conn.request(self.command, self.path, body, headers)
                    response = conn.getresponse()
                    self.send_response(response.status)
                    for header, value in response.getheaders():
                        if header.lower() not in (
                            "date",
                            "connection",
                            "transfer-encoding",
                        ):
                            self.send_header(header, value)
                    self.end_headers()
                    self.wfile.write(response.read())
                finally:
                    conn.close()

            do_GET = do_POST = forward

        links = {}
        actors = ["admin", "operator", "reviewer"]
        if os.environ.get("FACTORIUM_PRODUCTS") == PROJECT:
            actors.append("engineer")
        for actor in actors:
            gateway = stack.enter_context(
                ThreadingHTTPServer(("127.0.0.1", 0), Gateway)
            )
            gateway.actor = actor
            threading.Thread(target=gateway.serve_forever, daemon=True).start()
            stack.callback(gateway.shutdown)
            links[actor] = f"http://127.0.0.1:{gateway.server_port}"
            print(
                "Pilot simulation",
                actor,
                links[actor]
                + (
                    "/settings"
                    if actor == "admin"
                    else "/products?engineering-review"
                    if actor == "engineer"
                    else "/"
                ),
                flush=True,
            )
        if (
            temporal_port
            and os.environ.get("FACTORIUM_PRODUCTS") == PROJECT
            and os.environ.get("FACTORIUM_GENERATION") == PROJECT
        ):
            import product_runner

            stop = threading.Event()
            broker = product_runner.connect(port_number, lambda: token(folder, "builder"))
            # Only the local simulation supervises both identities. Never forward
            # the evaluator assertion or evidence to a build worker.
            pending = []

            def call(action, **fields):
                result = broker(action, **fields)
                if result.get("evaluate"):
                    pending.append(result["evaluate"])
                return result

            def poll():
                while not stop.wait(1):
                    try:
                        if pending:
                            import product_checks

                            evaluator = product_runner.connect(
                                port_number,
                                lambda: token(folder, "evaluator"),
                                "/v1/products/evaluation",
                            )
                            product_checks.once(evaluator, pending.pop(0))
                            continue
                        if os.environ.get("FACTORIUM_PREVIEW") == PROJECT and os.environ.get("FACTORIUM_EVALUATION") == PROJECT:
                            import product_preview
                            product_preview.once(product_runner.connect(port_number,lambda:token(folder,"evaluator"),"/v1/products/preview-worker"))
                        product_runner.once(
                            call,
                            temporal_port,
                            "target/debug/factorium-experiment",
                            stop=stop,
                        )
                    except product_runner.Fenced:
                        continue
                    except (
                        OSError,
                        RuntimeError,
                        ValueError,
                        subprocess.SubprocessError,
                    ):
                        print(
                            "Local product broker unavailable. Check worker, cache and lease.",
                            file=sys.stderr,
                        )

            thread = threading.Thread(target=poll, daemon=True)
            thread.start()
            stack.callback(thread.join, 15)
            stack.callback(stop.set)
        yield links


def main():
    with fixture() as (folder, cfg, env, profile):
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
            state = call("settings", "admin")
            assert state["keys"]["openai"] == "saved"
            call(
                "configure",
                "admin",
                cap=200000,
                generation=state["generation"],
                agents={},
                keys={},
            )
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
            Remote.hang = False
            Remote.broken = False
            state = call("settings", "admin")
            call(
                "configure",
                "admin",
                422,
                cap=0,
                generation=state["generation"],
                agents={},
                keys={},
            )
            call(
                "configure",
                "admin",
                cap=200000,
                generation=state["generation"],
                agents={"backend": {"model": "gpt-small", "limit": 65000}},
                keys={},
            )
            job = call("request", agent="backend", provider="openai", test=True)
            assert job["test"] and "repository" not in job
            done = call("approve", "reviewer", digest=job["digest"])
            assert (
                done["state"] == "complete" and done["tariff"]["model"] == "gpt-small"
            )
            assert call("settings", "admin")["spent"]["backend"] == 345
            print(
                "PASS approved synthetic agent dispatch using persisted provider key, model and limit"
            )

        profile.update(app_id=0, installation=0, repository=0, issue=0)
        (folder / "policy.json").write_text(json.dumps(profile))
        (folder / "github.pem").rename(folder / "unused.pem")
        subprocess.run([APP, "migrate"], env=cfg, check=True)
        with process([APP, "serve"], cfg, None) as child:
            await_port(child, int(cfg["PILOT_PORT"]))
            assert not call("list")["routing"]["issues"]
            call("request", expected=403, agent="intake", provider="anthropic")
            intent = dict(
                kind="studio",
                revision="a" * 64,
                mode="loan",
                goal="monitor",
                consent=True,
            )

            def suggest(provider, expected=200, **override):
                return call(
                    "request",
                    expected=expected,
                    agent="product",
                    provider=provider,
                    intent={**intent, **override},
                )

            suggest("openai", 403, consent=False)
            suggest("openai", 400, records=["private"])
            suggest("openai", 400, goal="send")
            for provider in ["openai", "anthropic"]:
                draft = suggest(provider)
                assert "repository" not in draft and draft["intent"] == intent
                call("approve", expected=403, digest=draft["digest"])
                done = call("approve", "reviewer", digest=draft["digest"])
                assert done["result"]["answer"] == {"first": "filtered"}
            late = suggest("openai", revision="b" * 64)
            Remote.sent.clear()
            Remote.release.clear()
            Remote.delay_studio = True
            with ThreadPoolExecutor(1) as pool:
                pending = pool.submit(
                    call, "approve", "reviewer", digest=late["digest"]
                )
                assert Remote.sent.wait(6)
                call("stop", "admin")
                Remote.release.set()
                result = pending.result(timeout=5)
                assert result["state"] == "uncertain" and not result["result"]
            call("resume", "admin")
            count = len(Remote.calls)
            assert (
                call("approve", "reviewer", digest=late["digest"])["state"]
                == "uncertain"
                and len(Remote.calls) == count
            )
            print(
                "PASS scoped Studio consent, model routes, stale completion and no resend"
            )
            for agent in call("settings", "admin")["catalog"]:
                trial = call("request", agent=agent["id"], provider="openai", test=True)
                assert trial["test"] and "repository" not in trial
            sql(
                env,
                "UPDATE pilot_control SET settings=jsonb_set(settings,'{keys,anthropic}',settings#>'{keys,openai}')",
            )
            call(
                "request", expected=503, agent="intake", provider="anthropic", test=True
            )
            assert call("settings", "admin")["keys"]["anthropic"] == "unavailable"
            print(
                "PASS all 20 synthetic prompts, GitHub-free admission and key substitution denial"
            )


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Enable assertions")
    main()
