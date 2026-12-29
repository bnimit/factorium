"""Checks for verified local previews. All credentials are disposable demo roles."""
from test_local_plan import approved, JOURNAL, setup_review
from test_local_join import ROOT
from trial_checks import workspace, send, uid
from product_runner import canonical, sha


def begin(t, fault=None):
    t.policy["products"].update(
        generation=True, build_broker="builder", evaluator="judge"
    )
    setup_review(t)
    d = approved(t, JOURNAL, keep=True)
    return queue(t, d, fault)


def queue(t, d, fault=None):
    payload = dict(digest=d["local"]["contract"]["digest"])
    if fault:
        payload["exercise"] = fault
    send(t, d, "build_local", **payload)
    return t.api(ROOT, dict(action="claim", command=uid()), "builder")


def submit(t, job, action, role="", actor="builder", status=200, **evidence):
    return t.api(
        ROOT,
        dict(
            action=action,
            role=role,
            id=job["id"],
            product=job["product"],
            run=job["run"],
            command=uid(),
            evidence=evidence,
        ),
        actor,
        status,
    )


def assemble(t, job):
    lanes = {}
    common = dict(parent=job["id"], interface=job["interface"], passed=True)
    for role in ("frontend", "backend"):
        lanes[role] = common | dict(files=job["files"][role])
        submit(t, job, "lane", role, **lanes[role])
    assembly = common | dict(
        files=job["files"]["integration"],
        assets="a" * 64,
        binary="b" * 64,
        lanes=sha(canonical(lanes)),
        remaining=650,
        url="http://127.0.0.1:43567/#" + "f" * 64,
    )
    submit(t, job, "publish", **assembly)
    b = t.api(t.run)["local"]["build"]
    assert b["state"] == "checking" and not b.get(
        "url"
    ), "Unchecked builder can release a preview"
    return b


def evidence(job, b, cause="pass"):
    plan = job["quality"]
    frames = [
        [w, state, sha(canonical([w, state, "ref"])), sha(canonical([w, state, "app"]))]
        for w, _ in plan["viewports"]
        for state in plan["states"]
    ]
    return dict(
        seal=b["seal"],
        frames=frames if cause == "pass" else [],
        failure=cause,
        at=[] if cause == "pass" else [360, "empty"],
        environment="e" * 64,
        metrics={k: 1 for k in plan["limits"]},
    )


def observe(t, job, ev, status=200):
    return submit(t, job, "observe", actor="judge", status=status, **ev)


def review(job, ev):
    from visual_checks import critique

    return critique(job, ev, dict(seal=ev["seal"], qa=sha(canonical(ev))))


def release(t, job, b, status=200):
    submit(
        t,
        job,
        "release",
        status=status,
        seal=b["seal"],
        service=dict(
            invalid=422, conflict=[200, 409], api="b" * 64, stored="a" * 64, schema=1
        ),
        url="http://127.0.0.1:43567/#" + "f" * 64,
    )


def creator_release(args):
    with workspace() as t:
        job = begin(t)
        b = assemble(t, job)
        assert b["repairs"] == []
        from visual_checks import verify_harness

        verify_harness(job)
        for key in ("verifier", "renderer"):
            try:
                verify_harness(job | {key: "0" * 64})
            except ValueError:
                continue
            raise AssertionError("An unapproved observer was accepted")
        release(t, job, b, 409)
        ev = evidence(job, b)
        submit(t, job, "observe", status=403, **ev)
        send(t, t.api(t.run), "accept_local", 409, digest=b["seal"])
        t.restart()
        assert t.api(t.run)["local"]["build"] == b
        assert not t.api(ROOT, dict(action="claim", command=uid()), "builder")
        observe(t, job, ev)
        observe(t, job, ev, 409)
        release(t, job, b, 409)
        critique = review(job, ev)
        submit(t, job, "review", actor="judge", status=403, **critique)
        for change in [
            dict(closure="b" * 64),
            dict(qa="3" * 64),
            dict(checks={}),
            dict(
                checks=critique["checks"] | dict(clarity=critique["checks"]["feedback"])
            ),
            dict(checks=critique["checks"] | dict(clarity=[True, "a" * 64])),
        ]:
            submit(
                t, job, "review", actor="case-worker", status=409, **(critique | change)
            )
        submit(t, job, "review", actor="case-worker", **critique)
        release(t, job, b)
        release(t, job, b, 409)
        d = send(t, t.api(t.run), "accept_local", digest=b["seal"])
        saved = d["local"]["accepted"]
        send(t, d, "accept_local", 409, digest=b["seal"])
        d = send(t, d, "stop_local", digest=job["id"])
        job = queue(t, d, "triple")
        for i, cause in enumerate(("clip", "focus", "save")):
            parent = job
            b = assemble(t, job)
            observe(t, job, evidence(job, b, cause))
            release(t, job, b, 409)
            t.restart()
            d = t.api(t.run)
            build = d["local"]["build"]
            assert saved == d["local"]["accepted"] and len(build["repairs"]) == i
            f = build["finding"]
            assert (
                f["cause"] == cause
                and f["owner"] == "frontend"
                and f["parent"] == parent["id"]
            )
            send(t, d, "approve_correction", 409, digest="d" * 64)
            if i == 2:
                assert build["state"] == "blocked"
                send(t, d, "approve_correction", 409, digest=f["digest"])
                reopened=send(t,d,"reopen_local",digest=saved["version"])
                assert reopened["local"]["accepted"]==saved
                assert reopened["local"]["build"]["job"]["files"]==saved["source"]["files"]
                break
            assert build["state"] == "repair"
            d = send(t, d, "approve_correction", digest=f["digest"])
            send(t, d, "approve_correction", 409, digest=f["digest"])
            t.restart()
            assert t.api(t.run) == d
            job = t.api(ROOT, dict(action="claim", command=uid()), "builder")
            assert job["id"] != parent["id"] and job["correction"] == f
            assert job["files"]["frontend"][f["file"]] == f["after"] != f["before"]
            assert job["files"]["backend"] == parent["files"]["backend"]
            observe(t, parent, evidence(parent, b), 409)
    print(
        "PASS independent gates, restart, stale child, explicit acceptance and exhaustion"
    )
    if args.browser:
        from test_local_join import run_browser

        run_browser(("build-repair-timeline",))


def design_fidelity(args):
    with workspace() as t:
        job = begin(t)
        assert job["quality"]["viewports"] == [[360, 800], [768, 1024], [1440, 900]]
        b = assemble(t, job)
        ev = evidence(job, b)
        frames = ev["frames"]
        assert len(frames) == 21
        for change in (
            dict(frames=frames[:-1]),
            dict(frames=frames[:-1] + [frames[-1][:3] + [frames[0][3]]]),
            dict(frames=frames[:-1] + [frames[0]]),
            dict(frames=frames[:-1] + [frames[-1][:3] + [frames[-1][2]]]),
            dict(seal="a" * 64),
            dict(private="test marker"),
            dict(metrics={}),
        ):
            observe(t, job, ev | change, 409)
        ev["metrics"]["startup_ms"] = job["quality"]["limits"]["startup_ms"] + 1
        observe(t, job, ev)
        assert t.api(t.run)["local"]["build"]["state"] == "blocked"
        release(t, job, b, 409)
    print("PASS missing, substituted, out-of-budget and unapproved evidence blocked")
    if args.browser:
        from test_local_join import run_browser

        run_browser(("build-timeline", "build-receipt"), probes=args.faults)


def visual_repair(args):
    with workspace() as t:
        job = begin(t)
        b = assemble(t, job)
        ev = evidence(job, b)
        observe(t, job, ev)
        verdict = review(job, ev)
        verdict["checks"]["clarity"][0] = False
        submit(t, job, "review", actor="case-worker", **verdict)
        assert t.api(t.run)["local"]["build"]["finding"]["cause"] == "review"
        release(t, job, b, 409)
    print("PASS reviewer-only concerns require adjudication")
    if args.browser and args.faults:
        check_faults()


def check_faults():
    """Each fault has its own client, unshared database and observed finding."""
    import tempfile
    from pathlib import Path
    import local_join
    import visual_checks
    from local_app import Workspace
    from test_local_plan import SPLIT

    with workspace() as t:
        t.policy["products"].update(
            generation=True, build_broker="builder", evaluator="judge"
        )
        setup_review(t)
        base = queue(t, approved(t, SPLIT, keep=True))
        package = local_join.generate(base, lambda *a, **kw: None)
        starter, _ = local_join.sources(base)
        for fault in ("save", "aggregate", "focus", "clip"):
            job = queue(
                t, send(t, t.api(t.run), "stop_local", digest=base["id"]), fault
            )
            # Only the frontend varies. Exercise the exact signed modules against
            # the unchanged server. These negative probes cannot release an app.
            assert job["files"]["backend"] == base["files"]["backend"]
            _, owned = local_join.sources(job)
            files = {
                k: v
                for k, v in (starter | owned).items()
                if not k.startswith("server/")
            }
            bundle = package | dict(
                tree=job["id"], assets=local_join.client(files, True)
            )
            with tempfile.TemporaryDirectory() as tmp, Workspace(
                Path(tmp), bundle
            ) as app:
                app.open()
                result = visual_checks.observe(
                    job, app, job["id"], dict(build_ms=1, migration_ms=1)
                )
                assert result["failure"] == fault, (
                    fault,
                    result["failure"],
                    result["at"],
                )
                print("PASS browser detected", fault, result["at"])
            base = job
