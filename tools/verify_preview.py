"""Verify receipt integrity and template compatibility without granting local authority."""
import argparse
import json
from hashlib import sha256
from pathlib import Path

from verify_package import digest


def verify(file):
    def require(ok, what):
        if not ok:
            raise ValueError(what)

    library = json.loads(
        (Path(__file__).resolve().parents[1] / "config/studio-runtime.json").read_text()
    )
    manifest = file["manifest"]
    data = manifest["material"]
    source = data["source"]
    definition = source["definition"]
    task = definition["task"]
    app = library["templates"][task["mode"]]
    require(
        file["digest"] == digest(manifest) and manifest["subject"] == digest(data),
        "receipt",
    )
    require(
        sha256(file["markdown"].encode()).hexdigest() == manifest["markdown_sha256"],
        "Markdown",
    )
    require(
        data["format"] == "factorium.preview.v1"
        and data["policy"] == "studio.solo.v1"
        and data["external_writes"] is False,
        "scope",
    )
    require(
        definition["format"] == library["version"]
        and definition["zone"] == "UTC"
        and definition["app"] == app,
        "runtime",
    )
    layout = source["layout"]
    require(
        layout["first"] in {s["id"] for s in app["screens"]}
        and (not layout["week"] or task["mode"] != "reserve"),
        "layout",
    )
    ids = ["AC1", "AC2", "AC3"] + (["AC4"] if layout["week"] else [])
    require([x["requirement"]["id"] for x in data["criteria"]] == ids, "criteria")
    require(
        [x["id"] for x in data["checks"]] == (ids if source["tested"] else []), "checks"
    )
    for row, check in zip(data["criteria"], data["checks"]):
        require(
            check["revision"] == source["revision"]
            and check["runtime"] == definition["format"]
            and check["seed"] == digest(data["seeds"])
            and check["suite"] == "studio.checks.v1"
            and check["status"] == row["status"]
            and check["steps"] == row["test"],
            "check binding",
        )
    seen = set()
    for t in data["tasks"]:
        require(
            t["id"] not in seen
            and (t["after"] is None or t["after"] in seen)
            and t["acceptance"] in ids + ["all"]
            and t["owner"]
            and t["hours"] > 0,
            "task dependency",
        )
        seen.add(t["id"])
    require(
        sum(t["hours"] for t in data["tasks"])
        == data["estimated_hours"]
        <= data["capacity_hours"],
        "capacity",
    )
    decision = manifest["g2"]
    if decision is not None:
        require(
            manifest["status"] == "Reviewed at export"
            and source["funded"]
            and source["tested"]
            and not source["repeat"]
            and not data["blockers"]
            and all(c["status"] == "passed" for c in data["checks"])
            and decision["subject"] == manifest["subject"]
            and 0 < decision["expires"] <= source["expires"]
            and {t["acceptance"] for t in data["tasks"]} == set(ids + ["all"]),
            "review binding",
        )
    else:
        require(manifest["status"] == "Unreviewed draft", "draft")
    return file["digest"]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("file", type=Path)
    path = parser.parse_args().file
    try:
        if path.stat().st_size > 96 * 1024:
            raise ValueError("size")
        print(verify(json.loads(path.read_text(encoding="utf-8"))))
        print(
            "Consistent local file. Approval, access and withdrawal require a fresh server check."
        )
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        RecursionError,
        AttributeError,
    ) as e:
        raise SystemExit("Invalid Studio file. Download a fresh copy.") from e
