"""Isolated engineering exercises using the pilot's real HTTP clients."""
import json
import threading
import io
from contextlib import contextmanager
import subprocess
import sys
from phase2 import sql
from engineering_runner import check
import hashlib
import base64
import http.client
from concurrent.futures import ThreadPoolExecutor
from phase6 import Remote, fixture, token, APP
from test_phase1 import process, await_port

BASE = "module.exports = n => n < 0 ? n : n;\n"
FIX = "module.exports = n => Math.abs(n);\n"
TESTS = json.dumps([dict(input=-3, expected=3), dict(input=2, expected=2)])
ROOT = "/repos/team/widgets"
REV = "a" * 40
HEAD = "e" * 40
EDIT = "f" * 40
TREE = "b" * 40
SRC = "c" * 40
CASES = "d" * 40


def digest(s):
    return hashlib.sha256(s.encode()).hexdigest()


scope = dict(
    source="src/absolute.cjs",
    source_sha256=digest(BASE),
    tests="test/examples.json",
    tests_sha256=digest(TESTS),
    delivery=dict(
        operator_login="author",
        operator_id=101,
        reviewer_login="lead",
        reviewer_id=102,
        check="test",
        check_app=88,
    ),
)


class Forge(Remote):
    title = "Calculate absolute values"
    mode = "100644"
    truncated = False
    source = BASE
    calls = []
    answer = FIX
    writes = []
    pulls = []
    branch = None
    message = None
    check_id = 11
    trusted = True
    permitted = True
    lose = True

    def do_POST(self):
        if self.path not in ["/v1/messages", "/v1/responses"]:
            data = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            if self.path == "/app/installations/77/access_tokens":
                assert data["repository_ids"] == [42]
                perm = data["permissions"]
                token = (
                    "branch"
                    if perm.get("contents") == "write"
                    else "pr"
                    if perm.get("pull_requests") == "write"
                    else "selected"
                )
                assert (
                    token == "selected" or sum(v == "write" for v in perm.values()) == 1
                )
                return self.reply(
                    dict(token=token, permissions=dict(metadata="read", **perm)), 201
                )
            path = self.path[len(ROOT) :]
            self.writes.append(path)
            if path == "/pulls":
                assert (
                    self.headers["Authorization"] == "Bearer pr"
                    and data["draft"]
                    and data["head"] == self.branch
                    and data["base"] == "main"
                )
                record = dict(
                    number=9,
                    state="open",
                    draft=True,
                    title=data["title"],
                    body=data["body"],
                    head=dict(repo=dict(id=42), sha=HEAD, ref=self.branch),
                    base=dict(repo=dict(id=42), sha=REV, ref="main"),
                )
                self.pulls.append(record)
                if self.lose:
                    return self.reply({}, 502)
                return self.reply(record, 201)
            assert self.headers["Authorization"] == "Bearer branch"
            if path == "/git/trees":
                assert data == dict(
                    base_tree=TREE,
                    tree=[
                        dict(
                            mode="100644",
                            type="blob",
                            path=scope["source"],
                            content=FIX,
                        )
                    ],
                )
                return self.reply(dict(sha="1" * 40), 201)
            if path == "/git/commits":
                assert data["parents"] == [REV] and data["tree"] == "1" * 40
                Forge.message = data["message"]
                return self.reply(dict(sha=HEAD), 201)
            if path == "/git/refs":
                assert (
                    data["sha"] == HEAD
                    and data["ref"].startswith("refs/heads/factorium-")
                    and not self.branch
                )
                Forge.branch = data["ref"].split("/")[-1]
                return self.reply(dict(ref=data["ref"]), 201)
            raise AssertionError(path)
        raw = self.rfile.read(int(self.headers["Content-Length"]))
        data = json.loads(raw)
        if self.demo and "untrusted_module" not in str(data):
            self.rfile = io.BytesIO(raw)
            return super().do_POST()
        ai = self.path == "/v1/responses"
        if ai:
            assert (
                self.demo or self.headers["Authorization"] == "Bearer test-only"
            ) and data["store"] is False
        else:
            assert self.demo or self.headers["x-api-key"] == "test-only"
        body = json.loads(data["input"] if ai else data["messages"][0]["content"])
        idea = body.pop("untrusted_idea", None)
        plan = body.pop("proposed_plan", None)
        answers = body.pop("operator_answers", None)
        assert body == dict(
            untrusted_issue=self.title, path=scope["source"], untrusted_module=BASE
        )
        assert "tools" not in data and "PRIVATE BODY" not in str(data)
        schema = data["text"]["format"] if ai else data["output_config"]["format"]
        self.calls.append(self.path)
        if "complexity" in schema["schema"]["required"]:
            assert idea and not plan
            text = json.dumps(
                dict(
                    outcome="Show distances as positive values.",
                    criteria="A negative distance returns its magnitude. Positive values stay unchanged.",
                    steps="Check signs then verify zero.",
                    questions="Should zero stay zero?",
                    risks="Non-numeric input is outside this change.",
                    complexity="standard",
                )
            )
        else:
            assert schema["schema"]["required"] == ["replacement", "rationale"]
            if idea:
                assert plan["complexity"] == "standard" and answers
            text = json.dumps(
                dict(replacement=self.answer, rationale="Handle negative numbers.")
            )
        usage = dict(input_tokens=25, output_tokens=18)
        if ai:
            return self.reply(
                dict(
                    object="response",
                    id="resp_fix",
                    model=data["model"],
                    status="completed",
                    usage=usage,
                    output=[
                        dict(
                            type="message",
                            role="assistant",
                            status="completed",
                            content=[dict(type="output_text", text=text)],
                        )
                    ],
                )
            )
        self.reply(
            dict(
                id="msg_fix",
                model=data["model"],
                type="message",
                role="assistant",
                stop_reason="end_turn",
                usage=usage,
                content=[dict(type="text", text=text)],
            )
        )

    def do_GET(self):
        auth = self.headers["Authorization"]
        assert auth in ["Bearer selected", "Bearer pr", "Bearer branch"]
        if (
            self.path.startswith("/installation/repositories")
            or self.path == ROOT + "/commits/main"
        ):
            self.headers.replace_header("Authorization", "Bearer selected")
            return super().do_GET()
        path = self.path[len(ROOT) :]
        if path.startswith("/collaborators/"):
            return self.reply(
                dict(
                    user=dict(id=101 if "/author/" in path else 102),
                    permission="write" if self.permitted else "read",
                )
            )
        if path.startswith("/git/ref/heads/"):
            return self.reply(
                dict(ref="refs/heads/" + self.branch, object=dict(sha=HEAD))
            )
        if path == "/commits/" + HEAD:
            return self.reply(
                dict(
                    sha=HEAD,
                    parents=[dict(sha=REV)],
                    commit=dict(message=self.message),
                    files=[dict(filename=scope["source"], status="modified", sha=EDIT)],
                )
            )
        if path == "/git/blobs/" + EDIT:
            return self.reply(
                dict(
                    sha=EDIT,
                    encoding="base64",
                    content=base64.b64encode(FIX.encode()).decode(),
                )
            )
        if "/check-runs?" in path:
            return self.reply(
                dict(
                    total_count=1,
                    check_runs=[
                        dict(
                            name="test",
                            status="completed",
                            head_sha=HEAD,
                            conclusion="success",
                            app=dict(id=88 if self.trusted else 89),
                            id=self.check_id,
                        )
                    ],
                )
            )
        if path.startswith("/pulls?"):
            return self.reply(self.pulls)
        if not self.path.startswith(ROOT + "/git/"):
            return super().do_GET()
        assert self.headers["Authorization"] == "Bearer selected"
        path = self.path[len(ROOT) :]
        if path == "/git/commits/" + REV:
            return self.reply(dict(sha=REV, tree=dict(sha=TREE)))
        if path == "/git/trees/" + TREE + "?recursive=1":
            return self.reply(
                dict(
                    sha=TREE,
                    truncated=self.truncated,
                    tree=[
                        dict(
                            type="blob",
                            mode=self.mode,
                            path=scope["source"],
                            size=len(self.source),
                            sha=SRC,
                        ),
                        dict(
                            type="blob",
                            mode="100644",
                            path=scope["tests"],
                            size=len(TESTS),
                            sha=CASES,
                        ),
                        dict(type="blob", mode="100644", path=".env", sha="0" * 40),
                    ],
                )
            )
        for key, content in [(SRC, self.source), (CASES, TESTS)]:
            if path == "/git/blobs/" + key:
                return self.reply(
                    dict(
                        sha=key,
                        encoding="base64",
                        content=base64.b64encode(content.encode()).decode(),
                    )
                )
        raise AssertionError(path)


@contextmanager
def verifier(folder, env):
    sql(
        env,
        "CREATE ROLE pilot_runner LOGIN; GRANT SELECT ON pilot_pending TO pilot_runner; GRANT EXECUTE ON FUNCTION pilot_record_check(text,jsonb) TO pilot_runner",
    )
    stop = threading.Event()

    def poll():
        while not stop.wait(2):
            if sql(env, "SELECT count(*) FROM pilot_pending") != "0":
                subprocess.run(
                    [sys.executable, "-B", "tools/engineering_runner.py"],
                    env=dict(
                        env,
                        PGHOST=str(folder),
                        PGPORT="5432",
                        PGUSER="pilot_runner",
                        PGDATABASE="postgres",
                    ),
                    check=True,
                )

    worker = threading.Thread(target=poll, daemon=True)
    worker.start()
    try:
        yield
    finally:
        stop.set()
        worker.join(timeout=30)


def main():
    with fixture(remote=Forge, engineering=scope) as (folder, cfg, env, _), process(
        [APP, "serve"], cfg, None
    ) as child:
        await_port(child, int(cfg["PILOT_PORT"]))

        def call(action, who="operator", expected=200, **fields):
            conn = http.client.HTTPConnection(
                "127.0.0.1", int(cfg["PILOT_PORT"]), timeout=45
            )
            conn.request(
                "POST",
                "/pilot",
                json.dumps(dict(action=action, **fields)),
                {
                    "Authorization": "Bearer " + token(folder, who),
                    "X-Factorium": "pilot",
                    "Content-Type": "application/json",
                },
            )
            r = conn.getresponse()
            raw = r.read()
            conn.close()
            assert r.status == expected, (action, r.status, raw[:120])
            assert b"PRIVATE BODY" not in raw and b"test-only" not in raw
            return json.loads(raw) if raw else None

        call("inspect", "reviewer", 403)
        call("inspect", expected=400, path=".env")
        inspection = call("inspect")
        assert (
            inspection["revision"] == REV
            and inspection["inspection"]["content"] == BASE
        )
        for key, value in [("mode", "120000"), ("truncated", True), ("source", FIX)]:
            old = getattr(Forge, key)
            setattr(Forge, key, value)
            call("inspect", expected=409)
            setattr(Forge, key, old)
        assert not Forge.calls
        print(
            "PASS pinned source and tests, symlink, truncated tree, drift and scope denial",
            flush=True,
        )

        def generate(provider, **options):
            req = call("request", agent="backend", provider=provider, **options)
            assert req["state"] == "review" and "expected" not in req["evidence"]
            key = req["digest"]
            call("approve", expected=403, digest=key)
            Forge.source = FIX
            call("approve", "reviewer", 409, digest=key)
            Forge.source = BASE
            with ThreadPoolExecutor(2) as pool:
                list(
                    pool.map(
                        lambda _: call("approve", "reviewer", digest=key), range(2)
                    )
                )
            return call("approve", "reviewer", digest=key)

        call(
            "request",
            agent="backend_edit",
            test=True,
            provider="anthropic",
            expected=400,
        )
        light = call("request", agent="intake", provider="openai")
        assert (
            light["tariff"]["model"] == "gpt-small"
            and light["selection"]["mode"] == "auto"
        )
        Forge.title = "Review permissions before login"
        deep = call("request", agent="intake", provider="openai")
        assert deep["tariff"]["model"] == "gpt-test"
        manual = call("request", agent="intake", provider="openai", model="gpt-small")
        assert (
            manual["selection"]["mode"] == "manual"
            and manual["tariff"]["model"] == "gpt-small"
        )
        Forge.title = "Calculate absolute values"
        note = dict(kind="idea", note="Always display distances as positive values")
        planning = call("request", agent="product", provider="openai", intent=note)
        intent = dict(
            kind="build", plan=planning["digest"], answers="Keep zero unchanged."
        )
        call(
            "request",
            agent="backend",
            provider="anthropic",
            intent=intent,
            expected=409,
        )
        result = call("approve", "reviewer", digest=planning["digest"])
        assert result["result"]["answer"]["criteria"]
        a = generate("anthropic", intent=intent)
        assert (
            a["selection"]["target"] == "standard"
            and "Keep zero unchanged" in a["evidence"]
        )
        assert a["result"]["answer"]["replacement"] == FIX
        Forge.answer = "module.exports = n => 3;\n"
        b = generate("openai")
        assert b["result"]["answer"]["replacement"] == Forge.answer
        assert Forge.calls == ["/v1/responses", "/v1/messages", "/v1/responses"]
        assert call("list")["committed"] == 1035
        Forge.title = "Ineligible output"
        Forge.answer = "\x60\x60\x60js\\nmodule.exports = x => x;"
        assert generate("openai")["state"] == "uncertain"
        assert len(Forge.calls) == 4 and call("list")["committed"] == 61707
        Forge.title = "Calculate absolute values"
        Forge.answer = FIX
        print(
            "PASS coding routes, held-out cases, stale source, concurrent approval and cost",
            flush=True,
        )

        sql(
            env,
            "CREATE ROLE pilot_runner LOGIN; GRANT SELECT ON pilot_pending TO pilot_runner; GRANT EXECUTE ON FUNCTION pilot_record_check(text,jsonb) TO pilot_runner",
        )
        assert (
            sql(
                env,
                "SELECT has_table_privilege('pilot_runner','pilot_control','SELECT') OR has_table_privilege('pilot_api','pilot_checks','INSERT') OR has_function_privilege('pilot_api','pilot_record_check(text,jsonb)','EXECUTE')",
            )
            == "f"
        )
        for _ in range(3):
            subprocess.run(
                [sys.executable, "-B", "tools/engineering_runner.py"],
                env=dict(
                    env,
                    PGHOST=str(folder),
                    PGPORT="5432",
                    PGUSER="pilot_runner",
                    PGDATABASE="postgres",
                ),
                check=True,
            )
        rows = {j["digest"]: j["verification"] for j in call("list")["jobs"]}
        good = rows[a["digest"]]
        assert (
            good["status"] == "passed"
            and good["baseline"] == [False, True]
            and good["candidate"] == digest(FIX)
        )
        assert rows[b["digest"]]["status"] == "failed"
        assert rows[b["digest"]]["results"] == [True, False]
        assert sql(env, "SELECT count(*) FROM pilot_checks") == "2"
        assert (
            check(dict(inspection=inspection["inspection"], replacement=BASE))["status"]
            == "blocked"
        )
        print(
            "PASS isolated baseline, fix, regression, no-op, privilege separation and replay",
            flush=True,
        )

        call("propose", expected=409, digest=b["digest"], kind="branch")
        key = a["digest"]
        call("propose", expected=409, digest=key, kind="draft")
        call("propose", "reviewer", 403, digest=key, kind="branch")
        if "--browser" in sys.argv:
            subprocess.run(
                ["node", "apps/console/phase8.mjs"],
                input=json.dumps(
                    dict(
                        origin=f"http://127.0.0.1:{cfg['PILOT_PORT']}",
                        operator=token(folder, "operator"),
                        reviewer=token(folder, "reviewer"),
                        key=key,
                    )
                ),
                text=True,
                check=True,
            )
        proposal = call("propose", digest=key, kind="branch")["delivery"][0]
        decision = dict(
            digest=key,
            subject=proposal["subject"],
            approve=True,
            reason="Inspected exact candidate and evidence",
        )
        call("decide", expected=403, **decision)
        denied = call("decide", "reviewer", **dict(decision, approve=False))
        assert denied["delivery"][0]["state"] == "rejected"
        renewed = call("propose", digest=key, kind="branch")["delivery"][0]
        assert renewed["subject"] != proposal["subject"]
        decision["subject"] = renewed["subject"]
        Forge.title = "Changed title"
        call("decide", "reviewer", 409, **decision)
        Forge.title = "Calculate absolute values"
        Forge.permitted = False
        call("decide", "reviewer", 409, **decision)
        Forge.permitted = True
        assert not Forge.writes
        for _ in range(2):
            assert (
                call("decide", "reviewer", **decision)["delivery"][0]["state"]
                == "confirmed"
            )
        assert Forge.writes == ["/git/trees", "/git/commits", "/git/refs"]
        Forge.trusted = False
        call("propose", expected=409, digest=key, kind="draft")
        Forge.trusted = True
        draft = call("propose", digest=key, kind="draft")["delivery"][0]
        decision["subject"] = draft["subject"]
        Forge.check_id += 1
        call("decide", "reviewer", 409, **decision)
        Forge.check_id -= 1
        assert not Forge.pulls
        assert (
            call("decide", "reviewer", **decision)["delivery"][0]["state"] == "sending"
        )
        call("decide", "reviewer", 409, **decision)
        result = call("reconcile", digest=key, subject=draft["subject"])
        assert result["delivery"][0]["receipt"]["number"] == 9
        assert len(Forge.pulls) == 1 and Forge.writes.count("/pulls") == 1
        print(
            "PASS branch authorization, CI drift, independent draft approval and read-only recovery",
            flush=True,
        )


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Enable assertions")
    main()
    if "--demo-browser" in sys.argv:
        from phase6 import preview

        with preview(engineering=True) as links:
            subprocess.run(
                ["node", "apps/console/engineering-demo.mjs"],
                input=json.dumps(links),
                text=True,
                check=True,
            )
