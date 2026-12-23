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


def preview_tests(env, user, reviewer, sample):
    from concurrent.futures import ThreadPoolExecutor
    from phase2 import sql

    def url(i):
        return f"{ROOT}/{i['id']}/previews"

    def get(i):
        return request(env, url(i), cookie=user)

    def body(v, op, **values):
        return dict(
            key=str(uuid4()),
            revision=v["revision"],
            data_version=v["data_version"],
            action=dict(type=op, **values),
        )

    def post(i, b, status=200):
        return request(env, url(i), b, user, status)

    def trial(mode, rule):
        task = dict(SAMPLE["task"], mode=mode, rule=rule, record="Example")
        i = create(env, user, "Test an original workflow", task)
        request(env, url(i), cookie=user, expected=409)
        evidence = submit(env, user, i)
        decision(env, reviewer, evidence, "g1", "experiment")
        item = read(env, user, i)
        post(item, body(get(item), "open"))
        return item

    for actor in [reviewer, login(env, "viewer"), login(env, "outsider")]:
        request(env, url(sample), cookie=actor, expected=403)
    start = get(sample)
    assert start["actions"] == ["open"]
    post(sample, body(start, "open"))
    v = get(sample)
    assert v["records"][0]["name"] == "Drill"

    def lend(person):
        return body(v, "lend", person=person, resource="s0", due="2026-05-12")

    cmds = [lend("FictionalSam"), lend("FictionalMax")]

    def send(cmd):
        try:
            return post(sample, cmd)
        except AssertionError as err:
            assert err.args[0][2] == 409

    with ThreadPoolExecutor(2) as workers:
        results = list(workers.map(send, cmds))
    assert results.count(None) == 1
    n = 1 - results.index(None)
    assert post(sample, cmds[n]) == results[n]
    assert post(sample, cmds[1 - n], 409)["reason"] == "stale_data"
    state = get(sample)
    assert len(state["records"]) == 3 and state["data_version"] == 1
    assert (
        post(sample, dict(cmds[1 - n], data_version=1), 409)["reason"] == "already_lent"
    )
    assert "records" not in read(env, reviewer, sample)["state"]
    assert (
        post(sample, body(state, "add", name="<script>"), 422)["reason"]
        == "invalid_label"
    )
    assert (
        post(sample, body(state, "add", name="Example", script="forbidden"), 422)[
            "reason"
        ]
        == "invalid_command"
    )
    assert post(sample, dict(cmds[n], revision="old"), 409)["reason"] == "stale_review"
    sql(
        env,
        "UPDATE memberships SET role='viewer' WHERE actor='maintainer' AND project='visualizer-import-pilot'",
    )
    try:
        request(env, url(sample), cookie=user, expected=409)
        post(sample, cmds[n], 409)
    finally:
        sql(
            env,
            "UPDATE memberships SET role='approver' WHERE actor='maintainer' AND project='visualizer-import-pilot'",
        )
    for label in ["FictionalSam", "FictionalMax"]:
        assert label not in json.dumps(read(env, reviewer, sample))
        assert label not in sql(env, "SELECT request::text||result::text FROM commands")
        assert label not in sql(env, "SELECT detail FROM audit")
    scoped = "SET ROLE factorium_app; SET factorium.tenant='fixture_tenant'; SET factorium.project='visualizer-import-pilot';"
    for who, run in [("editor", state["run"]), ("operator", "wrong")]:
        assert (
            sql(
                env,
                scoped
                + f" SET factorium.preview_owner='{who}'; SET factorium.preview_run='{run}'; SELECT count(*) FROM studio_previews",
            )
            == "0"
        )
    sql(env, "REVOKE INSERT ON audit FROM factorium_app")
    try:
        post(sample, body(state, "close", id="r1"), 500)
    finally:
        sql(env, "GRANT INSERT ON audit TO factorium_app")
    assert get(sample) == state
    post(sample, body(state, "close", id="r1"))
    assert get(sample)["records"][-1]["closed"]

    def assess(item, op, **values):
        v = get(item)
        return post(item, body(v, op, evidence=v["evidence"]["version"], **values))

    assess(sample, "check")
    assert [r["status"] for r in get(sample)["evidence"]["checks"]] == ["passed"] * 3
    stable = get(sample)
    base = stable["history"][0]

    def edit(v, layout, confirm=True):
        return body(v, "edit", layout=layout, confirm=confirm)

    proposed = dict(base, week=True)
    post(sample, edit(stable, proposed, False), 422)
    post(sample, edit(stable, dict(proposed, first="execute")), 422)
    post(sample, edit(stable, dict(proposed, drop="name")), 422)
    cmd = edit(stable, proposed)
    receipt = post(sample, cmd)
    assert receipt == post(sample, cmd)
    assert post(sample, edit(stable, proposed), 409)["reason"] == "stale_layout"
    assert get(sample)["records"] == stable["records"]
    assert not get(sample)["evidence"]["checks"]
    assess(sample, "check")
    assert len(get(sample)["evidence"]["checks"]) == 4
    simulated = dict(consent=True, success=False, assisted=True, issue="navigation")
    v = get(sample)

    def practice(**changes):
        return body(
            v, "practice", evidence=v["evidence"]["version"], **{**simulated, **changes}
        )

    post(sample, practice(consent=False), 409)
    post(sample, practice(guest="private"), 422)
    post(sample, practice())
    assert get(sample)["evidence"]["repeat"]
    assess(sample, "withdraw")
    ev = get(sample)["evidence"]
    assert ev["practice"] is None and not ev["checks"]
    post(sample, practice(), 409)
    assess(sample, "practice", consent=True, success=True, assisted=False, issue="none")
    assert not get(sample)["evidence"]["repeat"]

    def package(i, action="inspect", info=None, actor=user, status=200, **changes):
        body = dict(
            action=action,
            confirmed=True,
            key=str(uuid4()),
            reason="Checked recovery and capacity",
        )
        if info:
            body.update(subject=info["subject"], request=info["request"])
        return request(
            env, f"{ROOT}/{i['id']}/package", {**body, **changes}, actor, status
        )

    def replay(file, status=200, actions=None):
        return request(
            env,
            ROOT + "/replay",
            dict(file=file, workspace=str(uuid4()), actions=actions or []),
            user,
            status,
        )

    def approve():
        owner = package(sample)
        assert owner["ready"]
        package(sample, "submit", owner)
        info = package(sample, actor=reviewer)
        assert "FictionalSam" not in json.dumps(info) and "practice" not in json.dumps(
            info
        )
        package(sample, "approve", info, status=409)
        package(sample, "approve", info, reviewer, 409, confirmed=False)
        package(sample, "approve", info, reviewer)
        return package(sample)

    incomplete = package(sample)
    package(sample, "submit", incomplete, status=409)
    package(sample, actor=reviewer, status=404)
    assess(sample, "check")
    owner = package(sample)
    package(sample, "submit", owner)
    old = package(sample, actor=reviewer)
    package(sample, "revise", old, reviewer)
    package(sample, "submit", package(sample))
    package(sample, "approve", old, reviewer, 409)
    package(sample, "approve", package(sample, actor=reviewer), reviewer)
    authorized = package(sample)
    file = package(sample, "download", authorized)
    assert file == package(sample, "download", authorized)
    assert "Fictional" + "Sam" not in json.dumps(
        file
    ) and "FictionalMax" not in json.dumps(file)
    from verify_preview import verify

    assert verify(file) == authorized["receipt"]
    copy = replay(file)
    assert copy["records"] == file["manifest"]["material"]["seeds"]
    assert (
        copy["revision"] != replay(file)["revision"]
        and len(copy["evidence"]["checks"]) == 4
    )
    assert len(replay(file, actions=[dict(type="add", name="Later")])["records"]) == 3
    replay(dict(file, markdown="tampered"), 422)
    from verify_package import digest

    for mutate in ["tasks", "definition"]:
        bad = json.loads(json.dumps(file))
        m = bad["manifest"]
        if mutate == "tasks":
            m["material"]["tasks"][0]["after"] = "T1"
        else:
            m["material"]["source"]["definition"]["format"] = "unknown"
        m["subject"] = m["g2"]["subject"] = digest(m["material"])
        bad["digest"] = digest(m)
        replay(bad, 422)
    assess(sample, "withdraw")
    package(sample, "download", authorized, status=409)
    assess(sample, "check")
    accepted = approve()
    sql(
        env,
        f"""UPDATE studio_previews SET review=jsonb_set(review,'{{expires}}','0') WHERE idea='{sample["id"]}'""",
    )
    package(sample, "download", accepted, status=409)
    accepted = approve()
    post(sample, edit(get(sample), base))
    package(sample, "download", accepted, status=409)
    print(
        "PASS draft guard, revise, stale submission, approval, clean replay, corruption, expiry, withdrawal and edits"
    )
    bookings = trial("reserve", "overlap")
    book_view = get(bookings)
    initial = book_view["history"][0]
    post(bookings, edit(book_view, dict(initial, week=True)), 422)
    for number in range(1, 20):
        post(bookings, edit(get(bookings), dict(initial, title=f"Room {number}")))
    assert (
        post(bookings, edit(get(bookings), initial), 409)["reason"] == "revision_limit"
    )

    def book(a, b, status=200, room="s0"):
        return post(
            bookings,
            body(
                get(bookings),
                "reserve",
                person="Guest",
                resource=room,
                start="2026-05-13T" + a,
                end="2026-05-13T" + b,
            ),
            status,
        )

    book("10:00:00Z", "11:00:00Z")
    book("11:00:00Z", "12:00:00Z")
    assert book("11:30:00+01:00", "11:30:00Z", 409)["reason"] == "overlap"
    book("10:30:00Z", "11:30:00Z", room="s1")
    book("12:00:00Z", "11:00:00Z", 422)
    book("12:30:00", "13:00:00", 422)
    post(bookings, body(get(bookings), "close", id="r1"))
    book("10:00:00Z", "11:00:00Z")
    track = trial("track", "unique")
    post(track, body(get(track), "add", name="Report", due="2026-02-29"), 422)
    post(track, body(get(track), "add", name="Report", due="2026-05-14"))
    post(track, body(get(track), "add", name="REPORT", due="2026-05-14"), 409)
    for case in [track, bookings]:
        assess(case, "check")
        assert [r["status"] for r in get(case)["evidence"]["checks"]] == ["passed"] * 3
    experiment = package(track)
    package(track, "submit", experiment, status=409)
    package(track, "download", experiment, status=409)
    draft = package(track, "draft", experiment)
    assert verify(draft) == draft["digest"]
    assert draft["manifest"]["g2"] is None and replay(draft)["records"] == []
    post(track, body(get(track), "reset", confirm=False), 422)
    post(track, body(get(track), "reset", confirm=True))
    assert get(track)["records"] == [] and len(get(bookings)["records"]) == 6
    change(env, user, bookings, "withdraw")
    request(env, url(bookings), cookie=user, expected=409)
    assert (
        sql(env, f"SELECT count(*) FROM studio_previews WHERE idea='{bookings['id']}'")
        == "0"
    )
    change(env, user, track, "delete")
    assert sql(env, "SELECT count(*) FROM studio_previews") == "1"
    sql(
        env,
        "UPDATE projects SET open=false WHERE tenant='fixture_tenant' AND project='visualizer-import-pilot'",
    )
    post(sample, cmds[n], 409)
    sql(
        env,
        "UPDATE projects SET open=true WHERE tenant='fixture_tenant' AND project='visualizer-import-pilot'",
    )
    print(
        "PASS isolation, race, exact retries, rollback, intervals, reset, revocation and deletion",
        flush=True,
    )
    return url(sample)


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
        sample = briefs(env, user, reviewer)
        sample_url = preview_tests(env, user, reviewer, sample)
        server.terminate()
        server.wait(timeout=10)
        with process(
            [BINARY, "serve"], dict(env, FACTORIUM_STUDIO="off"), None
        ) as disabled:
            await_port(disabled, int(env["FACTORIUM_PORT"]))
            request(env, sample_url, cookie=user, expected=404)
            assert read(env, user, sample)["state"]["stage"] == "funded"
        restarted = stack.enter_context(process([BINARY, "serve"], env, None))
        await_port(restarted, int(env["FACTORIUM_PORT"]))
        assert request(env, sample_url, cookie=user)["data_version"] == 2
        print("PASS server restart with preserved preview", flush=True)
        if browser:
            subprocess.run(
                [
                    "node",
                    "apps/console/phase10.mjs",
                    env["FACTORIUM_PORT"],
                    sample["id"],
                ],
                check=True,
            )


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Enable assertions")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--browser", action="store_true")
    main(parser.parse_args().browser)
