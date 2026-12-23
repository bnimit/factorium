"""Check a Phase 9 package against a current independently obtained receipt."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import time
from verify_package import digest


def require(condition, label):
    if not condition:
        raise ValueError(label)


def verify(packet, receipt=None):
    p = packet["manifest"]
    require(
        p["format"] == "factorium.idea.v1"
        and p["external_writes"] is False
        and p["version"] > 0,
        "scope",
    )
    require(packet["digest"] == digest(p), "manifest digest")
    require(
        p["markdown_sha256"] == sha256(packet["markdown"].encode()).hexdigest(),
        "Markdown digest",
    )
    require(p["spend"]["settled"] == p["spend"]["reserved"] == 0, "spend")
    if p["status"] == "Unreviewed · planning only":
        require(receipt is None and p["decisions"]["g2"] is None, "unreviewed")
        return "Unreviewed · consistency only"
    require(
        p["status"] == "Reviewed" and receipt == packet["digest"],
        "current trusted receipt required",
    )
    review = p["decisions"]
    for k in ("g1", "g2"):
        d = review[k]
        require(
            d["action"] == k
            and d["expires"] > time.time()
            and d["generation"] == p["generation"]
            and d["run"] == p["definition"]["parent"],
            "expired or unrelated decision",
        )
    require(
        review["g1"]["choice"] == "fund"
        and review["g2"]["choice"] == "approve"
        and review["g2"]["checks"] is True
        and review["g2"]["version"] + 1 == p["version"],
        "review",
    )
    require(p["definition"]["g1"] == digest(review["g1"]), "definition")
    if p["scope"] == "shared":
        require(
            review["security"]["actor"] != review["g2"]["actor"]
            and review["security"]["choice"] == "approve",
            "security",
        )
    require(
        [r["role"] for r in p["reports"]]
        == ["intake", "market", "research", "feasibility"],
        "reports",
    )
    claims = {}
    for r in p["reports"]:
        for c in r["claims"]:
            require(
                c["id"] not in claims
                and c["date"]
                and c["digest"]
                == digest([c["id"], r["role"], c["source"], c["excerpt"]]),
                "source",
            )
            claims[c["id"]] = c
    require("U1" in claims and len(p["library"]) == 64, "missing evidence")
    first = [f for f in p["brief"]["features"] if f["bucket"] == "First release"]
    t = p["technical"]
    require(
        first
        and len(first) == len(t["tasks"])
        and not t["blockers"]
        and t["range"][1] <= t["capacity"],
        "readiness",
    )
    seen = set()
    cases = set()
    for task, f in zip(t["tasks"], first):
        require(
            f["source"] in claims
            and f["id"] not in seen
            and task["feature"] == f["id"]
            and task["id"] == "W-" + f["id"],
            "feature",
        )
        require(
            task["after"] == f["after"]
            and set(task["after"]) <= seen
            and task["owner"] == f["owner"]
            and task["owner"],
            "dependency",
        )
        test = task["test"]
        require(
            task["ac"] == f["ac"]
            and f["ac"] in p["journey"]["states"]
            and test["id"] == "T-" + f["ac"]
            and test["id"] not in cases
            and test["status"] == "planned",
            "test",
        )
        seen.add(f["id"])
        cases.add(test["id"])
    return "Consistent reviewed simulation · planning only"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("package", type=Path)
    parser.add_argument(
        "--receipt", help="Current digest from the authenticated workspace"
    )
    parser.add_argument("--markdown", type=Path)
    args = parser.parse_args()
    try:
        packet = json.loads(args.package.read_text(encoding="utf8"))
        if args.markdown:
            require(
                args.markdown.read_bytes() == packet["markdown"].encode(),
                "separate Markdown differs",
            )
        print(verify(packet, args.receipt))
    except (KeyError, TypeError, ValueError, OSError, IndexError, AttributeError) as e:
        raise SystemExit("Package verification failed") from e
