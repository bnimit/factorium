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


def render_source(task):
    import protected_checks

    runner.require(task["harness"] == protected_checks.harness())
    source = runner.materialize(task)
    runner.require(runner.git_tree(source)[1] == task["tree"])
    digest, assets, _ = qa.build(runner.git_tree(source, checkout=True))
    runner.require(digest == task["dist"])

    def view(saved, steps):
        (row,) = qa.browser_script(
            "agent-checks.mjs",
            dict(assets=assets, widths=[320], probes=[steps], saved=saved),
        )
        runner.require(
            row["security"] and row["accessible"] and not row.get("incomplete")
        )
        values = row["values"]
        runner.require(
            len(values) == steps + 2
            and values[-2] == values[-1]
            and isinstance(values[-1], int)
        )
        data = row.get("saved", {})
        runner.require(
            (not data and values[-1] == 0)
            or (
                list(data.values()) == [str(values[-1])]
                and row["restored"] == values[-1]
            )
        )
        return data, values[-1]

    saved = task["saved"]
    if task["reset"]:
        # Trial destructive changes in a new browser. Independently read the
        # backup again before returning the temporary branch.
        original = view(saved, 0)
        runner.require(original[0] == saved)
        data, value = view({}, 0)
        runner.require(view(saved, 0) == original)
    else:
        data, value = view(saved, int(task["press"]))
    label = task["input"]["project"]["requirements"][0]["action"]
    return dict(saved=data, value=value, label=label[:120])


def source_once(call, job):
    task = call("claim", job=job)
    args = dict(job=job, token=task["token"])
    try:
        result = render_source(task)
    except (
        ValueError,
        OSError,
        KeyError,
        RuntimeError,
        TypeError,
        subprocess.SubprocessError,
    ):
        return call("fail", **args)["state"]
    return call("complete", **args, **result)["state"]


if __name__ == "__main__":
    if sys.argv[1:] == ["service"]:
        import service_trial

        service_trial.trial(preview=service_trial.actions())
        sys.exit(0)
    if len(sys.argv) == 4 and sys.argv[1] == "source":
        from uuid import UUID

        product, job = sys.argv[2:]
        runner.require(str(UUID(product)) == product and str(UUID(job)) == job)
        key = Path(os.environ["EVALUATOR_ASSERTION_FILE"])
        call = runner.connect(
            int(os.environ["PILOT_PORT"]),
            lambda: key.read_text().strip(),
            f"/v1/products/{product}/source-render",
        )
        print(source_once(call, job))
        sys.exit(0)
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
