"""Check public guides and Factorium fixtures with Python 3.9+ and no third-party packages."""
from pathlib import Path
import argparse
import json
import os
import re

ROOT = Path(__file__).resolve().parents[1]


def read_json(name):
    return json.loads((ROOT / name).read_text(encoding="utf-8"))


def require(ok, message):
    if not ok:
        raise SystemExit(message)


def binding(source, name):
    match = re.search(r"^const " + name + r"=(.*)$", source, re.M)
    require(match, f"Missing reference binding {name}")
    return json.loads(match.group(1))


def inspect_reference():
    catalog = read_json("config/agents.json")["agents"]
    workflow = read_json("config/visualizer-pilot.json")
    source = (ROOT / "design/orchestration.html").read_text(encoding="utf-8")
    require(workflow["mode"] == "simulation" and workflow["external_writes"] is False
            and workflow["network"] == "fixture_only", "Pilot must stay fixture-only")
    require("connect-src 'none'" in source and 'src="http' not in source,
            "The design must stay self-contained")
    ids = [a["id"] for a in catalog]
    require(len(set(ids)) == len(ids) == 20, "Expected 20 unique agents")
    design = read_json("design/vivid.json")
    require(design["version"] == 1 and design["status"] == "approved"
            and design["style"] == "Minimal + Swiss" and design["palette"] == "Vivid"
            and design["mode"] == "light" and design["themeSwitch"] is False
            and design["paletteSwitch"] is False, "Approved light design changed")
    require('data-skin="hybrid" data-palette="vivid" data-theme="light"' in source
            and "color-scheme:only light" in source
            and not re.search(r'prefers-color-scheme|id="(?:appearance|fm3-(?:theme|glass|colors))"', source),
            "Reference must open directly in Vivid light with no presentation switch")
    teams = design["teams"]
    require(len(teams) == 5 and binding(source, "teams") == [t["label"] for t in teams]
            and binding(source, "vivid") == [t["color"] for t in teams],
            "Team labels or palette differ from the approved design")
    require(all(len(t["roles"]) == 4 for t in teams)
            and [(t["key"], role) for t in teams for role in t["roles"]]
            == [(a["team"], a["id"]) for a in catalog],
            "Vivid team assignments differ from the catalog")
    css = source.partition("<style>")[2].partition("</style>")[0].upper()
    for token, value in design["colors"].items():
        require(value in css or (value == "#FFFFFF" and "#FFF" in css),
                f"Missing design color {token} in the reference")
    require(binding(source, "roles") == [
        [a["id"], a["name"], a["system_prompt"], " · ".join(a["tools"]),
         a["output"], a["max_calls"]] for a in catalog
    ], "Prompt, output, tool or role drift between reference and catalog")
    graph = {}
    for step in workflow["steps"]:
        keys = [step[k] for k in ("agent", "checkpoint", "gate") if k in step]
        require(len(keys) == 1 and keys[0] not in graph, f"Duplicate or invalid step {step}")
        require(set(step["after"]) <= graph.keys(), f"Invalid dependency order {step}")
        graph[keys[0]] = step["after"]
    ids.extend(["G1", "G2", "G3", "draft_pr_receipt", "G4", "G5"])
    require(set(graph) == set(ids) | {"G0"}, "Catalog and workflow IDs differ")
    require(graph["intake"] == ["G0"] and graph["draft_pr_receipt"] == ["G3"]
            and graph["G4"] == ["draft_pr_receipt"], "Gate boundary changed")
    expected = [[ids.index(k) for k in graph[i] if k != "G0"] for i in ids]
    require(binding(source, "inputs") == expected, "Inspector dependencies differ from workflow")
    order = binding(source, "order")
    layout = binding(source, "layout")
    require(sorted(order) == list(range(26)) and len(layout) == len(order),
            "Incomplete layout or tab order")
    for i, (col, y) in enumerate(layout):
        require(0 <= col <= 4 and 22 <= y <= 602, f"Out of bounds {ids[i]}")
        require(all(col != c or abs(y - other) >= 44 for c, other in layout[:i]),
                f"Overlapping nodes at {ids[i]}")

    frames = re.findall(r"^\['([^']+)','([dbfq]+)',.*,'([0-9.]+)','([0-9:]+)'\]", source, re.M)
    require([row[0] for row in frames] == ["Build", "QA failure", "Retest", "PR review", "Receipt"],
            "Expected five documented checkpoints")
    require(set(design["replayTeamDeliveries"]) == {row[0] for row in frames},
            "Incorrect team progress checkpoint names")
    cases = []
    for index, (label, codes, cost, elapsed) in enumerate(frames):
        deliveries = [sum(codes[ids.index(role)] == "d" for role in t["roles"]) for t in teams]
        require(deliveries == design["replayTeamDeliveries"][label],
                f"Team delivery totals differ at {label}")
        require(len(codes) == 20 and codes.count("b") <= workflow["limits"]["concurrent_agents"],
                f"Invalid assignment count in {label}")
        require(float(cost) <= workflow["limits"]["run_usd"], f"Cost over cap in {label}")
        statuses = {key: dict(d="complete", b="working", f="failed", q="queued")[code]
                    for key, code in zip(ids, codes)}
        if index == 1:
            statuses["backend"] = "repair_requested"
        if index >= 3:
            statuses["uat"] = "waived"
        gates = {"G1": "approved", "G2": "approved", "G3": "waiting",
                 "draft_pr_receipt": "pending", "G4": "waiting", "G5": "waiting"}
        if index == 3:
            gates["G3"] = "needs_review"
        if index == 4:
            gates.update(G3="approved", draft_pr_receipt="recorded")
        transfers = [
            [("G2", "backend"), ("G2", "frontend")],
            [("automation", "backend")],
            [("integration", r) for r in ("automation", "review", "security", "performance")],
            [("marketing", "G3"), ("release", "G3")],
            [("G3", "draft_pr_receipt")],
        ][index]
        for a, b in transfers:
            require(a in graph[b] or (index == 1 and (a, b) == ("automation", "backend")),
                    f"Unexpected handoff {a} to {b}")
        cases.append(dict(label=label, elapsed_hh_mm=elapsed, spent_usd=cost,
                          completed_assignments=codes.count("d"), working=codes.count("b"),
                          agents=statuses, checkpoints=gates,
                          transfers=[{"from": a, "to": b} for a, b in transfers]))
    return dict(schema=1, simulation=True, project=workflow["id"], run="r42",
                initial_checkpoint="QA failure", initial_selection="automation",
                nodes=[dict(id=ids[i], column=layout[i][0], center_y=layout[i][1]) for i in order],
                checkpoints=cases)


def check_practices():
    """Check the published design examples, without executing any workflow."""
    p = read_json("config/practices.json")
    catalog = read_json("config/agents.json")
    workflow = read_json("config/visualizer-pilot.json")
    roles = {a["id"]: a for a in catalog["agents"]}
    limits = workflow["limits"]
    require(p["design_version"] == "0.1" and p["schema"] == 1
            and p["project"] == workflow["id"] and p["workflow_version"] == workflow["version"]
            and p["catalog_version"] == catalog["catalog_version"]
            and p["mode"] == "simulation" and p["network"] == "fixture_only"
            and p["external_writes"] is False, "Practice fixture version or scope mismatch")
    rules = p["constitution"]
    require(rules["required_rules"] == [f"C{i}" for i in range(1, 7)]
            and rules["on_conflict"] == "block" and rules["allow_self_approval"] is False,
            "Invalid constitution example")
    ctx = p["context"]
    require(ctx["input_ceiling_tokens"] > 0 and ctx["reserved_output_tokens"] > 0
            and ctx["required_overflow"] == "block" and ctx["share_builder_transcript"] is False,
            "Invalid context example")
    memory = p["memory"]
    require(memory["scope"] == "tenant_project" and memory["retrievable_state"] == "active"
            and memory["require_source"] is True and memory["require_expiry"] is True
            and memory["auto_activate"] is False, "Invalid lesson scope")
    verification = p["verification"]
    checks = verification["checks_by_role"]
    require(verification["require_independent_verdict"] is True
            and verification["on_missing_evidence"] == "blocked"
            and checks.keys() == roles.keys() and all(v.strip() for v in checks.values()),
            "Expected an independent check for every role")
    require(p["skills"]["auto_install"] is False and p["skills"]["examples"],
            "Missing isolated skill example")
    for skill in p["skills"]["examples"]:
        require(skill["status"] == "draft" and skill["roles"]
                and set(skill["criteria"]) <= set(workflow["criteria"]), "Invalid draft skill")
        for name in skill["roles"]:
            require(name in roles and set(skill["tools"]) <= set(roles[name]["tools"])
                    and skill["output"] == roles[name]["output"]
                    and 0 < skill["timeout_seconds"] <= roles[name]["timeout_seconds"],
                    f"Skill incompatible with role {name}")
    routing = p["routing"]
    profiles = routing["profiles"]
    require([t["id"] for t in profiles] == ["discovery", "feature", "defect"]
            and routing["default"] == "feature" and routing["unresolved_risk"] == "park"
            and profiles[2]["enabled"] is False, "Unexpected example routing")
    steps = workflow["steps"]
    ids = [next(s[k] for k in ("agent", "gate", "checkpoint") if k in s) for s in steps]
    for profile, stop, count in zip(profiles[:2], ["G1", "draft_pr_receipt"], [5, 19]):
        require(profile["source"] == "pilot_prefix" and profile["stop_after"] == stop
                and profile["roles_in_scope"] == count
                and len(set(ids[:ids.index(stop) + 1]) & roles.keys()) == count,
                f"Invalid profile boundary at {stop}")
    require(ids[ids.index("draft_pr_receipt") + 1:] == routing["observation_only"]
            == ["G4", "G5", "insights"], "Observation steps must remain separate")
    trial = p["experiments"]
    require(trial["enabled"] is False and trial["allow_external_effects"] is False
            and trial["on_inconclusive"] == "retain_baseline" and trial["wall_seconds"] > 0
            and 0 < trial["max_parallel_jobs"] <= limits["concurrent_vms"]
            and 0 < trial["budget_usd_micros"] <= limits["run_usd"] * 1_000_000,
            "Experiment outside pilot limits")
    change = p["improvement"]
    require(change["auto_activate"] is False and change["shadow_external_effects"] is False
            and change["activation_scope"] == "future_runs"
            and change["minimum_trials_per_fixture"] >= 3, "Unsafe promotion example")


def public_documents():
    for folder, dirs, files in os.walk(ROOT):
        dirs[:] = [d for d in dirs if d not in
                   {".git", ".factorium", "node_modules", "target", "vendor"}]
        for name in files:
            if name.endswith(".md"):
                yield Path(folder) / name


def check_links():
    for page in ("accounts", "ai", "development", "engineering", "github", "operations", "planning"):
        require((ROOT / "docs" / f"{page}.md").is_file(), f"Missing guide: {page}")
    readme = (ROOT / "README.md").read_text(encoding="utf-8")
    model = readme.partition("\n## Operating model\n")[2].partition("\n## ")[0]
    require(re.search(r"^```mermaid\nflowchart [^\n]+\n.+?^```$", model, re.M | re.S),
            "Missing operating model flowchart")
    diagrams = 0
    for doc in public_documents():
        body = doc.read_text(encoding="utf-8")
        diagrams += len(re.findall(r"^```mermaid$", body, re.M))
        for raw in re.findall(r"```json\n([\s\S]*?)```", body):
            json.loads(raw)
        for link in re.findall(r"\]\(([^)]+)\)", body):
            if link.startswith(("https://", "http://")):
                continue
            path, _, anchor = link.partition("#")
            dest = doc.parent / path if path else doc
            require(not Path(path).is_absolute() and dest.resolve().is_relative_to(ROOT)
                    and dest.exists(), f"Broken link {doc.name} → {link}")
            if anchor:
                headings = re.findall(r"^#+ (.+)$", dest.read_text(encoding="utf-8"), re.M)
                slugs = {re.sub(r"[^a-z0-9 -]", "", h.lower()).replace(" ", "-") for h in headings}
                require(anchor in slugs, f"Missing heading {link}")
    return diagrams


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--refresh-fixture", action="store_true",
                        help="Rewrite design/replay.json after reviewing reference changes")
    args = parser.parse_args()
    data = inspect_reference()
    check_practices()
    fixture = ROOT / "design/replay.json"
    if args.refresh_fixture:
        fixture.write_text(json.dumps(data, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    require(read_json("design/replay.json") == data, "Replay fixture differs from reference")
    diagrams = check_links()
    print(f"Handoff OK. Factorium v0.1, 8 practices. Minimal + Swiss / Vivid / light. "
          f"20 roles, 27 workflow steps, "
          f"5 checkpoints, local links and diagrams: {diagrams}.")
