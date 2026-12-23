"""Exercise local Product Studio without external services."""
import argparse
from contextlib import ExitStack
import json
from pathlib import Path
import subprocess
import tempfile
import time
from uuid import uuid4

from phase2 import PROJECT, cluster, login, request
from phase9 import BINARY, ROOT, change, decision, read
from test_phase1 import await_port, port, process

SAMPLE = json.loads(Path("config/idea-studio.json").read_text())["sample"]


def create(env, user, note, task):
    result = request(
        env,
        ROOT,
        dict(
            action="save",
            version=0,
            key=str(uuid4()),
            data=dict(note=note, kind="new", summary="", answers={}),
        ),
        user,
    )
    change(env, user, result, "outline", dict(task=task))
    return read(env, user, result)


def submit(env, user, item, case="studio-missing", status=200):
    change(
        env,
        user,
        item,
        "research",
        dict(
            case=case,
            confirmed=True,
            consent=True,
            subject=item["history"][-1]["digest"],
        ),
        status,
    )
    if status != 200:
        return None
    for _ in range(75):
        v = read(env, user, item)
        if v["state"]["stage"] == "evidence":
            return v
        time.sleep(0.25)
    raise AssertionError("discovery stalled")


def briefs(env, user, reviewer):
    task = SAMPLE["task"]
    other = create(
        env, user, "Neighbors want to share books", dict(task, record="Book")
    )
    assert not request(env, ROOT, cookie=reviewer)["ideas"]
    assert other["state"]["outline"]["checks"][2]["id"] == "AC3"
    change(env, user, other, "outline", dict(task=dict(task, rule="unsure")), 422)
    change(env, user, other, "outline", dict(task=dict(task, script="invalid")), 422)
    submit(env, user, other, "studio-loan", 422)
    change(
        env,
        user,
        other,
        "research",
        dict(case="studio-missing", consent=True, confirmed=True, subject="bad"),
        422,
    )
    change(env, user, other, "research", dict(case="studio-missing", consent=True), 422)
    first = submit(env, user, other)
    assert first["state"]["scope"] == "solo"
    assert not first["state"]["reports"][2]["claims"]
    decision(env, reviewer, first, "g1", "fund", 409)
    decision(env, user, first, "g1", "experiment", 403)
    decision(env, reviewer, first, "g1", "experiment")
    allowed = read(env, user, first)
    change(env, user, allowed, "preview", {}, 403)
    change(env, user, allowed, "reconsider")
    draft = read(env, user, first)
    assert draft["state"]["prior_run"] == first["state"]["run"]
    assert "g1" not in draft["state"]
    assert draft["state"]["outline"] == first["state"]["outline"]
    revisited = submit(env, user, draft)
    decision(env, reviewer, revisited, "g1", "investigate")
    change(env, user, read(env, user, revisited), "reconsider")
    assert read(env, user, revisited)["state"]["stage"] == "draft"
    sample = create(env, user, **SAMPLE)
    supported = submit(env, user, sample, "studio-loan")
    assert supported["state"]["brief"]["choice"] == "define"
    assert "tool librarian" in supported["state"]["reports"][2]["claims"][0]["excerpt"]
    decision(env, reviewer, supported, "g1", "fund")
    print(
        "PASS private outline, scope, pinned research, confirmation, independent decisions and revalidation",
        flush=True,
    )
    return read(env, user, sample)


def main(browser):
    with tempfile.TemporaryDirectory(dir="/tmp", prefix="studio-") as tmp, cluster(
        Path(tmp)
    ) as env, ExitStack() as stack:
        grpc = port()
        env.update(
            FACTORIUM_TEMPORAL_PORT=str(grpc),
            FACTORIUM_IDEAS=PROJECT,
            FACTORIUM_FACTORY_DEMO="ephemeral",
        )
        for _ in range(2):
            subprocess.run([BINARY, "migrate"], env=env, check=True)
        temporal = stack.enter_context(
            process(
                [
                    ".factorium/bin/temporal",
                    "server",
                    "start-dev",
                    "--headless",
                    "--ip",
                    "127.0.0.1",
                    "--port",
                    str(grpc),
                ],
                env,
                subprocess.DEVNULL,
            )
        )
        await_port(temporal, grpc)
        stack.enter_context(
            process(
                ["target/debug/factorium-experiment", "worker", tmp + "/effects.db"],
                env,
                None,
            )
        )
        server = stack.enter_context(process([BINARY, "serve"], env, None))
        await_port(server, int(env["FACTORIUM_PORT"]))
        user = login(env, "operator")
        reviewer = login(env, "maintainer")
        briefs(env, user, reviewer)
        if browser:
            subprocess.run(
                ["node", "apps/console/phase10.mjs", env["FACTORIUM_PORT"]], check=True
            )


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Enable assertions")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--browser", action="store_true")
    main(parser.parse_args().browser)
