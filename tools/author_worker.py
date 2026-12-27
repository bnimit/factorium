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


def trial_starter(recipe):
    import json

    files = runner.browser_starter()
    profile = recipe["runtime"]
    pins = runner.PINS
    if profile == "browser-records-v2":
        pins = Path("config/product-records.json").read_bytes()
        records = json.loads(pins)
        require(records["id"] == profile and records["base"] == sha(runner.PINS))
        module = runner.ROOT / profile / "src/records.mjs"
        require(not module.is_symlink() and module.resolve() == module.absolute())
        files["src/records.mjs"] = module.read_bytes()
        files["imports.mjs"] = files["imports.mjs"].replace(
            b'"./storage.mjs",', b'"./storage.mjs",\n    "./records.mjs",'
        )
        require(inventory(files) == records["files"])
    else:
        require(profile == PROFILE)
    require(
        recipe
        == dict(
            schema="source.tools.v2",
            runtime=profile,
            starter=sha(pins),
            image=runner.POLICY["image"],
            network="none",
            test="domain",
            build="browser",
        )
    )
    return files


def trial_source(versions):
    """Reconstruct an owner-supplied offline candidate for isolated tests only.

    This checks byte lineage, never grants authority or certifies a verdict.
    """
    require(1 <= len(versions) <= 2)
    recipe = versions[0]["inventory"]["recipe"]
    source = trial_starter(recipe)
    origins = {name: dict(kind="supplied") for name in source}
    effects = set()
    require(sum(len(v.get("repairs", [])) for v in versions) <= 2)
    for generation, version in enumerate(versions, 1):
        repairs = version.get("repairs", [])
        chain = [r["before"] for r in repairs] + [version["inventory"]]
        inv = chain[0]
        require(inv["schema"] == "source.inventory.v2")
        require(
            inv["digest"]
            == sha(canonical({k: v for k, v in inv.items() if k != "digest"}))
        )
        require(inv["recipe"] == recipe)
        require(inv["parent"] == sha(canonical(inventory(source))))
        require(generation == 1 or inv["change"]["parent"] == inv["parent"])
        proposals = version["proposals"]
        require(set(proposals) == set(PATHS))
        for roles in (("backend", "frontend"), ("integration",)):
            tree = sha(canonical(inventory(source)))
            for role in roles:
                item = proposals[role]
                batch = item["batch"]
                receipt = item["proof"]["receipt"]
                require(receipt["effect"] not in effects)
                effects.add(receipt["effect"])
                require(batch["schema"] == "source.patch.v2" and batch["role"] == role)
                require(sha(canonical(batch)) == receipt["response"])
                seen = set()
                for patch in batch["patches"]:
                    path = patch["path"]
                    require(path in PATHS[role] and path not in seen)
                    seen.add(path)
                    require(patch["input_tree"] == tree and patch["criteria"])
                    require(
                        patch["operation"]
                        == ("replace" if path in source else "create")
                    )
                    data = patch["content"].encode()
                    require(0 < len(data) <= 8192 and b"\0" not in data)
                    require(
                        sha(data)
                        == patch["output_hash"]
                        != patch["base_hash"]
                        == sha(source.get(path, b""))
                    )
                    origin = inv["origins"][path]
                    require(
                        origin["kind"] == "generated"
                        and origin["role"] == role
                        and origin["generation"] == generation
                    )
                    require(
                        origin["patch"] == sha(canonical(patch))
                        and origin["before"] == patch["base_hash"]
                    )
                    require(
                        origin["input"] == item["context"]
                        and origin["request"] == receipt["subject"]
                    )
                    require(origin["origin"] == receipt["origin"] == "offline_control")
                    require(
                        origin["effect"] == receipt["effect"]
                        and origin["response"] == receipt["response"]
                    )
                    origins[path] = origin
                    source[path] = data
                require(seen and (generation == 2 or seen == PATHS[role]))
        for index, current in enumerate(chain):
            if index:
                prior = chain[index - 1]
                item = repairs[index - 1]
                patch = item["patch"]
                path = patch["path"]
                origin = current["origins"][path]
                receipt = item["proof"]["receipt"]
                require(current["parent"] == patch["input_tree"] == prior["tree"])
                require(
                    current["recipe"] == prior["recipe"]
                    and current["plan"] == prior["plan"]
                    and current["change"] == prior["change"]
                )
                require(
                    origin["kind"] == "repaired" and origin["generation"] == generation
                )
                require(path in PATHS[origin["role"]] and path != "src/domain.test.mjs")
                require(
                    patch["operation"] == "replace"
                    and patch["task"] == "repair"
                    and patch["criteria"]
                )
                require(receipt["origin"] == origin["origin"] == "offline_control")
                require(
                    origin["effect"] == receipt["effect"]
                    and receipt["effect"] not in effects
                )
                effects.add(receipt["effect"])
                require(
                    origin["response"]
                    == origin["patch"]
                    == sha(canonical(patch))
                    == receipt["response"]
                )
                require(
                    origin["request"] == receipt["subject"]
                    and item["context"] == origin["input"]
                )
                data = patch["content"].encode()
                require(0 < len(data) <= 8192 and b"\0" not in data)
                require(
                    sha(data)
                    == patch["output_hash"]
                    != patch["base_hash"]
                    == sha(source[path])
                    == origin["before"]
                )
                source[path] = data
                origins[path] = origin
            require(
                current["digest"]
                == sha(canonical({k: v for k, v in current.items() if k != "digest"}))
            )
            require(
                current["origins"] == origins and current["files"] == inventory(source)
            )
            require(
                current["tree"]
                == sha(canonical(inventory(source)))
                != current["parent"]
            )
            fixed = sum(o["kind"] == "repaired" for o in origins.values())
            require(
                current["counts"]
                == dict(
                    supplied=len(source) - 6,
                    generated=6 - fixed,
                    human=0,
                    repaired=fixed,
                )
            )
    return source
