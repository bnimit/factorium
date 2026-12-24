"""Render a single owner action inside an isolated disposable browser."""
import os
from pathlib import Path
import subprocess
import sys
import product_checks as qa
import product_runner as runner


def module_view(grant, lab):
    button = grant.get("button")
    steps = [] if button is None else [button, "reload"]
    page = lab.observe(lab.assets(grant["source"]), steps, grant.get("saved"))
    frames = page["frames"]
    runner.require(not steps or frames[-1] == frames[-2])
    return dict(ok=True, view=frames[-1], saved=page["saved"])


def once(call):
    task = call("next")
    if not task:
        return "idle"
    job = task["job"]
    subject = dict(id=task["id"], lease=task["lease"], tree=task["tree"], job=job["id"])
    try:
        source = runner.materialize(task)
        runner.require(runner.git_tree(source)[1] == task["tree"])
        digest, assets, _ = qa.build(source)
        runner.require(digest == task["dist"])
        reverse = (b"b.id.localeCompare(a.id)" in source["src/records.mjs"]) != (
            b"[...rows].reverse()" in source["src/Entry.tsx"]
        )
        result = qa.browser_script(
            "product-preview.mjs",
            dict(
                assets=assets,
                project=task["input"]["project"],
                rows=task["rows"],
                job=dict(job, reverse=reverse),
                origin="http://"
                + runner.sha(runner.canonical(subject["lease"]))[:32]
                + ".localhost",
            ),
        )
        runner.require(
            len(runner.canonical(result)) < 63000
            and len(runner.canonical(result["rows"])) <= 11000
        )
    except (ValueError, OSError, KeyError, RuntimeError, subprocess.SubprocessError):
        return call("fail", **subject)["state"]
    return call("complete", **subject, **result)["state"]


if __name__ == "__main__":
    if sys.argv[1:] != ["once"]:
        sys.exit("Use once")
    key = Path(os.environ["EVALUATOR_ASSERTION_FILE"])
    print(
        once(
            runner.connect(
                int(os.environ["PILOT_PORT"]),
                lambda: key.read_text().strip(),
                "/v1/products/preview-worker",
            )
        )
    )
