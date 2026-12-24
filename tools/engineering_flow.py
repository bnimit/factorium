"""Offline approval, scheduling and project worker checks."""
import os
import shutil
import subprocess
from uuid import uuid4
from guided_flow import ROOT, setup, proposed, review_scope, change, browser
from test_phase1 import process, await_port, port
import product_runner


def admitted(t, multi=False, generation=False, requested_action=None):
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
            action=requested_action or "Advance the kiln",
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
    source, turn = proposals(t, state, stream)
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


def proposals(t, state, stream):
    import json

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

    return source, turn


class Batch:
    def __init__(self, t, *, protected=False, prepared=False, requested_action=None):
        if not prepared:
            t.prepare()
        t.policy["products"]["evaluator"] = "evaluator"
        if protected:
            t.policy["products"]["preview"] = True
        self.t = t
        self.path, self.d = admitted(
            t, generation=True, requested_action=requested_action
        )
        hybrid, stream = t.source_models
        hybrid.coding = True
        t.root, t.revision = self.path, self.d["revision"]
        assemble(t)
        self.nodes = self.state()["graph"]["nodes"]
        self.source, self.turn = proposals(t, self.state, stream)
        self.suite = [[0, 7, 7], [0, 7, 9, 15, 15]]
        self.pin = product_runner.sha(product_runner.canonical(self.suite))
        if protected:
            import protected_checks

            self.qa(
                "protect",
                version=self.state()["version"],
                suite=self.pin,
                harness=protected_checks.harness(),
            )
            self.source[
                "storage.mjs"
            ] = "export function load(){const n=Number(localStorage.getItem('kiln'));return Number.isSafeInteger(n)?n:0} export function save(v){localStorage.setItem('kiln',String(v))}"
        else:
            self.qa("pin", version=self.state()["version"], suite=self.pin)

    def state(self):
        return self.t.api(self.path + "/changes")

    def submit(self, action, op=None, status=200):
        submit(self.t, self.path, self.d, self.state(), action, op, status)

    def qa(self, action, status=200, **fields):
        return self.t.api(
            self.path + "/source-checks",
            dict(action=action, **fields),
            "evaluator",
            status,
        )

    def worker(self, action, status=200, **fields):
        return self.t.api(
            self.path + "/source-worker",
            dict(action=action, **fields),
            "builder",
            status,
        )

    def enqueue(self, index, replace=None):
        node = self.nodes[index]
        source = self.source | (replace or {})
        op = self.turn(
            node, [dict(path=k, source=source[k.split("/")[-1]]) for k in node["write"]]
        )
        self.submit("queue_source", op)
        return op["run"]

    def build(self):
        print(
            "Building integrated candidate after",
            len(self.state()["parallel"]["history"]),
            "repairs",
            flush=True,
        )
        self.submit("build_source", status=202)
        assemble(self.t)
        return self.state()["candidate"]["run"]


def parallel_merge(t):
    import time
    import agent_runner as lab
    from concurrent.futures import ThreadPoolExecutor

    b = Batch(t)
    backend = b.enqueue(
        0, {"domain.mjs": "export function step(value,extra){return value}"}
    )
    old = b.worker("claim", run=backend)
    b.worker("claim", run=backend, status=409)
    t.api(b.path + "/source-worker", dict(action="claim", run=backend), status=403)
    front = b.enqueue(1, {"View.tsx": b.source["View.tsx"].replace("step", "rotate")})
    time.sleep(10.1)
    with ThreadPoolExecutor(2) as pool:
        jobs = [pool.submit(b.worker, "claim", run=run) for run in (backend, front)]
        left, right = [job.result() for job in jobs]
        assert left["fence"] > old["fence"] and left["lease"] != old["lease"]
        b.worker(
            "complete",
            run=backend,
            lease=old["lease"],
            fence=old["fence"],
            outcome="pass",
            digest=old["digest"],
            status=409,
        )
        jobs = [
            pool.submit(lab.task_once, b.worker, run, claim)
            for run, claim in [(backend, left), (front, right)]
        ]
        assert [job.result()["state"] for job in jobs] == ["interface", "conflict"]
        assert not b.state()["generated"]
        for run in (backend, front):
            a = dict(
                version=b.state()["version"], integration=b.nodes[-1]["id"], run=run
            )
            t.api(b.path + "/source-integration", a, status=403)
            t.api(b.path + "/source-integration", a, "engineer")
            t.api(b.path + "/source-integration", a, "engineer", 409)
        runs = [b.enqueue(i) for i in range(2)]
        claims = [b.worker("claim", run=k) for k in runs]
        jobs = [
            pool.submit(lab.task_once, b.worker, k, c) for k, c in zip(runs, claims)
        ]
        assert all(job.result()["state"] == "merged" for job in jobs)
    t.restart()
    first = claims[0]
    replay = dict(
        run=runs[0], lease=first["lease"], fence=first["fence"], digest=first["digest"]
    )
    assert b.worker("complete", outcome="pass", **replay)["state"] == "merged"
    b.worker("complete", outcome="conflict", status=409, **replay)
    assert len(b.state()["generated"]) == 2
    assert lab.task_once(b.worker, b.enqueue(2))["state"] == "merged"
    run = b.build()
    b.qa("inspect", run=run, suite="0" * 64, status=409)
    t.api(
        b.path + "/source-checks",
        dict(action="inspect", run=run, suite=b.pin),
        "builder",
        403,
    )
    assert lab.source_once(b.qa, run, b.suite)["outcome"] == "pass"
    assert not b.state()["candidate"]["source"]["verified"]
    browser(t, "source", b.d)
    print(
        "PASS concurrent isolated edits, fenced retry, interface and merge conflicts, integration and protected rerun"
    )


def repair_bounds(t):
    import agent_runner as lab
    from unittest.mock import patch

    b = Batch(t)
    backend = b.nodes[0]
    path = next(k for k in backend["write"] if k.endswith("/domain.mjs"))
    test = next(k for k in backend["write"] if k.endswith(".test.mjs"))

    def issue():
        return b.state()["parallel"]["result"]

    def start():
        op = dict(
            task=backend["id"],
            path=path,
            hypothesis="The wrap calculation uses the wrong offset",
            reproducer=issue()["reproducer"],
        )
        for wrong in [
            dict(path=test),
            dict(path="package-lock.json"),
            dict(path="grader.mjs"),
            dict(path="approval.json"),
            dict(hypothesis=""),
            dict(reproducer="0" * 64),
        ]:
            b.submit("repair_source", op | wrong, 409)
        b.submit("repair_source", op)
        assert b.state()["ready"][backend["id"]].keys() == {path}

    def fix(value):
        op = b.turn(backend, [dict(path=path, source=value)])
        b.submit("queue_source", op)
        assert lab.task_once(b.worker, op["run"])["state"] == "merged"
        return op["run"]

    def stage(index, replace=None):
        return lab.task_once(b.worker, b.enqueue(index, replace))["state"]

    def reset():
        b.submit("rollback_source")
        b.qa("pin", version=b.state()["version"], suite=b.pin)

    with patch.object(lab.qa, "build", return_value=("a", {}, {})), patch.object(
        product_runner, "materialize", return_value={}
    ), patch.object(product_runner, "git_tree", return_value={}), patch.object(
        lab.qa, "browser_script", side_effect=[[0, 2, 2], [0, 1, 1]]
    ):
        assert lab.qa.source_suite(dict(distribution="a"), [[0, 1, 1]]) == ("flaky", "")

    assert (
        stage(0, {"domain.mjs": "export function step(value){return (}"}) == "compiler"
    )
    assert issue()["class"] == "application"
    start()
    op = b.turn(backend, [dict(path=test, source="")])
    b.submit("queue_source", op)
    assert issue()["class"] == "policy" and not issue()["can_repair"]
    assert not b.state()["ready"]
    t.propose(agent="backend", source_task=backend["id"], status=409)
    b.submit("build_source", status=409)
    reset()

    def wrong(n):
        return (
            "export function step(value){return value===7?"
            + str(n)
            + ":(value*3+7)%19}"
        )

    def broken():
        for i in range(3):
            assert stage(i, {"domain.mjs": wrong(4)}) == "merged"
        run = b.build()
        assert lab.source_once(b.qa, run, b.suite)["outcome"] == "logic"
        assert "signal" not in issue() and issue()["can_repair"]
        return b.state()["candidate"]

    if t.args.faults:
        broken()
        for offset in [5, 6]:
            start()
            fix(wrong(offset))
            run = b.build()
            assert lab.source_once(b.qa, run, b.suite)["outcome"] == "logic"
        assert issue()["pause"] == "repair limit reached"
        t.restart()
        assert b.state()["parallel"]["remaining"] == 0 and not issue()["can_repair"]
        reset()

    first = broken()
    browser(t, "diagnosis", b.d)
    start()
    run = fix(b.source["domain.mjs"])
    fresh = b.build()
    b.qa("inspect", run=first["run"], suite=b.pin, status=409)
    assert lab.source_once(b.qa, fresh, b.suite)["outcome"] == "pass"
    t.restart()
    state = b.state()
    files = state["candidate"]["source"]["files"]
    assert (
        state["parallel"]["history"][0]["tree"]
        == first["tree"]
        != state["candidate"]["tree"]
    )
    assert files[test] == first["source"]["files"][test]
    trace = files[path]["provenance"]
    assert (
        trace["run"] == run
        and trace["repair"]["before"] == first["source"]["files"][path]["sha256"]
    )
    assert not issue()["can_repair"] and not state["candidate"]["source"]["verified"]
    print(
        "PASS compiler, policy, flaky checks, reproducible hidden defect, scoped repair, limits, provenance and independent rerun"
    )


def verified_source(t, faults=False, *, requested_action=None):
    from copy import deepcopy
    import agent_runner as lab
    import protected_checks as qa

    b = Batch(
        t,
        protected=True,
        prepared=bool(requested_action),
        requested_action=requested_action,
    )
    if requested_action:
        # The fictional author changes only the reviewed button label.
        b.source["View.tsx"] = b.source["View.tsx"].replace(
            "Position {v}", "Rotation {v}"
        )
    initial = b.state()
    plan = initial["parallel"]["protection"]["contract"]
    assert not initial["ready"] and plan["max_micros"] == 0
    t.propose(agent="backend", source_task=b.nodes[0]["id"], status=409)
    b.submit("approve_checks", "0" * 64, 409)
    b.submit("approve_checks", plan["digest"])
    for i in range(3):
        assert lab.task_once(b.worker, b.enqueue(i))["state"] == "merged"
    run = b.build()
    args = dict(run=run, suite=b.pin)
    b.qa("report", **args, outcome="pass", signal="", digest="0" * 64, status=409)
    for role in ("operator", "builder", "engineer"):
        t.api(b.path + "/source-checks", dict(action="inspect", **args), role, 403)
    claim = b.qa("inspect", **args)
    b.qa("inspect", **args, status=409)
    assert "key" not in b.state()["parallel"]["protection"]
    submission = qa.evaluate(claim, b.suite)
    report = submission["report"]
    assert all(c["state"] == "pass" for c in report["checks"].values()), report[
        "checks"
    ]
    key = claim["protected"]["key"]
    for fault in ("missing", "swapped", "tampered", "skipped"):
        bad = deepcopy(report)
        if fault == "missing":
            del bad["checks"]["negative"]
        if fault == "swapped":
            bad["target"]["tree"] = "0" * 64
        if fault == "tampered":
            bad["action_ms"] += 1
        if fault == "skipped":
            bad["checks"]["accessibility"]["state"] = "skipped"
        b.qa(
            "attest",
            **args,
            report=bad,
            tag=submission["tag"] if fault == "tampered" else qa.sign(key, bad),
            status=409,
        )
    if faults:
        source = product_runner.materialize(claim)
        for fault, view in [
            (
                "negative",
                {
                    "storage.mjs": "export function load(){return Number(localStorage.getItem('kiln'))} export function save(v){localStorage.setItem('kiln',String(v))}"
                },
            ),
            (
                "accessible",
                {
                    "View.tsx": b.source["View.tsx"].replace(
                        "<button ", "<button tabIndex={-1} "
                    )
                },
            ),
            (
                "false_success",
                {"domain.mjs": "export function step(v){console.log('PASS');return v}"},
            ),
        ]:
            changed = source | {
                "src/features/0/" + k: v.encode() for k, v in view.items()
            }
            _, assets, _ = qa.qa.build(changed)
            row = qa.observe(assets, [1], [320])[0]
            if fault == "negative":
                assert row["invalid"] is None
            elif fault == "accessible":
                assert not row["accessible"]
            else:
                assert row["values"] == [0, 0, 0]
    result = b.qa("attest", **args, **submission)
    assert result["verified"] and result["outcome"] == "pass"
    assert result == b.qa("attest", **args, **submission)
    b.qa("attest", **args, report=report, tag="changed", status=409)
    t.restart()
    final = b.state()["parallel"]["result"]
    assert (
        final["receipt"] == result["receipt"]
        and final["tree"] == b.state()["candidate"]["tree"]
    )
    return b, claim


def protected_verdict(t):
    b, _ = verified_source(t, t.args.faults)
    browser(t, "protected", b.d)
    print(
        "PASS owner-pinned conditions, private behavioral probes, known-bad control, report integrity and exact tree"
    )


def visible_iteration(t):
    import agent_runner
    import product_preview
    import time
    from unittest.mock import patch

    b, _ = verified_source(t)

    def read(after=0):
        return t.api(b.path + "/iteration?after=" + str(after))

    start = read()
    assert (
        len(start["roles"]) == 20
        and len([s for s in start["steps"] if "gate" in s]) == 6
    )
    assert any(s.get("checkpoint") == "draft_pr_receipt" for s in start["steps"])
    assert len(start["turns"]) == 3 and len(start["files"]) == 5
    assert all("prompt" not in x and "source" not in x for x in start["events"])
    assert read(start["cursor"])["events"] == [] and read(start["cursor"] + 1)["reset"]
    receipt = start["batch"]["result"]["receipt"]

    def action(kind, status=200, **fields):
        b.submit("trial_" + kind, dict(receipt=receipt) | fields, status)
        return read()["preview"]

    def worker(action, status=200, **fields):
        return t.api(
            b.path + "/source-render",
            dict(action=action, **fields),
            "evaluator",
            status,
        )

    def run(kind, **fields):
        w = action(kind, **fields)
        assert product_preview.source_once(worker, w["job"]) == "ready"
        return read()["preview"]

    b.submit("trial_open", dict(receipt="0" * 64), 409)
    pending = action("open", seconds=2)
    stale = worker("claim", job=pending["job"])
    time.sleep(2.1)
    worker("fail", job=pending["job"], token=stale["token"], status=409)
    assert read()["preview"]["state"] == "expired"
    assert run("open")["screen"]["value"] == 0
    old = b.state()
    paused = action("pause")
    assert paused["state"] == "paused" and not paused["screen"]
    submit(t, b.path, b.d, old, "trial_accept", dict(receipt=receipt), 409)
    run("resume")
    assert run("press")["screen"]["value"] == 7
    delta = action(
        "plan",
        note="Start each kiln session with an empty counter",
        task=b.nodes[0]["id"],
        data="irreversible",
    )["delta"]
    assert (
        delta["checks"]
        and delta["maximum_micros"] == 0
        and delta["parent"] == start["batch"]["result"]["tree"]
    )
    assert run("press")["screen"]["value"] == 9
    action("migrate", 409, delta="0" * 64)
    job = action("migrate", delta=delta["digest"])["job"]
    with patch.object(product_preview, "render_source", side_effect=ValueError()):
        assert product_preview.source_once(worker, job) == "blocked"
    recovered = run("restore", delta=delta["digest"])
    assert recovered["branch"] != "main" and recovered["screen"]["value"] == 7
    assert run("main")["screen"]["value"] == 9
    assert run("migrate", delta=delta["digest"])["screen"]["value"] == 0
    action("accept", 409)
    assert run("main")["screen"]["value"] == 9
    assert action("accept")["decision"]["receipt"] == receipt
    b.submit("rollback_source", status=409)
    t.restart()
    assert read()["preview"]["screen"]["value"] == 9
    browser(t, "iteration", b.d)
    assert action("stop")["state"] == "stopped"
    job = action("open")["job"]
    t.api(b.path + "/source-render", dict(action="claim", job=job), "builder", 403)
    claim = worker("claim", job=job)
    action("revoke")
    worker(
        "complete",
        job=job,
        token=claim["token"],
        value=0,
        saved={},
        label="Advance",
        status=409,
    )
    action("open", 409)
    if t.args.faults:
        t.source_models[0].coding = False
        b = Batch(t, prepared=True)
        n = b.nodes[0]
        path = next(k for k in n["write"] if k.endswith("/domain.mjs"))
        assert (
            agent_runner.task_once(
                b.worker,
                b.enqueue(0, {"domain.mjs": "export function step(value){return (}"}),
            )["state"]
            == "compiler"
        )
        issue = b.state()["parallel"]["result"]
        b.submit(
            "repair_source",
            dict(
                task=n["id"],
                path=path,
                hypothesis="Close the expression in the rotation rule",
                reproducer=issue["reproducer"],
            ),
        )
        op = b.turn(n, [dict(path=path, source=b.source["domain.mjs"])])
        b.submit("queue_source", op)
        lease = b.worker("claim", run=op["run"])
        b.submit("rollback_source")
        b.worker(
            "complete",
            run=op["run"],
            fence=lease["fence"],
            lease=lease["lease"],
            digest=lease["digest"],
            outcome="pass",
            status=409,
        )
        assert not b.state()["generated"]
    print(
        "PASS scoped event cursors, verified preview, expiry, pause, copied migration, recovery, stale commands and revocation"
    )
