"""Synthetic author replies for the reviewed disposable browser exercise only."""
import json
from copy import deepcopy
from pathlib import Path
import tempfile
import subprocess
import os
from phase6 import token
import product_runner as runner
import product_checks as isolated
import author_worker
from agent_flow import Stream, uid
from creator_checks import change, turn, BASE
from work_checks import configure, approved, proposal, approve

STORE = """const db=new Promise((ok,no)=>{const r=indexedDB.open('local',1);r.onupgradeneeded=()=>r.result.createObjectStore('data');r.onsuccess=()=>ok(r.result);r.onerror=no});
export async function record(v){const d=await db;return new Promise((ok,no)=>{const t=d.transaction('data','readwrite'),s=t.objectStore('data');if(v!=null)s.put(v,1);const r=s.get(1);t.oncomplete=()=>ok(r.result||'');t.onabort=no})}"""
VIEW = """import React,{useEffect,useState} from 'react';
import {valid} from './domain.mjs';
import {record} from './storage.mjs';
import './style.css';
export default function View(){
const [v,set]=useState(''),[row,show]=useState(''),[err,warn]=useState('');
useEffect(()=>{record(null).then(show)},[]);
return <><label>FIELD<input value={v} onChange={e=>set(e.target.value)}/></label>
<button onClick={()=>{if(!valid(v))return warn('Invalid');warn('');record(v).then(show)}}>Save</button>
<p role="alert">{err}</p><output>{row}</output></>}"""
MAIN = """import React from 'react';
import {createRoot} from 'react-dom/client';
import View from './View';
createRoot(document.getElementById('app')!).render(<View/>);"""


def replies(label):
    count = label == "Steps"
    rule = "/^(0|[1-9][0-9]{0,5})$/.test(s)" if count else "!!s.trim()"
    trial = (
        "assert(valid('0'));assert(!valid('-1'))"
        if count
        else "assert(valid('Tulip'));assert(!valid(''))"
    )
    return {
        "src/domain.mjs": "export const valid=s=>" + rule,
        "src/storage.mjs": STORE,
        "src/domain.test.mjs": "import test from 'node:test';import assert from 'node:assert/strict';import {valid} from './domain.mjs';test('entry',()=>{"
        + trial
        + "})",
        "src/View.tsx": VIEW.replace("FIELD", label),
        "src/style.css": "body{font:18px system-ui;margin:2rem}input{display:block;max-width:90%}",
        "src/main.tsx": MAIN,
    }


def rejected(f, *args):
    try:
        f(*args)
    except ValueError:
        return
    raise AssertionError("Expected rejection")


def request(t, task, files, apply=True):
    role = task["role"]
    args = dict(agent=role, provider="openai", source_task=task["id"])
    preview = t.api(t.root + "/agent-route", args | dict(expected_revision=t.revision))
    assert preview["model"] == "gpt-test"
    context = json.loads(preview["body"]["input"])["module"]
    if task["id"].startswith(":"):
        assert "cases" not in json.dumps(context) and "controls" not in context
        assert "observations" not in context and "suite" not in context
    else:
        check_assignment(context, task)
    return dispatch(t, args, preview, files, apply)


def check_assignment(context, task):
    assert context["task"] == task and "cases" not in json.dumps(context)
    assert set(context["base"]) == set(task["write"])
    if task["after"]:
        assert context["read"]
    else:
        assert not context["read"]


def dispatch(t, args, preview, files, apply):
    r = t.propose(**args, quote=preview["quote"])
    t.command(r, "approve", "reviewer")
    Stream.proposal = json.dumps(files, separators=(",", ":"))
    assert len(Stream.proposal.encode()) <= 1024
    t.send()
    assert Stream.calls[-1] == preview["body"]
    done = t.api(t.path(r))
    assert done["state"] == "complete", done["state"]
    t.command(done, "accept")
    if not apply:
        return r["run"]
    return change(t, "use_turn", run=r["run"])["work"]


def original_app(t):
    configure(t)
    t.policy["products"].update(generation=True, build_broker="builder")
    t.restart()
    blank = runner.browser_starter()
    if t.args.faults:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / author_worker.PROFILE
            for name, data in blank.items():
                (root / name).parent.mkdir(parents=True, exist_ok=True)
                (root / name).write_bytes(data)
            for name in ["ci.sh", "package-lock.json", "src/main.tsx"]:
                (root / name).write_bytes(b"changed")
                rejected(runner.browser_starter, Path(tmp))
                (root / name).write_bytes(blank[name])
            (root / "src/feature.mjs").write_bytes(b"export const prebuilt=true")
            rejected(runner.browser_starter, Path(tmp))
    if t.args.browser:
        assert (
            isolated.browser_script(
                "author-check.mjs", dict(assets=isolated.build(blank)[1])
            )
            == "missing_form"
        )
    # The negative controls use the blank starter alone. Keep them outside
    # the lease for the independently approved candidate.
    if t.args.faults:
        for path, value in [
            ("src/domain.mjs", b"import 'other-dependency'"),
            ("src/View.tsx", b"const bad: number='wrong'"),
        ]:
            rejected(isolated.build, blank | {path: value})
    endpoint = BASE + "/source-builder"

    def queue():
        return t.api(endpoint, dict(action="next"), "builder")["items"]

    t.api(endpoint, dict(action="next"), "operator", 403)
    inventories = []
    for label, sample in [("Plant", "Iris"), ("Steps", "12")]:
        id = approved(t, "Remember one " + label + " entry", label, sample)
        tasks = proposal(label)
        plan = turn(t, "lead", tasks)["work"]

        def deny(task):
            t.api(
                t.root + "/agent-route",
                dict(
                    agent=task["role"],
                    provider="openai",
                    expected_revision=t.revision,
                    source_task=task["id"],
                ),
                status=409,
            )

        deny(tasks[0])
        approve(t, plan)
        deny(tasks[-1])
        files = replies(label)

        def response(task):
            return [dict(path=p, source=files[p]) for p in task["write"]]

        if label == "Plant" and t.args.faults:
            for path in ["../main.tsx", "package-lock.json", "ci.sh", "src/domain.mjs"]:
                broken = response(tasks[0])
                broken[-1]["path"] = path
                run = request(t, tasks[0], broken, False)
                change(t, "use_turn", 409, run=run)
                fresh = change(t, "plan_work", tasks=tasks)["work"]
                approve(t, fresh)
                change(t, "use_turn", 409, run=run)
        for task in tasks:
            work = request(t, task, response(task))
            deny(task)
            assert not queue()
        inv = work["inventory"]
        assert inv["origins"]["ci.sh"]["kind"] == "supplied"
        assert all(inv["origins"][path]["kind"] == "simulated_model" for path in files)
        if t.args.faults and label == "Steps":

            def adjust(inv, content, status=200):
                path = "src/style.css"
                patch = dict(
                    task="view",
                    input_tree=inv["tree"],
                    path=path,
                    operation="replace",
                    base_hash=inv["files"][path],
                    content=content,
                    output_hash=runner.sha(content.encode()),
                    criteria=["AC1"],
                )
                return change(
                    t,
                    "adjust_source",
                    status,
                    confirmed=True,
                    digest=inv["digest"],
                    patch=patch,
                )

            manual = adjust(inv, '@import "unknown-package";')["work"]["inventory"]
            assert manual["origins"]["src/style.css"]["kind"] == "manual"
            adjust(inv, "body{}", 409)
            change(t, "build_work", 409, digest=inv["digest"], confirmed=True)
            change(t, "build_work", digest=manual["digest"], confirmed=True)
            with tempfile.TemporaryDirectory() as tmp:
                assertion = Path(tmp) / "assertion"
                assertion.write_text(token(t.tmp, "builder"))
                subprocess.run(
                    ["python3", "-B", "tools/author_worker.py"],
                    env={
                        "PILOT_PORT": str(t.port),
                        "BROKER_ASSERTION_FILE": str(assertion),
                        "PATH": os.environ["PATH"],
                    },
                    check=True,
                )
            current = t.api(t.root)
            t.revision = current["revision"]
            assert current["creator"]["work"]["build"]["state"] == "failed"
            inv = adjust(manual, files["src/style.css"] + "output{display:block}")[
                "work"
            ]["inventory"]
            origin = inv["origins"]["src/style.css"]
            assert (
                origin["kind"] == "manual_repair"
                and origin["before"]["kind"] == "manual"
            )
            assert origin["before"]["before"]["kind"] == "simulated_model"
            adjust(manual, "body{}", 409)
        inventories.append(inv)
        change(t, "build_work", 409, digest=inv["digest"], confirmed=False)
        if t.args.browser and label == "Plant":
            subprocess.run(
                ["node", "apps/console/author-test.mjs"],
                input=json.dumps(
                    dict(
                        origin=f"http://127.0.0.1:{t.port}",
                        token=token(t.tmp, "operator"),
                        id=id,
                    )
                ).encode(),
                check=True,
            )
        else:
            change(t, "build_work", confirmed=True, digest=inv["digest"])
        (item,) = queue()
        lease = uid()
        claim = dict(action="claim", lease=lease, **item)
        job = t.api(endpoint, claim, "builder")
        t.api(endpoint, claim, "builder", 409)
        t.restart()
        assert not queue()
        if label == "Plant" and t.args.faults:
            for prop, value in [
                ("input_tree", "a" * 64),
                ("base_hash", "b" * 64),
                ("operation", "delete"),
                ("path", "src/../../x"),
            ]:
                invalid = deepcopy(job)
                invalid["patches"]["src/main.tsx"]["patch"][prop] = value
                rejected(author_worker.materialize, invalid)
        dist, assets = author_worker.execute(job)
        if t.args.browser:
            assert (
                isolated.browser_script(
                    "author-check.mjs", dict(assets=assets, label=label, sample=sample)
                )
                == "retained"
            )
        finish = dict(
            action="finish",
            id=id,
            lease=lease,
            revision=job["revision"],
            digest=item["digest"],
            distribution=dist,
        )
        t.api(endpoint, finish | dict(lease=uid()), "builder", 409)
        t.api(endpoint, finish | dict(digest="c" * 64), "builder", 409)
        assert (
            t.api(endpoint, finish, "builder")
            == t.api(endpoint, finish, "builder")
            == dict(state="unverified")
        )
        assert t.api(t.root)["creator"]["work"]["build"]["state"] == "unverified"
    a, b = inventories
    assert (
        a["tree"] != b["tree"]
        and a["files"]["src/domain.mjs"] != b["files"]["src/domain.mjs"]
    )
    print(
        "PASS blank shell, separate reviewed synthetic authors, sealed input trees, locked type/build/test checks, two behaviors and stale leases"
    )
