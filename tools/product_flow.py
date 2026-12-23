"""Authenticated product journey. Disposable test identities and fictional data only."""
import argparse
import http.client
import json
import subprocess
import sys
import os
import tempfile
from test_phase1 import port as free_port
from uuid import uuid4

from phase6 import APP, fixture, token, Remote
import shutil
from test_phase1 import process, await_port

CASES = "workspace_resume research_rights definition_trace profile_fit design_consent clean_build parallel_patch repair_boundary preview_restore clean_handoff".split()
NOTE = "Android voice journal with automatic labels and grouping"


def workspace_resume(api, browser, restart):
    settings = api("/pilot", dict(action="settings"), role="admin")
    removed = api(
        "/pilot",
        dict(
            action="configure",
            generation=settings["generation"],
            keys=dict(openai="", anthropic=""),
            agents={},
            cap=70000,
        ),
        role="admin",
    )
    assert set(removed["keys"].values()) == {"removed"}
    api("", role="reviewer", status=403)
    api("", role=None, status=401)
    api("", claims={"project": "other"}, status=403)
    api("", claims={"tenant": "foreign"}, status=403)
    cmd = dict(
        command_id=str(uuid4()),
        action="create",
        expected_revision=0,
        note=NOTE,
        goal="",
        excluded="No sharing",
    )
    item = api("", cmd)
    assert item == api("", cmd)
    api("", dict(cmd, note="changed"), status=409)
    path = "/" + item["id"]
    assert len(api("")["items"]) == 1
    api(path, role="admin", status=403)
    api("/" + str(uuid4()), status=404)
    saved = api(path)
    assert (
        saved["note"] == NOTE
        and not saved["confirmed"]
        and saved["excluded"] == "No sharing"
    )
    edit = dict(
        cmd,
        command_id=str(uuid4()),
        action="edit",
        expected_revision=1,
        goal="Speak without typing",
        confirmed=False,
    )
    rec = api(path + "/commands", edit)
    assert rec == api(path + "/commands", edit)
    api(path + "/commands", dict(edit, command_id=str(uuid4())), status=409)
    restart()
    assert api(path)["goal"] == edit["goal"]
    assert api(path)["excluded"] == "No sharing"
    events = api(path + "/events?after=1")["events"]
    assert [e["revision"] for e in events] == [2] and "Speak" not in str(events)
    api(path, claims={"auth_time": 1}, status=401)
    api(
        path + "/commands",
        dict(
            edit, action="request_build", expected_revision=2, command_id=str(uuid4())
        ),
        status=422,
    )
    api("/pilot", dict(action="stop"), role="admin")
    api(path, status=409)
    api("/pilot", dict(action="resume"), role="admin")
    assert api(path)["goal"] == edit["goal"]
    browser()
    assert not Remote.calls
    print("PASS workspace identity, consent boundary, stale saves, replay and restart")


def smoke():
    p = str(free_port())
    env = dict(os.environ, FACTORIUM_TEMPORAL_PORT=p)
    binary = "target/debug/factorium-experiment"
    with tempfile.TemporaryDirectory() as tmp, process(
        [
            shutil.which("temporal") or ".factorium/bin/temporal",
            "server",
            "start-dev",
            "--headless",
            "--ip",
            "127.0.0.1",
            "--port",
            p,
            "--db-filename",
            tmp + "/history.db",
        ],
        env,
        subprocess.DEVNULL,
    ) as server:
        await_port(server, int(p))
        with process([binary, "smoke-worker", "offline"], env, None):
            subprocess.run([APP, "starter-probe"], timeout=45, check=True, env=env)
    print("PASS isolated fixed starter and second process readback")


def run(args):
    if args.faults and (args.all or args.case == "workspace_resume"):
        smoke()
    with fixture() as (folder, cfg, env, policy):
        port = int(cfg["PILOT_PORT"])

        def api(path, body=None, status=200, role="operator", claims=None):
            c = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
            headers = {"Content-Type": "application/json", "X-Factorium": "pilot"}
            if role:
                headers["Authorization"] = "Bearer " + token(
                    folder, role, **(claims or {})
                )
            else:
                headers["Cookie"] = "session=demo"
            c.request(
                "GET" if body is None else "POST",
                path
                if path in ("/pilot", "/v1/discoveries")
                else "/v1/products" + path,
                None if body is None else json.dumps(body),
                headers,
            )
            res = c.getresponse()
            raw = res.read()
            c.close()
            assert res.status == status, (path, res.status, status, raw[:100])
            return json.loads(raw) if raw else None

        with process([APP, "serve"], cfg, None) as app:
            await_port(app, port)
            api("", status=404)
        policy["discovery"] = dict(live=False, cap_micros=70000)
        policy["products"] = dict(workspace=True)
        (folder / "policy.json").write_text(json.dumps(policy))
        for _ in range(2):
            subprocess.run([APP, "migrate"], env=cfg, check=True)
        child = None

        def restart():
            nonlocal child
            if child:
                child.__exit__(None, None, None)
            child = process([APP, "serve"], cfg, None)
            await_port(child.__enter__(), port)

        def browser():
            if args.browser:
                subprocess.run(
                    ["node", "apps/console/product-flow.mjs"],
                    input=json.dumps(
                        dict(
                            origin=f"http://127.0.0.1:{port}",
                            token=token(folder, "operator"),
                        )
                    ).encode(),
                    check=True,
                )

        try:
            restart()
            for case in CASES if args.all else [args.case]:
                if case in globals():
                    globals()[case](api, browser, restart)
                else:
                    print("PENDING", case)
        finally:
            if child:
                child.__exit__(None, None, None)


if __name__ == "__main__":
    if not __debug__:
        sys.exit("Enable assertions")
    parser = argparse.ArgumentParser()
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--case", choices=CASES)
    group.add_argument("--all", action="store_true")
    parser.add_argument("--browser", action="store_true")
    parser.add_argument("--faults", action="store_true")
    run(parser.parse_args())
