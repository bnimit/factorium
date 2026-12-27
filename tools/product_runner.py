"""Local artifact broker for the private browser profiles. Run from the checkout root."""
import base64
from concurrent.futures import ThreadPoolExecutor
import hashlib
import io
import json
import os
from pathlib import Path
import platform
import http.client
import re
import signal
import socket
import time
from uuid import UUID, uuid4
import subprocess
import sys
import tarfile
import tempfile

ROOT = Path("fixtures/product-starters")
PINS = Path("config/product-starters.json").read_bytes()
POLICY = json.loads(PINS)
CACHE = Path(".factorium/product-cache")
ENV = {"PATH": "/usr/local/bin:/opt/homebrew/bin:/usr/bin:/bin"}


def require(value):
    if not value:
        raise ValueError("unapproved project input")


def sha(data):
    return hashlib.sha256(data).hexdigest()


def files(profile, root=ROOT):
    require(profile in ("compact", "workspace"))
    result = {}
    for part in ("web", profile):
        folder = root / part
        require(not root.is_symlink() and not folder.is_symlink())
        for name, pin in POLICY[part].items():
            path = folder / name
            require(
                not Path(name).is_absolute()
                and ".." not in Path(name).parts
                and name not in result
            )
            require(
                path.resolve() == folder.resolve() / name
                and path.is_file()
                and path.stat().st_size <= 48000
            )
            content = path.read_bytes()
            require(sha(content) == pin)
            result[name] = content
    return result


def packages(source):
    arch = {"arm64": "arm64", "aarch64": "arm64", "x86_64": "x64"}[platform.machine()]
    for name, p in json.loads(source["package-lock.json"])["packages"].items():
        if not name:
            continue
        require(p["license"] in {"MIT", "ISC", "BSD-3-Clause", "Apache-2.0"})
        require(p["resolved"].startswith("https://registry.npmjs.org/"))
        if (
            "linux" not in p.get("os", ["linux"])
            or arch not in p.get("cpu", [arch])
            or "musl" not in p.get("libc", ["musl"])
        ):
            continue
        alg, encoded = p["integrity"].split("-", 1)
        require(alg == "sha512")
        digest = base64.b64decode(encoded, validate=True).hex()
        yield (
            digest,
            Path("_cacache/content-v2/sha512") / digest[:2] / digest[2:4] / digest[4:],
        )


def browser_starter(root=ROOT):
    prefix = "browser-local-v1"
    folder = root / prefix
    require(not folder.is_symlink() and not root.is_symlink())
    files = {}
    entries = list(folder.rglob("*"))
    require(not any(p.is_symlink() for p in entries))
    names = {p.relative_to(folder).as_posix() for p in entries if p.is_file()}
    require(names == set(POLICY[prefix]))
    for name, digest in POLICY[prefix].items():
        path = folder / name
        require(path.resolve() == folder.resolve() / name and path.is_file())
        data = path.read_bytes()
        require(sha(data) == digest)
        files[name] = data
    return files


def prepare():
    # Only explicit dependency preparation may contact the registry.
    for source in (files("compact"), browser_starter()):
        prepare_cache(source)


def prepare_cache(source):
    with tempfile.TemporaryDirectory() as tmp:
        for name in ("package.json", "package-lock.json"):
            (Path(tmp) / name).write_bytes(source[name])
        arch = "arm64" if platform.machine() in ("arm64", "aarch64") else "x64"
        npm = ["npm", "--ignore-scripts", "--registry=https://registry.npmjs.org/"]
        subprocess.run(npm + ["audit"], cwd=tmp, check=True)
        subprocess.run(
            npm
            + [
                "ci",
                "--no-fund",
                "--no-audit",
                "--os=linux",
                "--cpu=" + arch,
                "--libc=musl",
                "--cache",
                str(CACHE.resolve()),
            ],
            cwd=tmp,
            check=True,
        )
    cache(source)
    print("Verified locked Linux package cache")


def cache(source):
    entries = {}
    size = 0
    for digest, name in packages(source):
        path = CACHE / name
        require(path.is_file() and path.resolve() == CACHE.resolve() / name)
        size += path.stat().st_size
        require(size <= 64000000)
        data = path.read_bytes()
        require(hashlib.sha512(data).hexdigest() == digest)
        entries["cache/" + str(name)] = data
    return entries


def canonical(data):
    return json.dumps(
        data, sort_keys=True, ensure_ascii=False, separators=(",", ":"), allow_nan=False
    ).encode()


def materialize(claim, root=ROOT):
    work = claim["input"]
    require(sha(canonical(work)) == claim["digest"])
    require(
        work.keys() - {"patch"}
        == {"starter", "profile", "image", "command", "network", "isolation", "project"}
    )
    require(work["starter"] == sha(PINS) and work["image"] == POLICY["image"])
    require(
        work["command"] == ["sh", "ci.sh"]
        and work["network"] == "none"
        and work["isolation"] == "disposable-v1"
    )
    source = files(work["profile"], root)
    payload = canonical(work["project"])
    require(len(payload) < 24576)
    source["src/project.json"] = payload
    if "patch" in work:
        if work["patch"].get("schema") == "factorium.source.v1":
            apply_source(source, work["patch"])
        else:
            integrate(source, work["patch"])
    return source


OWNED = {
    "backend": {"src/rules.mjs", "src/records.mjs", "src/examples.test.mjs"},
    "frontend": {"src/Entry.tsx"},
    "integration": {"src/main.tsx"},
}


def apply_source(source, patch):
    require(set(patch) == {"schema", "base", "graph", "files", "trace"})
    require(git_tree(source)[1] == patch["base"])
    graph = patch["graph"]
    require(
        graph["digest"]
        == sha(canonical({k: v for k, v in graph.items() if k != "digest"}))
    )
    nodes = graph["nodes"]
    require(3 <= len(nodes) <= 12 and len(set(graph["order"])) == len(nodes))
    require(set(graph["order"]) == {n["id"] for n in nodes})
    require({n["role"] for n in nodes} == set(OWNED))
    update = {}
    done = set()
    for key in graph["order"]:
        n = next(node for node in nodes if node["id"] == key)
        require(
            n["base"] == patch["base"]
            and n["gates"] == ["G1", "G2"]
            and set(n["after"]) <= done
        )
        require(n["write"] and n["checks"] and n["budget_micros"] == 0)
        done.add(key)
        for path in n["write"]:
            require(
                path not in update and path in patch["files"] and path in patch["trace"]
            )
            if n["role"] == "integration":
                require(path == "src/main.tsx" and len(done) == len(nodes))
            else:
                suffix = (
                    r"(domain|domain\.test|storage)\.mjs"
                    if n["role"] == "backend"
                    else r"View\.tsx"
                )
                require(re.fullmatch(r"src/features/[0-4]/" + suffix, path))
            trace = patch["trace"][path]
            require(
                trace["task"] == key
                and trace["role"] == n["role"]
                and trace["origin"] == "simulated_model"
            )
            require(all(str(UUID(trace[k])) == trace[k] for k in ("attempt", "run")))
            require(trace["preimage"] == sha(source.get(path, b"")))
            data = patch["files"][path].encode()
            require(0 < len(data) <= 1024 and b"\0" not in data)
            update[path] = data
    require(update.keys() == patch["files"].keys() == patch["trace"].keys())
    source.update(update)


def integrate(source, patch):
    require(
        patch.keys() == {"base", "chunks", "files"}
        and git_tree(source)[1] == patch["base"]
    )
    chunks = patch["chunks"]
    contents = patch["files"]
    require([c["role"] for c in chunks] == list(OWNED))
    require(set(contents) == set.union(*OWNED.values()))

    def stage(chunk):
        paths = OWNED[chunk["role"]]
        require(
            sorted(paths) == chunk["paths"]
            and re.fullmatch("[a-f0-9]{64}", chunk["digest"])
        )
        update = {p: contents[p].encode() for p in paths}
        require(all(0 < len(v) <= 8192 and b"\0" not in v for v in update.values()))
        # Each task receives an isolated Git checkout. Never merge worker directories.
        git_tree({**source, **update})
        return update

    with ThreadPoolExecutor(max_workers=2) as pool:
        independent = list(pool.map(stage, chunks[:2]))
    for update in independent:
        source.update(update)
    source.update(stage(chunks[2]))


# Only the reviewed shell and fixed harness run. Inputs remain data in project.json.
SCRIPT = r"""
export HOME=/tmp/home npm_config_cache=/tmp/cache GIT_CONFIG_NOSYSTEM=1
cd /tmp
tar --no-same-owner -xf -
cd app
sh ci.sh >&2
if test -f src/examples.test.mjs; then node --test src/examples.test.mjs >&2; fi
test -s dist/index.html
find dist -type f -exec sha256sum {} \; | LC_ALL=C sort | sha256sum | cut -d' ' -f1
node /tmp/storage.cjs
"""
# A disposable SQLite snapshot exercises a real disk write across independent
# containers. The separate IndexedDB migration test uses an in-memory double.
STORAGE = b"""
const fs=require('node:fs'), { DatabaseSync }=require('node:sqlite');
const {store, screens}=JSON.parse(fs.readFileSync('src/project.json'));
const file='/tmp/probe.sqlite';
const fresh=!fs.existsSync(file);
const db=new DatabaseSync(file);
if(fresh){
  db.exec('CREATE TABLE smoke (id TEXT PRIMARY KEY, screen TEXT)');
  db.prepare('INSERT INTO smoke VALUES (?,?)').run(store,screens[0].requirement);
}
if(db.prepare('SELECT screen FROM smoke WHERE id=?').get(store)?.screen!==screens[0].requirement)
  throw Error();
db.close();
console.log(fresh ? fs.readFileSync(file).toString('base64') : 'restored');
"""
DOCKER = ["docker", "--host", "unix:///var/run/docker.sock"]


def archive(entries):
    buf = io.BytesIO()
    with tarfile.open(fileobj=buf, mode="w") as tar:
        for name, data in sorted(entries.items()):
            require(not name.startswith("/") and ".." not in name.split("/"))
            item = tarfile.TarInfo(name)
            item.size = len(data)
            tar.addfile(item, io.BytesIO(data))
    return buf.getvalue()


def sandbox_limits():
    return [
        "--network=none",
        "--cap-drop=ALL",
        "--security-opt=no-new-privileges",
        "--read-only",
        "--user=65534:65534",
        "--pids-limit=96",
        "--memory=768m",
        "--memory-swap=768m",
        "--cpus=2",
        "--log-driver=none",
        "--tmpfs",
        "/tmp:rw,exec,nosuid,nodev,size=384m",
    ]


def isolated(name, entries, image, script, *, limited=False):
    command = DOCKER + [
        "run",
        "--name",
        name,
        "--rm",
        "-i",
        "--pull=never",
        *sandbox_limits(),
        "--entrypoint=/usr/bin/timeout",
        image,
        "-k",
        "1",
        "18" if limited else "45",
        "sh",
        "-ec",
        script,
    ]
    if limited:
        require(re.fullmatch(r"factorium-module-[a-f0-9]{32}", name))
        # Bound stdout inside the container. Neither application diagnostics
        # nor a generated command line is passed back to the host.
        command[-1] = (
            "( "
            + script
            + "\n) > /tmp/result && test $(wc -c </tmp/result) -le 32768 && cat /tmp/result"
        )
        try:
            return subprocess.run(
                command,
                env=ENV,
                input=archive(entries),
                stdout=subprocess.PIPE,
                stderr=subprocess.DEVNULL,
                timeout=26,
            )
        finally:
            subprocess.run(
                DOCKER + ["rm", "-f", name],
                env=ENV,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                timeout=6,
            )
    output = subprocess.run(
        command, env=ENV, input=archive(entries), capture_output=True, timeout=50
    )
    return output


def container(name, entries):
    output = isolated(name, entries, POLICY["image"], SCRIPT)
    if output.returncode:
        raise RuntimeError("isolated build failed")
    require(len(output.stdout) < 65536)
    dist, readback = output.stdout.decode("ascii").splitlines()
    return dict(dist=dist, readback=readback)


def git_tree(source, *, checkout=False):
    # Only write the broker's verified bytes. Nothing from a container enters Git.
    with tempfile.TemporaryDirectory() as tmp:
        env = dict(
            ENV,
            HOME=tmp,
            GIT_CONFIG_NOSYSTEM="1",
            GIT_AUTHOR_DATE="2000-01-01T00:00:00Z",
            GIT_COMMITTER_DATE="2000-01-01T00:00:00Z",
            GIT_AUTHOR_NAME="Factorium",
            GIT_COMMITTER_NAME="Factorium",
            GIT_AUTHOR_EMAIL="starter@example.invalid",
            GIT_COMMITTER_EMAIL="starter@example.invalid",
        )

        def git(*args):
            return subprocess.run(
                ["git", *args],
                env=env,
                cwd=tmp,
                capture_output=True,
                check=True,
                timeout=5,
            ).stdout

        git("init", "-q", "-b", "main", "--object-format=sha256", "--template=")
        for name, content in source.items():
            path = Path(tmp) / name
            path.parent.mkdir(exist_ok=True, parents=True)
            path.write_bytes(content)
            path.chmod(0o644)
        git("add", "--", ".")
        git("commit", "-qm", "Create private starter")
        git("bundle", "create", "--version=3", "source.bundle", "refs/heads/main")
        git("bundle", "verify", "source.bundle")
        if checkout:
            git(
                "clone",
                "--quiet",
                "--template=",
                "-b",
                "main",
                "source.bundle",
                "clean",
            )
            fresh = {path: (Path(tmp) / "clean" / path).read_bytes() for path in source}
            require(fresh == source)
            return fresh
        commit, tree = git("rev-parse", "HEAD", "HEAD^{tree}").decode().splitlines()
        return (
            commit,
            tree,
            base64.b64encode((Path(tmp) / "source.bundle").read_bytes()).decode(),
        )


def execute(claim, name):
    source = materialize(claim)
    generated = claim["input"].get("patch", {}).get("schema") == "factorium.source.v1"
    if generated:
        source = git_tree(source, checkout=True)
        # Candidate-authored tests are smoke checks only. Run them without
        # evaluator data, npm cache, authority or access to either build.
        tests = {
            "app/" + k: v
            for k, v in source.items()
            if k.startswith("src/features/") and k.endswith(".mjs")
        }
        smoke = isolated(
            name + "-a",
            tests,
            POLICY["image"],
            "cd /tmp; tar --no-same-owner -xf -; cd app; timeout 12 node --test src/features/*/domain.test.mjs >/dev/null 2>&1",
        )
        require(smoke.returncode == 0)
    entries = {"app/" + k: v for k, v in source.items()}
    entries.update(cache(source))
    entries["storage.cjs"] = STORAGE
    first = container(name + "-a", entries)
    snapshot = base64.b64decode(first.pop("readback"), validate=True)
    require(snapshot.startswith(b"SQLite format 3") and len(snapshot) <= 16384)
    if generated:
        fresh = git_tree(materialize(claim), checkout=True)
        require(fresh == source)
        entries.update({"app/" + k: v for k, v in fresh.items()})
    entries["probe.sqlite"] = snapshot
    second = container(name + "-b", entries)
    require(second.pop("readback") == "restored" and first == second)
    commit, tree, bundle = git_tree(source)
    require((commit, tree) == git_tree(materialize(claim))[:2])
    first.update(commit=commit, tree=tree)
    return dict(
        bundle=bundle,
        output=dict(
            **first,
            files={k: sha(v) for k, v in source.items()},
            **({"sizes": {k: len(v) for k, v in source.items()}} if generated else {}),
            input=claim["digest"],
            bundle=sha(base64.b64decode(bundle, validate=True)),
            repeat=second["dist"],
            persistence=True,
        ),
    )


def cleanup(name):
    for suffix in ("-a", "-b"):
        subprocess.run(
            DOCKER + ["rm", "-f", name + suffix],
            env=ENV,
            capture_output=True,
            timeout=6,
        )


def supervise(claim, heartbeat, observed=None):
    # The child receives no pilot assertion, deployment settings, reviewer inputs or lease.
    name = "factorium-build-" + uuid4().hex
    child = subprocess.Popen(
        [sys.executable, "-I", __file__, "execute", name],
        env=ENV,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        start_new_session=True,
    )
    data = canonical({k: claim[k] for k in ("input", "digest")})
    deadline = time.monotonic() + 115
    try:
        while True:
            try:
                raw, _ = child.communicate(data, timeout=0.6)
                require(child.returncode == 0)
                return json.loads(raw)
            except subprocess.TimeoutExpired:
                data = None
                require(time.monotonic() < deadline)
                if observed:
                    observed(child, name)
                heartbeat()
    finally:
        if child.poll() is None:
            os.killpg(child.pid, signal.SIGKILL)
            child.wait()
        cleanup(name)


def perform(call, run, observed=None):
    claim = call("claim", run=run)
    if claim["state"] == "created":
        return "created"
    attempt = dict(run=run, lease=claim["lease"])
    try:
        result = supervise(claim, lambda: call("heartbeat", **attempt), observed)
    except (ValueError, RuntimeError, OSError, subprocess.SubprocessError):
        return call("fail", **attempt)["state"]
    return call("complete", **attempt, **result)["state"]


def once(
    call,
    port,
    binary,
    observed=None,
    stop=None,
    *,
    agent=False,
    creation=False,
    trial=False,
):
    require(sum([creation, agent, trial]) <= 1)
    workflow = "creation" if creation else "agent" if agent else "product"
    if trial:
        workflow = "trial"
        creation = True
    next_job = call("next")
    if "workflow" in next_job:
        require(not (agent or creation) and next_job["workflow"] == "graph-v1")
        workflow = "graph"
    run = next_job["run"]
    if not run:
        return "idle"
    require(str(UUID(run)) == run)
    if creation:
        # A fenced lease must not close the next worker's workflow. Keep the
        # lease itself out of history and deduplicate within one lease.
        require(
            set(next_job) == {"run", "lease"}
            and str(UUID(next_job["lease"])) == next_job["lease"]
        )
        run = str(UUID(sha(canonical([run, next_job["lease"]]))[:32]))
    env = dict(ENV, FACTORIUM_TEMPORAL_PORT=str(port))
    # Private directory and a single-use socket bind a worker to this outbox ID.
    with tempfile.TemporaryDirectory(dir="/tmp") as folder, socket.socket(
        socket.AF_UNIX
    ) as server:
        address = folder + "/exchange"
        server.bind(address)
        server.listen(1)
        server.settimeout(0.5)
        deadline = time.monotonic() + 170
        worker = subprocess.Popen([binary, workflow + "-worker", run, address], env=env)
        try:
            start = subprocess.Popen(
                [binary, workflow + "-start", run], env=env, stdout=subprocess.PIPE
            )
            try:
                while True:
                    if stop and stop.is_set():
                        raise Fenced()
                    require(
                        worker.poll() is None
                        and start.poll() is None
                        and time.monotonic() < deadline
                    )
                    try:
                        conn, _ = server.accept()
                        break
                    except socket.timeout:
                        continue
                with conn:
                    conn.settimeout(3)
                    require(conn.makefile("rb").read(37) == run.encode())
                    try:

                        def monitor(child, name):
                            if stop and stop.is_set():
                                raise Fenced()
                            if observed:
                                observed(child, name)

                        state = (
                            call("dispatch", **next_job)["state"]
                            if creation
                            else call("dispatch", run=run)["state"]
                            if agent
                            else perform(call, run, monitor)
                        )
                    except Fenced:
                        state = "cancelled"
                    conn.sendall(state.encode())
                out, _ = start.communicate(timeout=12)
                require(start.returncode == 0 and out.strip() == state.encode())
                return state
            finally:
                if start.poll() is None:
                    start.kill()
                    start.wait()
        finally:
            worker.terminate()
            try:
                worker.wait(timeout=5)
            except subprocess.TimeoutExpired:
                worker.kill()
                worker.wait()


class Fenced(Exception):
    pass


def connect(port, read_token, endpoint="/v1/products/build-broker", *, timeout=3):
    def call(action, **fields):
        conn = http.client.HTTPConnection("127.0.0.1", port, timeout=timeout)
        try:
            conn.request(
                "POST",
                endpoint,
                canonical(dict(action=action, **fields)),
                {
                    "Authorization": "Bearer " + read_token(),
                    "X-Factorium": "pilot",
                    "Content-Type": "application/json",
                },
            )
            res = conn.getresponse()
            if res.status == 409:
                raise Fenced()
            if res.status != 200:
                raise RuntimeError("broker unavailable")
            return json.loads(res.read())
        finally:
            conn.close()

    return call


if __name__ == "__main__":
    if sys.argv[1:] == ["prepare"]:
        prepare()
    elif sys.argv[1:2] == ["execute"]:
        name = sys.argv[2]
        require(re.fullmatch(r"factorium-build-[0-9a-f]{32}", name))
        print(json.dumps(execute(json.load(sys.stdin), name)))
    elif sys.argv[1:] == ["agent-once"]:
        path = Path(os.environ["AGENT_ASSERTION_FILE"])
        call = connect(
            int(os.environ["PILOT_PORT"]),
            lambda: path.read_text().strip(),
            "/v1/products/agent-worker",
            timeout=110,
        )
        print(
            once(
                call,
                int(os.environ["FACTORIUM_TEMPORAL_PORT"]),
                os.environ["PRODUCT_WORKER"],
                agent=True,
            )
        )
    elif sys.argv[1:] == ["once"]:
        path = Path(os.environ["BROKER_ASSERTION_FILE"])
        call = connect(int(os.environ["PILOT_PORT"]), lambda: path.read_text().strip())
        print(
            once(
                call,
                int(os.environ["FACTORIUM_TEMPORAL_PORT"]),
                os.environ["PRODUCT_WORKER"],
            )
        )
    else:
        sys.exit("Use prepare, once or agent-once")
