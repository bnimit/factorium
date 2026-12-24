"""Offline approval, scheduling and project worker checks."""
import os
import shutil
import subprocess
from uuid import uuid4
from guided_flow import ROOT, setup, proposed, review_scope, change, browser
from test_phase1 import process, await_port, port
import product_runner


def admitted(t, multi=False, generation=False):
    t.policy["products"].update(
        engineering_lead="engineer",
        trial_build_cap_micros=0,
        generation=True,
        build_broker="builder",
    )
    setup(t)
    d, spec = proposed(
        t,
        "Advance a kiln and remember its position"
        if generation
        else "Save a personal entry",
    )
    if generation:
        spec[
            "rules"
        ] = "Begin at zero. Each kiln rotation multiplies the previous position by three, adds seven and wraps modulo nineteen. Save the position."
        spec["items"][0].update(
            action="Advance the kiln",
            success="Show seven, nine, fifteen",
            failure="Storage unavailable",
            recovery="Keep previous position",
        )
    if multi:
        spec["items"][1].update(
            priority="first",
            depends=["main-story"],
            success="Grouped",
            failure="Missing entry",
            recovery="Choose another entry",
        )
    d = review_scope(t, d, spec, "fund")
    digest = d["definition"]["digest"]
    d = change(t, d, "approve_definition", digest=digest, consent=True)
    d = change(
        t,
        d,
        "select_profile",
        definition=digest,
        profile="compact",
        reason="One device",
        consent=True,
    )
    d = change(
        t, d, "design", architecture=d["architecture"]["digest"], layout="guided"
    )
    graph = d["qa"]["plan"]["graph"]
    if multi:
        assert len(graph["nodes"]) == 5 and len(graph["critical_path"]) == 3
        browser(t, "graph", d)
    d = change(
        t,
        d,
        "accept_design",
        digest=d["design"]["digest"],
        consent=True,
        cap_micros=0,
        qa=d["qa"]["digest"],
    )
    assert d["admission"]["checks"]["graph"] == graph
    t.api(
        ROOT + "/engineering-review",
        dict(
            command_id=str(uuid4()),
            action="grant",
            expected_revision=d["revision"],
            id=d["id"],
            digest=d["admission"]["digest"],
            consent=True,
            reason="Checked the graph",
        ),
        "engineer",
    )
    path = ROOT + "/" + d["id"]
    d = t.api(path)
    assert d["admission"]["state"] == "granted"
    t.api(
        path + "/build",
        dict(
            action="create_project",
            command_id=str(uuid4()),
            expected_revision=d["revision"],
            digest=d["admission"]["digest"],
        ),
        status=202,
    )
    return path, d


def broker(t):
    return lambda action, **fields: t.api(
        ROOT + "/build-broker", dict(action=action, **fields), "builder"
    )


def assemble(t):
    p = port()
    with process(
        [
            shutil.which("temporal") or ".factorium/bin/temporal",
            "server",
            "start-dev",
            "--headless",
            "--ip",
            "127.0.0.1",
            "--port",
            str(p),
        ],
        dict(os.environ),
        subprocess.DEVNULL,
    ) as server:
        await_port(server, p)
        assert (
            product_runner.once(broker(t), p, "target/debug/factorium-experiment")
            == "created"
        )


def submit(t, path, d, snapshot, action, operation, status=200):
    cmd = dict(
        command_id=str(uuid4()),
        action=action,
        expected_revision=d["revision"],
        version=snapshot["version"],
        base=snapshot["base"],
        operation=operation,
        consent=True,
    )
    response = t.api(path + "/changes", cmd, status=status)
    if status in (200, 202):
        assert response == t.api(path + "/changes", cmd, status=status)


def task_graph(t):
    path, d = admitted(t, True)
    assert broker(t)("next")["workflow"] == "graph-v1"
    assemble(t)
    s = t.api(path + "/changes")
    graph = s["graph"]
    assert graph["maximum_micros"] == 0 and graph["version"] == 1
    nodes = graph["nodes"]
    assert all(
        n["base"] == s["base"]
        and n["gates"] == ["G1", "G2"]
        and n["checks"]
        and n["role"] in graph["skills"]
        for n in nodes
    )

    def update(first):
        return [nodes[0] | first, *nodes[1:]]

    for fault in [
        dict(after=[nodes[-1]["id"]]),
        dict(checks=[]),
        dict(write=nodes[1]["write"]),
        dict(role=""),
        dict(role="review"),
        dict(tools=["network"]),
        dict(gates=[]),
        dict(budget_micros=1),
    ]:
        submit(t, path, d, s, "replan", update(fault), 422)
    submit(t, path, d, s, "replan", nodes * 3, 422)
    submit(t, path, d, s, "replan", update(dict(after=[nodes[1]["id"]])))
    v = t.api(path + "/changes")
    assert v["graph"]["version"] == 2 and len(v["graph"]["critical_path"]) == 4
    submit(t, path, d, s, "replan", nodes, 409)
    t.restart()
    assert t.api(path + "/changes") == v
    if t.args.faults:
        path, d = admitted(t)
        run = broker(t)("next")["run"]
        lease = broker(t)("claim", run=run)["lease"]
        change(
            t,
            d,
            "define",
            spec=dict(d["definition"]["spec"], value="Different requirement"),
        )
        t.api(
            ROOT + "/build-broker",
            dict(action="heartbeat", run=run, lease=lease),
            "builder",
            409,
        )
        assert broker(t)("next")["run"] is None
    print(
        "PASS approved engineering graph, ordering, constraints, restart, replan and fencing"
    )


def source_generation(t):
    import json
    import agent_runner
    from copy import deepcopy

    t.prepare()
    path, d = admitted(t, generation=True)
    hybrid, stream = t.source_models
    hybrid.coding = True
    t.root, t.revision = path, d["revision"]
    assemble(t)

    def state():
        return t.api(path + "/changes")

    before = state()
    assert not before["generated"]
    browser(t, "source-start", d)
    nodes = before["graph"]["nodes"]
    assert nodes[-1]["id"] not in before["ready"]
    t.propose(agent="integration", source_task=nodes[-1]["id"], status=409)
    t.propose(agent="review", source_task=nodes[0]["id"], status=409)
    source = {
        "domain.mjs": "export function step(value){return (value*3+7)%19}",
        "domain.test.mjs": "import {step} from './domain.mjs';if(step(9)!==15)throw Error()",
        "storage.mjs": "export function load(){return Number(localStorage.getItem('kiln')||0)} export function save(v){localStorage.setItem('kiln',String(v))}",
        "View.tsx": """import React from 'react';import {step} from './domain.mjs';import {load,save} from './storage.mjs';
export default function View(){const [v,set]=React.useState(load);return <button onClick={()=>{const n=step(v);save(n);set(n)}}>Position {v}</button>}""",
        "main.tsx": "import React from 'react';import {createRoot} from 'react-dom/client';import View from './features/0/View';createRoot(document.getElementById('app')).render(<View/>)",
    }

    def turn(n, files):
        stream.proposal = json.dumps(files)
        start = len(stream.calls)
        r = t.propose(agent=n["role"], source_task=n["id"])
        assert len(stream.calls) == start
        t.command(r, "approve", "reviewer")
        assert t.send()["state"] == "complete"
        assert len(stream.calls) == start + 1 and "kiln rotation" in str(
            stream.calls[-1]
        )
        assert "Original private note" not in str(stream.calls[-1])
        t.command(t.api(t.path(r)), "accept")
        return dict(run=r["run"], task=n["id"], preimages=state()["ready"][n["id"]])

    for n in nodes:
        s = state()
        files = [dict(path=k, source=source[k.split("/")[-1]]) for k in n["write"]]
        if n == nodes[0] and t.args.faults:
            for invalid in [
                dict(path="package-lock.json"),
                dict(source="fetch('hidden')"),
            ]:
                bad = turn(n, [files[0] | invalid, *files[1:]])
                submit(t, path, d, s, "adopt_source", bad, 422)
        op = turn(n, files)
        submit(t, path, d, s, "adopt_source", op | dict(preimages={}), 409)
        submit(t, path, d, s, "adopt_source", op)
        if n == nodes[0]:
            submit(t, path, d, state(), "build_source", None, 409)
    ready = state()
    if t.args.browser:
        browser(t, "source-build", d)
    else:
        submit(t, path, d, ready, "build_source", None, 202)
    b = broker(t)
    run = b("next")["run"]
    claim = b("claim", run=run)
    # The approved scaffold must itself be intact before changes can apply.
    assert not any(
        k.startswith("src/features/") for k in product_runner.files("compact")
    )
    for key in ("preimage", "lock", "base"):
        invalid = deepcopy(claim)
        patch = invalid["input"]["patch"]
        if key == "preimage":
            patch["trace"]["src/main.tsx"]["preimage"] = "0" * 64
        if key == "lock":
            patch["files"]["package-lock.json"] = "{}"
        if key == "base":
            patch["base"] = product_runner.sha(b"")
        invalid["digest"] = product_runner.sha(
            product_runner.canonical(invalid["input"])
        )
        try:
            product_runner.materialize(invalid)
        except ValueError:
            pass
        else:
            raise AssertionError(key)

    def heartbeat():
        b("heartbeat", run=run, lease=claim["lease"])

    result = product_runner.supervise(claim, heartbeat, None)
    assert b("complete", run=run, lease=claim["lease"], **result)["state"] == "created"
    t.restart()
    built = state()
    browser(t, "source", d)
    manifest = built["candidate"]["source"]
    assert (
        manifest["schema"] == "CandidateV2"
        and not manifest["verified"]
        and manifest["parent"] == before["base"]
    )
    assert manifest["files"]["package-lock.json"]["origin"] == "scaffold"
    for n in nodes:
        for k in n["write"]:
            item = manifest["files"][k]
            assert (
                item["origin"] == "generated"
                and item["provenance"]["task"] == n["id"]
                and item["provenance"]["attempt"]
                == ready["generated"][n["id"]]["attempt"]
            )
    observed = agent_runner.observe_source(claim, manifest["distribution"])
    assert observed == [0, 7, 9, 15, 15], observed
    submit(t, path, d, built, "rollback_source", None)
    restored = state()
    assert (
        restored["base"] == before["base"]
        and not restored["generated"]
        and not restored["candidate"]
    )
    submit(t, path, d, restored, "adopt_source", op, 409)
    if t.args.faults:
        # Two refused patches and one accepted patch already used three turns.
        prior = len(stream.calls)
        for _ in range(5):
            turn = t.propose(agent="backend", source_task=nodes[0]["id"])
            t.command(turn, "decline", "reviewer")
        t.restart()
        t.propose(agent="backend", source_task=nodes[0]["id"], status=409)
        assert len(stream.calls) == prior
    print(
        "PASS original multi-file rotation, provider receipts, preimages, clean rebuild, persisted behavior and rollback"
    )
