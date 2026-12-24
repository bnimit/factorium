"""Offline-only module rehearsal. No accepted file, credential or remote input."""
import argparse
from copy import deepcopy
import io
import json
import os
import subprocess
import sys
import time

from agent_flow import Lab, Stream, Trial
import agent_runner
from phase6 import fixture, sql
from product_runner import canonical, sha
from verify_product import require, verify_evaluation


class Destination(Stream):
    responses = []
    requests = []
    approved = None
    received_at = None

    def do_POST(self):
        body = self.rfile.read(int(self.headers["Content-Length"]))
        self.requests.append(self.path)
        if (
            self.requests != ["/v1/responses"]
            or self.approved is None
            or json.loads(body) != self.approved
            or self.headers.get("Authorization") != "Bearer test-only"
        ):
            self.send_error(403)
            return
        Destination.received_at = int(time.time())
        self.rfile = io.BytesIO(body)
        super().do_POST()

    def record_response(self, meta, result):
        self.responses.append((meta, json.loads(result)))


def denials(record, bundle, anchor):
    failures = 0
    for path, replacement in [
        (("origin",), "live_model"),
        (("reviewer",), None),
        (("sent_at",), record["approved"]["approved_until"]),
        (("receipt",), "a" * 64),
        (("approved", "approved_until"), 0),
        (("approved", "grant", "model"), "gpt-other"),
        (("approved", "grant", "provider"), "anthropic"),
        (("approved", "grant", "prompt"), "changed"),
        (("approved", "grant", "tools"), ["read"]),
        (("job", "subject", "run"), "other"),
        (("job", "result", "id"), "f" * 64),
        (("response", "next"), "changed"),
        (("provider_result", "model"), "gpt-other"),
        (("provider_result", "usage", "output_tokens"), 4),
        (("request", "model"), "gpt-other"),
        (("checks", "test", "ok"), False),
        (("rebuild",), "0" * 64),
        (("artifact",), "0" * 64),
    ]:
        changed = deepcopy(record)
        dest = changed
        for key in path[:-1]:
            dest = dest[key]
        dest[path[-1]] = replacement
        try:
            verify_evaluation(changed, bundle, anchor, offline=True)
        except ValueError:
            failures += 1
        else:
            raise AssertionError(path)
    for offline, expected in [(False, anchor), (True, "b" * 64)]:
        try:
            verify_evaluation(record, bundle, expected, offline=offline)
        except ValueError:
            failures += 1
        else:
            raise AssertionError("unexpected certification")
    mixed = deepcopy(bundle)
    mixed["manifest"]["origin"] = "live_model"
    try:
        verify_evaluation(
            dict(record, artifact=sha(canonical(mixed))), mixed, anchor, offline=True
        )
    except ValueError:
        failures += 1
    else:
        raise AssertionError("mixed candidate origin")
    return failures


def run(t, stop, faults):
    # The loopback destination accepts only one reviewed request.
    policy = t.policy
    policy.update(app_id=0, installation=0, issue=0, repository=0)
    policy.pop("studio_operator", None)
    policy["tariffs"] = [p for p in policy["tariffs"] if p["model"] == "gpt-small"]
    policy["model_classes"] = {"gpt-small": "quick"}
    goal = (
        "Count pairs of laps. Start at zero and add two per click. Remember the result."
    )
    lab = Lab(t, goal)
    lab.do(
        "remember",
        fact="Pairs of laps",
        assumption="One runner",
        decision="Add two",
        rights="project",
    )
    suite = dict(
        steps=[0, 0, 0, "reload"],
        title="Laps",
        actions=["Add"],
        bodies=["0", "2", "4", "6", "6"],
    )
    suite_id = sha(canonical(suite))
    turn = t.propose(agent="frontend", module=lab.data["context"])
    review = t.api(t.path(turn), role="reviewer")
    request = str(review["request"])
    require(
        goal in request and "Pairs of laps" in request and "Sort books" not in request
    )
    require(suite_id not in request and "reload" not in request)
    t.command(turn, "approve", "reviewer")
    approved = t.api(t.path(turn), role="reviewer")
    require(approved["state"] == "ready" and approved["request"] == review["request"])
    anchor = sha(canonical(approved))
    if stop:
        t.api("/pilot", dict(action="stop"), "admin")
        t.worker("dispatch", 409, run=approved["dispatch"])
        require(
            not Destination.requests
            and sql(t.pg, "SELECT count(*) FROM pilot_jobs") == "0"
        )
        return dict(state="stopped", calls=0, live=False)
    Destination.approved = approved["request"]
    Stream.proposal = """export function view(s){return {title:"Laps",body:String(s.n||0),actions:["Add"]}}
export function update(s){return {n:(s.n||0)+2}}"""
    started = time.monotonic_ns()
    require(t.send()["state"] == "complete")
    elapsed = (time.monotonic_ns() - started) // 1_000_000
    Destination.approved = None
    require(Destination.requests == ["/v1/responses"] and len(Stream.calls) == 1)
    ((meta, answer),) = Destination.responses
    complete = t.api(t.path(turn))
    t.command(complete, "accept")
    lab.do("adopt", run=turn["run"])
    lab.do("approve", "reviewer", suite=suite_id)
    lab.do("apply_patch")
    for action in ("build", "test", "browser"):
        require(lab.execute(action)["ok"])
    ticket = lab.do("verify")["ticket"]
    t.api(lab.path, dict(action="claim", ticket=ticket), "lab-worker", 409)

    def grade(action, **fields):
        return t.api(lab.path, dict(action=action, **fields), "lab-check")

    require(agent_runner.once(grade, ticket, suite)["ok"])
    lab.sync()
    seal = lab.do("seal")
    bundle = lab.do("download")
    archive = t.tmp / "candidate.json"
    archive.write_bytes(canonical(bundle))
    # A new process checks the receipt and regenerates the distribution in
    # fresh containers with no access to the evaluation database or grader.
    result = subprocess.run(
        [
            sys.executable,
            "-B",
            "tools/verify_product.py",
            str(archive),
            "--module",
            "--build",
            "--module-report",
            "--sha256",
            seal["digest"],
        ],
        env={"PATH": os.environ["PATH"]},
        capture_output=True,
        check=True,
        timeout=70,
    )
    rebuilt = json.loads(result.stdout.splitlines()[0])
    require(rebuilt["origin"] == "simulated_model")
    job = json.loads(sql(t.pg, "SELECT row_to_json(j) FROM pilot_jobs j"))
    record = dict(
        schema="module-evaluation.v1",
        origin="simulated_model",
        approved=approved,
        reviewer=lab.data["reviewer"],
        request=Stream.calls[0],
        sent_at=Destination.received_at,
        response=complete["proposal"],
        provider_result=dict(meta, id=sha(meta["id"].encode())),
        receipt=complete["receipt"],
        job=job,
        checks=lab.data["results"],
        suite=suite_id,
        artifact=seal["digest"],
        rebuild=rebuilt["distribution"],
    )
    require({**answer, "kind": "proposal"} == complete["proposal"])
    state = verify_evaluation(record, bundle, anchor, offline=True)
    rejected = denials(record, bundle, anchor) if faults else 0
    lab.do("withdraw")
    lab.do("download", status=409)
    require(
        not sql(
            t.pg,
            "SELECT run FROM agent_runs WHERE payload IS NOT NULL OR result IS NOT NULL",
        )
    )
    require(len(Destination.requests) == 1)
    return dict(
        state=state,
        calls=1,
        live=False,
        negative=True,
        rebuild=True,
        simulated_micros=job["charged"],
        dispatch_ms=elapsed,
        trace=sha(canonical(record)),
        denials=rejected,
    )


def main():
    parser = argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument("--offline", action="store_true", required=True)
    parser.add_argument("--stop-before-send", action="store_true")
    parser.add_argument("--faults", action="store_true")
    args = parser.parse_args()
    if not __debug__ or set(os.environ) - {
        "HOME",
        "PATH",
        "LANG",
        "LC_CTYPE",
        "__CF_USER_TEXT_ENCODING",
    }:
        parser.error("Use the isolated offline runner")
    with fixture(remote=Destination) as data:
        trial = Trial(*data)
        try:
            result = run(trial, args.stop_before_send, args.faults)
        finally:
            trial.close()
            Destination.approved = None
            Stream.proposal = None
            Stream.calls.clear()
            Destination.responses.clear()
    require(not trial.tmp.exists() and not agent_runner.leftovers())
    print(json.dumps(dict(result, removed=True)))


if __name__ == "__main__":
    main()
