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
    base_sha = "b" * 40
    head_sha = "a" * 40
    permission = "write"
    check = "success"
    check_app = 111
    pulls = []
    user = 909
    lose = False
    hide = False
    drift = False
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
        if route.path.startswith("/repos/example/widgets/branches/"):
            head = route.path.rsplit("/", 1)[1]
            self.reply(
                dict(
                    name=head,
                    commit=dict(sha=self.base_sha if head == "main" else self.head_sha),
                )
            )
        elif route.path.endswith("/check-runs"):
            self.reply(
                dict(
                    total_count=1,
                    check_runs=[
                        dict(
                            id=45,
                            name="ci",
                            app=dict(id=self.check_app),
                            status="completed",
                            conclusion=self.check,
                            head_sha=self.head_sha,
                        )
                    ],
                )
            )
        elif route.path == "/repos/example/widgets/collaborators/dev911/permission":
            self.reply(dict(permission=self.permission, user=dict(id=911)))
        elif route.path == "/repos/example/widgets/pulls":
            head = parse_qs(route.query)["head"][0].split(":")[1]
            self.reply(
                []
                if self.hide
                else [pr for pr in self.pulls if pr["head"]["ref"] == head]
            )
        elif route.path.startswith("/repos/example/widgets/issues"):
            assert self.headers["Authorization"] == "Bearer repo-token"
            if route.path.endswith("/7"):
                self.reply(self.issue)
            else:
                assert parse_qs(route.query)["state"] == ["all"]
                self.reply(
                    [self.issue, dict(self.issue, pull_request={}, number=8, id=78)]
                )
        elif route.path == "/installation/repositories":
            assert self.headers["Authorization"] in (
                "Bearer repo-token",
                "Bearer write-token",
            )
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
            self.reply(
                dict(
                    id=self.user,
                    login="example-dev" if self.user == 909 else "dev" + str(self.user),
                )
            )
        else:
            self.reply({}, 404)

    def do_POST(self):
        body = self.rfile.read(int(self.headers["Content-Length"]))
        if self.path == "/repos/example/widgets/pulls":
            assert self.headers["Authorization"] == "Bearer write-token"
            data = json.loads(body)
            assert (
                data["draft"] and data["base"] == "main" and "factorium" in data["body"]
            )

            def ref(name, sha):
                return dict(ref=name, sha=sha, repo={"id": 42})

            pr = dict(
                data,
                number=101 + len(self.pulls),
                head=ref(data["head"], self.head_sha),
                base=ref("main", self.base_sha),
            )
            self.pulls.append(pr)
            if self.lose:
                GitHub.lose = False
                self.reply({}, 502)
            else:
                self.reply(pr, 201)
        elif self.path == "/app/installations/73/access_tokens":
            params = json.loads(body)
            assert params["repository_ids"] == [42]
            perms = params["permissions"]
            if self.drift and perms.get("pull_requests") == "write":
                GitHub.head_sha = "d" * 40
            if "pull_requests" in perms:
                assert perms["pull_requests"] in ("read", "write")
            else:
                assert perms in (
                    {"issues": "read"},
                    {"contents": "read", "issues": "read", "checks": "read"},
                )
            jwt = self.headers["Authorization"].split()[1]
            header, claims, _ = jwt.split(".")

            def decode(v):
                return json.loads(base64.urlsafe_b64decode(v + "==="))

            assert (
                decode(header)["alg"] == "RS256" and decode(claims)["iss"] == "fixture"
            )
            self.reply(
                dict(
                    token="write-token"
                    if perms.get("pull_requests") == "write"
                    else "repo-token",
                    permissions=self.permissions
                    if len(perms) == 1 and "issues" in perms
                    else dict(perms, metadata="read"),
                ),
                201,
            )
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
    from phase7 import brief

    source = dict(repo=42, number=7, revision=items()[0]["revision"])
    request(env, "/v1/factory", dict(brief("github-intake"), source=source), operator)
    source["revision"] += 1
    request(env, "/v1/factory", dict(brief("stale-intake"), source=source), operator, 409)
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


def linked(env, id, role):
    import http.client

    def hit(method, path, cookie="", body=None):
        conn = http.client.HTTPConnection("127.0.0.1", int(env["FACTORIUM_PORT"]))
        conn.request(
            method,
            path,
            json.dumps(body) if body else None,
            {
                "Cookie": cookie,
                "Content-Type": "application/json",
                "X-Factorium": "local",
            },
        )
        r = conn.getresponse()
        data = r.read()
        assert r.status in (200, 303), (r.status, data)
        return (
            data,
            r.getheader("Location"),
            (r.getheader("Set-Cookie") or "").split(";")[0],
        )

    cookie = request(
        env,
        "/v1/accounts/signup",
        dict(email=f"dev{id}@example.test", password="Synthetic integration example"),
    )
    actor = request(env, "/v1/accounts/me", cookie=cookie)["actor"]
    request(
        env,
        "/v1/accounts/members",
        dict(actor=actor, role=role, version=1, enabled=True),
        login(env, "admin"),
    )
    cookie = request(
        env,
        "/v1/accounts/login",
        dict(email=f"dev{id}@example.test", password="Synthetic integration example"),
    )
    GitHub.user = id
    for link in [True, False]:
        raw, _, flow = hit("POST", "/v1/github/start", cookie, dict(link=link))
        query = parse_qs(urlsplit(json.loads(raw)["url"]).query)
        GitHub.challenge = query["code_challenge"][0]
        _, redirect, session = hit(
            "GET", "/v1/github/callback?code=ok&state=" + query["state"][0], flow
        )
        assert redirect == "/?account=home"
    return cookie, session


def drafts(env):
    _, creator = linked(env, 910, "operator")
    pwd, reviewer = linked(env, 911, "editor")
    path = "/v1/github/repositories/42/drafts"

    def propose(key, expected=200, head=None):
        return request(
            env,
            path,
            dict(
                key=key,
                issue=7,
                head=head or "feature-" + key,
                title="Fix retry",
                body="Preserve failed records",
                uat="Reviewed synthetic UAT report 7",
                cost_micros=100000,
            ),
            creator,
            expected,
        )

    def decide(row, status=200, action="approve", who=reviewer):
        return request(
            env,
            path + "/" + row["id"],
            dict(action=action, digest=row["digest"], reason="Independent check"),
            who,
            status,
        )

    GitHub.check_app = 112
    propose("wrong-provider", 409)
    GitHub.check_app = 111
    GitHub.check = "failure"
    propose("failed", 409)
    GitHub.check = "success"
    first = propose("one")
    assert first == propose("one") and first["status"] == "pending" and not GitHub.pulls
    decide(first, 403, who=creator)
    decide(first, 403, who=pwd)
    decide(dict(first, digest="different"), 409)
    GitHub.issue["title"] += " changed"
    decide(first, 409)
    GitHub.issue["title"] = GitHub.issue["title"].removesuffix(" changed")
    GitHub.permission = "read"
    decide(first, 403)
    GitHub.permission = "write"
    GitHub.head_sha = "f" * 40
    decide(first, 409)
    GitHub.head_sha = "a" * 40
    GitHub.base_sha = "c" * 40
    decide(first, 409)
    GitHub.base_sha = "b" * 40
    GitHub.check = "failure"
    decide(first, 409)
    GitHub.check = "success"
    assert decide(first, action="reject")["status"] == "rejected"
    decide(first, 409)
    old = propose("expired")
    sql(env, "UPDATE github_drafts SET expires=now()")
    decide(old, 409)
    stopped = propose("stopped")
    sql(env, "UPDATE projects SET open=false,version=version+1")
    decide(stopped, 409)
    sql(env, "UPDATE projects SET open=true,version=version+1")
    decide(stopped, 409)
    assert not GitHub.pulls
    revoked = propose("revoked")
    sql(
        env,
        "UPDATE accounts SET enabled=false WHERE actor=(SELECT actor FROM github_identities WHERE github_id=910)",
    )
    decide(revoked, 409)
    sql(
        env,
        "UPDATE accounts SET enabled=true WHERE actor=(SELECT actor FROM github_identities WHERE github_id=910)",
    )
    assert not GitHub.pulls
    ready = propose("ready")
    from concurrent.futures import ThreadPoolExecutor

    with ThreadPoolExecutor(3) as pool:
        replies = list(pool.map(lambda _: decide(ready), range(3)))
    assert len(GitHub.pulls) == 1
    saved = decide(ready)
    assert saved["status"] == "confirmed" and saved["receipt"]["number"] == 101
    assert all(r["status"] in ("sending", "confirmed") for r in replies)
    GitHub.hide = True
    decide(propose("duplicate", head="feature-ready"), 409)
    GitHub.hide = False
    lost = propose("lost")
    GitHub.lose = True
    assert decide(lost)["status"] == "uncertain"
    assert decide(lost)["status"] == "uncertain"
    assert decide(lost, action="reconcile")["status"] == "confirmed"
    assert len(GitHub.pulls) == 2 and all(p["draft"] for p in GitHub.pulls)
    assert (
        sql(env, "SELECT count(*) FROM audit WHERE action='github.draft_approved'")
        == "2"
    )
    assert sql(env, "SELECT count(*) FROM grants") == "0"
    subprocess.run(
        ["node", "apps/console/drafts.mjs"],
        env=dict(env, CREATOR=creator, REVIEWER=reviewer),
        check=True,
    )
    assert len(GitHub.pulls) == 3 and GitHub.pulls[-1]["draft"]
    race = propose("race")
    GitHub.drift = True
    assert decide(race)["status"] == "uncertain"
    decide(race, 409, "reconcile")
    assert len(GitHub.pulls) == 3
    assert (
        int(
            sql(
                env,
                "SELECT count(*) FROM audit WHERE action='github.draft_blocked' AND detail->>'cause'='conflict'",
            )
        )
        >= 4
    )
    print(
        "PASS GH4 two identities, exact SHA and check binding, denial, rejection, expiry, project stop, concurrent approval and lost response",
        flush=True,
    )


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Python assertions must be enabled")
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
        env.update(
            FACTORIUM_GH_DRAFTS="enabled",
            FACTORIUM_GH_REVIEWER="911",
            FACTORIUM_GH_CHECK_APP="111",
            FACTORIUM_GH_CHECK="ci",
        )
        app = "target/debug/factorium"
        for _ in range(2):
            subprocess.run([app, "migrate"], env=env, check=True)
        with process([app, "serve"], dict(env, FACTORIUM_GH_MODE="off"), None) as api:
            await_port(api, int(env["FACTORIUM_PORT"]))
            assert not request(env, "/v1/github")["sso"]
            request(env, "/v1/github/start", {"link": False}, expected=403)
        with process([app, "serve"], dict(env, FACTORIUM_GH_DRAFTS="off"), None) as api:
            await_port(api, int(env["FACTORIUM_PORT"]))
            admin = login(env, "admin")
            assert not request(env, "/v1/github/repositories", cookie=admin)["drafts"]
            request(
                env, "/v1/github/repositories/42/drafts", cookie=admin, expected=403
            )
        with process([app, "serve"], env, None) as api:
            await_port(api, int(env["FACTORIUM_PORT"]))
            check(env)
            onboarding(env)
            issues(env)
            drafts(env)
