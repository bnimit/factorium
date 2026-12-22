"""Phase 3 fixture acceptance. Isolated from running demos."""
from pathlib import Path
import os
import subprocess
import tempfile
import time
from phase2 import (
    identity,
    cluster,
    deliver,
    login,
    request,
    ROOT,
    start,
    wait_phase,
)
from test_phase1 import port, process, await_port


def registry(env, operator, viewer, run):
    editor = login(env, "editor")
    reviewer = login(env, "maintainer")
    path = ROOT + "/agents/backend/versions"
    before = request(env, path, cookie=viewer)
    assert before["active"] == 1
    prompt = (
        before["versions"][0]["prompt"]
        + "\nVerify {{criterion}} before recording evidence."
    )

    def edit(key, expected, action, **values):
        return dict(
            key=key, expected=expected, action=action, reason="Test revision", **values
        )

    invalid = edit("bad", 1, "draft", prompt=prompt + " {{secret}}")
    failed = request(env, path, invalid, editor)
    assert not failed["passed"]
    request(env, path, edit("reject", 2, "activate", version=2), reviewer, 409)
    body = edit("new", 2, "draft", prompt=prompt)
    request(env, path, body, viewer, 403)
    new = request(env, path, body, editor)
    assert new["passed"] and new["trials"] >= 6
    assert request(env, path, body, editor) == new
    request(env, path, dict(body, key="stale"), editor, 409)
    activate = edit("activate", 3, "activate", version=3)
    request(env, path, activate, editor, 403)
    request(env, path, activate, reviewer)
    assert request(env, path, cookie=viewer)["active"] == 3
    other = start(env, operator, "changed")
    request(env, path, edit("rollback", 4, "activate", version=1), reviewer)
    assert request(env, path, cookie=viewer)["active"] == 1
    for rid, version in [(run, 1), (other, 3)]:
        view = request(env, ROOT + "/runs/" + rid, cookie=viewer)
        assert len(view["pins"]) == 20 and view["pins"]["backend"] == version
    request(env, path, cookie=login(env, "outsider"), expected=403)
    print(
        "PASS F07 invalid draft, replay, independent activation, pinning and rollback",
        flush=True,
    )


def test(env, folder):
    deliver(env)
    operator = login(env, "operator")
    viewer = login(env, "viewer")
    run = start(env, operator)
    wait_phase(env, ROOT + "/runs/" + run, viewer, "waiting")
    registry(env, operator, viewer, run)
    browser = dict(
        os.environ,
        FACTORIUM_PORT=env["FACTORIUM_PORT"],
        RUN=run,
        EDITOR=identity(env, "editor"),
        REVIEWER=identity(env, "maintainer"),
    )
    subprocess.run(["node", "apps/console/phase3.mjs"], env=browser, check=True)


def main():
    binary = "target/debug/factorium"
    with tempfile.TemporaryDirectory(dir="/tmp", prefix="fctr3-") as temp, cluster(
        Path(temp)
    ) as env:
        folder = Path(temp)
        grpc = port()
        env["FACTORIUM_TEMPORAL_PORT"] = str(grpc)
        for _ in range(2):
            subprocess.run([binary, "migrate"], env=env, check=True)
        server = [
            os.getenv("TEMPORAL_CLI", ".factorium/bin/temporal"),
            "server",
            "start-dev",
            "--headless",
            "--ip",
            "127.0.0.1",
            "--port",
            str(grpc),
            "--db-filename",
            folder / "history.db",
        ]
        worker = ["target/debug/factorium-experiment", "worker", folder / "effects.db"]
        with process(server, env, subprocess.DEVNULL) as temporal:
            await_port(temporal, grpc)
            with process(worker, env, None), process(
                [binary, "serve"], env, None
            ) as app:
                await_port(app, int(env["FACTORIUM_PORT"]))
                test(env, folder)


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Enable assertions")
    now = time.monotonic()
    main()
    print(f"Phase 3 checks completed in {time.monotonic()-now:.2f}s")
