"""Offline consistency check for a Factorium local planning download."""
from hashlib import sha256
import json
from pathlib import Path
import sys


def digest(value):
    encoded = json.dumps(
        value, ensure_ascii=False, sort_keys=True, separators=(",", ":")
    )
    return sha256(encoded.encode()).hexdigest()


def verify(data):
    def require(condition, label):
        if not condition:
            raise ValueError(label)

    run = data["run"]
    packet = data["package"]
    plan = data["plan"].copy()
    receipt = data["receipt"]
    source = digest(packet["brief"])
    require(
        packet["format"] == "factorium.planning.v1" and run.startswith("factory-"),
        "format",
    )
    require(
        packet["external_writes"] is False and packet["brief"]["synthetic"] is True,
        "scope",
    )
    require(packet["source"] == source == plan["inputs"]["factory"], "brief digest")
    require(plan.pop("digest") == packet["plan"] == digest(plan), "plan digest")
    require(plan["profile"] == packet["brief"]["profile"], "profile")
    gates = ["G1"] if plan["profile"] == "discovery" else ["G1", "G2", "G3"]
    require([r["gate"] for r in data["reviews"]] == gates, "review sequence")
    require(packet["gate"] == gates[-1], "terminal gate")
    reports = packet["reports"]
    require([r["role"] for r in reports] == plan["roles"], "roles")
    proofs = {}
    for report in reports:
        role = report["role"]
        require(
            report["source"] == source and role not in proofs, "source or duplicate"
        )
        require(report["version"] == plan["inputs"]["roles"][role], "pin")
        for prerequisite, proof in report["inputs"].items():
            require(proofs.get(prerequisite) == proof, "dependency")
        proofs[role] = digest(report)
    for review, count in zip(data["reviews"], [5, 8, 19]):
        staged = dict(packet, gate=review["gate"], reports=reports[:count])
        require(
            review["action"] == "approve"
            and review["subject"] == digest([run, staged]),
            "review subject",
        )
    require(len(reports) == (5 if len(gates) == 1 else 19), "role count")
    require(
        receipt["id"] == "local-" + run and receipt["subject"] == digest([run, packet]),
        "receipt",
    )
    return receipt["subject"]


if __name__ == "__main__":
    try:
        result = verify(json.loads(Path(sys.argv[1]).read_text(encoding="utf-8")))
    except (
        OSError,
        ValueError,
        KeyError,
        TypeError,
        AttributeError,
        IndexError,
    ) as exc:
        raise SystemExit("Invalid or missing local package") from exc
    print(
        "Consistent local package · Compare this subject with the server record", result
    )
