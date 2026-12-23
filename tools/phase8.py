"""Isolated engineering exercises using the pilot's real HTTP clients."""
import json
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
)


class Forge(Remote):
    title = "Calculate absolute values"
    mode = "100644"
    truncated = False
    source = BASE
    calls = []
    answer = FIX

    def do_POST(self):
        if self.path not in ["/v1/messages", "/v1/responses"]:
            return super().do_POST()
        data = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        ai = self.path == "/v1/responses"
        if ai:
            assert (
                self.headers["Authorization"] == "Bearer test-only"
                and data["store"] is False
            )
        else:
            assert self.headers["x-api-key"] == "test-only"
        body = json.loads(data["input"] if ai else data["messages"][0]["content"])
        assert body == dict(
            untrusted_issue=self.title, path=scope["source"], untrusted_module=BASE
        )
        assert "tools" not in data and "PRIVATE BODY" not in str(data)
        schema = data["text"]["format"] if ai else data["output_config"]["format"]
        assert schema["schema"]["required"] == ["replacement", "rationale"]
        self.calls.append(self.path)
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

        def generate(provider):
            req = call("request", agent="backend", provider=provider)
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
        a = generate("anthropic")
        assert a["result"]["answer"]["replacement"] == FIX
        Forge.answer = "module.exports = n => 3;\n"
        b = generate("openai")
        assert b["result"]["answer"]["replacement"] == Forge.answer
        assert Forge.calls == ["/v1/messages", "/v1/responses"]
        assert call("list")["committed"] == 690
        Forge.title = "Ineligible output"
        Forge.answer = "\x60\x60\x60js\\nmodule.exports = x => x;"
        assert generate("openai")["state"] == "uncertain"
        assert len(Forge.calls) == 3 and call("list")["committed"] == 61362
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


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Enable assertions")
    main()
