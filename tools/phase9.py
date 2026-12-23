"""Local idea workflow. No external services."""
import subprocess
import tempfile
from pathlib import Path
from concurrent.futures import ThreadPoolExecutor
from phase2 import cluster, request, login, sql, PROJECT
from test_phase1 import await_port, process

BINARY = "target/debug/factorium"
ROOT = "/v1/factory/ideas"


def drill(env):
    user = login(env, "operator")
    reviewer = login(env, "maintainer")
    for role in ["viewer", "editor", "outsider"]:
        request(env, ROOT, cookie=login(env, role), expected=403)
    note = dict(
        note="Help my parents remember paid bills",
        kind="new",
        summary="Bills",
        answers={},
    )
    body = dict(action="save", key="save", version=0, data=note)
    request(env, ROOT, body, reviewer, 403)
    request(env, ROOT, dict(body, data=dict(note, note="ghp_example")), user, 422)
    saved = request(env, ROOT, body, user)
    assert saved == request(env, ROOT, body, user)
    assert not request(env, ROOT, cookie=reviewer)["ideas"]
    assert "parents" not in sql(env, "SELECT request FROM commands WHERE key='save'")

    def race(n):
        update = dict(
            body,
            key=str(n),
            id=saved["id"],
            version=1,
            data=dict(note, answers=dict(access=str(n))),
        )
        try:
            return request(env, ROOT, update, user)["version"]
        except AssertionError as ex:
            assert ex.args[0][2] == 409
            return 0

    with ThreadPoolExecutor(2) as pool:
        assert sorted(pool.map(race, [1, 2])) == [0, 2]
    assert len(request(env, ROOT, cookie=user)["ideas"][0]["state"]["versions"]) == 2
    print(
        "PASS private drafts, denial, replay, audit minimization and racing edits",
        flush=True,
    )
    return user


def main():
    with tempfile.TemporaryDirectory(dir="/tmp", prefix="f9-") as tmp, cluster(
        Path(tmp)
    ) as env:
        env.update(FACTORIUM_FACTORY_DEMO="ephemeral", FACTORIUM_IDEAS=PROJECT)
        for _ in range(2):
            subprocess.run([BINARY, "migrate"], env=env, check=True)
        port = int(env["FACTORIUM_PORT"])
        with process([BINARY, "serve"], env, None) as server:
            await_port(server, port)
            user = drill(env)
        with process([BINARY, "serve"], env, None) as server:
            await_port(server, port)
            assert request(env, ROOT, cookie=user)["ideas"][0]["version"] == 2
            subprocess.run(["node", "apps/console/phase9.mjs", str(port)], check=True)
        with process(
            [BINARY, "serve"], dict(env, FACTORIUM_IDEAS="off"), None
        ) as server:
            await_port(server, port)
            request(env, ROOT, cookie=user, expected=404)


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Enable assertions")
    main()
