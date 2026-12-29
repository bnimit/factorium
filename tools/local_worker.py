"""Only the verified offline rehearsal may use this worker."""
import base64
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path
import subprocess

import product_checks as checks
import product_runner as runner
from product_runner import require, sha
from service_trial import local_binary
from local_runtime import Worker as Worker, RUST as RUST, PG as PG

HELPER = "target/debug/examples/local_web"


def helper(mode, data):
    return subprocess.run(
        [HELPER, mode],
        input=data,
        check=True,
        capture_output=True,
        env=runner.ENV,
        timeout=5,
    ).stdout


def pinned(folder, pins):
    require(not folder.is_symlink())
    files = {}
    for name, digest in pins.items():
        f = folder / name
        require(f.resolve() == folder.resolve() / name and f.stat().st_size <= 128000)
        files[name] = f.read_bytes()
        require(sha(files[name]) == digest)
    return files


def build():
    contract = Path("fixtures/local-demo/contract.json").read_bytes()
    helper("verify", contract)
    c = json.loads(contract)
    require(c["runtime"]["toolchain"] == [runner.POLICY["image"], RUST, PG])
    require(all(runner.POLICY["browser-local-v1"][k] == v for k, v in c["web"].items()))
    source = pinned(runner.ROOT / "browser-local-v1", c["web"])
    source.update(pinned(runner.ROOT / c["profile"], c["starter"]))
    source.update(pinned(Path("fixtures/local-demo/journal"), c["files"]))
    source = runner.git_tree(source, checkout=True)
    web = {k: v for k, v in source.items() if not k.startswith("server/")}
    api = {k[7:]: v for k, v in source.items() if k.startswith("server/")}
    with ThreadPoolExecutor(2) as pool:
        binary = pool.submit(local_binary, api)
        _, assets, _ = checks.build(web)
        return dict(
            tree=sha(contract),
            assets={k: base64.b64decode(v, validate=True) for k, v in assets.items()},
            binary=binary.result(),
            migration=api["migrations/001.sql"],
        )
