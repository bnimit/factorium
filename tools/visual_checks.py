"""Independent, offline observation and signed-example critique.

The trusted demo supervisor holds separate assertions. Browser input consists
only of a temporary URL, signed controls and fictional test settings.
"""
import json
import os
import subprocess
import time
from pathlib import Path

from product_runner import canonical, require, sha


def elapsed(start):
    return max(1, round((time.monotonic() - start) * 1000))


def verify_harness(job):
    files = (
        "apps/console/local-observer.mjs",
        "tools/visual_checks.py",
        "apps/console/package-lock.json",
        "fixtures/local-build/sources.json",
    )
    require(sha(b"".join(Path(p).read_bytes() for p in files)) == job["verifier"])
    require(
        sha(Path("apps/console/src/products/LocalSketch.tsx").read_bytes())
        == job["renderer"]
    )


def observe(job, app, seal, metrics, probes=False):
    verify_harness(job)
    start = time.monotonic()
    plan = job["quality"]
    assets = app.package["assets"]
    runtime = app.worker
    metrics.update(
        assets_bytes=sum(map(len, assets.values())),
        heap_bytes=1,
        startup_ms=1,
        response_ms=1,
    )
    result = dict(seal=seal, frames=[], metrics=metrics, at=[], failure="pass")
    for viewport in plan["viewports"]:
        require(runtime.count() == 0)
        request = dict(
            url=app.app_link,
            spec=job["spec"],
            amount=job["recipe"]["amount"],
            assets={k: sha(v) for k, v in assets.items()},
            viewport=viewport,
            probes=probes,
            tags=job["recipe"].get("tags", False),
        )
        run = subprocess.run(
            ["node", "apps/console/local-observer.mjs"],
            input=canonical(request),
            capture_output=True,
            timeout=38,
            env={"PATH": os.environ["PATH"]},
        )
        require(run.returncode == 0)
        evidence = json.loads(run.stdout)
        if probes:
            require(
                evidence["faults"]
                == dict(
                    contrast="contrast",
                    motion="motion",
                    clip="clip",
                    hidden="clip",
                    scroll="clip",
                    spacing="render",
                    css="render",
                )
            )
        environment = evidence["environment"]
        require(result.setdefault("environment", environment) == environment)
        result["frames"].extend(evidence["frames"])
        for name, code in (
            ("heap_bytes", "heap"),
            ("startup_ms", "startup"),
            ("response_ms", "response"),
        ):
            metrics[name] = max(metrics[name], evidence[code])
        if evidence["failure"] != "pass":
            result.update(failure=evidence["failure"], at=evidence["at"])
            break
        rows = runtime.rows()
        journal = runtime.table == "check_ins"
        if (
            len(rows) != 1
            or (journal and rows[0]["note"] != "Lunch")
            or (job["recipe"].get("tags") and rows[0].get("tag") != "Walk")
            or (
                not journal
                and (rows[0]["label"] != "Lunch" or rows[0]["amount_cents"] != 1000)
            )
        ):
            result.update(failure="storage", at=[viewport[0], "populated"])
            break
        runtime.sql(f"TRUNCATE {runtime.table} RESTART IDENTITY")
        require(runtime.count() == 0)
        app.store.save([])
    verify_harness(job)
    metrics["checks_ms"] = elapsed(start)
    return result


def critique(job, observation, receipt):
    # A closed reference comparison for the two fictional apps. It has no
    # model, network access or free-form response channel.
    from local_worker import helper

    verify_harness(job)

    clean = json.loads(
        helper(
            "render",
            canonical({k: v for k, v in job["recipe"].items() if k != "exercise"}),
        )
    )
    reference = {p: sha(s.encode()) for p, s in clean["files"].items()}
    candidate = {p: d for m in job["files"].values() for p, d in m.items()}
    require(sha(canonical(observation)) == receipt["qa"])
    captures = {
        (w, state): shot for w, state, ref, shot in observation["frames"] if ref != shot
    }
    checks = {}
    grouped = {
        "clarity": ["src/View.tsx"],
        "hierarchy": ["src/View.tsx", "src/style.css"],
        "legibility": ["src/style.css"],
        "consistency": ["src/style.css", "src/main.tsx"],
        "responsive": ["src/style.css", "src/View.tsx"],
        "feedback": ["src/View.tsx", "src/api.ts"],
        "correctness": list(reference),
    }
    for key, width, state in [
        ("clarity", 360, "empty"),
        ("hierarchy", 1440, "populated"),
        ("legibility", 768, "long-content"),
        ("consistency", 1440, "success"),
        ("responsive", 360, "populated"),
        ("feedback", 360, "error"),
        ("correctness", 768, "success"),
    ]:
        matches = all(reference[p] == candidate[p] for p in grouped[key])
        checks[key] = [matches, captures[(width, state)]]
    return dict(
        seal=receipt["seal"],
        qa=receipt["qa"],
        checks=checks,
        closure=(job.get("correction") or {}).get("digest"),
    )
