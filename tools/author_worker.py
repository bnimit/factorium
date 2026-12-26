"""Disposable offline creator builds. No generated code runs on the pilot host."""
from uuid import uuid4
import re
import subprocess
import os
from pathlib import Path
import product_runner as runner
from product_runner import require, sha, canonical
from product_checks import SHELL, build, sandbox

PROFILE = "browser-local-v1"
PATHS = {
    "backend": {"src/domain.mjs", "src/storage.mjs", "src/domain.test.mjs"},
    "frontend": {"src/View.tsx", "src/style.css"},
    "integration": {"src/main.tsx"},
}


def inventory(source):
    return {name: sha(data) for name, data in source.items()}


def materialize(job):
    source = runner.browser_starter()
    inv = job["inventory"]
    patches = job["patches"]
    require(
        inv["runtime"] == PROFILE
        and inv["image"] == runner.POLICY["image"]
        and inv["starter"] == sha(runner.PINS)
    )
    require(
        inv["digest"] == sha(canonical({k: v for k, v in inv.items() if k != "digest"}))
    )
    require(set(patches) == set.union(*PATHS.values()))
    origins = {name: dict(kind="supplied") for name in source}
    remaining = set(patches)
    while remaining:
        tree = sha(canonical(inventory(source)))
        batch = [
            p for p in sorted(remaining) if patches[p]["patch"]["input_tree"] == tree
        ]
        require(batch)
        task = patches[batch[0]]["patch"]["task"]
        for path in batch:
            item = patches[path]
            p = item["patch"]
            author = item["origin"]
            require(author["kind"] == "simulated_model")
            origins[path] = author
            require(path in PATHS.get(author["agent"], set()) and p["path"] == path)
            require(p["task"] == task and p["criteria"] == ["AC1"])
            require(p["operation"] == ("replace" if path in source else "create"))
            value = p["content"].encode()
            require(
                0 < len(value) <= 8192
                and sha(value)
                == p["output_hash"]
                != p["base_hash"]
                == sha(source.get(path, b""))
            )
            source[path] = value
            remaining.remove(path)
    seen = set()
    for entry in job.get("edits") or []:
        patch, author = entry["patch"], entry["origin"]
        path = patch["path"]
        kind = author["kind"]
        if kind == "agent_change":
            require(author["receipt"] and author["run"] and path == "src/View.tsx")
            require("agent_change" not in seen)
            seen = {"agent_change"}
            kind = "change"
        elif kind == "agent_repair":
            require(author["receipt"] and author["verdict"] and author["run"])
            require(len([x for x in seen if x.startswith("repair:")]) < 2)
            kind = "repair:" + author["verdict"]
        else:
            require(
                kind in ("manual", "manual_repair")
                and not any(x.startswith("repair:") for x in seen)
            )
            require(kind != "manual" or not seen)
            require(kind != "manual_repair" or author["failed_build"])
        require(kind not in seen)
        seen.add(kind)
        require(
            path in PATHS.get(author["agent"], set()) and path != "src/domain.test.mjs"
        )
        require(
            author["before"] == origins[path]
            and author["patch"] == sha(canonical(patch))
        )
        require(patch["input_tree"] == sha(canonical(inventory(source))))
        require(patch["operation"] == "replace" and patch["criteria"] == ["AC1"])
        content = patch["content"].encode()
        require(
            0 < len(content) <= 8192
            and patch["output_hash"]
            == sha(content)
            != patch["base_hash"]
            == sha(source[path])
        )
        origins[path] = author
        source[path] = content
    require(origins == inv["origins"])
    files = inventory(source)
    require(files == inv["files"] and sha(canonical(files)) == inv["tree"])
    return source


def execute(job):
    return run_source(materialize(job))


def run_source(source):
    # Run author tests separately. A test cannot modify the subsequent build.
    entries = {"app/" + k: v for k, v in source.items()}
    entries.update(runner.cache(source))
    sandbox(
        runner.POLICY["image"],
        SHELL
        + """
cd app
npm ci --offline --ignore-scripts --no-fund --no-audit >/dev/null 2>&1
node imports.mjs >/dev/null 2>&1
node --test src/domain.test.mjs >/dev/null 2>&1
""",
        entries,
    )
    dist, assets, _ = build(source)
    require(re.fullmatch("[a-f0-9]{64}", dist))
    return dist, assets


def once(call):
    for item in call("next")["items"]:
        lease = str(uuid4())
        job = call("claim", lease=lease, **item)
        require(job["inventory"]["digest"] == item["digest"])
        try:
            digest, _ = execute(job)
        except (ValueError, RuntimeError, OSError, subprocess.SubprocessError):
            digest = None
        call(
            "finish",
            lease=lease,
            revision=job["revision"],
            id=item["id"],
            digest=item["digest"],
            distribution=digest,
        )


if __name__ == "__main__":
    path = Path(os.environ["BROKER_ASSERTION_FILE"])
    once(
        runner.connect(
            int(os.environ["PILOT_PORT"]),
            lambda: path.read_text().strip(),
            "/v1/products/source-builder",
        )
    )
