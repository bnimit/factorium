"""Compare local route previews and exercise the shared pilot ledger."""
import json
import time
import statistics
from concurrent.futures import ThreadPoolExecutor

import subprocess
from uuid import uuid4
from phase6 import fixture, sql, token
from phase8 import Forge, scope


def exercise(service, migrate, faults, browser, Exchange, oauth, path):
    import provider_router
    import provider_endpoints

    def compare(folder, cfg, policy):
        policy["comparison"] = dict(
            version=1,
            payer="fixture",
            payer_micros=70000,
            trial_micros=70000,
            trial_calls=10,
            day_micros=65000,
            day_calls=10,
            run_micros=61000,
            quality_floor=50,
            models={},
        )
        (folder / "policy.json").write_text(json.dumps(policy))
        migrate(cfg)

    provider_router.exercise(Exchange, service, oauth, path, faults, compare)
    provider_endpoints.exercise(service, path, faults, compare)

    class Meter(Forge):
        demo = True
        calls = []
        broken = False

    with fixture(remote=Meter, engineering=scope) as (folder, cfg, pg, profile):
        profile["discovery"] = dict(cap_micros=70000, live=False)
        models = {
            t["model"]: dict(
                region="test",
                healthy=True,
                verified_until=int(time.time()) + 600,
                roles=["intake", "backend", "product"],
                data=["synthetic", "discovery", "engineering"],
                tools=[],
                context=20000,
                output=768,
            )
            for t in profile["tariffs"]
        }
        models["gpt-test"].update(quality=94, latency_ms=800)
        policy = dict(
            version=1,
            payer="fixture",
            payer_micros=70000,
            trial_micros=70000,
            trial_calls=4,
            day_micros=65000,
            day_calls=1,
            run_micros=61000,
            quality_floor=50,
            models=models,
        )

        def save():
            profile["comparison"] = policy
            (folder / "policy.json").write_text(json.dumps(profile))
            migrate(cfg)

        save()

        def preview(agent="intake", policy="balanced", task="synthetic", **kw):
            return call(
                "preview",
                generation=generation,
                provider="openai",
                agent=agent,
                comparison=dict(task=task, preference=policy),
                **kw,
            )

        def configure(agents):
            return call(
                "configure", generation=generation, cap=70000, agents=agents, keys={}
            )["generation"]

        def request(model):
            return call(
                "request",
                who="operator",
                agent="intake",
                provider="openai",
                model=model,
                test=True,
            )["digest"]

        with service(folder, cfg) as call:
            generation = call("settings")["generation"]
            if browser:
                subprocess.run(
                    ["node", "apps/console/comparison-test.mjs"],
                    input=json.dumps(
                        dict(
                            origin="http://127.0.0.1:" + cfg["PILOT_PORT"],
                            admin=token(folder, "admin"),
                        )
                    ),
                    text=True,
                    check=True,
                )
            idea = "Show distances as positive values"
            discover = call(
                "preview",
                who="operator",
                path="/v1/discoveries",
                key=str(uuid4()),
                provider="openai",
                text=idea,
            )
            plan = call(
                "request",
                who="operator",
                agent="product",
                provider="openai",
                intent=dict(kind="idea", note=idea),
            )
            assert (
                discover["comparison"]["task"] == "discovery"
                and plan["comparison"]["task"] == "engineering"
            )
            assert not Meter.calls and not Meter.writes
            for task, agent, winner in [
                ("discovery", "intake", "gpt-small"),
                ("engineering", "backend", "gpt-test"),
            ]:
                item = preview(agent, task=task)["comparison"]
                assert item["model"] == winner and item["maximum"] == 60672
            assert preview(policy="quality")["comparison"]["model"] == "gpt-test"
            assert preview(policy="economy")["comparison"]["model"] == "gpt-small"
            assert preview("security")["comparison"]["blocked"] == "role"
            assert preview("intake", task="advice")["comparison"]["blocked"] == "data"
            generation = configure(dict(intake=dict(model="gpt-small")))
            assert preview(policy="quality")["comparison"]["model"] == "gpt-small"
            baseline = dict(
                action="preview",
                agent="intake",
                provider="openai",
                generation=generation,
            )
            bearer = token(folder, "admin")
            samples = [[], []]
            for i in range(43):
                for index in [i % 2, 1 - i % 2]:
                    start = time.perf_counter_ns()
                    data = (
                        preview(bearer=bearer)
                        if index
                        else call(bearer=bearer, **baseline)
                    )
                    elapsed = (time.perf_counter_ns() - start) / 1e6
                    if i >= 3:
                        samples[index].append(elapsed)
                    assert data["maximum"] == 60672 and data["model"] == "gpt-small"
                    if index:
                        assert data["comparison"]["maximum"] == data["maximum"]
            metrics = [(statistics.median(a), sorted(a)[37]) for a in samples]
            print(
                "Preview HTTP ms n=40 median/p95",
                metrics,
                "added",
                tuple(b - a for a, b in zip(*metrics)),
            )
            assert not Meter.calls
            generation = configure({})
            jobs = [request(model) for model in ("gpt-small", "gpt-test")]

            def approve(digest):
                return call("approve", (200, 409), "reviewer", digest=digest)

            with ThreadPoolExecutor(2) as pool:
                results = list(pool.map(approve, jobs))
            assert sum(bool(r) for r in results) == 1 and len(Meter.calls) == 1
            winner = next(r for r in results if r)
            assert winner["state"] == "complete" and approve(winner["digest"]) == winner
            assert preview()["blocked"] and len(Meter.calls) == 1
            if not faults:
                return
            sql(
                pg,
                "UPDATE pilot_jobs SET reserved_at=now()-interval '25 hours' WHERE state='complete'",
            )
            assert preview()["comparison"]["maximum"] == 60672
            Meter.broken = True
            held = next(d for d in jobs if d != winner["digest"])
            assert approve(held)["state"] == "uncertain"
            sql(pg, "UPDATE pilot_jobs SET reserved_at=now()-interval '25 hours'")
        policy.update(payer="replacement", day_calls=4)
        save()
        with service(folder, cfg) as call:
            generation = call("settings")["generation"]
            assert "unresolved" in preview()["blocked"].lower()
            assert call("approve", who="reviewer", digest=held)["state"] == "uncertain"
            assert len(Meter.calls) == 2
            proof = dict(digest=held, charged=123, evidence="a" * 64)
            call("settle", 403, "reviewer", **proof)
            call("settle", 409, **{**proof, "charged": 999999})
            call("settle", **proof)
            call("settle", 409, **proof)
            assert call("settings")["billing"] == dict(held=0, settled=468)
            reconciled = next(j for j in call("list")["jobs"] if j["digest"] == held)
            assert reconciled["state"] == "reconciled" and reconciled["result"] is None
            assert len(Meter.calls) == 2
            pending = request("gpt-test")
        policy["payer"] = "other"
        policy["models"]["gpt-test"]["healthy"] = False
        save()
        with service(folder, cfg) as call:
            generation = call("settings")["generation"]
            call("approve", 409, "reviewer", digest=pending)
            generation = configure(dict(intake=dict(model="gpt-test")))
            assert preview()["comparison"]["blocked"] == "health"
            assert len(Meter.calls) == 2
        # The same manual pin must never fall through to another provider.
        model = models["gpt-test"]
        model.update(healthy=True, data=["synthetic", "advice"])
        for patch, task, reason in [
            (dict(tools=[]), "advice", "tools"),
            (dict(quality=49), "synthetic", "quality_floor"),
            (dict(verified_until=1), "synthetic", "expired_pricing"),
            (dict(context=17000), "synthetic", "context"),
            (dict(output=767), "synthetic", "output"),
            (dict(region="another"), "synthetic", "data"),
        ]:
            original = model.copy()
            model.update(patch)
            save()
            with service(folder, cfg) as call:
                generation = call("settings")["generation"]
                result = preview(task=task)["comparison"]
                assert result["blocked"] == reason and not result["eligible"]
            model.update(original)
        model["extras"] = dict(
            cache_read_tokens=10,
            cache_read_micros_per_million=1,
            cache_write_tokens=0,
            cache_write_micros_per_million=0,
            extra_units=3,
            extra_micros_per_unit=2,
            request_micros=1,
        )
        save()
        with service(folder, cfg) as call:
            generation = call("settings")["generation"]
            result = preview()
            assert (
                result["comparison"]["maximum"] == 60680 and result["maximum"] == 60672
            )
            candidate = request("gpt-test")
            generation = call(
                "configure",
                generation=generation,
                cap=70000,
                agents={},
                keys={"openai": "fixture-private-replacement"},
            )["generation"]
            call("approve", 409, "reviewer", digest=candidate)
            assert len(Meter.calls) == 2
        policy["trial_calls"] = 0
        save()
        with service(folder, cfg) as call:
            generation = call("settings")["generation"]
            assert preview()["blocked"]
            call("approve", 409, "reviewer", digest=request("gpt-test"))
            assert len(Meter.calls) == 2
