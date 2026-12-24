"""Review and export the fixed private booking trial after independent checks."""
import argparse
import json
from pathlib import Path

import product_runner as runner
import service_trial as trial
import verify_product as v


def review():
    snapshot = trial.source()
    dist = trial.trial(snapshot=snapshot)
    tree = runner.git_tree(snapshot)[1]
    receipt = v.sha(
        runner.canonical(
            ["booking-service.v1", tree, dist, "race-isolation-restore.v1"]
        )
    )
    return snapshot, ".".join((receipt, tree, dist))


def export(snapshot, pin, accepted):
    v.require(pin == accepted)
    receipt, tree, dist = pin.split(".")
    packages = json.loads(snapshot["package-lock.json"])["packages"]
    inventory = [
        dict(path=name, **{k: item[k] for k in ("version", "license", "integrity")})
        for name, item in packages.items()
        if name
    ]
    files = {"app/" + k: b for k, b in snapshot.items()}
    files.update(
        {
            "LICENSE": b"Private-use terms\nRun, study and modify privately with the owner's permission. No warranty. Dependencies retain the licenses in DEPENDENCIES.json. No images or binaries are distributed.\n",
            "DEPENDENCIES.json": runner.canonical(inventory),
            "README.md": b"""# Private booking trial

Use an isolated Linux test environment with no published ports, host secrets or shared database. Check app/service/images.json for pinned Node, Rust and PostgreSQL images. The API uses the Rust standard library and psql. The client uses Node 22.24.0 and npm. On an approved connected machine prepare the locked npm cache in app with npm ci --ignore-scripts --no-audit --no-fund. Copy that cache to the isolated builder and set npm_config_cache. Run sh verify.sh with those tools installed, or run each build step in its corresponding image from app. See GUIDE.md to run the result. The nested README and IndexedDB files refer only to the starter.
""",
            "verify.sh": b"""#!/bin/sh
set -eu
cd app
sh ci.sh
rustc --edition=2024 -C strip=symbols service/main.rs -o api
""",
            "GUIDE.md": b"""# First run

Create an empty PostgreSQL database trial on internal host db. Create login roles red and blue with distinct random passwords using a secure local console. Require password authentication from api. As database owner run psql -X -v ON_ERROR_STOP=1 -d trial -f app/service/001.sql once. It creates the schema and upgrades existing rows to revision 1.

On internal host api, use a new private working directory with mode 0600 files red and blue holding just the respective password without a newline. Put two fresh random tokens in tokens, one per line in that order. Run the built api as an unprivileged process with psql on PATH. Use a private same-origin proxy to serve app/dist and forward /slot unchanged to api port 8080. Enter a trial token and choose My slots. The count starts at zero.

Use a disposable HTTP test client to POST /slot twice concurrently with the red token. Expect one 200 and one 409. Book once as blue. With a temporary copy of tokens on the internal test client, run node app/service/check.mjs from that private directory. It expects one booking for each tenant and rejects an invalid token. Destroy all test secrets and environments when done.

## Restore

Only with separate data authorization, use pg_dump -Fc -f backup trial before upgrading. Keep backups private and separate. Recreate roles on a clean isolated cluster, create a fresh trial database and run pg_restore --exit-on-error -d trial backup. Use matching API and client versions, verify row counts and role separation, and retain the original until checks pass.
""",
            "ARCHITECTURE.md": b"""# API

React calls GET /slot for the current tenant count. POST /slot books slot 9 and returns 9 or HTTP 409 on duplicate. Use the Authorization header with Bearer and a trial token. Missing or invalid credentials return 401. The Rust API runs fixed psql queries. PostgreSQL row policies scope each login to its own bookings.
""",
            "RELEASE.md": b"# Booking trial\n\nOne fixed slot per identity. Local HTTP demonstration only. No production authentication, public service, personal records, credentials or backups are included.\n",
            "AGENTS.md": b"# Contributor checks\n\nFollow README.md then GUIDE.md on a disposable network. Preserve row policies and uniqueness. Rehearse failed upgrades and restore on copies. Review data access and release permissions separately before any changes.\n",
            "TRACE.json": runner.canonical(
                dict(
                    slot=[
                        "src/main.tsx",
                        "service/main.rs",
                        "service/001.sql",
                        "service/check.mjs",
                    ]
                )
            ),
        }
    )
    files["manifest.json"] = runner.canonical(
        dict(
            schema="booking-service.v1",
            tree=tree,
            distribution=dist,
            receipt=receipt,
            files={k: v.sha(b) for k, b in files.items()},
        )
    )
    raw = v.pack(files)
    v.verify(raw, v.sha(raw), pin)
    return raw


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--accept")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    if bool(args.accept) != bool(args.output):
        parser.error("Supply both --accept and --output to save a reviewed trial")
    snapshot, pin = review()
    print("Acceptance pin", pin)
    if args.accept:
        raw = export(snapshot, pin, args.accept)
        with args.output.open("xb") as output:
            output.write(raw)
        print("Archive SHA-256", v.sha(raw))
