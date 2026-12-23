"""Summarize independently adjudicated first-action comparisons without note text."""
import json
import sys
from collections import Counter, defaultdict
from pathlib import Path


def score(rows):
    totals = Counter()
    domains = defaultdict(Counter)
    ids = set()
    for r in rows:
        if not isinstance(r["id"], str) or not r["id"] or r["id"] in ids:
            raise ValueError("Duplicate or missing case")
        ids.add(r["id"])
        if not isinstance(r["domain"], str) or not r["domain"]:
            raise ValueError("Missing domain")
        if r["preferred"] not in ("model", "local", "tie") or r["status"] not in (
            "ok",
            "refusal",
            "timeout",
        ):
            raise ValueError("Invalid comparison")
        keys = (
            "useful",
            "reversal",
            "fabrication",
            "repeat",
            "irrelevant",
            "false_confirmation",
            "missed_question",
        )
        if not all(isinstance(r[k], bool) for k in keys):
            raise ValueError("Use boolean labels")
        if (
            not all(
                isinstance(r[k], int) and not isinstance(r[k], bool)
                for k in ("preserved", "constraints")
            )
            or not 0 <= r["preserved"] <= r["constraints"]
        ):
            raise ValueError("Invalid constraint counts")
        ok = r["status"] == "ok"
        for group in (totals, domains[r["domain"]]):
            group["cases"] += 1
            group[r["preferred"] if ok else "local"] += 1
            group["constraints"] += r["constraints"]
            group["preserved"] += r["preserved"] if ok else 0
            for k in keys:
                group[k] += int(r[k] and (ok or k != "useful"))
            group["unavailable"] += int(not ok)
    met = (
        len(ids) == 40
        and totals["useful"] >= 36
        and totals["constraints"] > 0
        and 100 * totals["preserved"] >= 95 * totals["constraints"]
        and not totals["reversal"]
        and not totals["fabrication"]
        and totals["model"] > totals["local"]
    )
    return dict(totals=totals, domains=dict(domains), numeric_targets_met=met)


if __name__ == "__main__":
    print(
        json.dumps(
            score(json.loads(Path(sys.argv[1]).read_text())), indent=2, sort_keys=True
        )
    )
