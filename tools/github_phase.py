"""Exercise the actual HTTP connector against a loopback GitHub double only."""
import base64
import hashlib
import hmac
import json
import subprocess
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlsplit
from phase2 import cluster, request, process, await_port, b64, sql, login


class GitHub(BaseHTTPRequestHandler):
    challenge = ""
    issue = dict(
        id=77,
        number=7,
        state="open",
        title="Fix retry",
        updated_at="2026-01-01T00:00:00Z",
        body="UNTRUSTED BODY",
        repository_url="https://api.github.com/repos/example/widgets",
    )
    repo_id = 42
    repo_name = "example/widgets"
    permissions = {"issues": "read", "metadata": "read"}

    def log_message(self, *args):
        pass

    def reply(self, obj, status=200):
        data = json.dumps(obj).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        route = urlsplit(self.path)
        if route.path.startswith("/repos/example/widgets/issues"):
            assert self.headers["Authorization"] == "Bearer repo-token"
            if route.path.endswith("/7"):
                self.reply(self.issue)
            else:
                assert parse_qs(route.query)["state"] == ["all"]
                self.reply(
                    [self.issue, dict(self.issue, pull_request={}, number=8, id=78)]
                )
        elif route.path == "/installation/repositories":
            assert self.headers["Authorization"] == "Bearer repo-token"
            self.reply(
                dict(
                    total_count=1,
                    repositories=[
                        dict(
                            id=self.repo_id,
                            full_name=self.repo_name,
                            default_branch="main",
                            archived=False,
                            disabled=False,
                        )
                    ],
                )
            )
        elif route.path == "/login/oauth/authorize":
            q = parse_qs(route.query)
            assert q["code_challenge_method"] == ["S256"] and q["client_id"] == [
                "fixture"
            ]
            GitHub.challenge = q["code_challenge"][0]
            self.send_response(302)
            self.send_header(
                "Location", q["redirect_uri"][0] + "?code=ok&state=" + q["state"][0]
            )
            self.end_headers()
        elif (
            self.path == "/user"
            and self.headers.get("Authorization") == "Bearer temporary"
        ):
            self.reply(dict(id=909, login="example-dev"))
        else:
            self.reply({}, 404)

    def do_POST(self):
        body = self.rfile.read(int(self.headers["Content-Length"]))
        if self.path == "/app/installations/73/access_tokens":
            params = json.loads(body)
            assert params["repository_ids"] == [42]
            assert params["permissions"] == {"issues": "read"}
            jwt = self.headers["Authorization"].split()[1]
            header, claims, _ = jwt.split(".")

            def decode(v):
                return json.loads(base64.urlsafe_b64decode(v + "==="))

            assert (
                decode(header)["alg"] == "RS256" and decode(claims)["iss"] == "fixture"
            )
            self.reply(dict(token="repo-token", permissions=self.permissions), 201)
        elif self.path == "/login/oauth/access_token":
            params = parse_qs(body.decode())
            assert params["client_secret"] == ["fixture-only"]
            assert (
                b64(
                    hashlib.sha256(params["code_verifier"][0].encode()).digest()
                ).decode()
                == self.challenge
            )
            self.reply(dict(access_token="temporary", token_type="bearer"))
        else:
            self.reply({}, 404)


def check(env):
    cfg = request(env, "/v1/github")
    assert cfg["sso"] and not cfg["linked"]
    subprocess.run(["node", "apps/console/github.mjs"], env=env, check=True)
    assert sql(env, "SELECT count(*) FROM github_identities") == "0"
    assert (
        sql(env, "SELECT count(*) FROM audit WHERE detail::text LIKE '%temporary%'")
        == "0"
    )


def onboarding(env):
    p = "/v1/github/repositories"
    admin = login(env, "admin")
    viewer = login(env, "viewer")
    request(env, p, cookie=viewer, expected=403)
    assert request(env, p, cookie=admin)["allowed"] == [42]

    def act(action, key, expected=0, status=200, repo=42, actor=admin):
        return request(
            env,
            p,
            dict(action=action, key=key, expected=expected, repository=repo),
            actor,
            status,
        )

    act("connect", "viewer", status=403, actor=viewer)
    act("connect", "bad", status=403, repo=56)
    GitHub.repo_id = 66
    act("connect", "mismatch", status=409)
    GitHub.repo_id = 42
    GitHub.permissions["contents"] = "write"
    act("connect", "overbroad", status=403)
    del GitHub.permissions["contents"]
    row = act("connect", "connect")
    assert (
        row["name"] == "example/widgets"
        and row["version"] == 1
        and row == act("connect", "connect")
    )
    act("disconnect", "stale", status=409)
    GitHub.repo_name = "example/moved"
    assert act("connect", "renamed", 1)["name"] == "example/moved"
    act("disconnect", "disconnect", 2)
    assert not request(env, p, cookie=admin)["repositories"][0]["active"]
    GitHub.repo_name = "example/widgets"
    subprocess.run(
        ["node", "apps/console/repositories.mjs"],
        env=dict(env, ADMIN=admin),
        check=True,
    )
    assert (
        sql(env, "SELECT count(*) FROM audit WHERE detail::text LIKE '%repo-token%'")
        == "0"
    )
    print(
        "PASS GH2 scoped app token, denied drift, role, onboarding, rename and disconnect",
        flush=True,
    )


def issues(env):
    operator = login(env, "operator")
    editor = login(env, "editor")
    p = "/v1/github/repositories/42/issues"

    def items():
        return request(env, p, cookie=editor)

    request(env, p, {}, editor, 403)
    assert request(env, p, {}, operator)["changed"] == 0
    GitHub.repo_id = 55
    request(env, p, cookie=editor, expected=409)
    GitHub.repo_id = 42
    assert len(items()) == 1 and items()[0]["number"] == 7 and "body" not in items()[0]
    event = dict(
        installation=dict(id=73),
        repository=dict(id=42),
        action="closed",
        issue=dict(GitHub.issue, title="Forged"),
    )

    def deliver(key, expected=200, bad=False):
        raw = json.dumps(event).encode()
        sig = hmac.digest(
            b"fixture webhook secret for loopback only", raw, "sha256"
        ).hex()
        headers = {
            "X-GitHub-Event": "issues",
            "X-GitHub-Delivery": key,
            "X-Hub-Signature-256": "sha256=" + ("bad" if bad else sig),
        }
        return request(
            env, "/v1/github/webhook", event, headers=headers, expected=expected
        )

    deliver("bad", 403, True)
    event["installation"]["id"] = 10
    deliver("foreign", 403)
    event["installation"]["id"] = 73
    GitHub.issue.update(state="closed", updated_at="2026-01-02T00:00:00Z")
    assert deliver("close")["changed"] == 1
    assert deliver("close")["duplicate"]
    event["action"] = "edited"
    deliver("close", 409)
    assert items()[0]["state"] == "closed" and items()[0]["title"] == "Fix retry"
    GitHub.issue.update(state="open", updated_at="2026-01-01T00:00:00Z")
    assert (
        request(env, p, {}, operator)["changed"] == 0
        and items()[0]["state"] == "closed"
    )
    GitHub.issue.update(state="open", updated_at="2026-01-03T00:00:00Z")
    assert deliver("open")["changed"] == 1 and items()[0]["revision"] == 3
    assert sql(env, "SELECT count(*) FROM github_issues") == "3"
    assert sql(env, "SELECT count(*) FROM work_items") == "0"
    print(
        "PASS GH3 signed events, replay, independent refetch, PR exclusion, stale updates and reopening",
        flush=True,
    )


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(dir="/tmp", prefix="gh-") as tmp, cluster(
        Path(tmp)
    ) as env, ThreadingHTTPServer(("127.0.0.1", 0), GitHub) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        env = {k: v for k, v in env.items() if not k.startswith("FACTORIUM_GH_")}
        env.update(
            FACTORIUM_GH_MODE="test", FACTORIUM_GH_TEST_PORT=str(server.server_port)
        )
        subprocess.run(
            ["openssl", "genrsa", "-out", str(Path(tmp) / "fixture.pem"), "2048"],
            check=True,
            stderr=subprocess.DEVNULL,
        )
        env.update(FACTORIUM_GH_INSTALLATION="73", FACTORIUM_GH_REPOSITORIES="42")
        app = "target/debug/factorium"
        for _ in range(2):
            subprocess.run([app, "migrate"], env=env, check=True)
        with process([app, "serve"], dict(env, FACTORIUM_GH_MODE="off"), None) as api:
            await_port(api, int(env["FACTORIUM_PORT"]))
            assert not request(env, "/v1/github")["sso"]
            request(env, "/v1/github/start", {"link": False}, expected=403)
        with process([app, "serve"], env, None) as api:
            await_port(api, int(env["FACTORIUM_PORT"]))
            check(env)
            onboarding(env)
            issues(env)
