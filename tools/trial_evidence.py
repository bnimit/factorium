"""Offline validation of a private browser handoff. No deployment authority."""
import json
import re
from pathlib import Path

import verify_product as archive
from verify_product import canonical, require, sha


def digest(s):
    return isinstance(s, str) and re.fullmatch("[a-f0-9]{64}", s) is not None


def pin(value):
    return sha(canonical(value))


def inspect(raw, expected, tree, acceptance, key):
    import author_worker

    require(len(raw) <= 400000 and sha(raw) == expected)
    owned = {
        path: role for role, paths in author_worker.PATHS.items() for path in paths
    }
    static = {
        "ci.sh",
        "imports.mjs",
        "index.html",
        "package.json",
        "package-lock.json",
        "tsconfig.json",
    }
    support = {
        "manifest.sig",
        "manifest.json",
        "README.md",
        "LICENSE",
        "DEPENDENCIES.json",
        "serve.mjs",
    }
    files = archive.unpack(
        raw, support | {"app/" + p for p in static | set(owned) | {"src/records.mjs"}}
    )
    require(support.issubset(files))
    body = files["manifest.json"]
    signer = archive.verify_signature(key, body, files["manifest.sig"])
    m = json.loads(body, object_pairs_hook=archive.unique)
    require(
        canonical(m) == body
        and set(m)
        == set(
            "schema origin receipt key source tree distribution recipe provenance verification files".split()
        )
    )
    require(
        m["schema"] == "trial.browser.v2"
        and m["origin"] == "offline_control"
        and signer == m["key"]
    )
    require(
        m["tree"] == tree
        and m["receipt"] == acceptance
        and all(
            digest(m[k])
            for k in ("source", "distribution", "verification", "receipt", "tree")
        )
    )
    require(
        m["files"]
        == {
            k: sha(v)
            for k, v in files.items()
            if k not in ("manifest.sig", "manifest.json")
        }
    )
    require(
        files["serve.mjs"] == Path("fixtures/creator-handoff/serve.mjs").read_bytes()
    )
    source = archive.sources_of(files)
    starter = author_worker.trial_starter(m["recipe"])
    require(
        set(source) == set(starter) | set(owned)
        and pin(author_worker.inventory(source)) == tree
    )
    require(all(source[k] == v for k, v in starter.items() if k not in owned))
    require(set(m["provenance"]) == set(owned))
    for path, role in owned.items():
        record = m["provenance"][path]
        require(
            set(record) == {"kind", "role", "receipt"}
            and record["role"] == role
            and record["kind"] in ("generated", "repaired")
            and digest(record["receipt"])
        )
    return files, m


def reproduce(raw, expected, tree, acceptance, key, replay):
    import author_worker
    import product_checks as qa

    files, m = inspect(raw, expected, tree, acceptance, key)
    require(isinstance(replay, list) and len(replay) == 2)
    first, last = replay
    for i, s in enumerate(replay, 1):
        require(
            s["schema"] == "trial.snapshot.v2"
            and s["revision"] == i
            and s["digest"] == pin({k: v for k, v in s.items() if k != "digest"})
        )
        require(
            1 <= len(s["inputs"]) <= 8
            and all(isinstance(v, str) and len(v.encode()) <= 256 for v in s["inputs"])
        )
    require(
        first["digest"] == last["parent"]
        and last["digest"] == acceptance
        and last["tree"] == tree
        and first["tree"] != tree
        and last["distribution"] == m["distribution"]
    )
    actual, assets = author_worker.run_source(archive.sources_of(files))
    rows = qa.browser_script(
        "trial-observer.mjs",
        dict(
            assets=assets, prior=assets, prefix=first["inputs"], inputs=last["inputs"]
        ),
    )
    require(
        len(rows) == 2
        and all(
            r["clean"]
            and r["local"]
            and r["accessible"]
            and r["fits"]
            and len(r["values"]) == len(last["inputs"])
            and r["before"] == r["migrated"] == first["output"]
            and r["storage"]
            and r["storage"] == rows[0]["storage"]
            and r["values"][-1] == r["restored"] == r["reopened"] == last["output"]
            for r in rows
        )
    )
    return dict(
        archive=expected,
        manifest=sha(files["manifest.json"]),
        receipt=acceptance,
        tree=tree,
        distribution=actual,
        identical=actual == m["distribution"],
        replay="passed",
        independent="pending",
    )


def main():
    import argparse

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("--sha256", required=True)
    parser.add_argument("--tree", required=True)
    parser.add_argument("--receipt", required=True)
    parser.add_argument("--public-key", type=Path, required=True)
    parser.add_argument("--replay", type=Path)
    parser.add_argument("--extract", type=Path)
    args = parser.parse_args()
    require(args.archive.stat().st_size <= 400000)
    params = (
        args.archive.read_bytes(),
        args.sha256,
        args.tree,
        args.receipt,
        args.public_key,
    )
    files, _ = inspect(*params)
    if args.replay:
        require(args.replay.stat().st_size <= 32000)
        result = reproduce(
            *params,
            json.loads(args.replay.read_bytes(), object_pairs_hook=archive.unique),
        )
        print(json.dumps(result, sort_keys=True))
        require(result["identical"])
    if args.extract:
        args.extract.mkdir(mode=0o700, exist_ok=False)
        for name, data in files.items():
            path = args.extract / name
            path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
            with path.open("xb") as stream:
                stream.write(data)
    if not args.replay:
        print(
            "Manifest and accepted source verified. Rebuild and independent reproduction pending."
        )


if __name__ == "__main__":
    main()


def check_product_turns(draft):
    """Recompute a planning chain independently from the stored encrypted revision."""
    from trial_cohort import journey_slots

    local = draft["local"]
    catalog = json.loads(Path("config/local-responses.json").read_text())
    roles = {
        r["id"]: r["version"]
        for r in json.loads(Path("config/agents.json").read_text())["agents"]
    }
    require(
        local["guidance"]
        == dict(pack=catalog["guidance"], digest=pin(catalog["guidance"]))
    )
    require(draft["origin"] == "simulated" and draft["dispatch"] is False)
    slots = journey_slots("local-web-v1", bool(local.get("feedback")), True, [])
    turns = local["turns"]
    require(len(turns) == slots.index(("code", "backend", 1)))
    require(local["phase"] == "ready" and not local["superseded"])
    require(
        all(
            isinstance(local.get(k), dict)
            for k in ("g1", "g2", "execution", "inputs", "admission")
        )
    )
    head = pin(
        [
            local["owner"],
            draft["product"],
            draft["run"],
            draft["revision"],
            draft["note"],
        ]
    )
    require(head == local["intent"] and local["scope"]["intent"] == head)
    require(
        draft["note"].lower().strip().rstrip(".!?")
        in [s.lower() for s in catalog[local["kind"]]["notes"]]
    )
    design = draft["design"]
    require(
        design["digest"] == pin(design["subject"]) and design["state"] == "reviewed"
    )
    require(
        local["scope"]["digest"]
        == pin({k: v for k, v in local["scope"].items() if k != "digest"})
    )
    seen = set()
    for receipt, (stage, actor, ordinal) in zip(turns, slots):
        subject = receipt["subject"]
        context = subject["scope"]
        variant = (
            "alternate"
            if actor == "intake"
            and draft["requested"] == "local_history"
            and local["kind"] == "journal"
            else "standard"
        )
        reply = catalog[local["kind"]]["alternate" if variant == "alternate" else actor]
        require(digest(context["input"]) and context["input"] not in seen)
        planned = actor in ("lead", "design")
        revised = ordinal == 2
        prior_design = (
            pin(local["previous"])
            if revised
            else design["digest"]
            if actor == "lead"
            else None
        )
        previous_review = (
            local.get("previous_review")
            if revised
            else design["engineering"]
            if actor == "lead"
            else None
        )
        require(
            context["input"]
            == pin(
                [
                    local["intent"],
                    head,
                    local["guidance"],
                    None,
                    local["amount"] if actor != "intake" else None,
                    local["skipped"] if actor != "intake" else None,
                    local["g1"] if planned else None,
                    local["admission"] if planned else None,
                    local.get("feedback") if actor == "lead" or revised else None,
                    prior_design,
                    previous_review,
                ]
            )
        )
        if actor == "lead":
            require(design["subject"]["parent"] == head)
        seen.add(context["input"])
        require(
            context
            == dict(
                project=draft["product"],
                run=draft["run"],
                revision=draft["revision"],
                actor=actor,
                stage=stage,
                ordinal=ordinal,
                until=local["until"],
                parent=head,
                prompt=local["routes"]["prompts"][actor],
                input=context["input"],
            )
        )
        require(
            subject
            == dict(
                schema="product.turn.v1",
                scope=context,
                role_version=roles[actor],
                profile="local-web-v1",
                model="offline-fixture",
                files=[],
                maximum=0,
                origin="simulated",
                catalog=pin(catalog),
                scenario=local["kind"],
                variant=variant,
            )
        )
        require(receipt == dict(subject=subject, body=pin(subject), output=pin(reply)))
        head = pin(receipt)
    require(head == local["head"] and local["quote"]["remaining"] == 23 - len(turns))
    contract = local["contract"]
    require(
        head == contract["parent"]
        and contract["digest"]
        == pin({k: v for k, v in contract.items() if k != "digest"})
    )
    require(
        contract["scope"] == local["scope"]
        and contract["design"] == draft["design"]["digest"]
    )
    require(contract["engineering"]["actor"] != contract["approval"]["actor"])
    require(
        contract["approval"]["digest"]
        == contract["engineering"]["digest"]
        == contract["design"]
    )

    require(
        contract["approval"] == design["creator"]
        and contract["engineering"] == design["engineering"]
        and design["engineering"]["approve"] is True
    )
    require(
        contract["scope_approval"] == local["g1"]
        and contract["admission"] == local["admission"]
    )
    owner = design["creator"]["actor"]
    g1, g2, admission, execution = (
        local[k] for k in ("g1", "g2", "admission", "execution")
    )
    require(
        g1["subject"] == local["scope"]["digest"]
        and g1["parent"] == admission["parent"] == pin(turns[4])
    )
    require(
        admission["subject"]
        == pin([g1, local["guidance"], dict(local["quote"], completed=5, remaining=18)])
    )
    require(
        g2["subject"] == contract["digest"]
        and execution["subject"] == pin(g2)
        and execution["parent"] == g2["parent"] == head
    )
    require(
        g1["revision"]
        < admission["revision"]
        < g2["revision"]
        < execution["revision"]
        <= draft["seq"]
    )
    require(
        all(decision["actor"] == owner for decision in [g1, admission, g2, execution])
    )
    require(
        local["inputs"]
        == {
            role: dict(
                contract=contract["digest"],
                approval=execution,
                files=contract["owners"][role],
                after=["backend", "frontend"] if role == "integration" else [],
            )
            for role in ("frontend", "backend", "integration")
        }
    )


def local_evidence(record, expected):
    """Offline consistency only. No local record grants live trial authority."""
    require(pin(record) == expected and record.get("profile") == "offline")
    try:
        _local_chain(record)
    except (TypeError, KeyError, IndexError, AttributeError) as err:
        raise ValueError("Incomplete local evidence") from err
    return "offline_verified"


def _local_chain(record):
    import local_join
    from visual_checks import critique

    draft = record["draft"]
    check_product_turns(draft)
    local = draft["local"]
    events = record["events"]
    require([e["seq"] for e in events] == list(range(1, draft["seq"] + 1)))
    require(all(e["origin"] == "simulated" and digest(e["decision"]) for e in events))
    actions = iter(e["action"] for e in events)
    require(
        all(
            action in actions
            for action in (
                "confirm_scope",
                "approve_design",
                "engineering_review",
                "authorize_handoff",
                "build_local",
                "local_qa",
                "local_critique",
                "accept_local",
                "request_tags",
                "local_qa",
                "local_critique",
                "accept_tags",
                "restore_local",
                "restore_local",
                "export_local",
            )
        )
    )
    parent, child = local["recovery"], local["accepted"]
    for schema, version in enumerate((parent, child), 1):
        proof = version["proof"]
        job = version["source"]
        assembly = proof["assembly"]
        require(
            job["product"] == draft["product"]
            and job["run"] == draft["run"]
            and job["contract"] == local["contract"]["digest"]
            and job["execution"] == pin(local["execution"])
            and job["design"] == draft["design"]["digest"]
            and job["recipe"]["kind"] == "journal"
            and job["recipe"].get("tags", False) == (schema == 2)
        )
        starter, owned = local_join.sources(job)
        require(
            assembly["job"] == job
            and assembly["passed"] is True
            and pin(assembly) == version["seal"]
        )
        require(
            version["job"] == job["id"]
            and digest(assembly["binary"])
            and digest(assembly["assets"])
        )
        for role in ("frontend", "backend"):
            require(
                assembly["lanes"][role]
                == dict(
                    parent=job["id"],
                    interface=job["interface"],
                    files=job["files"][role],
                    passed=True,
                )
            )
        observed = proof["observation"]
        require(
            pin(observed) == version["qa"]
            and observed["failure"] == "pass"
            and observed["seal"] == version["seal"]
            and digest(observed["environment"])
        )
        policy = json.loads(Path("config/local-quality.json").read_text())
        frames = observed["frames"]
        expected = {(w, s) for w, h in policy["viewports"] for s in policy["states"]}
        require(
            len(frames) == len(expected) and {(f[0], f[1]) for f in frames} == expected
        )
        require(all(digest(r) and digest(a) and a != r for w, s, r, a in frames))
        require(
            all(
                0 < observed["metrics"][k] <= limit
                for k, limit in policy["limits"].items()
            )
        )
        verdict = proof["critique"]
        require(
            verdict == critique(job, observed, version)
            and pin(verdict) == version["review"]
            and all(v[0] is True for v in verdict["checks"].values())
        )
        service = proof["service"]
        require(
            service["schema"] == schema
            and service["invalid"] == 422
            and service["conflict"] == [200, 409]
            and digest(service["api"])
            and digest(service["stored"])
        )
    require(
        child["source"]["parent"] == parent["seal"]
        and child["source"]["operation"] == "request_tags"
    )
    package = record["package"]
    tree = pin({p: sha(b) for p, b in (starter | owned).items()})
    require(
        package["seal"] == child["seal"]
        and package["tree"] == tree
        and package["digest"] == local["delivery"]
        and digest(local["delivery"])
    )
    from replay_local import check_report

    receipt = package["receipt"]
    require(
        receipt
        == dict(
            schema="local.export.v1",
            profile="offline",
            archive=local["delivery"],
            tree=tree,
            seal=child["seal"],
            bytes=package["bytes"],
            manifest=receipt["manifest"],
        )
        and digest(receipt["manifest"])
        and isinstance(receipt["bytes"], int)
        and 1024 < receipt["bytes"] <= 400000
        and pin(receipt) == package["receipt_digest"]
    )
    check_report(receipt, record["replay"], record["replay_digest"])
