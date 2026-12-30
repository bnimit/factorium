"""Package an accepted project without local state or provider information."""
import hashlib
import io
import json
from pathlib import Path
import sys
import zipfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from workspace_worker import project, sources  # noqa: E402


def bundle(tree, guide, checks=None):
    files = sources(tree)
    files.update(
        {
            "checks.json": json.dumps(checks or []).encode(),
            "workspace-test.mjs": (
                HERE.parent / "apps/console/workspace-test.mjs"
            ).read_bytes(),
            "start.py": (HERE / "workspace_start.py").read_bytes(),
            "workspace_worker.py": (HERE / "workspace_worker.py").read_bytes(),
            "local_runtime.py": (HERE / "local_runtime.py").read_bytes(),
            "project.py": Path(project.__file__).read_bytes(),
            "README.md": (
                """# Local application

Use fictional data only. Local personas do not provide authentication.

Requires Python 3.10+, Docker with a local Unix socket, Cargo and npm.
Review the project before starting. From the extracted directory, run
`python3 -I start.py prepare` once to download pinned images and dependencies.
Run `python3 -I start.py test` to build and run the client and service tests.
For the acceptance journeys, install Chrome and run
`npm install --prefix .qa --ignore-scripts playwright-core@1.66.1`.
Then run `NODE_PATH="$PWD/.qa/node_modules" python3 -I start.py journeys`.
These checks run on a temporary database.
Run `python3 -I start.py run` to open the private link printed by the launcher.
Use Ctrl+C to close the session. Each session lasts up to 15 minutes.
Keep .data private. Stop before copying .data for backup. Restore the matching
folder and original project together to recover. This export contains no records.
See server/migrations for database setup and server/src/app.rs for the API.

## Using the app

"""
                + guide
                + "\n"
            ).encode(),
        }
    )
    files["manifest.json"] = json.dumps(
        {k: hashlib.sha256(v).hexdigest() for k, v in files.items()}, sort_keys=True
    ).encode()
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w") as z:
        for k, v in sorted(files.items()):
            z.writestr(zipfile.ZipInfo(k), v, zipfile.ZIP_DEFLATED)
    return out.getvalue()


if __name__ == "__main__":
    doc = json.load(sys.stdin)
    sys.stdout.buffer.write(bundle(doc["files"], doc["guide"], doc["checks"]))
