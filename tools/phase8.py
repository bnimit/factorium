"""Isolated engineering exercises using the pilot's real HTTP clients."""
import json
import hashlib
import base64
import http.client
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


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Enable assertions")
    main()
