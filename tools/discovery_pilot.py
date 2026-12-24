"""Local-only model dispatch tests using throwaway gateway identities."""
from concurrent.futures import ThreadPoolExecutor
import http.client
import hashlib
import json
import subprocess
import io
import sys
import os
import time
from uuid import uuid4

from phase2 import sql, identity
from phase6 import guided_reply, APP, fixture, token, preview
from phase8 import Forge, scope
from test_phase1 import await_port, process


class Models(Forge):
    guided = staticmethod(guided_reply)
    calls = []
    mode = "100644"
    scenario = "valid"

    def do_POST(self):
        if not self.path.startswith("/v1/"):
            return super().do_POST()
        raw = self.rfile.read(int(self.headers["Content-Length"]))
        data = json.loads(raw)
        if "untrusted_note" not in str(data):
            if self.scenario == "engineering":
                self.sent.set()
                self.release.wait(10)
            self.rfile = io.BytesIO(raw)
            return super().do_POST()
        assert len(raw) <= 8192
        assert "untrusted_note" in str(data)
        assert "repository_url" not in str(data)
        self.calls.append(data)
        if self.scenario == "delay":
            self.sent.set()
            self.release.wait(10)
            if self.scenario == "disconnected":
                return
        if self.scenario == "unknown":
            return self.reply({}, 502)
        answer = json.dumps(
            type(self).guided(data)
            if "Discovery v2" in str(data)
            else dict(
                understanding="Record bird calls", question="Must it work offline?"
            )
            if self.scenario != "bad"
            else dict(unexpected="Injected")
        )
        common = dict(
            model=data["model"], usage=dict(input_tokens=25, output_tokens=18)
        )
        if self.path == "/v1/messages":
            assert self.headers["x-api-key"] == "test-only"
            self.reply(
                dict(
                    **common,
                    id="msg_01",
                    type="message",
                    role="assistant",
                    stop_reason="end_turn",
                    content=[dict(type="text", text=answer)],
                )
            )
        else:
            assert (
                self.path == "/v1/responses"
                and self.headers["Authorization"] == "Bearer test-only"
            )
            self.reply(
                dict(
                    **common,
                    id="resp_02",
                    object="response",
                    status="completed",
                    output=[
                        dict(
                            type="message",
                            role="assistant",
                            status="completed",
                            content=[dict(type="output_text", text=answer)],
                        )
                    ],
                )
            )


def conversation(call, wait):
    def book(op, **kw):
        return call("book", op=op, **kw)

    note = "Android voice journal, no sharing"
    saved = book("create", note=note)
    ref = dict(id=saved["id"], revision=1)
    assert book("read", **ref)["note"] == note
    call("book", "reviewer", 403, op="read", **ref)
    call("book", expected=409, op="edit", id=ref["id"], revision=0, note=note)

    def ask(provider, mode, grant=""):
        args = dict(
            **ref,
            key=str(uuid4()),
            provider=provider,
            mode=mode,
            grant=grant,
            text=note,
            task="intake",
        )
        p = book("preview", **args)
        assert note in str(p["envelope"])
        args.update(consent=True, digest=p["digest"])
        result = book("send", **args)
        assert book("send", **args) == result
        if not grant:
            call("approve", "reviewer", digest=p["digest"])
        return p["digest"], wait(p["digest"], "complete")["candidate"]

    first, c = ask("anthropic", "session")
    assert c["questions"][0]["field"] == "privacy"
    for i, field in enumerate(["privacy", "audience"]):
        saved = book("answer", **ref, field=field, value="Unsure", source=first)
        ref["revision"] += 1
        prev = first
        if i == 0:
            root = first
        first, c = ask("anthropic", "session", root)
        assert not any(q["field"] == field for q in c["questions"])
        assert first != prev
    assert not c["questions"]
    assert book("read", **ref)["answers"]["privacy"] == "Unsure"

    def update(op, **kw):
        value = book(op, **ref, **kw)
        ref["revision"] = value["revision"]
        return value

    update("edit", goal="Capture voice privately", excluded="sharing", confirmed=True)
    card = dict(
        branch="market",
        kind="workaround",
        excerpt="Existing recorder already works",
        source="Diary test",
        expires=int(time.time()) + 3600,
        allowed=True,
    )
    evidence = update("sources", cards=[card])["cards"]
    args = dict(
        **ref,
        key=str(uuid4()),
        provider="openai",
        text="Capture voice privately",
        mode="exact",
        grant="",
        task="research",
        refs=[evidence[0]["id"]],
    )
    call("book", op="preview", expected=409, **args)
    args["task"] = "market"
    p = book("preview", **args)
    assert card["excerpt"] in str(p) and "Unsure" not in str(p)
    book("send", **args, consent=True, digest=p["digest"])
    call("approve", "reviewer", digest=p["digest"])
    result = wait(p["digest"], "complete")["candidate"]
    assert result["quote"] == card["excerpt"]

    def parallel_branch(role):
        values = dict(args, task=role, key=str(uuid4()), refs=[])
        plan = book("preview", **values)
        book("send", **values, consent=True, digest=plan["digest"])
        call("approve", "reviewer", digest=plan["digest"])
        candidate = wait(plan["digest"], "complete")["candidate"]
        assert candidate["quote"] == "unknown"

    with ThreadPoolExecutor(2) as pool:
        list(pool.map(parallel_branch, ["research", "feasibility"]))
    reports = {
        k: dict(
            claim=k + " uncertain",
            limitation="One observation",
            opposition="Missing comparison",
            method="Test in person",
            reference="",
            quote="",
        )
        for k in ("market", "research", "feasibility")
    }
    reports["market"].update(reference=evidence[0]["id"], quote="forged")
    call("book", op="join", expected=409, **ref, reports=reports)
    reports["market"]["quote"] = card["excerpt"]
    update("join", reports=reports)
    print("PASS role-scoped evidence, opposing claims, and manual join")
    step = dict(
        id="record",
        action="Record a note",
        benefit="Keep memories",
        priority="first",
        depends=[],
        success="Recording saved",
        failure="Mic denied",
        recovery="Try again",
    )
    scope = dict(
        personal=False,
        items=[step],
        recommendation="Investigate",
        alternative="Keep existing recorder",
        tradeoff="Less speed",
        counter="Existing tool may suffice",
        experiment="Compare with recorder",
        stop="No improvement",
        estimates="Unknown until measured",
        owner="Creator",
        platform="Android",
        access="TalkBack",
        data="Local",
        risk="Mic permission",
        metric="Save time",
        unit="seconds",
        condition="Offline",
        method="Phone clock",
        objections="Unknown demand",
        critical=False,
    )
    call(
        "book",
        op="scope",
        expected=409,
        **ref,
        scope=dict(scope, items=[dict(step, depends=["record"])]),
    )
    call(
        "book",
        op="scope",
        expected=409,
        **ref,
        scope=dict(scope, items=[dict(step, recovery="")]),
    )
    args.update(**ref, task="product", key=str(uuid4()), refs=[])
    p = book("preview", **args)
    assert card["excerpt"] not in str(p)
    book("send", **args, consent=True, digest=p["digest"])
    call("approve", "reviewer", digest=p["digest"])
    assert wait(p["digest"], "complete")["candidate"]["counter"]
    result = update("scope", scope=scope)
    assert "demand" in result["blockers"] and "Mic denied" in result["brief"]
    print("PASS product synthesis, scope graph and missing demand guard")
    packet = book("export", **ref)
    assert "Unsure" not in str(packet) and note not in str(packet)
    assert book("verify", **ref, checksum=packet["checksum"])["current"]

    def share(response=""):
        return update("share", consent=True, response=response)["review"]["digest"]

    def decide(action, digest, status=200, **more):
        return call(
            "book",
            "reviewer",
            status,
            op="decide",
            **ref,
            digest=digest,
            decision=action,
            reason="Need a better trial",
            challenge="Will the microphone work?",
            owner="Product",
            **more,
        )

    digest = share()
    assert "Unsure" not in str(call("book", "reviewer", op="reviews"))
    call("book", op="verify", expected=409, **ref, checksum=packet["checksum"])
    decide("fund", digest, 409)
    decide("investigate", digest)
    decide("stop", digest, 409)
    ref["revision"] += 1
    next_digest = share("Test the microphone")
    assert next_digest != digest
    decide("stop", next_digest)
    ref["revision"] += 1
    reviewed = book("export", **ref)
    assert "stop" in reviewed["manifest"]
    update("revoke")
    call("book", op="verify", expected=409, **ref, checksum=reviewed["checksum"])
    print(
        "PASS independent review, challenge, resubmission, funding denial and stale export"
    )
    audit = book("activity", **ref)
    assert (
        len(audit["nodes"]) == 27
        and note not in str(audit)
        and "Unsure" not in str(audit)
    )
    assert audit["requests"] == 7 and audit["held"] == 0
    for node in audit["nodes"]:
        if node["key"] in ("backend", "G4", "draft_pr_receipt"):
            assert node["state"] == "unused" and not node["calls"]
    for decision in ("keep", "experiment"):
        digest = share("Recheck microphone")
        decide(
            decision,
            digest,
            rights=True,
            end=int(time.time()) + 86400,
            cap=0,
            **{
                "pass": "saved",
                "stop": "lost",
                "method": "try a note",
                "uncertainty": "noise",
            },
        )
        ref["revision"] += 1
    print("PASS scoped workflow activity, keep and bounded experiment")
    # A new, manual decision with separate evidence. No inferred approvals.
    entries = [
        card,
        dict(
            card,
            branch="research",
            kind="observation",
            excerpt="A fictional tester saved audio",
        ),
        dict(
            card,
            branch="feasibility",
            kind="measurement",
            excerpt="Local sample saved within 2 seconds",
        ),
    ]
    markers = update("sources", cards=entries)["cards"]
    for src in markers:
        reports[src["branch"]].update(reference=src["id"], quote=src["excerpt"])
    update("join", reports=reports)
    final = update(
        "scope",
        scope=dict(scope, estimates="One to two days assuming an existing recorder"),
    )
    assert final["blockers"] == []
    digest = share("Capped local test")
    decide("fund", digest, rights=True, supported=True, low_risk=True, costed=True)
    ref["revision"] += 1
    assert json.loads(book("export", **ref)["manifest"])["review"]["decision"] == "fund"
    call("stop", "admin", legacy=True)
    assert book("read", **ref)["review"]["decision"] == "stale"
    call("resume", "admin", legacy=True)
    assert book("read", **ref)["review"]["decision"] == "stale"
    update("sources", cards=[])
    call("book", expected=409, op="export", **ref)
    # Two independent requests preview the eighth slot. Only one may bind it.
    plans = []
    for role in ["research", "feasibility"]:
        entry = dict(args, task=role, key=str(uuid4()), refs=[])
        entry.update(ref)
        entry["digest"] = book("preview", **entry)["digest"]
        plans.append(entry)

    def attempt(request):
        try:
            return book("send", **request, consent=True)["digest"]
        except AssertionError as e:
            if e.args[0][3] != 409:
                raise
            return None

    with ThreadPoolExecutor(2) as pool:
        winners = list(filter(None, pool.map(attempt, plans)))
    assert len(winners) == 1
    call("approve", "reviewer", digest=winners[0])
    wait(winners[0], "complete")
    assert book("activity", **ref)["requests"] == 8
    call(
        "book",
        op="preview",
        expected=409,
        **dict(args, **ref, task="product", key=str(uuid4()), refs=[]),
    )
    print("PASS simulated definition, withdrawal, racing final slot and ninth denial")
    book("delete", **ref)
    call("book", expected=404, op="read", **ref)
    print("PASS private revisions and one approval for three metered requests")
    for mode in ["exact", "session"]:
        start = time.monotonic()
        extra = book("create", note=note)
        ref = dict(id=extra["id"], revision=1)
        grant = ""
        for index in range(3):
            digest, c = ask("anthropic", mode, grant)
            if index == 2:
                break
            if mode == "session" and not index:
                grant = digest
            update(
                "answer",
                source=digest,
                field=c["questions"][0]["field"],
                value="Unsure",
            )
            if grant:
                call(
                    "book",
                    expected=409,
                    op="preview",
                    **ref,
                    provider="anthropic",
                    task="intake",
                    mode=mode,
                    key=str(uuid4()),
                    text="Other scope",
                    grant=grant,
                )
        stats = book("activity", **ref)
        assert (
            stats["requests"] == 3
            and stats["approvals"] == (1 if grant else 3)
            and stats["held"] == 0
        )
        print(
            "PASS",
            mode,
            "automated seconds",
            round(time.monotonic() - start, 3),
            "approvals",
            stats["approvals"],
            "micros",
            stats["charged"],
        )
        book("delete", **ref)

    extra = book("create", note=note)
    ref = dict(id=extra["id"], revision=1)
    root, c = ask("anthropic", "session")
    update("answer", source=root, field="privacy", value="Unsure")
    follow, c = ask("anthropic", "session", root)
    call("withdraw", digest=root)
    call(
        "book",
        expected=409,
        op="answer",
        source=follow,
        field="audience",
        value="Me",
        **ref,
    )
    print("PASS revoked session cannot attach a saved reply")


def main():
    with fixture(remote=Models, engineering=scope) as (folder, cfg, env, policy):
        port = int(cfg["PILOT_PORT"])
        path = "/v1/discoveries"

        def call(
            action, role="operator", expected=200, legacy=False, claims=None, **opts
        ):
            conn = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
            conn.request(
                "POST",
                "/pilot" if legacy else path,
                json.dumps(
                    dict(
                        action=action,
                        **({"command": opts} if action == "book" else opts),
                    ),
                    ensure_ascii=False,
                ).encode(),
                {
                    "Content-Type": "application/json",
                    "X-Factorium": "pilot",
                    "Authorization": "Bearer " + token(folder, role, **(claims or {})),
                },
            )
            r = conn.getresponse()
            raw = r.read()
            conn.close()
            assert r.status == expected, (action, role, expected, r.status, raw[:140])
            if legacy:
                assert b"canary" not in raw
            return json.loads(raw) if raw else None

        with process([APP, "serve"], cfg, None) as app:
            await_port(app, port)
            call("list", expected=404)
        if "--conversation" in sys.argv:
            policy["cap_micros"] = 500000
        policy["discovery"] = dict(
            cap_micros=policy["cap_micros"],
            live=False,
            sessions="--conversation" in sys.argv,
        )
        (folder / "policy.json").write_text(json.dumps(policy))
        for _ in range(2):
            subprocess.run([APP, "migrate"], env=cfg, check=True)

        if "--release" in sys.argv:
            approval = hashlib.sha256(
                (folder / "policy.json").read_bytes()
                + (folder / "identity.pub").read_bytes()
            ).hexdigest()
            (folder / "approval.sha256").write_text(approval)
            (folder / "demo.token").write_text(identity(env, "operator"))
            (folder / "gateway.token").write_text(token(folder, "operator"))
            (folder / "expired.token").write_text(
                token(folder, "operator", auth_time=int(time.time()) - 301)
            )
            (folder / "foreign.token").write_text(
                token(folder, "operator", tenant="different")
            )
            subprocess.run(
                [
                    "cargo",
                    "test",
                    "--release",
                    "--locked",
                    "--offline",
                    "-p",
                    "factorium-pilot",
                    "--bin",
                    "factorium-pilot",
                    "release_gateway",
                    "--",
                    "--ignored",
                ],
                env=dict(
                    os.environ, DISCOVERY_TEST_DIR=str(folder), PILOT_MODE="serve"
                ),
                check=True,
            )

        def submit(provider="anthropic"):
            args = dict(
                key=str(uuid4()), provider=provider, text="Record bird calls canary"
            )
            preview = call("preview", **args)
            assert preview["maximum"] == 60672 and preview["envelope"]["model"] in [
                "gpt-small",
                "claude-test",
            ]
            digest = preview["digest"]
            call(
                "submit",
                expected=409,
                **dict(args, text="Different"),
                digest=digest,
                consent=True,
            )
            body = dict(**args, digest=digest, consent=True)
            r = call("submit", **body)
            assert r == call("submit", **body)
            return digest

        def wait(digest, status):
            for _ in range(45):
                rows = call("list")["items"]
                for row in rows:
                    if row["digest"] == digest and row["state"] == status:
                        return row
                time.sleep(0.1)
            raise AssertionError((digest, status, rows))

        with process([APP, "serve"], cfg, None) as app:
            await_port(app, port)
            call("list", claims=dict(auth_time=int(time.time()) - 310), expected=401)
            call("list", claims=dict(tenant="other"), expected=403)
            call("list", "fixture", 403)
            if "--load" in sys.argv:

                def timed(opts):
                    start = time.perf_counter()
                    out = call("book", **opts)
                    return (1000 * (time.perf_counter() - start), out)

                cold, _ = timed(dict(op="index"))
                with ThreadPoolExecutor(10) as pool:
                    drafts = list(
                        pool.map(
                            timed,
                            [
                                dict(op="create", note=f"Voice diary example {i}")
                                for i in range(100)
                            ],
                        )
                    )
                    reads = list(
                        pool.map(
                            timed, [dict(op="read", id=d["id"]) for _, d in drafts] * 2
                        )
                    )
                assert len(call("book", op="index")) == 100
                call("book", op="create", expected=507, note="Over limit")
                print(
                    "PASS cold index, create p95, read p95 (ms)",
                    round(cold, 2),
                    round(sorted(t for t, _ in drafts)[94], 2),
                    round(sorted(t for t, _ in reads)[189], 2),
                )
                return
            if "--conversation" in sys.argv:
                conversation(call, wait)
                return
            d = submit()
            call("stop", "admin", legacy=True)
            call("approve", "reviewer", 409, digest=d)
            call("resume", "admin", legacy=True)
            call("approve", "reviewer", 409, digest=d)
            d = submit()
            sql(env, "UPDATE pilot_discovery SET owner_until=0")
            call("approve", "reviewer", 409, digest=d)
            assert "canary" not in str(call("list", "reviewer"))
            d = submit()
            call("reject", "reviewer", digest=d)
            call("approve", "reviewer", 409, digest=d)
            assert not Models.calls
            assert sql(env, "SELECT count(*) FROM pilot_discovery", "pilot_api") == "0"
            config = call("settings", "admin", legacy=True)
            call(
                "configure",
                "admin",
                legacy=True,
                generation=config["generation"],
                cap=70000,
                agents={"intake": {"limit": 0}},
                keys={},
            )
            call(
                "preview",
                expected=409,
                key=str(uuid4()),
                provider="openai",
                text="Record bird calls",
            )
            config = call("settings", "admin", legacy=True)
            call(
                "configure",
                "admin",
                legacy=True,
                generation=config["generation"],
                cap=70000,
                agents={},
                keys={},
            )
            for provider in ["anthropic", "openai"]:
                for value in [
                    "sk-ant-invalid",
                    "é" * 2100,
                    "\\ " * 2000,
                    "test@example.org",
                ]:
                    call(
                        "preview",
                        key=str(uuid4()),
                        text=value,
                        provider=provider,
                        expected=422,
                    )
                digest = submit(provider)
                assert not call("list", legacy=True)["jobs"]
                assert "canary" not in str(call("list", "admin"))
                assert "canary" in str(call("list", "reviewer"))
                call("approve", expected=403, digest=digest)
                call("approve", "reviewer", 404, legacy=True, digest=digest)
                before = len(Models.calls)
                with ThreadPoolExecutor(2) as pool:
                    list(
                        pool.map(
                            lambda _: call("approve", "reviewer", digest=digest),
                            range(2),
                        )
                    )
                done = wait(digest, "complete")
                assert (
                    len(Models.calls) == before + 1
                    and done["candidate"]["question"] == "Must it work offline?"
                )
                assert done["charged"] == 345
                assert "Record bird" not in str(call("list", "reviewer"))
            assert call("list", legacy=True)["committed"] == 690
            assert "canary" not in sql(
                env,
                "SELECT row_to_json(j) FROM pilot_jobs j UNION ALL SELECT row_to_json(d) FROM pilot_discovery d UNION ALL SELECT row_to_json(a) FROM pilot_audit a",
            )
            sql(
                env,
                "UPDATE pilot_discovery SET purge_at=now()-interval '1 minute' WHERE phase='complete'",
            )
            assert "candidate" not in str(call("list"))
            Models.scenario = "bad"
            d = submit()
            call("approve", "reviewer", digest=d)
            assert wait(d, "failed")["charged"] == 345
            d = submit()
            call("withdraw", digest=d)
            call("approve", "reviewer", 409, digest=d)
            Models.scenario = "delay"
            d = submit()
            call("approve", "reviewer", digest=d)
            assert Models.sent.wait(6)
            call("stop", "admin", legacy=True)
            Models.release.set()
            assert not wait(d, "stale").get("candidate")
            call("resume", "admin", legacy=True)
            Models.scenario = "unknown"
            d = submit()
            call("approve", "reviewer", digest=d)
            wait(d, "uncertain")
            call("withdraw", expected=409, digest=d)
            assert call("list", "admin")["held"] == 60672
            assert call("list", legacy=True)["committed"] >= 60672
            proof = dict(digest=d, charged=345, evidence="a" * 64)
            call("settle", "operator", 403, **proof)
            call("settle", "admin", **proof)
            call("settle", "admin", 409, **proof)
            assert wait(d, "reconciled")["charged"] == 345
            Models.scenario = "valid"
            if "--browser" in sys.argv:
                subprocess.run(
                    ["node", "apps/console/discovery-pilot.mjs"],
                    input=json.dumps(
                        {
                            "origin": f"http://127.0.0.1:{port}",
                            "operator": token(folder, "operator"),
                            "reviewer": token(folder, "reviewer"),
                        }
                    ).encode(),
                    check=True,
                )
            # Keep the engineering reservation open until discovery tries to claim.
            engineering = call(
                "request", legacy=True, agent="backend", provider="openai"
            )
            d = submit()
            Models.scenario = "engineering"
            Models.sent.clear()
            Models.release.clear()
            with ThreadPoolExecutor(1) as pool:
                running = pool.submit(
                    call,
                    "approve",
                    "reviewer",
                    legacy=True,
                    digest=engineering["digest"],
                )
                assert Models.sent.wait(5)
                before = len(Models.calls)
                call("approve", "reviewer", digest=d)
                wait(d, "stale")
                assert len(Models.calls) == before
                Models.release.set()
                assert running.result()["state"] == "complete"
            engineering = call(
                "request", legacy=True, agent="backend", provider="anthropic"
            )
            Models.scenario = "delay"
            Models.sent.clear()
            Models.release.clear()
            d = submit()
            call("approve", "reviewer", digest=d)
            assert Models.sent.wait(5)
            call("approve", "reviewer", 409, legacy=True, digest=engineering["digest"])
            Models.scenario = "disconnected"
            app.kill()
            app.wait()
            Models.release.set()
        sql(
            env,
            "UPDATE pilot_discovery SET sent=now()-interval '46 seconds' WHERE phase='sending'",
        )
        count = len(Models.calls)
        with process([APP, "serve"], cfg, None) as app:
            await_port(app, port)
            wait(d, "uncertain")
            assert len(Models.calls) == count
            print(
                "PASS isolated queues, both providers, concurrency, stale usage, bad output and held spend"
            )


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Enable assertions")
    main()
    if "--browser" in sys.argv:
        os.environ["FACTORIUM_DISCOVERY"] = "visualizer-import-pilot"
        with preview() as urls:
            subprocess.run(
                ["node", "apps/console/discovery-pilot.mjs"],
                input=json.dumps({"gateways": urls}).encode(),
                check=True,
            )
