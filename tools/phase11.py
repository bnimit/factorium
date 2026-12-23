"""Private discovery drill using a disposable local database and fictional notes."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import subprocess
import tempfile
from uuid import uuid4

from phase2 import PROJECT, cluster, login, request, sql
from phase9 import BINARY
from test_phase1 import await_port, process

ROOT = "/v1/discoveries"


def main(browser):
    with tempfile.TemporaryDirectory(dir="/tmp") as tmp, cluster(Path(tmp)) as env:
        env.update(
            FACTORIUM_IDEAS=PROJECT,
            FACTORIUM_DISCOVERY=PROJECT,
            FACTORIUM_FACTORY_DEMO="ephemeral",
        )
        for _ in range(2):
            subprocess.run([BINARY, "migrate"], env=env, check=True)

        def serve(flag=PROJECT):
            return process([BINARY, "serve"], dict(env, FACTORIUM_DISCOVERY=flag), None)

        def ready(server):
            await_port(server, int(env["FACTORIUM_PORT"]))

        with serve() as server:
            ready(server)
            user = login(env, "operator")
            other = login(env, "maintainer")

            def call(path="", data=None, status=200):
                return request(env, ROOT + path, data, user, status)

            assert call()["items"] == []
            data = dict(
                note="Predict auroras near the cabin",
                goal="",
                features=[],
                excluded=[],
                answers=[],
                evidence=[],
            )
            new = dict(key=str(uuid4()), version=0, action="save", data=data)
            with ThreadPoolExecutor(2) as pool:
                a, b = pool.map(lambda _: call("", new), range(2))
            assert a == b and a["version"] == 1
            path = "/" + a["id"]
            assert call(path)["data"] == data
            request(env, ROOT + path, cookie=other, expected=403)
            call("", dict(new, data=dict(data, goal="changed")), 409)
            update = dict(
                new,
                key=str(uuid4()),
                version=1,
                data=dict(
                    data, features=["Forecast brightness"], excluded=["Book rooms"]
                ),
            )
            assert call(path + "/commands", update)["version"] == 2
            call(path + "/commands", dict(update, key=str(uuid4())), 409)
            sql(env, "REVOKE INSERT ON audit FROM factorium_app")
            call(path + "/commands", dict(update, key=str(uuid4()), version=2), 500)
            sql(env, "GRANT INSERT ON audit TO factorium_app")
            assert call(path)["version"] == 2
            assert not sql(
                env, "SELECT id FROM audit WHERE detail::text like '%auroras%'"
            ).strip()
            for k, v in [
                ("goal", "sk-ant-invalid"),
                ("features", [""]),
                ("owner", "forged"),
            ]:
                call("", dict(new, key=str(uuid4()), data=dict(data, **{k: v})), 422)
            for actor, project in [("maintainer", PROJECT), ("operator", "wrong")]:
                assert (
                    sql(
                        env,
                        f"SET factorium.tenant='fixture_tenant'; SET factorium.project='{project}'; SET factorium.discovery_owner='{actor}'; SELECT count(*) FROM discovery_drafts",
                        "factorium_app",
                    )
                    == "0"
                )
        with serve("off") as server:
            ready(server)
            call(path, None, 404)
        with serve() as server:
            ready(server)
            assert len(call(path)["history"]) == 2
            assert len(call()["items"]) == 1
            call(path + "/commands", dict(action="delete", key=str(uuid4()), version=2))
            call(path, None, 404)
            assert sql(env, "SELECT count(*) FROM discovery_revisions") == "0"
            if browser:
                subprocess.run(
                    ["node", "apps/console/phase11.mjs", env["FACTORIUM_PORT"]],
                    check=True,
                )
        print(
            "PASS private discovery, isolation, concurrency, rollback, restart and removal"
        )


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Enable assertions")
    parser = argparse.ArgumentParser()
    parser.add_argument("--browser", action="store_true")
    main(parser.parse_args().browser)
