"""Portable entry point included with each project."""
import fcntl
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import sys

ROOT = Path(__file__).resolve().parent


def launch():
    os.chdir(ROOT)
    os.umask(0o077)
    manifest = json.loads(Path("manifest.json").read_bytes())
    files = {}
    for path, checksum in manifest.items():
        item = Path(path)
        if (
            not item.is_file()
            or item.resolve() != ROOT / path
            or not item.resolve().is_relative_to(ROOT)
        ):
            raise ValueError("Unexpected project path")
        content = item.read_bytes()
        if hashlib.sha256(content).hexdigest() != checksum:
            raise ValueError("Changed project file " + path)
        if path.startswith(("src/", "server/")) or path in (
            "package.json",
            "package-lock.json",
            "index.html",
            "tsconfig.json",
        ):
            files[path] = content
    sys.path.insert(0, str(ROOT))
    from workspace_worker import project, build, running

    mode = sys.argv[1]
    deps = Path(sys.argv[2]).resolve() if len(sys.argv) == 3 else ROOT / ".dependencies"
    if mode == "prepare" and len(sys.argv) == 2:
        deps.mkdir(exist_ok=True)
        for image in (project.NODE, project.RUST, project.PG):
            subprocess.run(["docker", "pull", image], check=True)
        subprocess.run(
            [
                "cargo",
                "vendor",
                "--locked",
                "--versioned-dirs",
                "--manifest-path",
                "server/Cargo.toml",
                str(deps / "local-vendor"),
            ],
            check=True,
        )
        arch = "arm64" if platform.machine() in ("arm64", "aarch64") else "x64"
        subprocess.run(
            [
                "npm",
                "ci",
                "--ignore-scripts",
                "--no-audit",
                "--no-fund",
                "--os=linux",
                "--cpu=" + arch,
                "--libc=musl",
                "--cache",
                str(deps / "product-cache"),
            ],
            check=True,
        )
        return
    if mode not in ("test", "run", "journeys"):
        raise ValueError("Choose prepare, test or run")
    tree = project.digest(Path("manifest.json").read_bytes())
    package = build(files, deps)
    if mode == "journeys":
        from workspace_worker import browser

        with running(package, []) as app:
            checks = json.loads(Path("checks.json").read_bytes())
            report = browser(app, {"tree": tree, "checks": checks})
            if not checks or report.get("completed") != len(checks):
                raise ValueError("Acceptance journey failed")
            print("Acceptance journeys passed", len(checks))
        return
    project.DATA.mkdir(mode=0o700, exist_ok=True)
    with (project.DATA / "lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        rows = project.read(project.STORE, tree) if project.STORE.exists() else []
        with running(package, rows) as app:
            if mode == "run":
                project.serve(app, tree)
            else:
                print("Client, service and database readiness passed")


if __name__ == "__main__":
    try:
        launch()
    except KeyboardInterrupt:
        pass
