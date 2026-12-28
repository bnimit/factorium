"""Independent local observer. Private cases stay in evaluator custody."""
from http.client import HTTPException
import json
import os
from pathlib import Path
import secrets
import sys
import subprocess
import tempfile
import threading
from uuid import uuid4
from product_runner import canonical, require, sha, connect, Fenced


def harness():
    return sha(
        b"".join(
            Path(p).read_bytes()
            for p in (
                "apps/console/design-controls.mjs",
                "tools/design_evaluator.py",
                "apps/console/package-lock.json",
            )
        )
    )


def observe(job, private):
    require(job["harness"] == harness())
    require(
        job["format"] in ("text", "count")
        and job["starter"] == sha(Path("config/product-starters.json").read_bytes())
    )
    protected = (
        [secrets.token_hex(9), secrets.choice("ABCDEFGH"), ""]
        if job["format"] == "text"
        else [str(secrets.randbelow(900000) + 1), "0", "-1"]
    )
    salt = secrets.token_hex(32)
    cases = [
        sha(canonical([salt, job["digest"], "AC1", i, v]))
        for i, v in enumerate(protected)
    ]
    request = dict(
        format=job["format"],
        profile=job["profile"],
        starter=job["starter"],
        sets=[job["examples"], protected],
    )
    completed = subprocess.run(
        ["node", "apps/console/design-controls.mjs"],
        input=canonical(request),
        capture_output=True,
        timeout=45,
        env={"PATH": os.environ["PATH"], "HOME": os.environ["HOME"]},
    )
    require(completed.returncode == 0)
    result = json.loads(completed.stdout)
    require(
        result
        == dict(blank="missing_form", mutant="lost_on_reload", reference="passed")
    )
    # Keep the commitment openings outside the operator's database and logs.
    with tempfile.NamedTemporaryFile(dir=private, delete=False) as f:
        f.write(canonical(dict(salt=salt, subject=job["digest"], inputs=protected)))
    return dict(
        action="commit",
        id=job["id"],
        expected_revision=job["revision"],
        command_id=str(uuid4()),
        controls=dict(
            subject=job["digest"],
            starter=job["starter"],
            harness=job["harness"],
            cases=cases,
            **result,
        ),
    )


def case_directory():
    private = Path(os.environ["DESIGN_CASE_DIR"]).resolve(strict=True)
    require(
        private.is_dir()
        and not private.is_relative_to(Path.cwd().resolve())
        and private.stat().st_mode & 0o077 == 0
        and private.stat().st_uid == os.getuid()
    )
    return private


def serve(port, read_token, stop):
    call = connect(port, read_token, "/v1/products/design-evaluation")
    with tempfile.TemporaryDirectory(prefix="factorium-protected-") as private:
        failed = set()
        while not stop.wait(3):
            try:
                for job in call("next")["items"]:
                    if stop.is_set():
                        return
                    if job["digest"] in failed:
                        continue
                    failed.add(job["digest"])
                    receipt = observe(job, private)
                    if stop.is_set():
                        return
                    call(**receipt)
            except (
                HTTPException,
                RuntimeError,
                OSError,
                ValueError,
                Fenced,
                subprocess.SubprocessError,
            ):
                print(
                    "Design check unavailable. Check local Chrome and the console build before saving a new design.",
                    flush=True,
                )


def start(stack, port, read_token):
    stop = threading.Event()
    worker = threading.Thread(target=serve, args=(port, read_token, stop), daemon=True)
    worker.start()
    stack.callback(worker.join, 50)
    stack.callback(stop.set)


if __name__ == "__main__":
    if sys.argv[1:] != ["source-once"]:
        raise SystemExit("Expected source-once")
    directory = case_directory()
    assertion = Path(os.environ["EVALUATOR_ASSERTION_FILE"])
    worker = connect(
        int(os.environ["PILOT_PORT"]),
        lambda: assertion.read_text().strip(),
        "/v1/products/design-evaluation",
    )
    for item in worker("next")["items"]:
        worker(**observe(item, directory))


def check_sketch(design, contract):
    """Independently check the offline review package against the saved scope."""
    subject = design["subject"]
    require(sha(canonical(subject)) == design["digest"])
    require(subject["scope"] == contract["digest"] and contract["confirmed"])
    require(subject["exclusions"] == contract["terms"]["exclusions"])
    require(
        subject["states"] == ["empty", "ready", "error", "recovery"]
        and subject["keyboard"] is True
    )
    require(
        subject["data"]["storage"]
        == contract["data"]["storage"]
        in ("local", "session")
    )
    lock = Path(
        "fixtures/product-starters/browser-local-v1/package-lock.json"
    ).read_bytes()
    require(subject["lock"] == sha(lock))
    packages = json.loads(lock)["packages"]
    require(
        subject["dependencies"]
        == [
            dict(
                name=k,
                version=packages["node_modules/" + k]["version"],
                integrity=packages["node_modules/" + k]["integrity"],
            )
            for k in ("react", "react-dom", "scheduler")
        ]
    )
    require(len(subject["screens"]) == len(contract["stories"]) > 0)
    for screen, story in zip(subject["screens"], contract["stories"]):
        require(screen["story"] == story["id"] and screen["title"] == story["text"])
        require(screen["widget"] == "example-picker" and screen["label"])
        require(
            screen["examples"]
            == [x for x in contract["examples"] if x["story"] == story["id"]]
        )


def check_local_sketch(draft):
    """Check the local design against independent goals and the fixed renderer."""
    local = draft["local"]
    scope = local["scope"]
    design = draft["design"]
    subject = design["subject"]

    def pin(x):
        return sha(canonical(x))

    require(design["digest"] == pin(subject) and subject["schema"] == "ux_spec.v2")
    require(
        subject["renderer"]
        == sha(Path("apps/console/src/products/LocalSketch.tsx").read_bytes())
    )
    require(
        subject["brief"] == scope["digest"] and subject["settings"] == scope["setting"]
    )
    catalog = json.loads(Path("config/local-responses.json").read_text())
    require(
        subject["guidance"]
        == dict(pack=catalog["guidance"], digest=pin(catalog["guidance"]))
    )
    expected = catalog[local["kind"]]
    require(
        subject["excluded"] == expected["product"]["excluded"]
        and subject["objection"] == expected["feasibility"]
    )
    spec = json.loads(Path("config/outputs.json").read_text())["ux_spec.v2"]
    spec.update(expected["design"])
    if local.get("feedback"):
        spec["layout"] = (
            "task-first" if spec["layout"] == "summary-first" else "summary-first"
        )
    spec["audience"] = expected["product"]["audience"]
    require(
        [g["id"] for g in scope["goals"]]
        == [g["id"] for g in expected["product"]["goals"]]
    )
    spec["screens"] = [
        dict(
            goal=g["id"],
            action=g["action"],
            acceptance="AC-" + g["id"],
            outcome=g["example"],
        )
        for g in scope["goals"]
    ]
    require(subject["spec"] == spec)
