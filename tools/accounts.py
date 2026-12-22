"""Local account regression suite with a private disposable cluster."""
from phase2 import identity, cluster, login, request, ROOT, sql, process, await_port
import tempfile
import subprocess
from pathlib import Path


def check(env, folder):
    base = "/v1/accounts/"
    user = dict(email="User@Example.test", password="Synthetic credentials number 1")
    alt = "Updated synthetic credentials number 2"

    def post(action, body, status=200, cookie=""):
        return request(env, base + action, body, cookie, status)

    post("signup", dict(user, password="tiny"), 422)
    member = post("signup", user)
    post("signup", dict(user, email="user@example.test"), 409)
    assert request(env, ROOT, cookie=member)["role"] == "viewer"
    post("login", dict(user, password=alt), 401)
    post("logout", {}, cookie=member)
    request(env, ROOT, cookie=member, expected=401)
    member = post("login", user)
    post("password", dict(password=alt, current=alt), 401, member)
    post("password", dict(password=alt, current=user["password"]), 200, member)
    request(env, ROOT, cookie=member, expected=401)
    post("login", user, 401)
    other = post("login", dict(user, password=alt))

    def recover():
        post("forgot", dict(email=user["email"]))
        file = max((folder / "mail").glob("*.txt"), key=lambda f: f.stat().st_mtime_ns)
        assert file.stat().st_mode & 0o077 == 0
        return file.read_text().strip().split("#")[-1]

    post("forgot", dict(email="unknown@example.test"))
    token = recover()
    sql(env, "UPDATE accounts SET reset_expires=now()")
    post("reset", dict(token=token, password=alt), 401)
    token = recover()
    post("reset", dict(token=token, password="short"), 422)
    post("reset", dict(token=token, password=user["password"]))
    post("reset", dict(token=token, password=alt), 401)
    request(env, ROOT, cookie=other, expected=401)
    member = post("login", user)
    admin = login(env, "admin")
    directory = base + "members"
    request(env, directory, cookie=member, expected=403)
    row = request(env, directory, cookie=admin)[0]
    assert row["email"] == "user@example.test" and "salt" not in row
    request(
        env, "/v1/session", dict(assertion=identity(env, row["actor"])), expected=401
    )
    change = dict(actor=row["actor"], role="operator", enabled=True, version=1)
    post("members", change, 403, member)
    post("members", dict(change, role="admin"), 422, admin)
    post("members", change, 200, admin)
    post("members", change, 409, admin)
    request(env, ROOT, cookie=member, expected=401)
    member = post("login", user)
    assert request(env, ROOT, cookie=member)["role"] == "operator"
    post("members", dict(change, enabled=False, version=2), 200, admin)
    post("login", user, 401)
    request(env, ROOT, cookie=member, expected=401)
    post("members", dict(change, version=3), 200, admin)
    post("login", user)
    assert (
        sql(env, "SELECT count(*) FROM audit WHERE action='account.membership'") == "3"
    )
    assert (
        sql(
            env,
            "SELECT count(*) FROM audit WHERE detail::text LIKE '%credentials number%'",
        )
        == "0"
    )
    for _ in range(10):
        post("login", dict(user, email="absent@example.test"), 401)
    post("login", dict(user, email="absent@example.test"), 429)
    print(
        "PASS signup, sign-in, logout, password change, reset expiry/reuse, roles, suspension, session revocation and throttling",
        flush=True,
    )


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(dir="/tmp", prefix="fact-") as tmp, cluster(
        Path(tmp)
    ) as env:
        app = "target/debug/factorium"
        subprocess.run([app, "migrate"], env=env, check=True)
        with process([app, "serve"], env, None) as server:
            await_port(server, int(env["FACTORIUM_PORT"]))
            check(env, Path(tmp))
        subprocess.run([app, "migrate"], env=env, check=True)
        with process([app, "serve"], env, None) as server:
            await_port(server, int(env["FACTORIUM_PORT"]))
            assert request(
                env,
                "/v1/accounts/login",
                dict(
                    email="user@example.test", password="Synthetic credentials number 1"
                ),
            )
            subprocess.run(
                ["node", "apps/console/accounts.mjs"],
                env=dict(env, ADMIN=login(env, "admin")),
                check=True,
            )
