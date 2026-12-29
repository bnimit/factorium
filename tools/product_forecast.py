"""Estimate a new full-stack exercise using a retained module verification result."""
import argparse
import json
from pathlib import Path

from evaluate_agents import read
from trial_cohort import forecast


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("pair", "proposal"):
        parser.add_argument("--" + name, type=Path, required=True)
        parser.add_argument("--" + name + "-sha256", required=True)
    args = parser.parse_args()
    try:
        report = forecast(
            read(args.pair, args.pair_sha256), read(args.proposal, args.proposal_sha256)
        )
    except (OSError, ValueError, TypeError, KeyError, RecursionError, OverflowError):
        parser.error(
            "Check the retained pair, usage, timings, rates, limits and file digests."
        )
    print(json.dumps(report, sort_keys=True))
    return 1 if report["over_seconds"] or report["over_micros"] else 0


if __name__ == "__main__":
    raise SystemExit(main())
