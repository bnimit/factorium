# Operating the pilot

The [pilot console](../crates/pilot/web/index.html) is embedded in the Rust pilot at `/`. Serve it at a dedicated gateway origin. The debug build labels its local data Simulation. The release build labels authorized traffic Live pilot. The existing React orchestration console continues to use the original fixture workflow. The basic pilot assigns issue discovery to Intake and Feasibility. The opt-in [engineering pilot](engineering.md) also supports Product planning and Backend changes. [AI settings](ai.md) can enable reviewed synthetic tests for the entire catalog.

The optional [discovery queue](ai.md#review-one-discovery-request) accepts a selected excerpt independently of GitHub. Its review screen and API are separate from issue review. A discovery request shares the project budget and Intake analyst limit with other work. Check both queues when investigating a charge.

## Release and infrastructure

Build the console with `npm --prefix apps/console ci` and `npm --prefix apps/console run build` before building the container. The image includes the [workspace bundle](products.md) under `/opt/factorium/`.

The [Dockerfile](../Dockerfile) builds only the release pilot. The [build workflow](../.github/workflows/build.yml) checks documentation, deployment structure and TypeScript, then uploads the Linux amd64 image, offline console preview and checksums for 14 days. Extract the Actions artifact, run `shasum -a 256 -c SHA256SUMS`, and unpack `factorium-console-preview.tar.gz` in an empty directory. Open `index.html` for the 20-agent simulation. The separate `factorium-pilot-linux-amd64.tar.gz` is a Docker image archive for the review service. There is no deployment or registry push. Verify the workflow commit and provenance separately before promoting. The [renderer](../deploy/render.py) targets an existing two-node or larger Kubernetes cluster with Cilium DNS policies. This is an infrastructure choice for portability. Cloud account, managed PostgreSQL, backups, identity gateway and regional data residency still require operator provisioning.

1. Obtain written scope, issue consent, provider region and retention review, budget, identities, on-call and restore owner. Use the [Kubernetes security checklist](https://kubernetes.io/docs/concepts/security/security-checklist/) and [REST security guidance](https://cheatsheetseries.owasp.org/cheatsheets/REST_Security_Cheat_Sheet.html). Require private transport with encryption between gateway and pods, HTTPS at ingress, a dedicated restricted `factorium` namespace with default deny, Cilium enforcement, DNS via kube-dns, encrypted secrets, workload admission and no other additive network grants. Validate DNS, database and provider egress from the actual cluster. FQDN policies resolve to IPs, so use a controlled egress proxy or equivalent network control where shared IPs are unacceptable.
2. Provision a private TLS PostgreSQL database named `factorium`, hostname matching the CA certificate, port 5432. The login `pilot_owner` owns the schema, `pilot_api` is runtime only. Revoke public CREATE. Configure HA, encrypted PITR and a separately administered append-only audit sink. Prove restoration to an isolated network before admitting traffic. The deployed database needs independent audit export. The local simulation does not provide this.
3. Inject four distinct Kubernetes Secrets from the approved secret manager. Use `pilot-policy` for `policy.json`, `identity.pub` (RSA public PEM) and `db.crt` (PostgreSQL root CA). An independent reviewer supplies `pilot-approval` with `approval.sha256`, the lowercase SHA-256 of the exact policy bytes followed by the exact public PEM bytes. Only that reviewer can replace it. This checksum depends on separation of privileges. Protect the CA and hostname through deployment review. `pilot-owner` holds the owner's `db.password`. During [direct key conversion](ai.md#upgrade-an-existing-pilot) only, provide the matching `settings.key` to the isolated migration job and remove it immediately afterwards. `pilot-runtime` holds its separate `db.password`, `github.pem` for issue access and `settings.key` for encrypted key entry. For the optional [connection vault](ai.md#enable-the-vault), mount the versioned key files on runtime replicas only and configure the origin and active key version in the reviewed deployment. Existing `anthropic.key` and `openai.key` mounts are optional initial values. Prevent duplicate projected filenames. Never put these in Git, browser storage, logs or CI. Restart pods on rotation.
4. Create policy JSON using the fields below. All values are fictitious and intentionally unusable. Replace each field, pin a supported model snapshot, verify rates and configure an independent vendor limit. Remove unused tariffs. The issuer must provide distinct subjects. Reject overlapping roles. The gateway in namespace `factorium-gateway` labelled `app=identity-gateway` must strip client authorization, require same-origin requests and MFA, inject a short RS256 bearer with matching `iss`, `aud`, `tenant`, `sub`, `iat`, `exp`, `amr` containing `mfa` and `auth_time` within 300 seconds. Require fresh authentication after expiry. Rate-limit and log status, request ID and latency only. Never cache responses. Exclude probes from public routing.

```json
{
  "tenant":"example","project":"widgets","owner":"project-owner","on_call":"ops","region":"example",
  "issuer":"https://id.example.invalid","audience":"pilot","operator":"requester","reviewer":"approver","admin":"controller",
  "app_id":0,"installation":0,"repository":0,"name":"example/widgets","issue":0,"share_body":false,"allow_agent_tests":false,"cap_micros":0,
  "tariffs":[
    {"provider":"anthropic","model":"claude-test","input_micros_per_million":0,"output_micros_per_million":0},
    {"provider":"openai","model":"gpt-test","input_micros_per_million":0,"output_micros_per_million":0}
  ]
}
```

### Build and stage locally

```sh
cargo build --release --locked -p factorium-pilot
cargo clippy --release --locked -p factorium-pilot -- -D warnings
python3 tools/check_deployment.py
docker build --tag factorium-pilot:local .
python3 deploy/render.py migrate "$IMAGE_BY_DIGEST" "$DB_HOST" > /tmp/factorium-migrate.json
python3 deploy/render.py serve "$IMAGE_BY_DIGEST" "$DB_HOST" > /tmp/factorium-serve.json
```

Review both outputs and server-side dry runs against the target cluster before applying. Install network rules first. Run the migration Job once and wait for success before the Deployment. Archive and retire the completed Job before another migration. Fail the rollout on readiness errors, unexpected egress, audit lag or stale reservations. Verify `/healthz` and `/readyz` privately. Run one reviewed title-only assignment per approved provider. Compare provider IDs, actual usage, holds and audit records. Stop for any disparity. For rollback, stop new sends, block model egress independently, drain pods, record all outstanding holds and restore the previous compatible signed image and reviewed policy through migration. Keep the ledger intact. Never replay external dispatches after a restore.

## Issue review API

Use one independently provisioned PostgreSQL database per pilot. The runtime role `pilot_api` must have no memberships, database ownership, CREATE, superuser or bypass privileges. The [migration](../crates/pilot/schema.sql) grants column-level access and insert-only audit access. Its separate owner runs `factorium-pilot migrate`. Reapplying an unchanged policy is safe. The policy hash covers the public identity key and every policy field. A change invalidates outstanding reviews and fences old servers. Changing tenant or project requires a new database. A stopped project stays stopped.

Use a dedicated [GitHub App installation token](https://docs.github.com/en/apps/creating-github-apps/authenticating-with-a-github-app/generating-an-installation-access-token-for-a-github-app) narrowed to one numeric repository ID and read-only contents and issues. Limit the installation itself to that repository. The [reader](../crates/pilot/src/github.rs) verifies the permission response, actual visible repositories, exact name, open issue and default branch head. Simple branch names only. Large commit responses over 512 KiB fail closed. For basic issue review, the model receives no clone, repository files or issue comments. [Engineering requests](engineering.md#approved-code-generation) also send the approved module. Title only is the default operational policy. Explicitly authorize body sharing separately.

`POST /pilot` takes JSON with `X-Factorium: pilot` and a signed identity assertion. All three subjects can `{"action":"list"}` the latest 50 assignments outside the discovery queue. The operator sends `{"action":"request","agent":"intake","provider":"anthropic"}` or selects feasibility and/or OpenAI. A different reviewer has ten minutes to `approve` or `reject` with the returned `digest`. The [service](../crates/pilot/src/pilot.rs) repeats source and prompt checks and atomically records the reviewer and full reservation before dispatch. The admin can `stop` and `resume`. Both state transitions invalidate existing reviews. Stop cannot recall a committed dispatch. An expired or rejected identical request stays closed until a new source, policy or admin stop/resume cycle creates a new subject.

The cap is lifetime spend for this database, including outstanding holds. After a lost response, never retry automatically. Reconcile `sending` and `uncertain` against provider records before another request. There is no automatic release of a hold. Preserve the digest, time, provider ID if present, evidence of cost and incident decision. Audit rows omit issue and response text. Issue review jobs contain both, so approve retention and deletion handling before live use. Discovery keeps encrypted temporary content separately. Its ledger stores a digest of the provider receipt when available. Check the [discovery charge recovery guide](ai.md#recover-a-held-charge) before reconciling a hold.

## Stop and restore discovery

Open **Workflow** in a saved pilot idea to inspect its 27 nodes. Expand a role for the input revision, request times, simulated or provider activity, review count, held amount and charges in millionths of a US dollar. Read older receipts as history. An unused role has no measured result. Empty source fields and skipped questions need follow-up. Pilot administration remains the place to check total spending.

1. If privacy, duplicate sends or spend are in doubt, select **Stop** in the administrator window. Block provider traffic independently if storage is unavailable. Stop prevents future dispatch. Already transmitted data cannot be recalled.
2. Preserve opaque receipts, inspect pending holds and [reconcile uncertain charges](ai.md#recover-a-held-charge). Never resubmit a timed-out operation on the assumption it failed. Have the operator withdraw shared reviews. Remove affected sources and reopen dependent work.
3. Drain workers before changing policy. Disable simulated session approval by omitting `sessions`, or remove the discovery policy to disable access entirely. Redeploy the matching policy and build. Keep migrations in place. Use only builds that isolate discovery jobs from the general pilot queue. Never restore a database snapshot without reconciling deleted content and outstanding charges.
4. Check current authentication, readiness, audit writes and ledger totals. Confirm that old reviews cannot dispatch and obsolete decision receipts fail online verification. Require fresh consent and review after **Resume**. Start with fictional text and the local drill. Live use still needs separately approved retention, provider and operational controls.

## Review and incident response

1. Sign in through the approved gateway as the operator. Confirm the repository, issue, title/body policy and budget. Choose an agent and provider and select **Request review**. No model request occurs yet.
2. A separate reviewer refreshes the queue. Inspect the exact issue text, provider, model, SHA, request digest, expiry and maximum reservation. Reject anything sensitive or out of scope. **Approve and send** authorizes one attempt. An incomplete response or interruption can leave the full reservation held. The service blocks new dispatches that would exceed the cap.
3. Refresh to see new work and check the receipt. Treat all responses as untrusted proposals. The page inserts data as text, blocks framing, remote assets and inline scripts, and avoids caching. It clears the active review on session expiry. Authentication is checked on the server for every API call. Six simultaneous GitHub reads per process and a 40-second deadline bound source verification. Configure gateway request limits and allow sufficient time for both verification and dispatch.
4. For an incident, an administrator selects **Stop**. Block outbound traffic independently if storage is unavailable. Inspect gateway status and latency, readiness, the latest 50 jobs and the entire database ledger. Alert on sustained errors, unavailable replicas, failed audit writes, any uncertain result, a send older than two minutes, or low remaining budget. Incident responders with separate read access can use this parameterized query. Keep confidential content out of incident exports.

```sql
SELECT a.seq, a.at, a.actor, a.event, a.subject, j.kind, j.state, j.maximum, j.charged,
       j.result->>'message_id' AS provider_receipt, j.result->>'receipt' AS receipt_digest
FROM pilot_audit a LEFT JOIN pilot_jobs j ON j.digest = a.subject
WHERE a.subject = $1 ORDER BY a.seq;
```

Confirm the independent audit copy, resolve provider discrepancies and record the incident before **Resume**. Only successful transitions are in the database journal. Authentication failures and request denials need the gateway's protected logs. The database owner remains a trust boundary. Independent archive validation, live identity mapping, infrastructure policy enforcement, key rotation, provider billing and restore drills are launch gates.

## Local inference controls

Run `python3 deploy/render.py inference-isolation` to inspect separate guardrails for an operator-managed inference workload. This prints a Cilium deny policy and a ConfigMap. The command creates no workload, opens no pilot egress and applies nothing to a cluster.

The policy selects pods in the `factorium` namespace labeled `app=factorium-local-inference`. It denies outbound connections, including downloads. Use a Cilium deployment that enforces deny policies. For Ollama, inject the generated `factorium-local-inference` ConfigMap into the container environment so that `OLLAMA_NO_CLOUD=1` takes effect. Provision reviewed models offline. Verify the effective label, environment and blocked outbound connectivity independently before declaring isolation. Keep inbound access restricted separately.

The pilot only exercises [loopback fixtures](ai.md#inspect-compatible-endpoints). Adding a private endpoint to inventory does not authorize traffic to it.
