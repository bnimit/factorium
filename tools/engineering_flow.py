"""Offline approval, scheduling and project worker checks."""
import os
import shutil
import subprocess
from uuid import uuid4
from guided_flow import ROOT, setup, proposed, review_scope, change, browser
from test_phase1 import process, await_port, port
import product_runner


def admitted(t, multi=False):
    t.policy["products"].update(
        engineering_lead="engineer",
        trial_build_cap_micros=0,
        generation=True,
        build_broker="builder",
    )
    setup(t)
    d, spec = proposed(t)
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
