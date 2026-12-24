"""Disposable, reviewed workspace discovery checks."""
import json
import time
import subprocess
from uuid import uuid4

from discovery_pilot import Models
from phase6 import guided_reply, token, sql

ROOT = "/v1/products"
API = "/v1/discoveries"


def setup(t):
    t.policy["cap_micros"] = 500000
    t.policy["discovery"] = dict(live=False, cap_micros=500000, sessions=True)
    t.restart()


def create(t, note):
    receipt = t.api(
        ROOT,
        dict(
            command_id=str(uuid4()),
            action="create",
            note=note,
            goal="",
            excluded="",
            expected_revision=0,
        ),
    )
    return t.api(ROOT + "/" + receipt["id"])


def change(t, d, action, status=200, **fields):
    path = ROOT + "/" + d["id"]
    body = dict(
        command_id=str(uuid4()),
        action=action,
        expected_revision=d["revision"],
        **fields,
    )
    r = t.api(path + "/commands", body, status=status)
    if status == 200:
        assert r == t.api(path + "/commands", body)
        return t.api(path)


def book(t, d, op, status=200, **fields):
    cmd = dict(id=d["id"], revision=d["revision"], op=op, **fields)
    return t.api(API, dict(action="book", command=cmd), status=status)


def ask(t, d, task="intake", session=False, missing=False, **extra):
    fields = dict(
        workspace=True,
        key=str(uuid4()),
        provider="openai",
        task=task,
        mode="session" if session else "exact",
        grant=d.get("grant", "") if session else "",
        refs=[],
        **extra,
        text=d["note" if task == "intake" else "goal"],
    )
    count = len(Models.calls)
    preview = book(t, d, "preview", **fields)
    assert fields["text"] in str(preview["envelope"])
    digest = preview["digest"]
    book(t, d, "send", 409, consent=False, digest=digest, **fields)
    for _ in range(2):
        assert (
            book(t, d, "send", consent=True, digest=digest, **fields)["digest"]
            == digest
        )
    if not fields["grant"]:
        assert len(Models.calls) == count
        assert book(t, d, "suggestion", task=task)["state"] == "review"
        t.api(API, dict(action="approve", digest=digest), "reviewer")
    for _ in range(60):
        r = book(t, d, "suggestion", task=task)
        if r.get("candidate") or (missing and r.get("state") == "check source"):
            assert r["digest"] == digest and len(Models.calls) == count + 1
            return r
        time.sleep(0.1)
    raise AssertionError(("No approved suggestion", r.get("state")))


def browser(t, stage, doc=None):
    if t.args.browser:
        subprocess.run(
            ["node", "apps/console/guidance-test.mjs"],
            input=json.dumps(
                dict(
                    stage=stage,
                    origin=f"http://127.0.0.1:{t.port}",
                    token=token(t.tmp, "operator"),
                    product=doc and doc["id"],
                )
            ).encode(),
            check=True,
            timeout=60,
        )


def note_to_intent(t):
    setup(t)
    voice = "Android voice journal with automatic labels and grouping. No sharing."
    notes = [
        voice,
        "Keep spoken diary entries on Android. Group and tag them, never publish.",
        "Help my club split shared purchases, but exclude anyone who opted out.",
    ]
    for i, note in enumerate(notes):
        d = create(t, note)

        def reply(data):
            v = guided_reply(data)
            v.update(
                audience="Club members" if i == 2 else "Journal owner",
                constraints="Offline",
                exclusions="Opted out members" if i == 2 else "Sharing",
                confidence="medium",
            )
            if i == 2:
                v["questions"][0].update(
                    field="outcome", question="How should we split uneven cents?"
                )
                v["questions"] = v["questions"][:1]
            return v

        Models.guided = staticmethod(reply)
        book(
            t,
            d,
            "preview",
            409,
            workspace=True,
            key=str(uuid4()),
            task="intake",
            mode="exact",
            text="Unrelated note",
            provider="openai",
            grant="",
        )
        if not i:
            browser(t, "preview", d)
            assert not Models.calls
        result = ask(t, d, session=True)
        v = result["candidate"]
        assert len(v["questions"]) == 1
        assert v["grounded"] and v["outcome"] == note and v["confidence"] == "medium"
        assert v["exclusions"] == ("Opted out members" if i == 2 else "Sharing")
        if i == 2:
            assert "uneven cents" in v["questions"][0]["question"]
        if not i:
            browser(t, "suggestion", d)
            source = result["digest"]
            d = change(t, d, "answer", source=source, field="privacy", value="No cloud")
            assert d["grant"] == source
            result = ask(t, d, session=True)
            assert "No cloud" in str(Models.calls[-1])
            assert all(
                q["field"] != "privacy" for q in result["candidate"]["questions"]
            )
            t.restart()
            assert t.api(ROOT + "/" + d["id"])["answers"] == dict(privacy="No cloud")
            updated = change(
                t,
                d,
                "edit",
                note="Typed entries only. No recordings.",
                goal="",
                excluded="",
                confirmed=False,
            )
            change(t, d, "clarify", 409, field="privacy", value="old")
            assert not updated["answers"] and not updated["grant"]
            assert not book(t, updated, "suggestion", task="intake")
            change(
                t,
                updated,
                "answer",
                409,
                source=result["digest"],
                field="audience",
                value="owner",
            )
    if t.args.faults:
        d = create(t, "A notebook for local trips")
        Models.guided = staticmethod(
            lambda data: dict(guided_reply(data), quote="Unrelated evidence")
        )
        q = ask(t, d, missing=True)
        assert not q.get("candidate") and q["state"] == "check source"
        change(
            t, d, "answer", 409, source=q["digest"], field="privacy", value="Private"
        )
    Models.guided = staticmethod(guided_reply)
    settings = t.api("/pilot", dict(action="settings"), "admin")
    t.api(
        "/pilot",
        dict(
            action="configure",
            generation=settings["generation"],
            keys=dict(openai="", anthropic=""),
            agents={},
            cap=500000,
        ),
        "admin",
    )
    count = len(Models.calls)
    d = create(t, voice)
    for k in ("audience", "outcome", "privacy"):
        d = change(t, d, "clarify", field=k, value="Unsure")
    change(t, d, "clarify", 409, field="scope", value="Skipped")
    brief = dict(
        outcome=voice,
        audience="",
        constraints="Offline",
        exclusions="Sharing",
        unknowns="Audience",
    )
    d = change(t, d, "review_intent", brief=brief, confirmed=False)
    assert not d["confirmed"] and d["intent"] == brief and not d["goal"]
    change(t, d, "review_intent", 409, brief=brief, confirmed=True)
    d = change(t, d, "review_intent", brief=brief, confirmed=True, accept=True)
    assert d["confirmed"] and d["goal"] == voice and d["excluded"] == "Sharing"
    browser(t, "manual")
    assert len(Models.calls) == count
    print(
        "PASS reviewed note, paraphrase, exclusions, session, stale answer, correction and manual brief"
    )


def research_rights(t):
    from concurrent.futures import ThreadPoolExecutor
    from research_proxy import sources

    with sources() as (urls, hits, entered, release):
        t.policy["products"]["sources"] = list(urls.values())
        setup(t)
        note = "Private fictional note about local diaries"
        goal = "Organize audio offline"
        d = change(
            t,
            create(t, note),
            "edit",
            note=note,
            goal=goal,
            excluded="No cloud",
            confirmed=True,
        )
        for branch, field in [
            ("market", "monetization"),
            ("research", "experiment"),
            ("feasibility", "operating_cost"),
        ]:
            r = ask(t, d, task=branch)
            assert r["candidate"]["query"] and r["candidate"][field]
            assert note not in str(Models.calls[-1]) and not hits
        browser(t, "research", d)
        assert not hits
        plan = dict(
            personal=False,
            question="What exists already?",
            disprove="Who prefers paper?",
            buy="Compare apps",
            adapt="Test a plugin",
            build="Try recorder",
            wait="Continue manually",
            competitors="Diary tools",
            monetization="Price unknown",
            integrations="Microphone",
            operating_cost="Device only",
            privacy="No sharing",
            experiment="Check one recording",
            stop="Audio leaves device",
        )
        d = change(t, d, "research_plan", plan=plan)
        assert d["research"]["demand"] == "Demand unverified"
        fields = dict(
            claim="An alternative exists",
            opposition="Fit unknown",
            uncertainty="Verify costs",
            classification="reported",
            branch="market",
            position="alternative",
            confidence="low",
            consent=True,
            expires=int(time.time()) + 3600,
        )
        for patch in [
            dict(consent=False),
            dict(expires=1),
            dict(confidence="certain"),
            dict(classification="observed"),
        ]:
            change(t, d, "collect", 409, url=urls["catalog"], **(fields | patch))
        change(t, d, "collect", 409, url=urls["catalog"] + "?note=private", **fields)
        assert not hits
        if t.args.faults:
            sql(t.pg, "DROP INDEX research_limit")
            change(t, d, "collect", 503, url=urls["catalog"], **fields)
            assert not hits
            t.restart()
            for path in ["redirect", "old", "future", "instructions", "oversize"]:
                change(t, d, "collect", 502, url=urls[path], **fields)
            assert hits == [
                "/redirect",
                "/old",
                "/future",
                "/instructions",
                "/oversize",
            ]
        d = change(t, d, "collect", url=urls["catalog"], **fields)
        assert hits.count("/catalog") == 1
        card = d["cards"][0]
        provenance = card["provenance"]
        assert (
            provenance["url"] == urls["catalog"]
            and provenance["permitted_use"] == "market"
            and provenance["confidence"] == "low"
        )
        assert provenance["as_of"] <= provenance["captured"] < card["expires"]
        book(
            t,
            d,
            "preview",
            409,
            workspace=True,
            key=str(uuid4()),
            provider="openai",
            task="research",
            mode="exact",
            grant="",
            refs=[card["id"]],
            text=goal,
        )
        assert d["research"]["demand"] == "Demand unverified"
        d = change(
            t,
            d,
            "collect",
            url=urls["contrary"],
            **(fields | dict(position="contrary")),
        )
        assert d["research"]["outcome"] == "resolve opposition"
        d = change(
            t,
            d,
            "record",
            source="Sample only",
            excerpt="Fictional interest",
            **(
                fields
                | dict(
                    branch="research", position="support", classification="synthetic"
                )
            ),
        )
        assert d["research"]["demand"] == "Demand unverified"
        d = change(
            t,
            d,
            "record",
            source="Feature comparison",
            excerpt="One diary tool has a microphone",
            **(
                fields
                | dict(
                    branch="research", position="alternative", classification="observed"
                )
            ),
        )
        assert d["research"]["demand"] == "Demand unverified"
        d = change(
            t,
            d,
            "record",
            source="Local trial",
            excerpt="One volunteer completed a task",
            **(
                fields
                | dict(branch="research", position="support", classification="observed")
            ),
        )
        assert d["research"]["demand"] == "Observation available for review"
        assert d["research"]["outcome"] == "resolve opposition"
        with ThreadPoolExecutor(1) as pool:
            pending = pool.submit(
                change, t, d, "collect", 409, url=urls["slow"], **fields
            )
            assert entered.wait(3)
            cleared = change(t, d, "withdraw_sources")
            release.set()
            pending.result()
        assert not cleared["cards"] and not cleared["research"]
        history = book(t, cleared, "history")
        assert len(history) == 1 and "competing offline" not in str(history)
        assert not book(t, cleared, "suggestion", task="market")
        if t.args.faults:
            # A failed read consumes the slot and survives service restart.
            # Allow the clock to cross one UTC hour during the test.
            def attempts():
                return int(
                    sql(
                        t.pg,
                        "SELECT count(*) FROM pilot_audit WHERE event='research.slot' AND at>=date_trunc('hour',clock_timestamp())",
                    )
                )

            t.restart()
            for _ in range(24):
                if attempts() == 12:
                    break
                change(t, cleared, "collect", 502, url=urls["old"], **fields)
            assert attempts() == 12 and 12 <= len(hits) <= 24
            used = len(hits)
            change(t, cleared, "collect", 429, url=urls["old"], **fields)
            assert len(hits) == used
        assert len(Models.calls) == 3
        print(
            "PASS reviewed specialist proposals, source rights, limited disclosure, conflicts, withdrawal and read limits"
        )


def decision(t, d, choice):
    cmd = dict(
        op="decide",
        id=d["id"],
        revision=d["revision"],
        digest=d["review"]["digest"],
        decision=choice,
        reason="Review decision",
        challenge="Verify the trial",
        owner="Product",
        rights=True,
        supported=True,
        costed=True,
        low_risk=True,
    )
    t.api(API, dict(action="book", command=cmd), "reviewer")
    return t.api(ROOT + "/" + d["id"])


def proposed(t, outcome="Save a personal entry"):
    d = create(t, "Original private note")
    d = change(
        t,
        d,
        "review_intent",
        brief=dict(
            outcome=outcome,
            audience="Device owner",
            constraints="One device",
            exclusions="Sharing",
            unknowns="",
        ),
        confirmed=True,
        accept=True,
    )
    d = change(
        t,
        d,
        "record",
        claim="One save succeeded",
        opposition="Need a longer test",
        uncertainty="Duration",
        classification="measured",
        branch="feasibility",
        position="support",
        confidence="low",
        consent=True,
        expires=int(time.time()) + 1800,
        source="Local trial",
        excerpt="Saved in one second",
    )
    candidate = ask(t, d, "product")["candidate"]
    assert "Original private note" not in str(
        Models.calls[-1]
    ) and "Saved in one second" not in str(Models.calls[-1])
    assert not any(i["confirmed"] for i in candidate["items"])
    for item in candidate["items"]:
        item["confirmed"] = True
    return d, candidate


def review_scope(t, d, spec, choice):
    d = change(t, d, "define", spec=spec)
    d = change(t, d, "prepare_scope", personal=True, digest=d["definition"]["digest"])
    assert not d["blockers"] and "main-story" in d["brief"]
    d = change(t, d, "share_scope", consent=True, response="Follow-up reviewed")
    d = decision(t, d, choice)
    assert d["review"]["decision"] == choice
    return change(t, d, "define", spec=spec)


def brief_trace(t):
    setup(t)
    d, spec = proposed(t)
    browser(t, "brief", d)
    d = t.api(ROOT + "/" + d["id"])
    if t.args.faults:
        change(
            t, d, "define", 422, spec=dict(spec, checks=[dict(requirement="missing")])
        )
        for patch, expected in [
            (
                dict(items=[dict(spec["items"][0], benefit="")]),
                "Confirm each action and benefit",
            ),
            (
                dict(items=[dict(spec["items"][0], action="Sharing")]),
                "Resolve duplicate or excluded behavior",
            ),
            (dict(critical="Decide privacy"), "Resolve critical questions"),
            (
                dict(plan=dict(spec["plan"], conflicts="Both public and private")),
                "Resolve conflicting goals",
            ),
            (
                dict(needs=dict(spec["needs"], shared=True)),
                "Resolve unavailable or conflicting runtime needs",
            ),
            (
                dict(
                    items=[
                        dict(
                            spec["items"][0],
                            basis=dict(kind="evidence", value="absent"),
                        )
                    ]
                ),
                "Replace missing or synthetic evidence",
            ),
        ]:
            d = change(t, d, "define", spec=spec | patch)
            assert expected in d["definition"]["blockers"], d["definition"]["blockers"]
            change(
                t,
                d,
                "prepare_scope",
                409,
                personal=True,
                digest=d["definition"]["digest"],
            )
    spec["items"][0]["basis"] = dict(kind="evidence", value=d["cards"][0]["id"])
    d = review_scope(t, d, spec, "stop")
    change(
        t, d, "approve_definition", 409, digest=d["definition"]["digest"], consent=True
    )
    packet = book(t, d, "planning_export")
    assert packet["decision"] == "stop" and len(packet["spec"]["items"]) == 2
    assert "Original private note" not in str(packet)
    d = review_scope(t, d, spec, "fund")
    assert not d["definition"]["blockers"], d["definition"]["blockers"]
    digest = d["definition"]["digest"]
    d = change(t, d, "approve_definition", digest=digest, consent=True)
    assert [c["id"] for c in d["definition"]["checks"]] == [
        "main-story/" + k for k in ["success", "failure", "recovery"]
    ]
    d = change(t, d, "define", spec=dict(spec, value="Revised benefit"))
    assert book(t, d, "planning_export")["decision"] == "unreviewed"
    assert d["definition"]["changes"] == [
        dict(field="value", before=spec["value"], after="Revised benefit")
    ]
    change(
        t, d, "approve_definition", 409, digest=d["definition"]["digest"], consent=True
    )
    d = change(
        t,
        d,
        "edit",
        note=d["note"],
        goal=d["goal"],
        excluded="Save a personal entry",
        confirmed=True,
    )
    assert not d.get("definition") and not d.get("review")
    change(t, d, "approve_definition", 409, digest=digest, consent=True)
    d = change(t, d, "define", spec=spec)
    assert "Resolve duplicate or excluded behavior" in d["definition"]["blockers"]
    t.api("/pilot", dict(action="stop"), "admin")
    assert book(t, d, "planning_export")["spec"]["items"][0]["id"] == "main-story"
    print(
        "PASS traced requirements, examples, funding refusal, corrected exclusion and stopped export"
    )


def design_fit(t):
    t.policy["products"].update(engineering_lead="engineer", trial_build_cap_micros=0)
    setup(t)
    d, spec = proposed(t)

    def fund(d, spec):
        d = review_scope(t, d, spec, "fund")
        return change(
            t, d, "approve_definition", digest=d["definition"]["digest"], consent=True
        )

    if t.args.browser:
        browser(t, "scope", d)
        d = decision(t, t.api(ROOT + "/" + d["id"]), "fund")
        browser(t, "funded", d)
        d = t.api(ROOT + "/" + d["id"])
        assert d["definition"]["approval"] and d["definition"]["spec"] == spec
    else:
        d = fund(d, spec)
    lead = ask(t, d, "lead")
    advice = lead["candidate"]
    assert all(
        advice[k] for k in ["stack", "schema", "migration", "api", "simpler", "risks"]
    )
    assert "Original private note" not in str(Models.calls[-1])

    def choose(d, profile, code=200, **extra):
        return change(
            t,
            d,
            "select_profile",
            code,
            definition=d["definition"]["digest"],
            profile=profile,
            reason="Reviewed the tradeoffs",
            consent=True,
            **extra,
        )

    if t.args.faults:
        choose(d, "workspace", 409, proposal=lead["digest"])
        choose(d, "compact", 409, proposal="stale")
    browser(t, "lead", d)
    d = (
        t.api(ROOT + "/" + d["id"])
        if t.args.browser
        else choose(d, advice["profile"], proposal=lead["digest"])
    )
    assert d["architecture"]["advice"]["candidate"] == advice

    def layout(d, code=200, **kw):
        return change(
            t, d, "design", code, architecture=d["architecture"]["digest"], **kw
        )

    d = layout(d, layout="guided")
    version = d["design"]["digest"]
    suggestion = ask(t, d, "design", instruction="Use an overview with less navigation")
    v = suggestion["candidate"]
    assert v["navigation"] and v["error_state"] and v["layout"] == "overview"
    if t.args.faults:
        layout(d, 409, proposal=suggestion["digest"], layout="guided")
        layout(d, 422, control="microphone")
    browser(t, "layout", d)
    d = (
        t.api(ROOT + "/" + d["id"])
        if t.args.browser
        else layout(
            d,
            proposal=suggestion["digest"],
            **{k: v[k] for k in ("title", "control", "layout", "palette")},
        )
    )
    assert (
        d["design"]["advice"]["candidate"] == v
        and d["alternatives"][0]["digest"] == version
    )

    def accept(d, status=200, consent=True, qa=None):
        return change(
            t,
            d,
            "accept_design",
            status,
            digest=d["design"]["digest"],
            consent=consent,
            qa=qa or d.get("qa", {}).get("digest"),
            cap_micros=0,
        )

    assert (
        d["qa"]["plan"]["examples"] == d["definition"]["checks"]
        and "held_out" not in d["qa"]["plan"]
    )
    assert len(d["qa"]["plan"]["graph"]["critical_path"]) == 3
    accept(d, 409, False)
    accept(d, 409, qa="stale")
    browser(t, "consent", d)
    d = t.api(ROOT + "/" + d["id"]) if t.args.browser else accept(d)
    path = ROOT + "/engineering-review"
    pending = t.api(path, role="engineer")["items"][0]
    assert (
        pending["subject"]["design"] == d["design"]["digest"]
        and pending["checks"]["examples"] == d["definition"]["checks"]
    )

    def grant(d, code):
        t.api(
            path,
            dict(
                command_id=str(uuid4()),
                action="grant",
                expected_revision=d["revision"],
                id=d["id"],
                digest=d["admission"]["digest"],
                consent=True,
                reason="Reviewed the acceptance checks",
            ),
            "engineer",
            code,
        )

    old = d
    d = layout(d, restore=version)
    grant(old, 409)
    accept(d, 409, qa=old["qa"]["digest"])
    d = accept(d)
    grant(d, 200)
    d = t.api(ROOT + "/" + d["id"])
    assert d["admission"]["state"] == "granted"
    d = change(t, d, "define", spec=dict(spec, data="Sensitive private entries"))
    assert not d.get("architecture") and not d.get("admission") and not d.get("design")
    change(
        t, d, "approve_definition", 409, digest=d["definition"]["digest"], consent=True
    )
    if t.args.faults:
        for profile, needs, reason in [
            ("compact", dict(microphone=True), "Microphone"),
            ("service", dict(shared=True, offline=False), "Shared service"),
        ]:
            scoped = dict(spec, needs=dict(spec["needs"], **needs))
            d = fund(d, scoped)
            d = choose(d, profile)
            assert reason in d["architecture"]["profile"]["planning_only"]
            d = layout(d, layout="guided")
            accept(d, 409)
            assert not t.api(path, role="engineer")["items"]
    print(
        "PASS eligible stack, reviewed layouts, planning limits, creator consent and stale engineering decisions"
    )
