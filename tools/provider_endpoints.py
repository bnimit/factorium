"""Exercise the compatible protocol against a disposable loopback inference service."""
import json
import os
import time
import subprocess
from concurrent.futures import ThreadPoolExecutor

from phase6 import fixture, Remote, APP, sql


class Inference(Remote):
    fault = ""
    hits = []

    def reply(self, data, status=200):
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.end_headers()
        self.wfile.write(json.dumps(data).encode())

    def do_POST(self):
        self.hits.append(self.path)
        assert self.path == "/v1/chat/completions"
        data = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        assert data["max_tokens"] == 32
        assert len(data["messages"]) == 1
        assert "authorization" not in self.headers
        model = data["model"]
        if self.fault == "timeout":
            time.sleep(0.45)
            return
        if self.fault == "mime":
            self.send_response(200)
            self.send_header("Content-Type", "text/plain")
            self.end_headers()
            self.wfile.write(
                json.dumps(
                    dict(
                        model=model,
                        id="fake",
                        choices=[
                            dict(
                                index=0,
                                message=dict(role="assistant", content="OK"),
                                finish_reason="stop",
                            )
                        ],
                        usage=dict(
                            prompt_tokens=10, completion_tokens=2, total_tokens=12
                        ),
                    )
                ).encode()
            )
            return
        if self.fault == "redirect":
            self.send_response(307)
            self.send_header("Location", "/forbidden")
            self.end_headers()
            return
        if self.fault == "offline":
            return self.reply({}, 503)
        usage = dict(prompt_tokens=10, completion_tokens=2, total_tokens=12)
        if self.fault == "usage":
            usage["total_tokens"] = 1
        if self.fault == "tokens":
            usage.update(completion_tokens=33, total_tokens=43)
        if self.fault == "model":
            model = "other"
        if data["stream"]:
            assert data["stream_options"]["include_usage"]
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.end_headers()

            def event(choices, **kw):
                raw = json.dumps(
                    dict(model=model, id="chatcmpl-fixture", choices=choices, **kw)
                )
                self.wfile.write(f"data: {raw}\n\n".encode())

            event([dict(index=0, delta=dict(content="OK"), finish_reason=None)])
            event([dict(index=0, delta={}, finish_reason="stop")])
            if self.fault != "truncated":
                event([], usage=usage)
                self.wfile.write(b"data: [DONE]\n\n")
            return
        message = dict(role="assistant", content="OK")
        reason = "stop"
        if "response_format" in data:
            assert data["response_format"]["type"] == "json_schema"
            message["content"] = (
                '{"ok":true}' if self.fault != "schema" else '{"ok":false}'
            )
        if "tools" in data or self.fault == "injected":
            reason = "tool_calls"
            message.update(
                content=None,
                tool_calls=[
                    dict(
                        id="call1",
                        type="function",
                        function=dict(name="confirm", arguments="{}"),
                    )
                ],
            )
        self.reply(
            dict(
                model=model,
                id="chatcmpl-fixture",
                choices=[dict(index=0, message=message, finish_reason=reason)],
                usage=usage,
            )
        )


def exercise(service, path, faults, comparison=None):
    with fixture(remote=Inference) as (folder, cfg, pg, policy):
        Inference.hits = []
        Inference.fault = ""
        if comparison:
            comparison(folder, cfg, policy)
        cfg.update(
            PILOT_CONNECTIONS_ORIGIN="http://127.0.0.1:" + cfg["PILOT_PORT"],
            PILOT_CONNECTIONS_VERSION="1",
        )
        (folder / "connections-1.key").write_bytes(os.urandom(32))
        base = "http://127.0.0.1:" + cfg["PILOT_TEST_PORT"] + "/v1"
        profile = dict(
            id="local",
            kind="ollama",
            model="local-1",
            base=base,
            ip="127.0.0.1",
            network="fixture",
            features=["text"],
            daily_calls=1,
            timeout_ms=1200,
            valid_until=int(time.time()) + 600,
            cloud_disabled=True,
            isolated=True,
            billing={"mode": "unmetered"},
        )
        paid = dict(
            mode="metered",
            input_micros_per_million=2000000,
            output_micros_per_million=5000000,
            trusted=True,
        )
        profiles = [
            profile,
            {
                **profile,
                "id": "batch",
                "kind": "vllm",
                "features": ["text", "stream", "structured", "tools"],
                "daily_calls": 5,
            },
            {**profile, "id": "race", "features": ["text", "structured"]},
            {**profile, "id": "meter", "kind": "compatible", "billing": paid},
        ]
        profiles.extend(
            [
                {**profile, "id": "expired", "valid_until": 1},
                {
                    **profile,
                    "id": "staged",
                    "network": "private",
                    "base": "https://inference.example.test/v1",
                    "ip": "10.0.0.10",
                },
            ]
        )
        tests = dict(
            redirect="text",
            mime="text",
            timeout="text",
            offline="text",
            tokens="text",
            usage="text",
            model="text",
            injected="text",
            truncated="stream",
            schema="structured",
        )
        if faults:
            profiles += [
                {
                    **profiles[1],
                    "id": k,
                    "timeout_ms": 150 if k == "timeout" else 1200,
                    "billing": paid if k == "usage" else profile["billing"],
                }
                for k in tests
            ]
        config = folder / "endpoints.json"
        config.write_text(json.dumps(profiles))

        def request(action, status=200, who="admin", **kw):
            return call(action, status, who, path=path, **kw)

        with service(folder, cfg) as call:
            request("endpoints", 403, "operator")
            items = {r["id"]: r for r in request("endpoints")["endpoints"]}
            assert len(items) == len(profiles)
            assert "tools" not in items["local"]["features"]
            assert not Inference.hits

            def check(name, feature="text", status=200, **extra):
                return request(
                    "check_endpoint",
                    status,
                    id=name,
                    feature=feature,
                    digest=items[name]["digest"],
                    **extra,
                )

            request("check_endpoint", 404, id="unknown", feature="text", digest="none")
            request("check_endpoint", 409, id="local", feature="text", digest="stale")
            check("local", "tools", 409)
            check("expired", "text", 409)
            check("staged", "text", 409)
            assert "example.test" not in str(items)
            check("local", "text", 400, url="http://other.invalid")
            assert not Inference.hits
            assert check("local")["infrastructure_cost"] == "unknown"
            check("local", "text", 409)
            for feature in ["text", "structured", "stream", "tools"]:
                result = check("batch", feature)
                assert result["status"] == "verified" and not result["dispatch"]
            assert check("meter")["account_micros"] == 30
            with ThreadPoolExecutor(2) as pool:
                raced = list(
                    pool.map(
                        lambda f: check("race", f, (200, 409)), ["text", "structured"]
                    )
                )
            assert sum(bool(v) for v in raced) == 1
            assert len(Inference.hits) == 7
            if faults:
                for fault, feature in tests.items():
                    Inference.fault = fault
                    result = check(fault, feature)
                    assert result["status"] == "blocked", fault
                assert len(Inference.hits) == 7 + len(tests) and set(
                    Inference.hits
                ) == {"/v1/chat/completions"}
        with service(folder, cfg) as call:
            check("local", "text", 409)
            saved = {r["id"]: r for r in request("endpoints")["endpoints"]}
            assert (
                saved["local"]["remaining_today"] == 0
                and not saved["local"]["testable"]
            )
            assert saved["local"]["checks"] == {"text": "verified"}
            assert (
                saved["batch"]["remaining_today"] == 1
                and not saved["batch"]["testable"]
            )
            if comparison:
                assert call("settings")["billing"] == dict(
                    held=1184 if faults else 0, settled=30
                )
                if faults:
                    (hold,) = call("settings")["holds"]
                    assert hold["kind"] == "probe" and hold["state"] == "uncertain"
                    proof = dict(
                        digest=hold["attempt"],
                        charged=30,
                        probe=True,
                        evidence="b" * 64,
                    )
                    call("settle", 409, "admin", **proof)
                    call("settle", 403, "operator", **proof)
                    call("settle", 200, "reviewer", **proof)
                    call("settle", 409, "reviewer", **proof)
                    assert call("settings")["billing"] == dict(held=0, settled=60)
            else:
                assert sql(pg, "SELECT count(*) FROM pilot_jobs") == "0"
        if faults:
            for bad in [
                dict(base="http://169.254.169.254/v1"),
                dict(base=base + "/../v1"),
                dict(base=base.replace("127.0.0.1", "admin@127.0.0.1")),
                dict(ip="::ffff:127.0.0.1"),
                dict(ip="fe80::1"),
                dict(cloud_disabled=False),
                dict(isolated=False),
                dict(billing={**paid, "trusted": False}),
                dict(model="model:latest"),
            ]:
                config.write_text(json.dumps([{**profile, **bad}]))
                test = subprocess.run(
                    [APP, "serve"], env=cfg, capture_output=True, timeout=4
                )
                assert test.returncode != 0, bad
