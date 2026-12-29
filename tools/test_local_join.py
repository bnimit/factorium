"""Exercise the authenticated two-lane offline build."""
from trial_checks import workspace, send, uid
from test_local_plan import JOURNAL, approved, setup_review
from product_runner import canonical, sha

ROOT = "/v1/products/local-builder"


def local_join(args):
    with workspace() as t:
        t.policy["products"].update(
            generation=True, build_broker="builder", evaluator="evaluator"
        )
        setup_review(t)
        d = approved(t, JOURNAL, keep=True)
        digest = d["local"]["contract"]["digest"]
        send(t, d, "build_local", 409, digest="0" * 64)
        d = send(t, d, "build_local", digest=digest)
        request = dict(action="claim", command=uid())
        t.api(ROOT, request, status=403)
        job = t.api(ROOT, request, "builder")
        assert job["contract"] == digest

        def report(action, role="", status=409, **fields):
            return t.api(
                ROOT,
                dict(
                    action=action,
                    role=role,
                    id=job["id"],
                    product=d["product"],
                    run=d["run"],
                    command=uid(),
                    evidence=fields,
                ),
                "builder",
                status,
            )

        common = dict(parent=job["id"], interface=job["interface"], passed=True)
        client = common | dict(files=job["files"]["frontend"])
        report("lane", "frontend", **(client | dict(interface="0" * 64)))
        report("lane", "frontend", **(client | dict(parent="0" * 64)))
        report("lane", "frontend", **(client | dict(passed=False)))
        report("lane", "frontend", **(client | dict(files=job["files"]["backend"])))
        report(
            "lane",
            "frontend",
            **(client | dict(files=client["files"] | {"src/rogue.ts": "0" * 64})),
        )
        report("lane", "frontend", 200, **client)
        report("lane", "frontend", **client)
        service = common | dict(files=job["files"]["backend"])
        assembly = common | dict(
            files=job["files"]["integration"],
            assets="a" * 64,
            binary="b" * 64,
            lanes=sha(canonical(dict(frontend=client))),
            remaining=60,
            url="http://127.0.0.1:43001/#" + "f" * 64,
        )
        report("publish", **assembly)
        d = t.api(t.run)
        assert d["local"]["build"]["state"] == "parallel" and not d["local"][
            "build"
        ].get("url")
        report("lane", "backend", 200, **service)
        report("publish", **assembly)
        assembly["lanes"] = sha(canonical(dict(frontend=client, backend=service)))
        for change in (
            dict(files=client["files"]),
            dict(parent="0" * 64),
            dict(interface="0" * 64),
            dict(passed=False),
            dict(remaining=0),
        ):
            report("publish", **(assembly | change))
        report(
            "publish", status=422, **(assembly | dict(url="https://example.invalid/"))
        )
        d = t.api(t.run)
        assert d["local"]["build"]["state"] == "joining"
        assert not d["local"]["build"].get("seal")
        d = send(t, d, "stop_local", digest=job["id"])
        report("publish", **assembly)
        d = send(t, d, "build_local", digest=digest)
        new = t.api(ROOT, dict(action="claim", command=uid()), "builder")
        assert new["id"] != job["id"]
        report("lane", "frontend", **client)
        report("publish", **assembly)
        d = t.api(t.run)
        assert [v["stage"] for v in d["local"]["build"]["history"]] == [
            "queued",
            "parallel",
            "frontend",
            "backend",
            "joining",
            "stopped",
            "queued",
            "parallel",
        ]
        d = send(t, d, "pause")
        assert d["local"]["build"]["state"] == "stopped"
        job = new
        report("check")
        send(t, d, "withdraw")
    print(
        "PASS local join rejects stale, mismatched, missing, duplicate and unauthorized lanes"
    )

    if args.browser:
        run_browser(("build-timeline", "build-receipt"))


def run_browser(stages, probes=False, after=None):
    import subprocess
    import json
    import time
    from contextlib import ExitStack
    import local_join
    from phase6 import token

    with workspace() as t, ExitStack() as stack:
        t.policy["products"].update(
            generation=True, build_broker="builder", evaluator="evaluator"
        )
        setup_review(t)
        local_join.start(stack, t.port, lambda role: token(t.tmp, role), probes)
        for stage in stages:
            config = dict(
                origin=f"http://127.0.0.1:{t.port}",
                path=getattr(t, "root", "/"),
                stage=stage,
                engineer=token(t.tmp, "engineer"),
            )
            # A multi-build journey can outlast the 240-second fixture login.
            # Keep the same operator and the original browser test deadline.
            cmd = ["node", "apps/console/trial-test.mjs"]
            with subprocess.Popen(cmd, stdin=subprocess.PIPE, text=True) as browser:
                deadline = time.monotonic() + 610
                try:
                    while browser.poll() is None:
                        remaining = deadline - time.monotonic()
                        if remaining <= 0:
                            raise subprocess.TimeoutExpired(cmd, 610)
                        config["token"] = token(t.tmp, "operator")
                        print(json.dumps(config), file=browser.stdin, flush=True)
                        config = {}
                        try:
                            browser.wait(timeout=min(90, remaining))
                        except subprocess.TimeoutExpired:
                            continue
                    if browser.returncode:
                        raise subprocess.CalledProcessError(browser.returncode, cmd)
                finally:
                    if browser.poll() is None:
                        browser.kill()
        if after:
            return after(t)
