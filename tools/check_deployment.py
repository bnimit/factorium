"""Structural checks for the rendered release. No cluster credentials needed."""
import json
import runpy
import subprocess
import sys
from pathlib import Path


def render(image, host, stage="serve", success=True):
    process = subprocess.run(
        [sys.executable, "deploy/render.py", stage, image, host], capture_output=True
    )
    if not success:
        assert process.returncode != 0 and not process.stdout
        return
    assert process.returncode == 0, process.stderr
    data = json.loads(process.stdout)
    assert data["kind"] == "List"
    return {obj["kind"]: obj for obj in data["items"]}


dockerfile = Path("Dockerfile").read_text()
context = set(Path(".dockerignore").read_text().splitlines())
# The source admission check embeds these fingerprints in the release binary.
assert "!config/author-fixtures.sha256" in context
for asset in ("products.js", "products.css"):
    assert f"apps/console/dist/{asset}" in dockerfile
    assert f"!apps/console/dist/{asset}" in context
assert "/opt/factorium/" in dockerfile

# The pilot embeds the portable export templates at compile time.
builder = dockerfile.split("RUN cargo build", 1)[0].splitlines()
for directory in ("fixtures/product-starters", "fixtures/creator-handoff"):
    assert f"COPY {directory} {directory}" in builder, directory
for directory, assets in {
    "fixtures/product-starters/browser-records-v2": ("src/records.mjs",),
    "fixtures/product-starters/browser-local-v1": (
        "ci.sh",
        "imports.mjs",
        "index.html",
        "package.json",
        "package-lock.json",
        "tsconfig.json",
    ),
    "fixtures/creator-handoff": (
        "README.md",
        "GUIDE.md",
        "ARCHITECTURE.md",
        "verify.sh",
        "serve.mjs",
        "replay.mjs",
    ),
}.items():
    for asset in assets:
        path = Path(directory, asset)
        assert path.is_file() and f"!{path.as_posix()}" in context, path

image = "registry.example.org/factorium@sha256:" + "d" * 64
db = "db.example.org"
render("registry.example.org/factorium:latest", db, success=False)
render(image, "*.example.org", success=False)
render(image, "localhost", success=False)
render(image, db, stage="evaluate", success=False)
try:
    runpy.run_path("deploy/render.py")["render"]("evaluate", image, db)
except ValueError as error:
    assert str(error) == "unsupported pilot workload"
else:
    raise AssertionError("Unexpected evaluation workload")
render(image, "openrouter.ai", success=False)
for mode, kind in [("serve", "Deployment"), ("migrate", "Job")]:
    docs = render(image, db, mode)
    assert "Secret" not in docs and "Ingress" not in docs
    pod = docs[kind]["spec"]["template"]["spec"]
    assert "PILOT_EVALUATION" not in str(pod)
    assert not pod["automountServiceAccountToken"]
    assert pod["securityContext"]["runAsNonRoot"]
    app = pod["containers"][0]
    assert app["args"] == [mode] and app["image"] == image
    security = app["securityContext"]
    assert (
        security["readOnlyRootFilesystem"] and not security["allowPrivilegeEscalation"]
    )
    assert security["capabilities"]["drop"] == ["ALL"]
    assert app["volumeMounts"][0]["readOnly"]
    sources = str(pod["volumes"])
    policy = str(docs["CiliumNetworkPolicy"])
    assert "openrouter.ai" not in policy
    targets = {
        item["matchName"]
        for rule in docs["CiliumNetworkPolicy"]["spec"]["egress"]
        for item in rule.get("toFQDNs", [])
    }
    assert targets == (
        {db, "api.openai.com", "api.anthropic.com", "api.github.com"}
        if mode == "serve"
        else {db}
    )
    assert db in policy and "0.0.0.0" not in policy
    if mode == "serve":
        assert "pilot-runtime" in sources and "pilot-owner" not in sources
        assert (
            "api.github.com" in policy
            and "api.anthropic.com" in policy
            and "api.openai.com" in policy
        )
        assert app["readinessProbe"] and app["livenessProbe"]
        assert docs["Service"]["spec"]["type"] == "ClusterIP"
        assert (
            docs["Deployment"]["spec"]["replicas"] >= 2
            and "PodDisruptionBudget" in docs
        )
    else:
        assert "pilot-owner" in sources and "pilot-runtime" not in sources
        assert "api.github.com" not in policy and "Service" not in docs
        assert not docs["Job"]["spec"]["backoffLimit"]
isolation = json.loads(
    subprocess.check_output([sys.executable, "deploy/render.py", "inference-isolation"])
)
policy, settings = isolation["items"]
assert policy["kind"] == "CiliumNetworkPolicy" and policy["spec"]["egressDeny"] == [
    {"toEntities": ["all"]}
]
assert policy["spec"]["endpointSelector"]["matchLabels"] == {
    "app": "factorium-local-inference"
}
assert settings["kind"] == "ConfigMap" and settings["data"] == {"OLLAMA_NO_CLOUD": "1"}
print("PASS isolated migration, runtime, image, network and pod controls")
