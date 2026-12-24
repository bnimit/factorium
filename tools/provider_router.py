"""Synthetic OpenRouter service. No third-party traffic or real credentials."""
import json
import os
import time
from phase6 import fixture, sql

MODEL = "studio/text-2026-01-01"
TAG = "studio/fp4/test"


def exercise(Exchange, service, oauth, path, faults, comparison=None):
    class Router(Exchange):
        fault = ""
        calls = []
        key = "fixture-private-oauth"

        def check(self):
            assert self.headers["Authorization"] == "Bearer " + self.key
            self.calls.append(self.path)

        def do_GET(self):
            self.check()
            if self.fault == "outage":
                return self.reply({}, 503)
            if self.path == "/api/v1/models":
                return self.reply(
                    dict(
                        data=[
                            dict(
                                id=MODEL,
                                name="<script>Bad</script>",
                                canonical_slug="studio/auto"
                                if self.fault == "alias"
                                else MODEL,
                            )
                        ]
                    )
                )
            if self.path == f"/api/v1/models/{MODEL}/endpoints":
                endpoint = dict(
                    tag=TAG,
                    provider_name="Studio",
                    context_length=8192,
                    supported_parameters=["max_tokens", "tools"],
                    pricing=dict(
                        prompt="0.000004" if self.fault == "price" else "0.0000025",
                        completion="0.000005",
                        request="0",
                    ),
                )
                entries = [endpoint]
                if self.fault == "conflict":
                    entries.append({**endpoint, "tag": TAG + "/priority"})
                if self.fault == "fee":
                    endpoint["pricing"]["web_search"] = "1"
                return self.reply(dict(data=dict(id=MODEL, endpoints=entries)))
            assert self.path == "/api/v1/generation?id=gen-demo"
            self.reply(
                dict(
                    data=dict(
                        id="gen-demo",
                        model=MODEL,
                        provider_name="Studio",
                        is_byok=False,
                        native_tokens_prompt=4,
                        native_tokens_completion=1,
                        total_cost=0.000016 if self.fault == "receipt" else 0.000015,
                    )
                )
            )

        def do_POST(self):
            if self.path == "/api/v1/auth/keys":
                return super().do_POST()
            self.check()
            assert self.path == "/api/v1/chat/completions"
            payload = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            assert payload == dict(
                model=MODEL,
                messages=[dict(role="user", content="Reply OK")],
                max_tokens=8,
                stream=False,
                service_tier="default",
                provider=dict(
                    only=[TAG],
                    allow_fallbacks=False,
                    require_parameters=True,
                    data_collection="deny",
                    zdr=True,
                    max_price=dict(prompt=2.5, completion=5, request=0),
                ),
            )
            usage = dict(
                prompt_tokens=4,
                completion_tokens=1,
                total_tokens=5,
                cost=0.000015,
                is_byok=False,
                cost_details=dict(upstream_inference_cost=0.52),
            )
            if self.fault == "partial":
                del usage["cost"]
            self.reply(
                dict(
                    id="gen-demo",
                    provider="Other" if self.fault == "processor" else "Studio",
                    model=MODEL,
                    usage=usage,
                    choices=[
                        dict(
                            message=dict(role="assistant", content="OK"),
                            finish_reason="stop",
                        )
                    ],
                )
            )

    Exchange.count = 0
    Exchange.broken = False
    with fixture(remote=Router) as (folder, cfg, pg, profile):
        if comparison:
            comparison(folder, cfg, profile)
        origin = "http://127.0.0.1:" + cfg["PILOT_PORT"]
        cfg.update(PILOT_CONNECTIONS_ORIGIN=origin, PILOT_CONNECTIONS_VERSION="1")
        (folder / "connections-1.key").write_bytes(os.urandom(32))
        config = dict(
            ttl_seconds=300,
            region="test",
            zdr_only=True,
            valid_until=int(time.time()) + 900,
            routes=[dict(model=MODEL, tag=TAG, provider="Studio")],
        )
        (folder / "openrouter.json").write_text(json.dumps(config))

        def request(action, status=200, who="operator", **kw):
            return call(action, status, who, path=path, **kw)

        with service(folder, cfg) as call:
            initial = call("settings")
            oauth(folder, cfg, pg, request, origin, False)
            linked = request("list")["connections"][0]
            target = dict(id=linked["id"], revision=1)
            request("refresh", 404, "admin", **target)
            assert not Router.calls
            view = request("refresh", **target)
            assert (
                view["fresh"] and not view["dispatch"] and "<script>" not in str(view)
            )
            assert view["routes"][0]["input_micros_per_million"] == 2500000
            assert request("catalog", **target) == view
            assert len(Router.calls) == 2
            request("check_route", 409, **target, digest="invalid", model=MODEL)
            approved = dict(**target, digest=view["digest"], model=MODEL)
            receipt = request("check_route", **approved)
            assert receipt["account_micros"] == 15 and receipt["status"] == "verified"
            if comparison:
                assert call("settings")["billing"] == dict(held=0, settled=15)
            request("check_route", 409, **approved)
            Router.fault = "price"
            newer = request("refresh", **target)
            assert newer["digest"] != view["digest"]
            request("check_route", 409, **approved)
            if faults:
                for fault in ("alias", "fee", "conflict", "outage"):
                    Router.fault = fault
                    request("refresh", 502, **target)
                    stale = request("catalog", **target)
                    assert (
                        not stale["fresh"]
                        and stale["last_success"] == newer["last_success"]
                    )
                    request(
                        "check_route",
                        409,
                        **target,
                        digest=newer["digest"],
                        model=MODEL,
                    )
                Router.fault = ""
                refreshed = request("refresh", **target)
                assert refreshed["fresh"]
                sql(pg, "UPDATE pilot_catalogs SET expires=now()-interval '1 second'")
                assert not request("catalog", **target)["fresh"]
            assert call("settings")["generation"] == initial["generation"]
            assert (
                call(
                    "request",
                    who="operator",
                    provider="openai",
                    agent="backend",
                    test=True,
                )["tariff"]["provider"]
                == "openai"
            )
            request("disconnect", **target)
            Router.key = "fixture-private-manual"
            for fault in ["processor", "partial", "receipt"] if faults else [""]:
                manual = request(
                    "create", scope="personal", provider="openrouter", key=Router.key
                )
                target = dict(id=manual["id"], revision=1)
                Router.fault = fault
                view = request("refresh", **target)
                args = dict(**target, digest=view["digest"], model=MODEL)
                check = request("check_route", **args)
                assert check["status"] == ("quarantined" if fault else "verified")
                if fault:
                    assert (
                        check["reconciliation_required"]
                        and len(check["generation_hash"]) == 64
                    )
                    assert check["reported_micros"] == (
                        16 if fault == "receipt" else 15
                    )
                    if comparison:
                        assert call("settings")["billing"]["held"] == 340
                        call(
                            "settle",
                            digest=check["attempt"],
                            probe=True,
                            charged=check["reported_micros"],
                            evidence="a" * 64,
                        )
                    request("refresh", 409, **target)
                request("rotate", **target, key="fixture-private-next")
                request("catalog", 409, **target)
                request("disconnect", id=manual["id"], revision=2)
            assert "fixture-private" not in sql(
                pg, "SELECT row_to_json(c) FROM pilot_catalogs c"
            )
