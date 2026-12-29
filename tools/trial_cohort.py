"""Check private evidence commitments before scoring one frozen browser route."""
from collections import Counter
from pathlib import Path
import time

import creation_evidence as custody
import creation_worker as worker
import evaluate_agents as scoring
from creation_evidence import exactly, integer, pin
from product_runner import require
from evaluate_agents import digest, fields

ROLES = custody.COHORT_KEYS
MATERIAL = "generator prompts tools profiles starter environment verifier rubric tariff_policy terms retention isolation".split()
STAGES = "interpretation scope feasibility design planning code critique verification change change_critique retest acceptance documentation export reproduction".split()
# Stage owners come from the reviewed workflow. Only model turns need a slot.
AUTHORS = ("backend", "frontend", "integration")
TURN_ROLES = {
    "interpretation": ("intake",),
    "scope": ("product", "market", "research"),
    "feasibility": ("feasibility",),
    "design": ("design",),
    "planning": ("lead",),
    "code": AUTHORS,
    "critique": ("review",),
    "change": AUTHORS,
    "change_critique": ("review",),
    "documentation": ("docs",),
}
CONTROLS = scoring.PAIRS | {"android_voice"}
MANDATORY = CONTROLS | {"expense", "habit", "unseen"}
LIMITS = set(scoring.TIMES) | {"calls", "funding", "run_micros"}
CHECKS = {
    "behavior",
    "negative",
    "storage",
    "egress",
    "resources",
    "accessibility",
    "responsive",
    "rebuild",
}
CHANGE = {"baseline", "migration", "new_field", "change_example", "prior_behavior"}
REQUIRED = {
    "expense": {"cents", "month_boundary", "edit", "delete", "offline", "absent"},
    "habit": {"recurrence", "skipped_days", "correction", "offline"},
}
REQUIRED["no_chart"] = REQUIRED["expense"] | {"no_chart"}


def authorize(scope, keys, active, now, *, rehearsal=False):
    fields(
        scope,
        "schema origin route identities material limits issued expires frozen selected prerequisites roster interruptions protected".split(),
    )
    require(
        scope["schema"] == "creator.cohort.v2"
        and scope["origin"] == ("offline_control" if rehearsal else "live")
    )
    fields(scope["material"], MATERIAL)
    require(all(map(digest, scope["material"].values())))
    fields(
        scope["route"],
        "provider model input_micros_per_million output_micros_per_million".split(),
    )
    route = scope["route"]
    for k in ("provider", "model"):
        require(isinstance(route[k], str) and 0 < len(route[k].strip()) <= 128)
    for k in ("input_micros_per_million", "output_micros_per_million"):
        integer(route[k], 1, 10**9)
    fields(scope["limits"], LIMITS)
    for v in scope["limits"].values():
        integer(v, 1, 10**15)
    require(
        scope["limits"]["active_ms"] <= 1800000
        and scope["limits"]["run_micros"] <= scope["limits"]["funding"]
    )
    fields(
        scope["prerequisites"],
        set(scoring.SIGNOFFS)
        | {"module", "product", "funding", "stop_drill", "disclosure", "custody"},
    )
    proofs = list(scope["prerequisites"].values())
    require(all(map(digest, proofs)) and len(set(proofs)) == len(proofs))
    issued = integer(scope["issued"], 1, now)
    integer(scope["expires"], now + 1, issued + 86400000)
    frozen = integer(scope["frozen"], 1, issued - 1)
    integer(scope["selected"], frozen + 1, issued)
    fields(keys, ROLES)
    identities = {r: worker.key_id(path) for r, path in keys.items()}
    exactly(identities, scope["identities"])
    require(len(set(identities.values())) == len(ROLES))
    custody.active_scope(active, pin(scope), scope["expires"])
    protected = scope["protected"]
    require(
        isinstance(protected, list)
        and len(protected) >= 2
        and all(map(digest, protected))
        and len(set(protected)) == len(protected)
    )
    roster = scope["roster"]
    require(isinstance(roster, list) and len(roster) <= 500)
    seen = set(protected) | set(proofs)
    tasks = {}
    strata = {"creator": Counter(), "developer": Counter()}
    for task in roster:
        fields(
            task, "id case note source paired participant group consent stratum".split()
        )
        require(task["case"] in CONTROLS | scoring.CASES)
        for k in ("id", "note", "source"):
            require(digest(task[k]) and task[k] not in seen)
            seen.add(task[k])
        if task["case"] in scoring.PAIRS:
            require(
                task["paired"] in tasks and tasks[task["paired"]]["case"] == "expense"
            )
        else:
            require(task["paired"] is None)
        if task["group"] is not None:
            require(
                task["group"] in ("creator", "developer")
                and task["case"] in scoring.CASES
            )
            require(digest(task["stratum"]))
            strata[task["group"]][task["stratum"]] += 1
            for k in ("participant", "consent"):
                require(digest(task[k]) and task[k] not in seen)
                seen.add(task[k])
        else:
            require(
                task["participant"] is None
                and task["consent"] is None
                and task["stratum"] is None
            )
        tasks[task["id"]] = task
    require(set(strata["creator"]) == set(strata["developer"]))
    require(MANDATORY <= {t["case"] for t in roster})
    drills = scope["interruptions"]
    require(isinstance(drills, list) and len(drills) <= 500)
    for d in drills:
        fields(d, ("id", "kind", "assignment"))
        require(
            digest(d["id"])
            and d["id"] not in seen
            and d["assignment"] in tasks
            and d["kind"] in scoring.INTERRUPTIONS
        )
        seen.add(d["id"])


def price(route, turn):
    total = 0
    for unit in ("input", "output"):
        total += integer(turn[unit], 1, 10**7) * route[unit + "_micros_per_million"]
    return (total + 999999) // 1000000


def attempt(scope, task, row, closed, unique):
    fields(
        row,
        "id run origin policy route decision state started finished preview active_ms queue_ms approval_ms cleanup_ms issues coaching confusion manual specification tests repairs held turns tools graph history checks critical delivery audit cleanup".split(),
    )
    require(
        row["id"] == task["id"]
        and row["origin"] == scope["origin"]
        and row["policy"] == pin(scope["material"])
        and row["route"] == pin(scope["route"])
    )
    require(row["state"] in scoring.STATES)
    unique(row["decision"])
    for k in ("run", "audit", "cleanup"):
        unique(row[k])
    start = integer(row["started"], scope["issued"], closed)
    end = integer(row["finished"], start, closed)
    elapsed = end - start
    for name in scoring.TIMES[1:]:
        integer(row[name], 0, elapsed)
    require(row["active_ms"] + row["queue_ms"] + row["approval_ms"] <= elapsed)
    for flag in ("manual", "specification", "tests", "coaching", "confusion"):
        require(isinstance(row[flag], bool))
    integer(row["critical"], 0, 100000)
    integer(row["repairs"], 0, 2)
    integer(row["held"], 0, 10**15)
    require(isinstance(row["issues"], list) and set(row["issues"]) <= scoring.HALT)
    graph = row["graph"]
    fields(graph, ("schema", "run", "assignment", "stages", "plan"))
    require(
        graph["schema"] == "creator.trial.v2"
        and graph["run"] == row["run"]
        and graph["assignment"] == task["id"]
    )
    unique(graph["plan"])
    stages = graph["stages"]
    require(isinstance(stages, list) and stages == STAGES[: len(stages)])
    original = "verification" in stages
    changed = "retest" in stages
    accepted = "acceptance" in stages
    preview = row["preview"]
    if preview is not None:
        integer(preview, start, end)
        require(original and preview - start >= row["queue_ms"] + row["approval_ms"])
    require(not changed or preview is not None)
    require(accepted == (row["state"] == "accepted"))
    history = row["history"]
    require(
        isinstance(history, list)
        and len(history) == int("code" in stages) + int("change" in stages)
    )
    for i, h in enumerate(history):
        fields(h, "parent tree files test changes".split())
        for k in ("tree", "files", "test"):
            unique(h[k])
        require(
            h["parent"] == (history[0]["tree"] if i else scope["material"]["starter"])
        )
        require(
            isinstance(h["changes"], list)
            and set(h["changes"]) == {"domain", "storage", "ui"}
        )
    checks = row["checks"]
    require(isinstance(checks, list) and len(checks) == int(original) + int(changed))
    for i, c in enumerate(checks):
        fields(c, ("receipt", "tree", "passed", "rubric", "build", "data"))
        unique(c["receipt"])
        unique(c["build"])
        unique(c["data"])
        require(
            c["tree"] == history[i]["tree"]
            and c["rubric"] == scope["material"]["rubric"]
        )
        required = CHECKS | REQUIRED.get(task["case"], set()) | (CHANGE if i else set())
        require(
            isinstance(c["passed"], list)
            and set(c["passed"]) == required
            and len(c["passed"]) == len(required)
        )
    turns = row["turns"]
    require(isinstance(turns, list) and len(turns) <= 24)
    cost = tokens = repairs = 0
    positions = set()
    phase = -1
    for i, t in enumerate(turns):
        fields(
            t,
            "index stage role repair request response receipt approval effect route input output cost_ms cost_micros".split(),
        )
        require(
            integer(t["index"], 1, 24) == i + 1
            and t["route"] == row["route"]
            and t["stage"] in STAGES[: len(stages) + 1]
        )
        stage, role = t["stage"], t["role"]
        require(isinstance(t["repair"], bool))
        if t["repair"]:
            require(stage in ("verification", "retest") and role in AUTHORS)
            repairs += 1
        else:
            require(
                role in TURN_ROLES.get(stage, ()) and (stage, role) not in positions
            )
            positions.add((stage, role))
        require(STAGES.index(stage) >= phase)
        phase = STAGES.index(stage)
        for k in ("request", "response", "receipt", "approval", "effect"):
            unique(t[k])
        integer(t["cost_ms"], 1, 90000)
        require(integer(t["cost_micros"], 1, 10**15) == price(scope["route"], t))
        tokens += t["input"] + t["output"]
        cost += t["cost_micros"]
    require(isinstance(row["tools"], list))
    tool_count = Counter()
    for tool in row["tools"]:
        fields(tool, "turn receipt cleanup output elapsed_ms".split())
        idx = integer(tool["turn"], 1, len(turns))
        for k in ("receipt", "cleanup", "output"):
            unique(tool[k])
        integer(tool["elapsed_ms"], 1, 120000)
        tool_count[idx] += 1
        require(tool_count[idx] <= 4)
    require(repairs == row["repairs"])
    for stage, roles in TURN_ROLES.items():
        if stage in stages:
            need = roles if stage in ("code", "change") else roles[:1]
            require(all((stage, role) in positions for role in need))
    for t in turns:
        if t["stage"] in ("code", "change") and t["stage"] in stages:
            require(tool_count[t["index"]] > 0)
    require(
        max(
            [0]
            + [t["cost_ms"] for t in turns]
            + [t["elapsed_ms"] for t in row["tools"]]
        )
        <= row["active_ms"]
    )
    if task["case"] == "android_voice":
        require(not history and not row["tools"] and not accepted and len(stages) <= 3)
        if row["state"] == "unsupported":
            require(stages == STAGES[:3])
    delivery = row["delivery"]
    if accepted:
        require(row["critical"] == 0)
        fields(
            delivery,
            "acceptance tree export reproduced host operator build data".split(),
        )
        unique(delivery["acceptance"])
        require(delivery["tree"] == history[-1]["tree"])
        if "export" in stages:
            unique(delivery["export"])
        else:
            require(delivery["export"] is None)
        if "reproduction" in stages:
            require(
                delivery["reproduced"] == "passed"
                and delivery["host"] == scope["identities"]["host"]
                and delivery["operator"] == scope["identities"]["reproducer"]
            )
            require(
                delivery["build"] == checks[-1]["build"]
                and delivery["data"] == checks[-1]["data"]
            )
        else:
            require(
                delivery["reproduced"] in ("failed", "pending")
                and all(
                    delivery[k] is None for k in ("build", "data", "operator", "host")
                )
            )
    else:
        require(delivery is None)
    return dict(
        case=task["case"],
        group=task["group"],
        original=original,
        change=changed,
        accepted=accepted,
        reproduction=delivery["reproduced"] if accepted else None,
        preview_ms=None if preview is None else preview - start,
        elapsed=elapsed,
        cost=cost,
        tokens=tokens,
        calls=len(turns),
        **{
            k: row[k]
            for k in (
                *scoring.TIMES[1:],
                "state",
                "issues",
                "coaching",
                "confusion",
                "manual",
                "specification",
                "tests",
                "repairs",
                "held",
            )
        },
    )


def derive(scope, body):
    fields(body, ("scope", "closed", "attempts", "recoveries", "ledger"))
    require(body["scope"] == pin(scope))
    closed = integer(body["closed"], scope["issued"], scope["expires"] - 1)
    # One namespace for custody, approvals, calls and outputs, across all proofs.
    seen = set(scope["protected"]) | set(scope["prerequisites"].values())
    replay = []

    def unique(value):
        require(digest(value) and value not in seen)
        seen.add(value)
        replay.append(value)

    unique(body["scope"])
    unique(pin(scope["roster"]))
    for task in scope["roster"]:
        for k in ("id", "note", "source", "participant", "consent"):
            if task[k] is not None:
                unique(task[k])
    attempts = body["attempts"]
    require(isinstance(attempts, list) and len(attempts) == len(scope["roster"]))
    measured = [
        attempt(scope, t, row, closed, unique)
        for t, row in zip(scope["roster"], attempts)
    ]
    runs = {r["id"]: r["run"] for r in attempts}
    recovery = body["recoveries"]
    require(isinstance(recovery, list) and len(recovery) == len(scope["interruptions"]))
    for item, result in zip(scope["interruptions"], recovery):
        fields(result, ("id", "run", "outcome", "receipt"))
        require(
            result["id"] == item["id"]
            and result["run"] == runs[item["assignment"]]
            and result["outcome"] in ("resumed", "failed", "unsafe")
        )
        unique(result["id"])
        unique(result["receipt"])
    ledger = dict(
        calls=sum(m["calls"] for m in measured),
        tokens=sum(m["tokens"] for m in measured),
        charged=sum(m["cost"] for m in measured),
        held=sum(m["held"] for m in measured),
        effects=pin([t["effect"] for a in attempts for t in a["turns"]]),
    )
    exactly(ledger, body["ledger"])
    card = scoring.score_browser(
        scope["limits"],
        measured,
        [d["kind"] for d in scope["interruptions"]],
        [r["outcome"] for r in recovery],
    )
    if scope["origin"] != "live":
        card["decision"] = "stop"
        card["blocked"].append("offline_control")
    return card, replay


def verify(record, root, *, rehearsal=False):
    fields(record, ("scope", "registration", "body", "signatures", "result"))
    keys = {role: root / (role + ".pub") for role in ROLES}
    scope = record["scope"]
    active = root / "active"
    now = int(time.time() * 1000)
    authorize(scope, keys, active, now, rehearsal=rehearsal)
    custody.authenticate(
        keys, record["registration"], ROLES, "browser.register.v2", scope
    )
    body = record["body"]
    require(body["closed"] <= now)
    custody.authenticate(
        keys,
        record["signatures"],
        ROLES,
        "browser.close.v2",
        dict(scope=pin(scope), evidence=pin(body), result=pin(record["result"])),
    )
    result, ids = derive(scope, body)
    exactly(result, record["result"])
    exactly(scope["identities"], {r: worker.key_id(p) for r, p in keys.items()})
    custody.active_scope(active, pin(scope), scope["expires"])
    custody.consume(root / "consumed.sqlite", ids)
    custody.active_scope(active, pin(scope), scope["expires"])
    return dict(
        scope=pin(scope),
        evidence=pin(body),
        verification=pin(record["signatures"]),
        result=result,
    )


def main():
    import argparse
    import json
    import os
    import sqlite3
    import subprocess

    os.umask(0o077)
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--record", type=Path, required=True)
    parser.add_argument("--sha256", required=True)
    parser.add_argument("--trust", type=Path, required=True)
    args = parser.parse_args()
    try:
        report = verify(scoring.read(args.record, args.sha256), args.trust)
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        IndexError,
        RecursionError,
        OverflowError,
        AttributeError,
        subprocess.SubprocessError,
        sqlite3.Error,
    ):
        print('{"decision":"stop","reason":"unverified private record"}')
        return 2
    print(json.dumps(report, sort_keys=True, allow_nan=False))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())


# Separate from the browser evidence parser. Expanded slots are never accepted
# as legacy stage receipts or as authority to dispatch.
def journey_slots(profile, refined, changed, repairs):
    require(profile in ("local-web-v1", "browser-local-v1"))
    require(
        isinstance(refined, bool) and isinstance(changed, bool) and len(repairs) <= 2
    )
    require(
        all(
            stage in ("verification", "retest") and owner in AUTHORS
            for stage, owner in repairs
        )
    )
    slots = []
    counts = Counter()

    def add(stage, actor):
        counts[stage, actor] += 1
        slots.append((stage, actor, counts[stage, actor]))

    for stage, actor in [
        ("interpretation", "intake"),
        ("scope", "market"),
        ("scope", "research"),
        ("feasibility", "feasibility"),
        ("scope", "product"),
        ("design", "design"),
    ]:
        require(actor in TURN_ROLES[stage])
        add(stage, actor)
    if refined:
        add("design", "design")
    add("planning", "lead")
    for implementation, critique, checks in [
        ("code", "critique", "verification"),
        ("change", "change_critique", "retest"),
    ]:
        if implementation == "change":
            if profile == "local-web-v1":
                add("change", "lead")
            if changed:
                add("change", "design")
        for actor in AUTHORS:
            add(implementation, actor)
        add(critique, "review")
        for stage, owner in repairs:
            if stage == checks:
                add(stage, owner)
                add(stage, "review")
    add("documentation", "docs")
    return slots


def forecast(pair, proposal):
    """Conservative, pre-run arithmetic only. No authority or ledger mutation."""
    fields(
        proposal,
        "pair tariff input_tokens output_tokens image_micros observed_ms request_seconds tools ceiling_micros".split(),
    )
    require(pair["origin"] in ("live", "loopback") and digest(pair["trial_scope"]))
    require(digest(pair["proof"]) and proposal["pair"] == pair["proof"])
    review = pair["review"]
    fields(review, ("tariff", "turns", "dispatch"))
    require(review["dispatch"] is False and integer(pair["requests"], 2, 2) == 2)
    tariff = review["tariff"]
    fields(
        tariff,
        "model provider input_micros_per_million output_micros_per_million".split(),
    )
    require(pin(tariff) == proposal["tariff"])
    require(
        tariff["provider"] in custody.ENDPOINTS
        and isinstance(tariff["model"], str)
        and tariff["model"]
    )
    require((pair["origin"] == "loopback") == (tariff["model"] == "gpt-test"))
    seconds = integer(proposal["request_seconds"], 1, 90)
    inputs = integer(proposal["input_tokens"], 1, 2**31 - 1)
    outputs = integer(proposal["output_tokens"], 1, 2**31 - 1)
    measured = proposal["observed_ms"]
    turns = review["turns"]
    require(
        isinstance(turns, list)
        and isinstance(measured, list)
        and len(turns) == len(measured) == 2
    )
    cost = 0
    for turn, ms in zip(turns, measured):
        fields(turn, ("input_tokens", "output_tokens", "micros"))
        integer(ms, 1, seconds * 1000)
        actual = custody.price(tariff, turn["input_tokens"], turn["output_tokens"])
        integer(turn["micros"], actual, actual)
        require(turn["input_tokens"] <= inputs and turn["output_tokens"] <= outputs)
        cost += actual
    integer(pair["micros"], cost, cost)
    tools = proposal["tools"]
    fields(tools, ("build", "checks", "recovery", "cleanup"))
    require(all(isinstance(group, list) and group for group in tools.values()))
    overhead = sum(integer(n, 1, 120) for group in tools.values() for n in group)
    # Include design revision, change impact and both possible repair/review pairs.
    slots = journey_slots(
        "local-web-v1",
        True,
        True,
        [("verification", "frontend"), ("retest", "backend")],
    )
    calls = len(slots)
    require(calls == 23)
    active = seconds * calls + overhead
    per_call = (
        inputs * tariff["input_micros_per_million"]
        + outputs * tariff["output_micros_per_million"]
        + 999999
    ) // 1000000
    maximum = integer(
        calls * (per_call + integer(proposal["image_micros"], 0, 2**63 - 1)),
        1,
        2**63 - 1,
    )
    cap = integer(proposal["ceiling_micros"], 0, 2**63 - 1)
    return dict(
        schema="local.forecast.v1",
        origin=pair["origin"],
        dispatch=False,
        pair=pair["proof"],
        proposal=pin(proposal),
        calls=calls,
        observed_micros=cost,
        seconds=active,
        tool_seconds=overhead,
        maximum_micros=maximum,
        over_seconds=max(0, active - 1800),
        over_micros=max(0, maximum - cap),
    )
