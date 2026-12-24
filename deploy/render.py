"""Render one reviewed stage on stdout. Never contacts the cluster."""
import argparse
import json
import re


def render(stage, image, host):
    if stage not in ("serve", "migrate"):
        raise ValueError("unsupported pilot workload")
    if not re.fullmatch(r"[a-z0-9.-]+/[a-z0-9._/-]+@sha256:[0-9a-f]{64}", image):
        raise ValueError("a registry image pinned by SHA-256 is required")
    if (
        not re.fullmatch(
            r"(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z]{2,63}", host
        )
        or len(host) > 253
    ):
        raise ValueError("provide the database DNS name")
    serving = stage == "serve"
    name = "factorium-" + stage
    labels = {"app": name}
    docs = []

    def add(api, kind, spec):
        docs.append(
            dict(
                apiVersion=api,
                kind=kind,
                metadata=dict(name=name, namespace="factorium", labels=labels),
                spec=spec,
            )
        )

    # Enrollment metadata and catalog entries cannot expand external egress.
    dns = ["api.github.com", "api.anthropic.com", "api.openai.com"] if serving else []
    if host in {"openrouter.ai", *dns} or host.endswith(".openrouter.ai"):
        raise ValueError("database and model destinations must be separate")

    def ports(n, protocol="TCP"):
        return [dict(ports=[dict(port=str(n), protocol=protocol)])]

    outbound = [
        dict(
            toEndpoints=[
                {
                    "matchLabels": {
                        "k8s:io.kubernetes.pod.namespace": "kube-system",
                        "k8s:k8s-app": "kube-dns",
                    }
                }
            ],
            toPorts=[
                dict(
                    ports=[dict(port="53", protocol="ANY")],
                    rules=dict(dns=[dict(matchName=n) for n in [host, *dns]]),
                )
            ],
        ),
        dict(toFQDNs=[dict(matchName=host)], toPorts=ports(5432)),
    ]
    if serving:
        outbound.append(
            dict(toFQDNs=[dict(matchName=n) for n in dns], toPorts=ports(443))
        )
    inbound = (
        [
            dict(
                fromEndpoints=[
                    {
                        "matchLabels": {
                            "k8s:io.kubernetes.pod.namespace": "factorium-gateway",
                            "k8s:app": "identity-gateway",
                        }
                    }
                ],
                toPorts=ports(8080),
            )
        ]
        if serving
        else []
    )
    add(
        "cilium.io/v2",
        "CiliumNetworkPolicy",
        dict(
            endpointSelector=dict(matchLabels=labels), egress=outbound, ingress=inbound
        ),
    )
    env = dict(PILOT_MODE=stage, PILOT_DB_HOST=host, PILOT_DIR="/run/pilot")
    container = dict(
        name="pilot",
        image=image,
        args=[stage],
        env=[dict(name=k, value=v) for k, v in env.items()],
        resources=dict(
            requests=dict(cpu="100m", memory="128Mi"),
            limits=dict(cpu="1", memory="384Mi"),
        ),
        securityContext=dict(
            allowPrivilegeEscalation=False,
            readOnlyRootFilesystem=True,
            capabilities=dict(drop=["ALL"]),
        ),
        volumeMounts=[dict(name="private", mountPath="/run/pilot", readOnly=True)],
    )
    sources = [
        dict(secret=dict(name=n))
        for n in [
            "pilot-policy",
            "pilot-approval",
            "pilot-runtime" if serving else "pilot-owner",
        ]
    ]
    pod = dict(
        automountServiceAccountToken=False,
        enableServiceLinks=False,
        terminationGracePeriodSeconds=60,
        securityContext=dict(
            runAsNonRoot=True,
            runAsUser=65532,
            runAsGroup=65532,
            fsGroup=65532,
            seccompProfile=dict(type="RuntimeDefault"),
        ),
        containers=[container],
        volumes=[
            dict(name="private", projected=dict(defaultMode=0o440, sources=sources))
        ],
    )
    template = dict(metadata=dict(labels=labels), spec=pod)
    if serving:

        def probe(path):
            return dict(
                httpGet=dict(path=path, port=8080),
                timeoutSeconds=3,
                periodSeconds=10,
                failureThreshold=3,
            )

        container.update(
            readinessProbe=probe("/readyz"), livenessProbe=probe("/healthz")
        )
        selector = dict(matchLabels=labels)
        pod["topologySpreadConstraints"] = [
            dict(
                maxSkew=1,
                topologyKey="kubernetes.io/hostname",
                whenUnsatisfiable="DoNotSchedule",
                labelSelector=selector,
            )
        ]
        add(
            "apps/v1",
            "Deployment",
            dict(
                replicas=2,
                selector=selector,
                template=template,
                strategy=dict(
                    type="RollingUpdate",
                    rollingUpdate=dict(maxUnavailable=0, maxSurge=1),
                ),
            ),
        )
        add("policy/v1", "PodDisruptionBudget", dict(minAvailable=1, selector=selector))
        add(
            "v1",
            "Service",
            dict(
                type="ClusterIP",
                selector=labels,
                ports=[dict(port=8080, targetPort=8080)],
            ),
        )
    else:
        pod["restartPolicy"] = "Never"
        add(
            "batch/v1",
            "Job",
            dict(backoffLimit=0, activeDeadlineSeconds=180, template=template),
        )
    return dict(apiVersion="v1", kind="List", items=docs)


def inference_isolation():
    """Separate guardrails for an operator-managed local runtime. No workloads."""
    name = "factorium-local-inference"
    meta = dict(name=name, namespace="factorium")
    return dict(
        apiVersion="v1",
        kind="List",
        items=[
            dict(
                apiVersion="cilium.io/v2",
                kind="CiliumNetworkPolicy",
                metadata=meta,
                spec=dict(
                    endpointSelector=dict(matchLabels=dict(app=name)),
                    egressDeny=[dict(toEntities=["all"])],
                ),
            ),
            dict(
                apiVersion="v1",
                kind="ConfigMap",
                metadata=meta,
                data={"OLLAMA_NO_CLOUD": "1"},
            ),
        ],
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("stage", choices=["migrate", "serve", "inference-isolation"])
    parser.add_argument("image", nargs="?")
    parser.add_argument("host", nargs="?")
    args = parser.parse_args()
    if args.stage == "inference-isolation":
        if args.image or args.host:
            parser.error("isolation requires no workload arguments")
        result = inference_isolation()
    else:
        if not args.image or not args.host:
            parser.error("provide the workload image and database host")
        result = render(**vars(args))
    print(json.dumps(result, indent=2))
