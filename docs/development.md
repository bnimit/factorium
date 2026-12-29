# Developing Factorium

Follow the [quick start](../README.md#create-a-project-locally) to install dependencies and build the workspace. Run commands from the repository root. The offline replay, local planning workspace and pilot review service can each be tested independently.

## Components and APIs

| Component | What it does |
|---|---|
| [Console](../apps/console/src) | React and TypeScript workspace at `/`. The [offline replay](../design/orchestration.html) uses synthetic events. |
| [Platform](../crates/platform/src) | Rust and Axum service for sessions, projects, approvals, audit and workflow events. [PostgreSQL migrations](../migrations) define persistent state. |
| [Ideas](../crates/platform/src/ideas.rs) | GET and POST `/v1/factory/ideas` for discovery and review. POST `/v1/factory/ideas/export` for [downloads and verification](planning.md#verify-an-idea-package). |
| [Private discovery](planning.md#private-discovery) | Optional local operator routes at `/v1/discoveries`. List or create drafts, GET `/{id}` for history and POST `/{id}/commands` to save or delete. Supply a unique command UUID as `key`, the current `version` (zero on create), `action` and the [draft data](../apps/console/src/discovery-contract.ts) for saves. Retry unchanged requests with the original key. |
| [Discovery pilot](ai.md#review-one-discovery-request) | On the separate pilot origin, POST JSON commands to `/v1/discoveries` with pilot authentication. The operator uses `preview`, `submit` and `withdraw`. The reviewer uses `approve` and `reject`. Each role can `list` its scoped view. Administrators can [settle a verified hold](ai.md#recover-a-held-charge). Local draft commands and cookies do not work here. |
| [Studio packages](../crates/platform/src/ideas/preview/package.rs) | POST `/v1/factory/ideas/{id}/package` with `inspect`, `submit`, `approve`, `revise`, `draft` or `download`. Use the current subject and request from inspection. Confirm decisions with a new UUID and provide a reviewer reason. POST `/v1/factory/ideas/replay` with a Studio file, fresh workspace UUID and up to 100 data actions. The 128 KiB limit covers the entire request. Set `FACTORIUM_STUDIO=off` and restart to disable preview operations while retaining Ideas. |
| [Product Studio](../crates/platform/src/ideas/preview.rs) | GET and POST `/v1/factory/ideas/{id}/previews` operate on a reviewed task. Use the current revision, data version and a unique UUID per command. Only retry an identical command with the same key. |
| [Project runs](../crates/platform/src/factory.rs) | GET and POST `/v1/factory` for the workspace and briefs. POST `/v1/factory/runs` to launch and `/v1/factory/decision` to record a review. |
| [Workflow worker](../crates/experiment/src) | Temporal workflows and activities for the local examples. Keep external effects disabled in simulations. |
| [Identity](accounts.md) and [GitHub](github.md) | Local accounts under `/v1/accounts` and opt-in GitHub App operations under `/v1/github`. |
| [Product workspace](products.md) | Pilot operator only. Read or create at `/v1/products`, read `/{id}`, POST `/{id}/commands` and poll `/{id}/events?after=0` for revision changes. |
| [Pilot](../crates/pilot/src) | Separate service for [model settings](ai.md), [issue review](operations.md#issue-review-api) and [restricted code changes](engineering.md). It has its own identities and spending controls. |

### Local app decision policy

The Rust [app run module](../crates/domain/src/app_run.rs) evaluates local build decisions in memory. The offline rehearsal below exposes this policy through a local API. The existing [Developer Sandbox](ai.md#developer-sandbox) modes are unchanged.

A new `Draft` defaults to `collaborative`. The other accepted values are `fully_autonomous` and `supervised`. Collaborative combines scope and design review. Fully autonomous can use a reversible recommendation and records the reason. Supervised waits for explicit requirements, design, architecture, repair and preview decisions. Every policy blocks conflicting or unsupported requirements, requires the same verification steps and leaves final acceptance to the creator.

Use `Run::next()` to inspect the pending decision or work ticket. Apply `decide(&run, event)` to produce a replacement state, decision records and at most one work request. The host must validate authority for that specific request, persist the transition and correlate results to the ticket. A policy choice grants no permission to spend, execute or publish. Edits invalidate dependent results. Settle cancelled work before retiring its ticket. Change policies only at a paused, settled boundary.

Run `cargo test --locked -p factorium-domain app_run_policy` to exercise the [decision and repair cases](../crates/domain/tests/app_run_policy.rs) without credentials or Docker.

### Offline app admission rehearsal

Use the debug sandbox to test approval, pausing and recovery with fictional data. A loopback server returns a fixed garden diary through the same structured contracts as [Build an app](ai.md#plan-an-app). The rehearsal accepts no API key, charges no real money and generates local source only when requested. Open the private link for the review controls. The normal sandbox dashboard and its balance stay separate.

Run the [sandbox checks](#local-checks) first to prepare the console bundle, local build dependencies and Docker images. Then run the following commands from the repository root.

```sh
cargo test --locked --offline -p factorium-pilot --example developer_sandbox app_run_
cargo run --locked --offline -p factorium-pilot --example developer_sandbox -- --app-run-fixture
```

Use the printed loopback origin for `POST /api` and the `Origin` header. Send the private launch fragment without the `#` as `x-sandbox-token`, with `Content-Type: application/json`. Keep the link and header private. Send `{"action":"status"}` to read `app_run`. To request a quote, send a fresh operation ID and an example like this one.

```json
{
  "action": "app_run",
  "control": {
    "op": "preview",
    "operation": "garden-1",
    "note": "Keep a fictional garden diary.",
    "scope": "discovery",
    "limit": 1000000
  }
}
```

- Review `body`, `endpoint`, `disclosure`, `calls`, `maximum` and `shortfall`. Amounts are simulated microdollars. `discovery` budgets five calls. `proposal` budgets six through design. The fixture-only `full` checks coverage for ten, with three extra calls if `repairs` is 1. Initial proposals stop after at most six calls. Edits require a fresh quote. A shortfall prevents approval. A new preview supersedes the previous quote.
- Replace `control` with `{"op":"start","operation":"garden-2","run":"<run>","revision":0,"quote":"<id>"}` using the returned values within five minutes. Each mutation needs a new operation ID. Include the current `run` and `revision` after starting, except for `reconnect` and `cancel_quote`. Use `status.app_run` for the current revision, next action, spending and history.
- For `decide`, include the current `decision` and `choice` of `approve` or `reject`. Use `pause` to finish the current request or `stop` to prevent further work and discard any late result. A stop may use an older revision of the same run. An already sent request still counts.
- At a settled checkpoint between groups, `switch` can change `autonomy`. To continue a paused run use `requote` with `scope`, then `resume` with the new quote. The original ten-minute deadline includes waiting. After restarting, use `{"op":"reconnect","operation":"garden-3"}` before requesting a new quote. An uncertain dispatch stays held and is never retried automatically. To count the simulated maximum once, send `{"action":"count_maximum","hold_id":"<balance.hold_id>"}`.
- The fixture stores encrypted checkpoints in `.factorium/app-run-fixture` alongside local accounting metadata. It keeps up to 30 runs for seven days or the shorter `FACTORIUM_HISTORY_DAYS` setting. Zero disables admission. Use `delete` with the saved run and revision after work stops. Deleting a checkpoint leaves charges and holds intact.

To [build from an approved proposal](ai.md#build-from-an-approved-proposal), check `status.app_run.proposal_build`. The current saved proposal must have an approved design and a pending contract step. Compare `calls` (required) with `capacity` (remaining under the run cap). A `next_action` of `call_limit` rules out continuation.

- Send `build_proposal` with a new operation ID, run and revision. It quotes `verify` on a copy. Check `from_proposal`, the first request, `maximum` and `shortfall`. The four calls exclude repairs and corrections. No ID is issued on a shortfall.
- Use `cancel_quote` with a new operation ID and `quote` set to the quote ID to discard it. After explicit approval, use `resume` with a fresh operation ID, run, revision and quote ID instead. A new window starts at quote creation within the original retention. The server rechecks the current proposal, request, connection, deadline, remaining calls and balance before saving the contract. The Supervised architecture decision still applies.

For [reply recovery](ai.md#recover-a-rejected-reply), `preview`, `change`, `requote` and `recover` accept an optional boolean `correction`, false by default. The quote includes the optional call in its maximum and call count. The grant pins the reply policy and original inputs. Earlier grants cannot authorize a new correction. In `status.app_run`, inspect `turns[].issue` for the host field path and guidance, `adjustments` for local edits, `strategy` for field replacement, regeneration, a constrained retry, a stop or a successful local recheck, and `repaired` for the attempted replacement path. Check `valid` for the outcome. The run also reports `corrections_left`, `recoverable` and `can_recheck`.

The sandbox rejects duplicate JSON keys. For an eligible field replacement, the encrypted checkpoint holds the draft, trusted field path, schema and original request digest. The provider receives the original inputs and a closed object schema with one required property, `value`. The host merges only that value and runs the complete assignment validator. A changed request invalidates the patch. A mismatched subject, binding or candidate requires regeneration.

- When `can_recheck` is true, send `recheck_design` with a fresh operation ID, run and revision. This replaces the paid recovery option for an eligible retained sketch. It requires the current Collaborative proposal, a settled design turn, matching original request and valid retention. Success records a local completion and stops at the proposal gate with no model grant.
- For explicit private inspection of a turn with `inspectable` set, send `inspect_rejection` with a fresh operation ID, run, revision and zero-based `turn`. Treat `reply` as untrusted private data. Never log the result.
- For the current recoverable failure send `recover` with a fresh operation ID, run and revision. This returns a quote for the remaining work in the same scope. Use `resume` with a new operation and the approved quote ID. Recovery renews the work window from quote creation within retention. Cumulative spending and calls carry over. No automatic replay follows reconnect.
- Exercise the loopback cases with `cargo test --locked --offline -p factorium-pilot --example developer_sandbox app_run_recovery_`. Set `PERSONAL_DOCKER_TEST=1` to include the two assessment roles after real local checks. Use the `validation_` filter for catalog coverage, private field replacement, repeated failures and local sketch recovery.

The default local launcher (also available with `--app-run`) uses the normal checkout ledger and direct Sonnet connection. Use `connect` with the existing limit. Never send a key to a fixture. A direct quote reports the maximum in `real_cost`. `origin` distinguishes `anthropic` from `loopback_fixture`. The direct scopes are `discovery`, `proposal`, `build` and `verify`.

For `build`, set `repairs` to zero or omit it. A fresh quote budgets ten calls including two verification slots. Generation stops after at most eight sends. `dispatch_calls` and `dispatch_maximum` show the send limit for this segment. `calls` and `maximum` include the verification allowance. Use the same scope on resume once engineering begins. In supervised mode approve `architecture` after the sketch. The [engineering prompts](../config/app-engineering.json) configure separate `frontend` and `backend` assignments. Each reply must match the contract digest and the field IDs. Backend rules must match the field order and types. Extra properties fail validation.

Read `app_run.engineering` for the contract, branch outputs and `source_digest`. A successful join has `state: "blocked"` and `reason: "candidate_generated"`. This indicates the verification boundary. No preview is available. Find `spec.json` and `source/` under `candidates/apps/<engineering.folder>/` in the active sandbox directory. The folder name hashes the serialized specification. The source digest hashes a canonical JSON map of relative paths to SHA-256 digests. Files persist independently of encrypted run history. Regeneration refuses to overwrite different files.

After `./tools/local-app prepare`, run `PERSONAL_DOCKER_TEST=1 cargo test --locked --offline -p factorium-pilot --example developer_sandbox app_run_build`. The test generates two fictional collections and exercises their offline builds, browser behavior, API and PostgreSQL persistence on restart. It needs Chrome and local Docker. No API key is used.

For `verify`, use `repairs: 0` or `repairs: 1`. Requote the same scope and allowance on resume. The full quote covers ten calls or thirteen with one repair. Local checks run on disposable stores. The [assessment prompts](../config/app-assessments.json) configure `automation` and `review`. Each must return the exact candidate digest and ordered acceptance IDs. Read `checks.measurements`, `checks.assessments` and `checks.repair`. Supervised runs can pause at `repair` and `release` decisions. Only a host verdict and release can lead to `ready`.

- Send `open` with a fresh operation, run and revision. Read the private URL only from `status.app_run.preview`. Never log that value. Send `close_preview` with the run and revision in `lease`.
- While a verified preview is ready, `accept` takes the run, revision and current decision. A spending grant never counts as acceptance. Use `versions` to reopen accepted apps independently of run history or a provider connection.
- Send `change` with the accepted run and revision, `note` and `limit` to quote a new run. Use `start` with the returned draft identity. Only lossless field permutations are supported. `rollback` uses the current accepted run and revision and checks both row snapshots under local store locks. Keep the local encryption key and project directory together.
- Run `PERSONAL_DOCKER_TEST=1 cargo test --locked --offline -p factorium-pilot --example developer_sandbox app_run_repair` and `PERSONAL_DOCKER_TEST=1 npm --prefix apps/console run test:sandbox` with the rebuilt sandbox example and bundle. Use the pinned images and local Chrome. Both use fictional providers.

The [discovery prompts](../config/app-run.json) use the six role IDs from the [catalog](../config/agents.json). Change the relevant instruction, increment the prompt version and rebuild. The [adapter](../crates/pilot/src/provider/app_run.rs) defines the response schemas and validates owner quotations, topic and answer limits, acceptance IDs, constraints and sketch fields. Inputs remain data. A changed prompt version prevents continuation of older work.

- Read `prior`, `brief`, `sketch`, `alternative` and `decisions` from `app_run`. For `clarification`, send `decide` with the displayed decision and `choice.answer` containing a JSON-encoded array of strings in question order, up to 140 UTF-8 bytes each.
- For `revise` send `decision` equal to the current `edit_subject` and either `answers` as an array or `feedback` up to 320 UTF-8 bytes. Set `design_only` to true for a sketch-only change. Send `narrow` only after the creator accepts the displayed alternative. Requote the paused revision before resuming.
- The earlier summary-only rehearsal history is read-only. Use a fresh draft for typed discovery.

### Configuration

The [catalog](../config/agents.json) defines 20 roles and their prompts. Validate edits against the [catalog schema](../config/agents.schema.json) and keep dependencies in the [workflow](../config/visualizer-pilot.json) aligned with role IDs and review gates. The [local profile](../config/local-pilot.json) and [practice examples](../config/practices.json) use synthetic data. They cannot authorize external writes.

The [Vivid tokens](../design/vivid.json) and [replay fixture](../design/replay.json) describe the light-mode console. After an intentional change to the offline reference, use `python3 tools/check_handoff.py --refresh-fixture` and review the resulting fixture diff before committing.

## Publishing documentation

Keep guides focused on how to use, operate and contribute to the released product. Keep development plans and implementation records in a separate private checkout. Review examples, screenshots, links and commit messages for information that should stay private.

Enable the Git hooks once in each full clone. If you already use hooks, integrate the two checks into your existing setup instead of replacing it.

```sh
git config --local core.hooksPath .githooks
python3 tools/check_public_docs.py --staged
python3 tools/check_public_docs.py --history
```

The commit hook checks the Git index. The push hook checks every commit reachable from the outgoing branches and tags, including documents removed later. For a new product guide, review its path in [the publication check](../tools/check_public_docs.py) and link it from the existing guides. If a check flags private material, keep it out of every outgoing revision. The checks recognize paths and common headings. They cannot determine the audience for every paragraph. CI runs after upload.

## Guided discovery API

Enable `products.trials` alongside `products.workspace` in the pilot policy and migrate the pilot database. The local product demo includes this option. Use an operator assertion for the current tenant and project, `X-Factorium: pilot` and JSON for writes. Browsers must use the same origin. See the [operator guide](products.md#guided-discovery).

Under `/v1/products/{id}/trials`, POST a fresh UUID in `command_id`, the saved product ID in `note_ref`, its `expected_revision`, `confirmed: true` and a `mode` of `manual`, `simulated`, `live` or `local_web`. Confirmation applies only to the referenced note. Simulated mode requires an accepted local intake suggestion. Live intent returns a blocked manual plan. All modes have zero dispatch authority.

GET the collection for `current`, GET `/{run}` for the latest plan or GET `/{run}/events?after=0` for redacted changes. POST to `/{run}/commands` with `command_id`, `expected_seq`, `subject_digest`, `action` and `payload`. Supply `{"text":"..."}` for `correct`, `answer` or `resolve`. Use `{}` for `skip`, `pause`, `resume`, `confirm`, `withdraw` or `delete`. Repeat the identical command ID and body after a lost response. Reload on 409 and correct invalid fields on 422. Encrypted revisions follow the source retention window. Erasure leaves the receipt and redacted event metadata.

For the [offline product rehearsal](products.md#rehearse-a-product-handoff), use `local_web` with a saved creator note, a debug pilot, `products.creator` and `products.trials` enabled and live agents disabled. The `local_history` test variant selects an alternate signed journal interpretation. The supported notes and replies are in [the offline catalog](../config/local-responses.json). The pilot verifies the exact catalog bytes. The active prompt digests and renderer are pinned to the rehearsal. Changes require fresh review. The signed catalog provides fictional content only.

For `local.phase` use the same versioned command envelope and these payloads. Decisions require the current digest. Use `pause`, `resume`, `revise` or `withdraw` with `{}`. A revision discards current approvals and retains superseded turns in the capacity calculation.

| Phase | Command | Payload |
|---|---|---|
| `clarify` | `answer` | `{"value":7}` within the supplied range or `{"skip":true}` |
| `scope` | `confirm_scope` | `local.scope.digest` as `digest` and `accept_limits: true` |
| `admission` | `admit_design` | The confirmed scope `digest` |
| `design`, `review` or `declined` | `refine` | Current design `digest` and `feedback` once |
| `design` | `approve_design` | Design `digest`, `tested: true` and `share: true` after trying recovery |
| `design` or `review` | `decline` | Design `digest` |
| `review` | Engineering decision | Use `/v1/products/trial-review` with the separate lead identity |
| `architecture` | `confirm_plan` | `local.contract.digest` as `digest` |
| `approved` | `authorize_handoff` | Same contract `digest` |

At `ready`, inspect `local.inputs` for ownership and dependencies. A separate build command is required to run these inputs in the [local studio](products.md#build-and-open-a-local-app). Run `python3 -B tools/trial_flow.py --case design_intent --browser --faults` with the [local prerequisites](#local-checks). Use `product_turns`, `design_decision`, `journey_budget` and `trial_boundary` for receipt, decision, capacity and release checks.

### Build a local rehearsal

The debug pilot requires the creator, trials and generation options, separate builder, evaluator, design evaluator and engineering lead identities, live agents disabled and a zero trial build cap. The [local studio](products.md#build-and-open-a-local-app) starts the worker. At `ready`, the creator can send `build_local` with the current contract `digest`. Inspect `local.build` for the job, stages, lane receipts, history, assembly digest, expiry and private preview link. Send `stop_local` with the current job `id` as `digest` to revoke the lease. Never log preview links.

The builder, evaluator and design evaluator have separate actions at `/v1/products/local-builder`. A claim returns one immutable recipe, ownership lists and pinned digests. Each lane reports its job, interface, complete file hashes and test result. Publication to the local owner requires matching receipts from both lanes, the integration files, asset and binary digests and an unexpired loopback preview. The worker checks the current lease for every API operation. A lost claim expires without automatic reassignment.

After preparing dependencies and building the console, debug pilot and `local_web` helper, run `python3 -B tools/trial_flow.py --case local_join --browser --faults`. The test uses Docker, Chrome and temporary databases. It exercises both note paths and writes fictional browser screenshots under `.factorium/local-checks`.

The builder's `publish` command seals the candidate in `checking`. The evaluator submits `observe` with the sealed assembly, environment digest, viewport and state pairs, measurement values and result. Limits are frozen in the [signed quality configuration](../config/local-quality.json). The design evaluator submits `review` against the QA receipt, matching screen references and any correction digest. Only the builder can then `release` the matching private address with service checks and, for a restored copy, the matching row digest. Use the local launcher to configure all roles. Demo identities share one supervisor.

The creator may add `exercise: "clip"` to `build_local` for a deliberate failure. The `repair` state exposes the owner, safe steps and allowed file change. Send `approve_correction` with the finding `digest` to queue a new job. A `blocked` finding requires further review. Only a verified `preview` accepts `accept_local` with the assembly seal as `digest`. Stopping the worker prevents new work. A lost claim expires and needs a fresh decision.

The signed local apps use the current trial sequence, command UUID and subject digest. The runtime uses `checkpoint` after each save and `seed` after review to restore a copy. Rows remain inside the encrypted trial log and the temporary runtime. Trial views expose counts and digests. The journal version adds `server/migrations/002.sql` under backend ownership.

| Creator action | Payload |
|---|---|
| `request_tags` or `reopen_local` | `digest` is `local.accepted.version`, which changes on writes. |
| `accept_tags` | `digest` is the child assembly seal. Send `parent` as the accepted version and `data` as the child row digest. |
| `restore_local` | Send the accepted version as `digest`, the recovery version as `restore` and `keep_newer: true`. |
| `export_local` | Send the accepted assembly seal as `digest` and `consent: true`. The owner can then GET `/v1/products/{id}/trials/{run}/package`. Verify the archive against `local.delivery`. |

Run `python3 -B tools/trial_flow.py --case local_revision --browser --faults` to check migration, recovery and an offline rebuild with isolated dependencies. This command exercises the signed journal example and makes no provider requests. The package response includes a `receipt` object with schema `local.export.v1`, offline profile, accepted seal, tree, manifest and archive SHA-256 values and archive size in bytes. `receipt_digest` covers its compact, sorted UTF-8 JSON without a trailing newline. The [standalone check](products.md#check-a-studio-download-on-another-machine) checks the inventory and pins the host launcher, runtime and image versions. Review changes to the launcher or browser check before updating the verifier pins.

Use the same browser and fault flags with `creator_release`, `design_fidelity` and `visual_repair` to check acceptance, approval, repair limits, visual comparisons and deliberately defective clients. Tests require local Chrome and use temporary databases. Raw screen comparisons stay in memory. The trial history records hashes and measurements.

Confirmed manual discovery plans accept the following commands. Read the current `research` and `assessment` before each edit. An expiry can change `subject_digest` without advancing the sequence.

| Action | JSON payload fields |
|---|---|
| `hypothesis` | `claim` and `uncertainty` strings |
| `approve_snapshot` | `source`, `excerpt`, `kind` (observation, participant or reference), `purpose` (discovery or feasibility), Unix seconds `retrieved` and `expires`, `permission: true` and a boolean `participant_consent` true exactly for participant feedback |
| `cite` | `source_id` from `research.sources[].id`, `claim`, `uncertainty`, `position` (support or contrary) and `quote` containing exact `text` and zero-based Unicode scalar offsets `start` inclusive and `end` exclusive within the excerpt |
| `assess` | `needs` array of distinct values from native, microphone, device, sync, inference and service. Use an empty array when none apply. |
| `withdraw_source` | `source_id` only. Also available during a pause. |

Plans allow eight hypotheses, eight active snapshots and sixteen current citations. Permissions must be active and end within seven days of retrieval. Source material and citations are encrypted separately from the intake history. Reads exclude expired grants and the retention sweep clears expired records. A changed evidence set invalidates the assessment. Only feasibility citations contribute to a manual assessment. No command grants execution rights.

Run `python3 -B tools/trial_flow.py --case intent_continuity --browser --faults` and `python3 -B tools/trial_flow.py --case evidence_rights --browser --faults` with the local prerequisites below.

### Review a trial contract

After `assess`, send `save_scope` with the exact current `terms`, `storage` (`session` or `local`), `risk`, `smaller` and up to 24 `examples`. For each goal, copy its ID into `goal` and its `operation` and `unit` unchanged. Add string fields `input` and `expected`. Include at least one distinct example per goal. Use unchanged text for `save`, comma-separated nonnegative integers for `sum` and an amount followed by a colon and an eligibility mask for `split`. See [examples](products.md#check-a-first-release).

Read `contract` and send `confirm_scope` with its `digest` and `accept_limits: true`. The digest binds the version, examples, feasibility and evidence. A new revision needs separate confirmation. Run `python3 -B tools/trial_flow.py --case scope_trace --browser --faults`.

### Review a trial sketch

On a confirmed contract with `can_sketch`, send `draft_design` with the contract `digest` and a `layout` of `guided` or `overview`. The service derives all screens, examples and architecture from the current contract and the locked browser starter. Use `approve_design` with the resulting **design** digest and `share: true` to request a review. Use `withdraw_design` with an empty object to cancel.

Configure a distinct `products.engineering_lead` and route GET and POST `/v1/products/trial-review` for that identity with the same controls as the engineering inbox. GET returns pending items. POST the item's `product`, `run`, `expected_seq`, `design.digest` as `digest`, a fresh `command_id`, boolean `approve` and a short `reason`. Retry with an identical request. Reload after a conflict. Both decisions bind the same digest. Run `python3 -B tools/trial_flow.py --case design_match --browser --faults` to check the workflow.

### Supervise an engineering plan

After both sketch approvals, send `plan_work` with `{"calls":24,"seconds":1800}`. Send `review_work` with the unchanged `graph` and `digest` from `tasks`. The server derives dependencies, ownership, role prompt versions and worst-case reserves. The `creator.trial.v2` events endpoint returns a cursor and ordered redacted records. On a gap stop processing and investigate the underlying store. Do not reconstruct an effect by resubmitting it.

With agents configured, the worker POSTs `{"action":"next"}` to `/v1/products/trial-worker` and returns the opaque `run` and `lease` with `action` set to `dispatch`. A lease lasts 30 seconds. The local Temporal bridge uses `product_runner.once(..., trial=True)` and the experiment binary's `trial-worker` and `trial-start` commands. Preflight ends blocked or cancelled. A stale lease conflicts. An identical completed delivery returns its saved result.

The optional `products.trial_gate` policy pins `keys.reviewer` and `keys.gateway` (distinct base64 Ed25519 public keys), a binding UUID, positive epoch, Unix expiry in `until`, microdollar `ceiling` and `measurements` with role, model, passed, total and report digest. Only fully passing measurements in the recommended class qualify. Leave it absent for ordinary local planning. The `record_stage` command imports a `proof` with a review signature, receipt and gateway signature over the exact ordered inputs and result. It never sends requests. Debug signatures use a separate offline origin and cannot be used in release. Run `python3 -B tools/trial_flow.py --case execution_graph --browser --faults` for a disposable example.

### Inspect signed source proposals

After signed interpretation, scope, feasibility, sketch and planning records, the owner can read `source_work` by role. Use only that role's context as its input. Never forward the full owner response. It includes other roles' artifacts and the private planning session. Each context lists its prompt version, tree, writable paths, preimages, authorized reads, criterion IDs and fixed sandbox recipe.

Send `submit_patch` with a `proof` over the exact context and result and a `batch` containing `schema` set to `source.patch.v2`, `role` and `patches`. Each patch supplies the context's task, tree as `input_tree`, checks as `criteria`, owned path, operation (`create` or `replace`), `base_hash`, UTF-8 content up to 8192 bytes and `output_hash`. Use SHA-256 of empty bytes for a new path. Refresh the command sequence after a parallel submission. Reuse a signed batch only if its context is unchanged.

The original requires all six owned files. Once both parallel batches are recorded, integration gets the merged tree. Its submission seals the inventory in `tasks.versions`. A change requires an accepted original preview and a [separate snapshot review](#accept-or-restore-trial-snapshots). A change uses updated preimages and each author submits only changed files. Production cannot use these controls.

Run `python3 -B tools/trial_flow.py --case source_lineage --browser --faults` for the two-version example. It uses separate disposable keys, the pinned browser starter and offline Docker workers for author tests and builds. Known fixture fingerprints and simple constant results are screened during import. Build success and source attribution alone cannot verify product behavior.

### Verify a trial candidate

The optional `products.trial_gate.evaluator` policy contains a distinct Ed25519 public `key` in base64, the SHA-256 digest of a private case set in `suite` and the digest returned by `creation_verifier.trial_harness()` in `harness`. Update the pin and review the new plan whenever worker code or tests change. Keep signing keys and protected cases outside the product service, browser and source workspace.

After integration send `critique` with a signed `proof` over the current tree, inventory and stage and a `finding` of `clear`, `concern` or `critical`. Read the resulting `verification_target`. The offline verifier takes this target, `tasks.versions`, the protected suite and an evaluator signing function. Only the rebuilt assets and input actions enter the browser. This observer supports one text field, a button and an output for one operation. Mixed operations and changes without private cases require separate review.

Submit the returned `report` and `signatures` with `evaluate_source`. Every signature covers the complete report digest and its criterion ID. The pilot rechecks identity, plan, current tree and exact criteria. An invalid or incomplete submission is rejected. A failed check, inconclusive result or safety finding stops advancement. Read `tasks.verdict` for the result. The same procedure applies to the revised tree.

Run `python3 -B tools/trial_flow.py --case independent_verdict --browser --faults` for the disposable browser example.

### Handle a failed trial check

Read `tasks.recovery` for the current decision, `tasks.last_verified` for the last passing tree and `repair_work` for the role-specific request. Only send the disclosed context to that role. The diagnostic uses a fixed category and one authorized source file. Evaluator cases, private answers and other files stay outside the request.

| Action | Payload and effect |
|---|---|
| `diagnose` | A separately reviewed turn with `proof` and `result`. Return `decision` of `repair` with the proposed `path`, or `clarify` alone to stop. |
| `approve_repair` | Copy the exact failed `tree` and diagnosis `decision` digest from the current recovery record. |
| `repair_patch` | New `proof` and a single `result` patch with task `repair`, operation `replace` and the current tree, path, preimage, content, output hash and criteria. Rebuild the new inventory and submit all independent results again. |
| `retry_checks` | Supply the same `tree` after an infrastructure interruption. Read the new target before the single recheck. |
| `repair_incident` | A reviewer and gateway signed `proof` with outcome `rejected` or `uncertain` and null provider, response and usage fields. The run stops. Uncertain usage retains the maximum in `incident.held`. |

Every decision requires a current sequence and subject digest. On conflict reload the run. A failed repair cannot replace the last verified record. Repairs cannot modify tests, add files or change dependencies. Run `python3 -B tools/trial_flow.py --case repair_budget --browser --faults` with the local prerequisites below.

### Run a private trial interaction

For local persistence only, add `"profile":"browser-records-v2"` to `plan_work` to include the related-record module. The runtime manifest pins both the original starter and the extended file inventory. Check it with `python3 -B tools/trial_flow.py --case record_rules --browser --faults`.

Send `open_preview` with the verified `tree`, then `try_input` with the returned `tasks.preview.lease` as `lease` and a fictional `value`. The owner can submit up to eight inputs over 15 minutes. Each new action invalidates the old observation. To cancel, submit `close_preview` with the lease.

Use `creation_verifier.preview_frame(tasks["preview"], tasks["versions"], sign)` on the offline evaluator. For a change, also pass the original accepted snapshot as the fourth argument. Submit its result unchanged as the payload of `apply_frame` with the current owner credentials. This integration requires a separate worker. It rebuilds the approved files and replays the inputs at two widths in fresh isolated browser contexts. The service accepts only a current signed text observation. Never forward console credentials to a worker or browser sandbox. The console refreshes from the saved run. For a disposable example run `python3 -B tools/trial_flow.py --case preview_identity --browser --faults`.

### Accept or restore trial snapshots

For `accept_version`, supply the current preview's `tree`, `lease`, `revision` and `observation`. Then send `begin_change` with the original tree as `parent`, the accepted digest as `base`, a short `request`, a fictional `example`, its `expected` result and explicit `consent` and `local_only` set to true. Only a local change is supported. The verifier needs the original accepted snapshot and a reviewed private suite with the requested behavior, storage key and expected stored value. The original must fail the new example.

A second acceptance requires a successful migration and a signed preview of the new example. For `backup_version` provide the accepted digest as `snapshot`. For `restore_previous` send that backup digest as `backup`, the current accepted `revision` and `accept_loss` set to true after review. The revision increases on restore. Run `python3 -B tools/trial_flow.py --case behavior_change --browser --faults` to test both versions.

### Verify a private handoff

In a disposable debug workspace with creator signing enabled, send `export_version` with the current `handoff.digest` as `digest` and explicit `consent`. Read `GET /v1/products/{id}/trials/{run}/package` as the same owner. For optional replay, separately send `share_replay` with the accepted digest as `snapshot` and explicit `consent`. Keep both files private. Obtain the public key and three fingerprints independently of the archive.

From a clean Factorium checkout with the pinned npm cache, Docker images and console dependencies provisioned, run this command in an isolated environment. Supply a new extraction directory.

```sh
python3 -B tools/trial_evidence.py product.tar --sha256 "$ARCHIVE" --tree "$TREE" --receipt "$ACCEPTED" --public-key public.pem --extract verified
```

Add `--replay private-replay.json` only with data consent. This runs the public tests, rebuilds the files and checks the original and changed examples, reload and reopen. A build difference is reported separately and stops confirmation. Inspect the included README before running anything. Stop on a missing pin, failed test, output mismatch or unexpected file. Never patch an accepted package in place.

Independent confirmation uses the [creator handoff](products.md#download-an-accepted-counter) trust files. The operator and clean host must independently sign the exact returned statement after checking the source, tests, changed behavior and data outcome. A second key alone cannot establish host independence. Submit `confirm_reproduction` with the current digest and statement to record the offline exercise. Test with `python3 -B tools/trial_flow.py --case portable_product --browser --faults`.

### Test cohort integrity

Run `python3 -B tools/trial_flow.py --case cohort_integrity --browser --faults` with the [local prerequisites](#local-checks). This generates disposable signing identities and fictional assignments, including withdrawals. It exercises the [offline verification format](ai.md#check-a-signed-browser-cohort), accounting, replay rejection and score boundaries. Never install test trust roots into a real custodian directory.

## Local checks

After installing the console dependencies, run the following checks. The documentation and deployment checks require only Python's standard library. The console tests use Chrome.

```sh
export CARGO_TARGET_DIR="$PWD/target"
python3 tools/check_handoff.py
python3 tools/check_deployment.py
cargo fmt --all --check
cargo build --workspace --locked
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
npm --prefix apps/console run build
npm --prefix apps/console test
```

For the [local journal](products.md#run-the-local-journal), prepare dependencies once with `./tools/local-app prepare`. After the console build, run the following offline checks with Docker and Chrome available. The end-to-end test creates a temporary store and writes fictional browser captures under `.factorium/local-checks`.

```sh
cargo build --locked --offline -p factorium-pilot --example local_web
cargo test --locked --offline -p factorium-pilot --example local_web
python3 -B tools/trial_flow.py --case local_slice --browser --faults
```

For the [Developer Sandbox](ai.md#developer-sandbox), use the same target directory, Chrome, Python 3.10+ and the pinned [Node worker image](#worker-images) on local Docker. These checks use loopback provider fixtures and exercise the Docker CLI's SSH transport with a local stand-in for SSH. They need no provider key or VM.

```sh
npm --prefix apps/console run build:sandbox
cargo test --locked -p factorium-pilot --lib provider::gateway::tests::sandbox_ -- --ignored
SANDBOX_DOCKER_TEST=1 cargo test --locked -p factorium-pilot --example developer_sandbox
cargo build --locked -p factorium-pilot --example developer_sandbox
SANDBOX_DOCKER_TEST=1 python3 -B tools/test_sandbox_worker.py
npm --prefix apps/console run test:sandbox
```

With the personal build dependencies available, `PERSONAL_DOCKER_TEST=1 npm --prefix apps/console run test:sandbox` also exercises the compiled discovery rehearsal, restart and all three autonomy levels through Chrome.

For the [personal app](ai.md#build-a-personal-app) integration check, run `./tools/local-app prepare` once. Run `PERSONAL_DOCKER_TEST=1 cargo test --locked -p factorium-pilot --example developer_sandbox personal_app_one`. A loopback provider supplies a fictional design. The test drives Chrome, Docker and PostgreSQL through creation, changes, stale writes, stop, reopen and deletion. It needs no API key.

The default local launcher exposes `status.app_run` alongside Manual and module history. The UI defaults to `verify` and `collaborative`. For live progress use `role`, `turns`, `local_client`, `elapsed`, `seconds_left` and `calls_left`. A preview reports its own approximate `seconds_left`. Store neither preview links nor raw status in logs.

The earlier `personal_preview`, `personal_approve` and module workflow `preview` and `start` commands return HTTP 409. Older projects stay under `status.personal.projects`. Use `personal_open` and `personal_stop` with the original ID. Cloud workers reject app operations. The compatibility tests use a private loopback fixture for older runs.

With the sandbox binary and bundle built, run `(cd apps/console && node workflow-journey.mjs --apps)` to check the same note through verified release at each autonomy level. Run `(cd apps/console && node workflow-journey.mjs --proposal)` to check reload, keyboard navigation, cancellation and a verified build from a saved proposal. Use `PERSONAL_DOCKER_TEST=1 npm --prefix apps/console run test:sandbox` to include preview, acceptance, a new layout, rollback and disconnected reopen.

The sandbox transport tests use loopback sockets to stall or reject TLS, delay HTTP headers and interrupt a response after HTTP 200. The stalled handshake exercises the full 15-second connection allowance. The standard pilot keeps its five-second setup limit. The browser check opens a temporary ledger with a held request and older timeout records.

Each manual sandbox request expects a single structured JSON response. Test each direct adapter with local fixtures for metered invalid output and unconfirmed charges. The browser test exercises explicit reply inspection, offline editing, source loading and one-time accounting for older reservations in a temporary checkout. Keep the streaming pilot and its independent review rules separate.

The sandbox example also tests typed role handoffs with local provider fixtures. Run `cargo test --locked -p factorium-pilot --example developer_sandbox workflow_` to exercise both provider envelopes. A valid meter settles independently of content validation. Role-specific replies belong to the run that requested them. The spending ledger contains no module or review findings. Keep the versioned templates in `config/sandbox-workflow.json` aligned with the role IDs in `config/agents.json`. Intake, Market, Research and Feasibility use bounded sandbox instructions. Frontend, QA and Review also use their catalog instructions. Both provider adapters use the same role schemas and host-generated validation guidance.

### Sandbox billing reports

A local exporter can supply an optional JSON array at `.factorium/developer-sandbox/billing-report.json`. Use one object per request and the exact provider request ID. Use Unix seconds in UTC for `time`, integers for token counts and optional integer microdollars for `micros`. This is a normalized input format. Convert provider-specific exports locally. Do not put API keys, headers or prompts in this file.

```json
[{"request_id":"req_fictional","time":1800000000,"model":"claude-sonnet-4-6","input":500,"output":200,"micros":4500}]
```

Restrict the file to the checkout owner and replace it atomically. Use a regular file of at most 256 KiB and 1,024 rows. Remove it when finished. The sandbox reads the file on startup, every five seconds while running and before paid dispatch. Invalid input shows a warning. An absent file leaves checks available for manual comparison. There is no outbound request or background retry of a generation.

The matcher requires a unique request fingerprint, the same model, time within 120 seconds of local reservation, identical counts and, if supplied, identical cost. Unknown IDs are ignored. Repeated matching rows are idempotent. Conflicting observations pause further paid requests, including previously previewed actions. Review the source records before manually resolving a conflict. An already transmitted call can still settle.

The authenticated sandbox `status` response includes `billing` counts and rows, plus `report_error`. To compare one row use `{"action":"reconcile","id":"<local row ID>","record":{...}}` with the object format above. Rows without a provider fingerprint require explicit selection. Keep pending charges, comparison results and uncertain holds separate. Test offline with `cargo test --locked -p factorium-pilot --example developer_sandbox billing_` and `npm --prefix apps/console run test:sandbox` after rebuilding the example and UI.

### Manual revision diagnostics

Run these in the checkout that owns the sandbox. Use the full immutable revision ID from the first command in place of `ID`. These read-only commands work while the server runs or after it exits. They require cached build dependencies and local account access to the history directory.

```sh
./tools/developer-sandbox --history revisions
./tools/developer-sandbox --history revision ID
./tools/developer-sandbox --history source ID
```

The list shows metadata, digests, parent identity, result state, selection and last passing version. The second command includes source, saved expectations and observations as JSON. The third writes only the original UTF-8 bytes to standard output with no added newline. Compare the SHA-256 digest before using a separate local harness. Keep the output private and run generated JavaScript only through the isolated worker. Missing, expired or unreadable revisions fail without supplying replacement bytes.

Manual revisions use a separate, atomically replaced encrypted file under `.factorium/developer-sandbox/history/`. It shares the owner-only key and expiry setting with workflow history. The server prunes expired content at startup and periodically. The access check also filters expired revisions on every read. No launch link, approval, provider credentials or raw reply is saved there.

The same-origin sandbox API requires the current private session token. Use `{"action":"revisions","query":{"op":"list"}}` to read the collection. Mutations use the returned collection `version` and revision `id` with `restore`, `delete` or `test`. The latter appends the supplied `cases` array and replays all checks locally. Use an empty array for a repeat. A stale version requires a fresh read. For a new Manual Build, `preview_build` takes `note`, `source` and `options` with version, parent ID or null, an automatic flag and additional cases. The approval binds the exact source and local expectations separately from the model request. See [Manual Build](ai.md#recover-and-test-a-manual-build).

For an optional body label, add a Manual case such as `{"presses":["Add"],"expected":"1","label":"Total"}`. Omit `field` and `comparison` for this shape. Existing exact, substring and ordered-button cases retain their original meanings. The saved outcome includes one-based case numbers in `failed` and `presentation`. Accepted differences stay visible in `observations`. Older outcomes may omit `presentation`.

#### Compare two recorded screens offline

Freeze the expected frame and any optional label before collecting observations. Supply two independent results for the same action sequence on standard input, up to 32 KiB. Use one comparison per sequence. Omit `label` for strict equality.

```sh
./tools/developer-sandbox --compare-frames <<'JSON'
{
  "expected": {"title":"Counter","body":"2","actions":["Add","Reset"]},
  "label": "Total",
  "observed": [
    {"title":"Counter","body":"Total: 2","actions":["Add","Reset"]},
    {"title":"Counter","body":"Total: 2","actions":["Add","Reset"]}
  ]
}
JSON
```

The command prints `exact` or `presentation` on success. Different observations produce `replay`. Other mismatches produce `functional`. Both failures and invalid inputs exit nonzero. Title and ordered actions always match literally. The command compares supplied data only. It cannot verify provenance, execution or hidden state. It never executes code, saves a pass, opens the ledger or calls a model.

### Sandbox workflow history

The console sends `discovery: true` on a workflow preview by default. An omitted or false flag keeps the four-role API path. The quote binds discovery, history days, templates and limits. The three additional role IDs are `market`, `research` and `feasibility`. Each returns its stage, finding, recommendation and decision. Only feasibility may return `blocked`. The frontend receives the accumulated findings with the frozen brief. Each paid attempt retains the same correction, timing and reserve checks.

Use the CLI from the checkout that owns the runs. It reads local files without a browser session, provider key or checkout balance lock. Replace `RUN` with the full ID from the list. The wrapper builds the locked binary offline, which requires cached dependencies.

```sh
./tools/developer-sandbox --history list
./tools/developer-sandbox --history report RUN
./tools/developer-sandbox --history show RUN
./tools/developer-sandbox --history replay RUN 1
```

Start with `report` for a diagnosis, handoffs and per-revision outcomes without source or agent prose. Treat `show` as private. It includes saved artifacts and tests. Replay explicitly executes the saved revision after validation and may return observed text. Use the spending ledger for late settlements or unresolved holds. Costs in the archive are the usage known when the run was recorded.

The local sandbox accepts POST `/api` with the same origin, JSON and the current `x-sandbox-token`. Use the console session for browser access. This example requests a diagnostic summary.

```json
{"action":"history","query":{"kind":"report","run":"<run ID>"}}
```

The `query.kind` values are `list` (no ID), `report`, `show`, `replay` (also supply integer `revision`, starting at 1) and `delete`. Deletion requires a finished run. The SSH profile rejects history commands. The archive never restores workflow authority. Expired or unreadable records cannot be replayed. See [retention and deletion](ai.md#inspect-a-saved-workflow).

### Sandbox workflow tests

These compatibility tests exercise the earlier module driver with injected providers. Use the app workflow for new builds. Production sandbox commands for archived modules are limited to inspection, cancellation, cleanup and history.

Run the Docker-enabled example tests with the `workflow_buttons` filter for intake, replay and review. The intake user message carries the exact idea once. The versioned response schema permits two shapes for each example. Both start from a fresh state.

```json
[
  {"presses": [], "buttons": ["Add", "Reset"]},
  {"presses": ["Add", "Add"], "field": "body", "comparison": "equals", "expected": "2"}
]
```

Use zero to 32 presses and one to eight distinct visible buttons per button check. Each label can use up to 64 UTF-8 bytes. A text check targets `title` or `body` using `equals` or `contains` with up to 256 bytes of expected text. The input reader accepts the earlier `actions` sequence and exact string-encoded button list. It canonicalizes these before freezing the brief. Keep the module’s `view().actions` interface unchanged. A review finding uses `actions` for the press sequence and `expected` for the original ordered button array or text. Never reinterpret duplicate labels as repeated user presses.

Run `cargo test --locked -p factorium-pilot --example developer_sandbox workflow_validation` for normalization, discovery, repeated errors, decision changes and budget boundaries. [User-facing limits](ai.md#response-corrections-and-code-repairs) apply to all seven workflow roles. Preserve exact evidence, labels, actions and test values. Keep manual operations single-send.

A preview reports `corrections_per_turn` (0, 1 or 2) and `correction_limit` for the run. Paid corrections reuse the same role and task input under the original grant. QA and independent review can use the second attempt for two different eligible formatting errors on the same turn. Other agents require the same eligible error twice. Its stronger instruction changes the request digest while the input digest remains stable. Each send rechecks available funds, remaining calls, time, binding and downstream verification reserves.

The live timeline and saved history expose these optional handoff fields.

| Field | Meaning |
|---|---|
| `repair_strategy` | Host guidance sent with a frontend repair after a static rejection. |
| `normalized` | Descriptive text or an unambiguous assessment location was standardized locally before acceptance. |
| `category` | `format`, `contract`, `source_size`, `code` or `context`. Provider and infrastructure errors keep their existing problem codes. |
| `correction_attempt` | Paid response correction 1 or 2 within the same turn. |
| `unsent` | The assembled request failed the 15 KiB context check before a charge reservation. |
| `guidance` | Trusted instruction, with measured size or count, maximum and required reduction for oversized fields. |

Use the `workflow_assessor` test filter for both provider envelopes, mixed correction sequences, limits and blocker preservation. The preview shows the full range of choices. Each request narrows the schema using the sealed revision. Locations include `view`, `update` and up to the first 32 existing lines of `app.mjs`. The host also accepts explicit references to later existing lines. It rejects ranges, foreign filenames and guessed locations.

Both assessors receive `evidence_ids`. Each observed acceptance case contributes its one-based ID. Only failed invariants contribute `interface` or `replay`. A citation must match the criterion or use `inferred`. Factorium checks that relationship after schema validation. A location error followed by an evidence error can consume two corrections. Neither authorizes an extra revision or bypasses review.

A `decision_changed` stop rejects changes to protected verdicts and lost or reassigned blockers. Each blocker is matched by severity, criterion, ordered actions and expected value, including duplicate counts. Descriptive wording can change. Ambiguous obligation fields can stop the run with `ambiguous_assessment`. Rejected text stays out of subsequent prompts and saved history. Prior blockers remain scoped to the originating reviewer and revision. Earlier history can omit the optional fields above.

Use the `workflow_feedback` test filter to exercise field-specific corrections and run-scoped inspection. A workflow transition can include `problem`, `guidance` and `inspectable`. The authenticated workflow control `{"kind":"inspect_rejected","run":"<current run>","sequence":1}` returns only the screened answer for that turn. Keep rejected output out of ordinary snapshots, balance history, accepted artifacts and future requests. In corrections use only trusted diagnostic rules, schema field names, positions, counts and recognized decision values. Never include raw parser errors or model-supplied field names in a correction.

The same test filter covers single-use workflow approvals, local worker cancellation and late usage. The test harness enables legacy starts for isolated test sessions. SSH workers reject these commands. The tests inject loopback responses into the Rust driver and use temporary balances. For local worker tests, keep the managed worker’s input pipe open after its request line. Closing the pipe signals cancellation and container cleanup. Managed mode only accepts the local Docker socket.

Use the `workflow_size` filter for UTF-8 limits, request sizing, compaction and role-specific metering. The optional preview field `source_limit` accepts 1,024 through 8,192 bytes and defaults to 8,192. The server binds the limit, role templates and output allowances to the single-use approval. Only a complete screened frontend response can trigger local compaction or a size retry. The `resize` handoff and `size_retries` counter distinguish the one permitted paid size retry from format corrections and code repairs. A revision reports `generated_bytes`, `source_bytes` and `source_limit`. Compare the source digest against the exact accepted bytes.

Typed workflow requests have a 15 KiB serialized limit. The frontend reply envelope inside the provider response allows 24 KiB for escaped source and metadata. Other role replies allow 8 KiB. The transport response stays capped at 64 KiB. The local worker accepts 32 KiB input frames and enforces the 8 KiB source cap separately. Keep the smaller Manual proposal and streaming pilot limits separate. Reserve for the current role and all remaining calls needed to verify the revision before each dispatch.

Use the `workflow_static` test filter for source rejection and revalidation. The frontend prompt and TypeScript parser share the JavaScript lists in `config/sandbox-workflow.json`. Rebuild the sandbox when changing them. Before the first replay, worker exit 2 can carry a recognized rule and a one-based line and UTF-16 column in the original source. The host validates the location and supplies the guidance. The worker transition includes `validation: true`. Frontend receives the parent source, diagnostic and `finding_ids` including `validation`. Preserve the frozen examples, regression cases and unresolved review obligations. A malformed diagnostic, worker failure or interruption must stop the run without ordering a repair.

A code repair after a static rejection adds `validation.excerpt`, `validation.occurrence` and `validation.strategy` to the rule, position and guidance. The excerpt contains up to 48 Unicode characters on either side of the parser position in the screened parent. Treat it as untrusted source data. It stays out of the ledger, timeline and diagnostic report. The worker sends only a fixed rule and coordinates. The host maps codes such as `string_line_break`, `invalid_escape`, `unexpected_semicolon` and `missing_brace` to instructions. Unknown syntax diagnostics use the generic `syntax` rule. A repeated rule on a changed revision selects a simpler implementation strategy.

The approval preview binds `full_repairs` (the number of complete rounds after the initial build at maximum cost before corrections) and `repairs` (the conditional ceiling). Each failed static check saves two assessment calls. Recheck actual usage against both the grant and checkout balance before dispatch. Retain enough time and calls for verification. A stop with `insufficient_budget` or `insufficient_time` occurs before the next reservation. Run the Docker-enabled example suite with the `workflow_targeted_repair` filter for conditional capacity, UTF-16 positions, repeated failures, cost and time reserves, revalidation and assessor handoffs.

The browser suite also projects a synthetic repair on the 20-role map using the shared replay geometry. Hover and keyboard focus preview details. The reference layout contributes no execution evidence. It checks two tabs, missing and stale events, reconnect, restart, revision comparison, keyboard selection, reduced motion and phone layout. Set `SANDBOX_SCREENSHOTS` to a temporary directory to capture the fixture. The fixture intercepts requests in the test browser only.

Build the sandbox assets before running the Docker-enabled Rust suite. The `workflow_journal_journey` test launches Chrome against the sandbox router with a temporary ledger, loopback model replies and real Docker checks. It covers an empty button expectation, a same-role correction, a direct frontend repair for unsupported JavaScript, a separate replay repair for a hidden timestamp, reload and interactive use of the corrected journal. Run the example tests with the `workflow_correction` filter for per-role corrections, allowance exhaustion and dispatch guards. The compatibility fixture sends its selected correction flag. Track calls and corrections separately from accepted artifacts. Only typed validation codes can trigger a newly metered send. The injected provider is available only in test code. The separate `workflow_review_only_repair_obeys_quoted_rounds` case checks a reviewer finding and the spending boundary. See [Run with agents](ai.md#run-with-agents) for the user controls.

The local replay tests use the console’s locked TypeScript parser to admit a restricted JavaScript module with exported `view` and `update` functions. The host parses the module without executing it. Each scenario runs in two fresh offline containers under different clocks. Rust compares the state and screen at every action and checks the final expected value. The trace worker receives only source, action labels and a clock selection. Each revision allows up to three scenarios of 32 actions each. Infrastructure failures and malformed traces leave verification incomplete. Interactive sandbox previews still use the separate single-run worker.

Run `SANDBOX_DOCKER_TEST=1 cargo test --locked -p factorium-pilot --example developer_sandbox workflow_` to exercise the repair driver. The tests use fictional provider replies and include a real local worker round trip. A revision keeps its parent digest, frozen examples and both sets of findings. Each assessor receives the current checks and its own earlier blockers. A passing revision needs successful replay, two fresh passes and explicit resolution of earlier blockers. Unsupported requests, conflicting expectations, invalid evidence, repeated failures or exhausted limits stop the run. The fixture results do not establish live provider performance.

For integration tests use a non-root account, PostgreSQL 17 tools on PATH, OpenSSL and Chrome. Some tests expect the Temporal CLI at `.factorium/bin/temporal`. If absent, link your installed CLI once.

```sh
mkdir -p .factorium/bin
ln -s "$(command -v temporal)" .factorium/bin/temporal
```

The [GitHub Actions build](../.github/workflows/build.yml) runs five workspace jobs in parallel after the documentation checks. Each job has its own runner. If a job fails, open its **Check** step to find the commands for that suite. The other jobs continue so you can see all failures in one run.

Run the tests that cover the behavior you changed. Use a disposable environment without real credentials. These scripts start local services.

| Area | Command |
|---|---|
| All provider checks including the [offline module check](ai.md#check-a-module-offline) | `python3 -B tools/provider_flow.py --all --browser --faults` with the pinned Node and browser images |
| Workflow recovery | `python3 -B tools/test_phase1.py --temporal .factorium/bin/temporal` |
| Platform and browser reconnect | `python3 -B tools/phase2.py --browser` |
| Account lifecycle | `python3 -B tools/accounts.py` |
| GitHub sign-in, issues and drafts | `python3 -B tools/github_phase.py` |
| Managed runs and controls | `python3 -B tools/phase3.py` and `python3 -B tools/phase5.py` with both worker images |
| [Guided clarification](products.md#clarify-a-note), manual fallback, corrections and mobile conflicts | `python3 -B tools/agent_flow.py --case note_to_intent --browser --faults` |
| Reviewed module change, saved state and independent export | `python3 -B tools/agent_flow.py --case original_slice --browser --faults` with the pinned product images |
| Offline module tools, browser isolation and leases | `python3 -B tools/agent_flow.py --case isolated_tools --browser --faults` with the pinned product images |
| Advisory routing, overrides, model eligibility and held charges | `python3 -B tools/agent_flow.py --case route_limits --browser --faults` |
| Metered advisory turns, recovery and prompt controls | `python3 -B tools/agent_flow.py --case metered_turn --browser --faults` with local Temporal |
| [Desktop sign-in isolation](ai.md#desktop-sign-in-and-billing) and rejected client submissions | `python3 -B tools/provider_flow.py --case handoff --faults` |
| [Route comparisons](ai.md#compare-routes-locally), reservation races, restart, settlement and timing | `python3 -B tools/provider_flow.py --case routing --browser --faults` |
| [AI settings](ai.md#navigate-ai-settings), setup, accessible navigation and stale edits | `python3 -B tools/provider_flow.py --case settings --browser --faults` |
| [Connection API](ai.md#manage-saved-connections), credential recovery and loopback OAuth | `python3 -B tools/provider_flow.py --case connections --browser --faults` |
| [Compatible endpoints](ai.md#inspect-compatible-endpoints), quotas, redirects and malformed streams | `python3 -B tools/provider_flow.py --case endpoints --faults` |
| [OpenRouter discovery](ai.md#check-openrouter-routes-locally), price changes and receipt checks | `python3 -B tools/provider_flow.py --case openrouter --faults` |
| Provider migration, restart and rollback | `python3 -B tools/provider_flow.py --case gateway --browser --faults` |
| Provider settings and receipts | `python3 -B tools/phase6.py --browser` |
| Project launch and reviews | `python3 -B tools/phase7.py --browser` |
| Engineering and simulated delivery | `python3 -B tools/phase8.py --browser --demo-browser` with the Node image |
| Idea discovery and verified downloads | `python3 -B tools/phase9.py` |
| Guided tasks and working previews | `python3 -B tools/phase10.py --browser` |
| Private drafts and local imports | `python3 -B tools/phase11.py --browser` |
| Guided discovery and review | `python3 -B tools/discovery_pilot.py --conversation` |
| Provider recovery and authentication | `python3 -B tools/discovery_pilot.py --release --browser` |
| Workspace continuity | `python3 -B tools/product_flow.py --case workspace_resume --browser --faults` also checks the fixed offline starter with Temporal and the pinned Node image. |
| [Specialist questions](products.md#compare-evidence), feed authorization, rate limits and revoked reads | `python3 -B tools/agent_flow.py --case research_rights --browser --faults` with disposable loopback sources |
| [Release planning](products.md#define-a-product), evidence links, funding and export | `python3 -B tools/agent_flow.py --case brief_trace --browser --faults` |
| Research consent, provenance and withdrawal | `python3 -B tools/product_flow.py --case research_rights` |
| Definition and approval | `python3 -B tools/product_flow.py --case definition_trace` |
| [Design proposals](products.md#try-the-design), eligibility, keyboard preview and consent | `python3 -B tools/agent_flow.py --case design_fit --browser --faults` |
| [Engineering plan](products.md#review-the-engineering-plan), restart, invalid proposals and fencing | `python3 -B tools/agent_flow.py --case task_graph --browser --faults` with Docker and Temporal |
| [Offline source trial](products.md#offline-source-trial), clean rebuild and rollback | `python3 -B tools/agent_flow.py --case source_generation --runtime browser --browser --faults` |
| Concurrent edits, conflict review and independent checks | `python3 -B tools/agent_flow.py --case parallel_merge --browser --faults` |
| Repair limits, hidden cases and service compilation | `python3 -B tools/agent_flow.py --case repair_bounds --browser --faults` |
| [Offline outcome scoring](ai.md#score-agent-outcomes-offline), evidence integrity and budget limits | `python3 -B tools/agent_flow.py --case evaluation_integrity --faults` uses fictional inputs. Run `python3 -B tools/test_evaluate_agents.py` for the standalone tests. |
| Protected source evaluation and broken controls | `python3 -B tools/agent_flow.py --case protected_verdict --browser --faults` |
| [Portable trials](products.md#take-an-accepted-source-trial-with-you), isolated rebuilds and private Git reconciliation | `python3 -B tools/agent_flow.py --case portable_delivery --browser --faults` runs both profiles. Add `--runtime browser` or `--runtime service` for one profile. |
| Project activity, reconnect, disposable previews and rollback | `python3 -B tools/agent_flow.py --case visible_iteration --browser --faults` |
| Private service trial and damaged backup | `python3 -B tools/agent_flow.py --case source_generation --runtime service --faults` |
| Architecture options and constraints | `python3 -B tools/product_flow.py --case profile_fit --browser` |
| Design preview and independent build review | `python3 -B tools/product_flow.py --case design_consent --browser` |
| GitHub App permission checks for product delivery | `python3 -B tools/test_product_delivery.py` uses simulated installation responses. |
| Portable product and private delivery | `python3 -B tools/product_flow.py --case clean_handoff --browser` uses the same images, cache, temporary Git repositories and a simulated forge. |
| Private preview | With the same browser and cache, run `python3 -B tools/product_flow.py --case preview_restore --browser`. |
| Independent record checks | [Prepare the browser image](products.md#independent-record-checks) and starter cache. Run `python3 -B tools/product_flow.py --case repair_boundary --browser`. |
| Record changes | `python3 -B tools/product_flow.py --case parallel_patch --browser` uses the same local prerequisites as the private browser starter. |
| Private browser starter | [Prepare the cache](products.md#try-it-on-localhost), then run `python3 -B tools/product_flow.py --case clean_build --browser` with Docker, Temporal and the Node image. The combined product suite needs the same prerequisites. |
| Local pilot read and save timings | `python3 -B tools/discovery_pilot.py --load` |

### Check offline creation approvals

Run `python3 -B tools/creation_flow.py --case stale_quote --browser --faults` after building the debug workspace. The test creates a temporary signing key, database, Temporal server and fictional product. It checks approval expiry, competing reservations, audit rollback, worker lease recovery and reconciliation. Use the local services listed above. No provider key is needed.

Creation rehearsals are disabled by default and unavailable in release builds and role-switching demos. The test uses an offline quote for the current goal and exclusions. A reviewer must approve that exact request with a separate signing key. A valid worker attempt ends in `blocked` and releases the reservation. A stale approval ends in `cancelled`. A simulated uncertain outcome keeps its full hold until signed reconciliation. These rehearsal amounts have no effect on provider billing.

### Check module readiness

Build both pilot profiles with `cargo build --locked -p factorium-pilot` and `cargo build --locked --release -p factorium-pilot`. Use the isolated module prerequisites below, a local PostgreSQL installation and an environment without pilot or provider bindings.

Run `python3 -B tools/trial_flow.py --case readiness --browser --faults` for the [signed report](ai.md#inspect-module-readiness), stop and quarantine tests. The harness creates short-lived test identities and uses local containers. A passing test cannot certify an independent host or authorize paid execution.

### Test reviewed module requests

After [building both pilot profiles](#check-module-readiness), run these checks from the repository root.

```sh
cargo test --locked --release -p factorium-pilot --lib provider::trial::tests
python3 -B tools/trial_flow.py --case exact_request --browser --faults
python3 -B tools/trial_flow.py --case release_dispatch --browser --faults
python3 -B tools/trial_flow.py --case module_pair --browser --faults
python3 -B tools/trial_flow.py --case release_pair --browser --faults
```

The Rust tests inspect the HTTP request in memory and inject synthetic OpenAI and Anthropic responses. The Python checks use a disposable PostgreSQL ledger and a loopback HTTP peer. The exact request test races two dispatchers and checks that a malformed reply, redirect or oversized response leaves exactly one held reservation. Use `--all` to include worker isolation, readiness and the other trial cases.

The [release regression](../tools/test_release_dispatch.py) builds an optimized Rust unit-test executable offline. Only that executable substitutes the transport in the [operator command](ai.md#operator-dispatch-for-a-reviewed-module). The test generates temporary keys and fictional approvals and exercises both success and lost delivery against a disposable database. It rejects mismatched authorizations, rotated owner keys, changed credential bytes, expiry during request preparation, revoked scope and duplicate dispatch. It also tests withdrawal after key removal and duplicate late settlement. Keep provider bindings out of the test environment. A passing result cannot certify a real destination or authorize spending.

The pair test runs Chromium against the starter, the original module, the change and a rebuild from the reviewed export. It checks the original behavior, a new action and state after reload. It kills a local process before and after sending, withdraws the assignment and reconciles a late receipt twice to confirm one settlement. The two host identities are fictional. Both workers run on the same Docker host.

The `release_pair` regression uses two in-memory responses with fixture IDs. It checks both ledger settlements, refuses reuse of the original activation and verifies the change requires the same key and an unchanged [signed replay](ai.md#verify-an-original-module-and-a-change). It simulates the replay statement. The separate `module_pair` case exercises the browser checks.

For a reviewed change, sign the complete quote including `original`. The verifier signs a `trial.change.v2` baseline containing the quote digest as `subject`, the original suite digest, a passing result and the operator's signed `module.accept.v1` decision on the original lease, tree and observation. Keep the private checks out of provider requests. See the [pair verifier](ai.md#verify-an-original-module-and-a-change) for checking completed evidence.

The [review command](ai.md#review-an-exact-module-request) reads canonical JSON on standard input. The debug form takes a temporary directory. Release uses the fixed module evaluation directory, the socket at `/run/factorium-module` and the dedicated [module database](../crates/pilot/module.sql). Use the [offline test](../tools/trial_flow.py) as the request example. Each `preview` signs the array of `trial-preview`, overlay digest, role and input digest. The `reserve` action in release verifies decisions only. Each decision covers the action `send`, the role and the complete returned quote. The command rejects release dispatch and alternate roots. Keep the authenticated request and response bodies private.

### Check isolated module execution

Run `python3 -B tools/creation_flow.py --case isolated_build --browser --faults` from the repository root. Use Python 3.10+, OpenSSL, the locked console dependencies and a local Linux Docker engine with cgroup v2. Prepare the [Node worker image](#worker-images) and [Chromium image](products.md#independent-record-checks) first. The harness uses the local Docker socket and never pulls an image. Run container suites sequentially on a disposable development machine.

The harness creates temporary reviewer, builder and verifier keys. A signed 120-second authorization binds the source, worker recipe, images, resource limits and public key identities. The builder accepts one synthetic JavaScript module. A separate process checks the signed four-file package in a clean directory and observes a keyboard action and reload in Chromium. The expected values stay outside the disposable containers. The harness rejects archive input, changed files, reused leases, missing cleanup evidence and unsigned or mismatched observations.

Each role uses its own private working directory. A `STOP` file suspends new work there. A missing destruction receipt blocks reuse until the host recovers the recorded container and checks its removal. For cleanup failures, inspect Docker availability and the exact job label before retrying. Preserve the worker directory during recovery. Never remove unrelated containers.

This is a single-host offline exercise. Docker shares the host kernel. The separate processes and test signatures demonstrate the handoff on that machine only. Use fictional inputs, keep credentials out of the test environment and leave live evaluation disabled.

### Check creator planning

The disposable product demo enables manual creator entry. The two checks below also exercise the opt-in debug agent policy with a local HTTP fixture, temporary signing keys and independent test identities. Use the debug workspace and console builds, PostgreSQL tools and Chrome. Leave provider credentials and pilot environment variables unset.

```sh
python3 -B tools/creation_flow.py --case voice_control --browser --faults
python3 -B tools/creation_flow.py --case grounded_scope --browser --faults
python3 -B tools/creation_flow.py --case design_contract --browser --faults
python3 -B tools/creation_flow.py --case planned_work --browser --faults
```

The tests check exact quoted text, a stale browser tab, refusal to disclose, unsupported capabilities, changes to reviewer subjects and source withdrawal. Quote ranges count Unicode code points from zero and exclude the end position. Simulated advice demonstrates request handling and validation. It cannot measure how a real model interprets the note.

The design check requires local Chrome and the locked console dependencies. Rebuild the debug workspace after changing the evaluator, browser controls or console lockfile. The product demo starts its own observer. Its temporary private cases stay outside the checkout. Run on a disposable development machine. The test identities share a host and are intended only for simulation.

With creator drafts enabled, use the creator command payloads `design` with a [walkthrough](../crates/domain/src/product_design.rs) in `plan` and `choose_design` with the returned `digest` and `confirmed`. The dedicated design evaluator posts `next` and `commit` to `/v1/products/design-evaluation`. Only the engineering lead may post `next` and `decide` to `/v1/products/design-review`. Decisions use the current review digest, which includes the evaluator receipt. Supply a fresh command UUID and expected revision for each write. Replay identical requests with the original UUID after a lost response. See the [request fields](../crates/pilot/src/products/contract.rs).

For [engineering work](products.md#review-engineering-work), a debug workspace needs creator reviews and simulated agents. Set optional `products.work_model` to an enabled model ID to pin the work routes. A conflicting role override blocks the plan. In Settings inspect the suggested model, reason and maximum and open **Prompt versions** for the selected role. Previews use saved preferences. Exact eligibility is checked again for each request.

A reviewed lead suggestion or creator `plan_work` edit supplies an array of [tasks](../crates/domain/src/task_graph.rs) in `tasks`. Inspect `creator.work` before submitting `approve_work` with its `digest` and `confirmed`. The server attaches the approved inputs and full cost estimate. Unknown prices block approval.

### Rehearse creator source

Prepare the [local worker images](#worker-images), Chrome, the console dependencies and the debug workspace. Run `python3 -B tools/product_runner.py prepare` to audit the lockfiles and populate the local package cache for both browser starters. This preparation uses the package registry. Keep the starter directories clean. Run the following offline check from the repository root.

```sh
python3 -B tools/creation_flow.py --case original_app --browser --faults
```

This runs two fictional [creator builds](products.md#build-the-reviewed-local-source) with scripted provider replies, PostgreSQL and disposable containers. The authoring path is debug-only and requires creator review, simulated agents, generation, a separate build broker and a zero trial cap. An agent request specifies the approved `source_task` and role. Each response supplies a JSON array of path and source pairs inside `next` within the 1,024-byte turn limit. The pilot constructs the patch and records its input tree and origin. Build scripts, dependencies, imports policy and lockfile are immutable.

After all tasks merge, the owner may submit one manual replacement before building. The creator command `adjust_source` takes `confirmed`, the exact inventory `digest` and a [PatchV1](../crates/domain/src/creation.rs) under `patch`. It must name an assigned source path and the current input tree, base and output hashes. Use SHA-256 of the UTF-8 file content. Author tests stay protected. A failed author build permits one manual repair. Both operations preserve prior origins and invalidate the previous build subject.

Use the creator command `build_work` with `confirmed` and the current inventory digest. For a separately configured local pilot, run `python3 -B tools/author_worker.py` with `PILOT_PORT` and a short-lived `BROKER_ASSERTION_FILE` outside the checkout. This processes the current queue once over loopback. A worker must finish on the same lease and inventory within three minutes. A lost or expired lease cannot promote a result.

### Check a creator build independently

Use the [creator source prerequisites](#rehearse-creator-source). The following offline exercise runs the design and build evaluators as separate local processes with fictional inputs and temporary credentials.

```sh
python3 -B tools/creation_flow.py --case false_green --browser --faults
```

For a configured debug pilot, set separate identities for `products.design_evaluator`, `products.build_broker` and `products.evaluator`. Run the following commands at the indicated steps. Both evaluators use `PILOT_PORT` and a dedicated `DESIGN_CASE_DIR` outside the checkout owned by the worker account with mode `0700`. Set `EVALUATOR_ASSERTION_FILE` to the corresponding short-lived identity file outside that directory for each command. Use fictional examples on a trusted local machine.

- After choosing the design, run `python3 -B tools/design_evaluator.py source-once` as the design evaluator. Keep the private cases available to the build evaluator for the entire review, including repairs. The ordinary demo uses temporary cases.
- After a successful author build, request a separate reviewed `review` turn for `source_task` `:critique0`. The JSON in `next` contains a short `reason` and a `finding` of `clear`, `concern` or `critical`. Applying a critical finding stops work immediately. Other accepted critiques queue evaluation.
- Run `python3 -B tools/creation_verifier.py source-once` as the evaluator. The worker claims the exact inventory for three minutes, validates the private examples, rebuilds from locked inputs and runs offline Chromium at 320 and 1280 pixels. The authenticated result binds the source, distribution, criterion, environment, evaluator code and suite. A missing case or worker failure blocks verification.
- For a repair, request `:repair1` or `:repair2` from the owner of the assigned path. Return the same `path` and revised `source` as one JSON object in `next`. Rebuild and repeat with `:critique1` or `:critique2`. After a repair the manual edit route stays closed. Keep the private cases through any preview changes and undo. Remove the private case directory when finished.

The checks cover one local record with a named input, a Save action, an alert for errors and an output for the saved value. They cannot evaluate arbitrary prose requirements or establish production isolation. Keep the evaluator inputs, credentials and private case directory away from authors and generated programs.

### Try a creator revision

Use the [independent check prerequisites](#check-a-creator-build-independently). This disposable exercise runs a fictional count app, a reviewed frontend edit and the [owner controls](products.md#try-a-creator-app) with simulated replies.

```sh
python3 -B tools/creation_flow.py --case stale_copy --browser --faults
```

For a configured debug pilot, apply the current schema and enable `products.preview`. The app must store one string in IndexedDB database `local` version 1, store `data`, key 1. The evaluator uses a separate page to seed and read this record on an isolated origin for each version. The operator console never loads the app bundle.

- Read `GET /v1/products/{id}/iteration?after=0` as the owner. Use the returned `version` for `POST /v1/products/{id}/creator-preview` with `confirmed: true`, a fresh UUID in `command_id` and an `action`. Use `open` first. Optional `seconds` ranges from 2 to 900, defaults to 600 and cannot extend work approval. Refresh after every change. If a reply is lost, retry the same request or reload current state before making another decision.
- For queued actions (`save` with a string `value`, `reload`, `migrate`, `promote`, `increment`, `undo`), run `python3 -B tools/product_preview.py creator-once` as the evaluator with the same `PILOT_PORT`, `EVALUATOR_ASSERTION_FILE` and `DESIGN_CASE_DIR` as source verification. Each worker claim lasts two minutes. Use `cancel` to discard an interrupted action. The immediate controls are `pause`, `resume` and permanent `revoke`.
- For a verified count, prepare the change in the console. After work approval, the reviewed frontend task `:change` supplies one JSON object in `next` with `path` set to `src/View.tsx` and the replacement `source`. Keep the original controls and add a button named **Add one**. Rebuild, review and verify the revised tree. Migration and undo repeat the independent checks against copied data. Promotion requires explicit acceptance and a current tested copy.

### Configure and verify a creator download

Use the [creator revision setup](#try-a-creator-revision). To rehearse a complete export with disposable keys, simulated replies and an offline browser, run the following command with OpenSSL 3 or newer on PATH.

```sh
python3 -B tools/creation_flow.py --case portable_build --browser --faults
```

For a configured debug pilot, provision a dedicated Ed25519 private key as PKCS#8 DER in `PILOT_DIR/creator-export.der` before startup. Keep the directory private and outside the checkout. Make only the public PEM available through a trusted channel. The key fingerprint is SHA-256 of the raw 32-byte public key. Missing signing material disables the download controls. Never reuse the identity, settings or reviewer keys.

While the accepted counter is open, the owner can inspect `GET /v1/products/{id}/creator-export`. POST to the same path with the returned `digest` and `version`, the current draft `expected_revision`, a fresh UUID in `command_id`, `consent: true` and `action` set to `download` or `backup`. Each needs separate consent and a distinct UUID. An identical retry while current returns the same result. Recheck after an edit, expiry or pause.

Use a trusted copy of [verify_product.py](../tools/verify_product.py) with Python 3.10+ and OpenSSL. Supply the SHA-256 and acceptance pin collected before download as `ARCHIVE_SHA` and `ACCEPTANCE`. These commands assume the archive is named `product.tar` and the independently obtained public key is `creator.pem`. The first command works with just the verifier and these inputs. Use an empty, private destination.

```sh
python3 -I -B tools/verify_product.py product.tar --sha256 "$ARCHIVE_SHA" --acceptance "$ACCEPTANCE" --creator-key creator.pem --extract snapshot
```

The `creator-browser.v1` verifier checks the signature, receipt, exact source tree, distribution pin, path and size limits, fixed launch commands, dependency lock and license inventory. Inspect the files before use. For a local rehearsal from this checkout with the approved product cache and pinned images already installed, run the following command. It tests in one disposable environment, rebuilds in a clean second one and starts the loopback server in an offline browser worker. The report is a local measurement.

```sh
python3 -B tools/verify_product.py product.tar --sha256 "$ARCHIVE_SHA" --acceptance "$ACCEPTANCE" --creator-key creator.pem --build --creator-report measurement.json
```

For independent reproduction, a different operator must start on a fresh separate host, verify the inputs there, then follow the packaged README and ARCHITECTURE guides with external networking blocked, an approved matching offline cache and no Factorium services, model access or manual edits. Run the public tests and clean build separately. Confirm the distribution digest, local save, increment and reload. Keep the replay report, host evidence and decision separately. Stop on any mismatch.

Only after these checks, the independent operator and host custodian can separately sign the exact UTF-8 `statement` string returned by inspection with distinct Ed25519 keys. Compare its archive, manifest, tree, distribution and receipt to the measured results first. Sign the decoded string without an extra newline. Provision their independently trusted public keys as SubjectPublicKeyInfo DER in `creator-reproducer.pub.der` and `creator-host.pub.der` under `PILOT_DIR`. Install the corresponding raw detached signatures as `creator-reproducer.sig` and `creator-host.sig` and restart the pilot. It checks this pair against the current archive. Missing, reused or mismatched signatures leave the status pending. The attestations rely on the operator’s identity and host review process. They confer no deployment or repository permissions.

### Rehearse a module change and a lost reply

Use the [isolated worker prerequisites](#check-isolated-module-execution), a non-root account, PostgreSQL 17 tools and the debug workspace build. The optional release build below lets the tests check that binary too. Run from the repository root in a shell without model keys, pilot configuration or a database URL.

```sh
export CARGO_TARGET_DIR="$PWD/target"
cargo build --locked -p factorium-pilot --release
python3 -B -m unittest discover -s tools -p test_creation_evidence.py
python3 -B tools/creation_flow.py --case lost_reply --browser --faults
```

The browser check uses a local HTTP simulator to propose a small counter and then add a second action. It checks the empty starter, saves state across reloads, repeats the original interaction, verifies the change and rebuilds the signed export in a separate disposable worker. The harness creates and discards a local database and signing keys. The rebuild shares the Docker host. The test cannot certify an external service or independent operator.

The debug `module-rehearsal` command accepts only the loopback fixture. The separate release `module-evaluate` command is restricted to authenticated previews against a dedicated signed assignment. It accepts no directory argument or pilot credentials and has no live dispatch or provider key support. Normal pilot sessions and the offline module lab cannot start an evaluation.

| Observed state | Meaning |
|---|---|
| Reserved | Both reviewers saw the exact request and approved its ceiling. No request has left the worker. |
| Held | Dispatch may have started. Keep the maximum reserved. A retry cannot send it again. |
| Settled | The signed usage receipt matches the request, provider ID and price. Settlement alone cannot establish that any source was received. |
| Withdrawn | Stop future previews, sends and proof acceptance. Unresolved accounting can still be reconciled. Previously copied files cannot be recalled. |

If a test fails, check the local database and Docker prerequisites first. A replay, expired lease, changed review subject, mismatched usage or missing cleanup receipt invalidates the affected evidence. Run a fresh fictional exercise to create a new assignment. Never relabel loopback evidence as a live result.

### Check a signed creator trial

Use Python 3.10+ and OpenSSL from the repository root. For the focused test, leave pilot configuration, provider credentials and database variables unset. It creates disposable signers, a private registration and a replay journal in a temporary directory.

```sh
python3 -B tools/creation_flow.py --case evidence_chain --browser --faults
```

The [private record verifier](../tools/creation_evidence.py) authenticates a single registered browser route. See the [operator instructions](ai.md#verify-a-signed-creator-trial) before running it on a real record. [FictionalCohort](../tools/test_creation_evidence.py) shows the exact JSON fields, role assignments, event ordering and signature inputs for a simulated trial. Keep its disposable keys separate from any operational trust directory.

| Record | Validation |
|---|---|
| `policy`, `registration` and `scope` | Freeze the generator, role prompts, model, tariff, region, profile, starter, images, grader, limits, rubric and failure policy. Select assignments after freeze. Bind each note to a distinct protected suite and each person or interruption to a registered slot. Times are integer Unix milliseconds. |
| `grants` and `prerequisites` | Match the custodian’s active scope, key fingerprints, authorization window and separate attestations for the prior module and product trials. Keep their assignments outside the measured set. |
| `attempts` | Supply one history per assignment in registration order. Retain failed calls and repairs in the original history. Link each event to the previous one. Operator and reviewer approve the quote, the gateway signs the response and settlement, and a separate usage signer confirms the billable counts. |
| Product checks | Reconstruct the file inventory from role-owned edits. Check the failed starter, build, protected behavior, requested change, retest, acceptance, documentation, export and independent rebuild. The Android voice control ends with clarification and an unsupported decision. |
| `trials` and `close` | Check observer signatures, consent references, interruptions, creator outcomes, sign-offs, interval coverage and final accounting. Active reservations count at their maximum until settlement. A held result keeps its reservation and blocks qualification. |

Use SHA-256 over compact, key-sorted UTF-8 JSON for receipt subjects. The signed envelope contains `payload` and a base64 `signature`. Signatures use the [worker convention](../tools/creation_worker.py) with OpenSSL and SHA-256. The verifier recomputes the scorer’s registration binding separately. It passes only derived observations to the [aggregate scorer](../tools/evaluate_agents.py). The checker trusts the provisioned authorities to report authentic measurements. It cannot independently observe a remote provider, inspect an external machine or confirm a person’s identity.

### Comparing first actions

For fictional inputs, set `FACTORIUM_CAPTURE` to a JSON array file of objects with unique `id` and `note` strings and `FACTORIUM_CAPTURE_OUT` to an unused local output path during the private draft browser test. Keep both files outside the checkout. The capture substitutes the note in a saved draft response and records the first rendered Studio panel. Check for missing panels before comparing.

Use `python3 -B tools/score_discovery.py ratings.json` on adjudicated ratings. Supply one row per case in a JSON array. Include unique string `id`, string `domain`, `preferred` (model, local or tie), `status` (ok, refusal or timeout), integer counts `preserved` and `constraints`, and boolean labels `useful`, `reversal`, `fabrication`, `repeat`, `irrelevant`, `false_confirmation` and `missed_question`. The scorer counts timeouts and refusals as misses. It cannot establish the independence or quality of the ratings.

## Worker images

The engineering example requires the pinned Node image. The managed GeoJSON workflow also requires the Rust image. Use a dedicated development machine with a trusted Docker daemon available at `/var/run/docker.sock`. Keep the socket away from untrusted code.

```sh
docker pull node@sha256:83d923b3c7447fd998cbada9d918d67f64efc7375a104f4ce681f0e8cd496400
docker pull rust@sha256:77237dd363a0b127bb5ef532c2d64c0deb380b738e43a9c4bdac73398d6d0a08
```

Both source generation checks use the [locked starter cache](products.md#try-it-on-localhost), console dependencies and a pinned browser. The browser project check also uses Temporal and local PostgreSQL. The service trial adds the Rust image above and its own database image.

```sh
docker pull mcr.microsoft.com/playwright@sha256:6446946a1d9fd62d9ae501312a2d76a43ee688542b21622056a372959b65d63d
docker pull postgres@sha256:8b91ad9fee480dd9c050dd82285299bd6922db2a7cf19afb00fdb936ec561ce5
```

The service check runs a fixed React booking example with a Rust API and a disposable PostgreSQL cluster. It uses internal Docker networks, fresh fictional identities, temporary storage and no published port. It checks simultaneous writes, per-tenant reads, upgrades, rollback, restore and cleanup. Run `python3 -B tools/service_trial.py` for both recovery cases alone. A failed isolation or recovery check fails the trial. This example grants no shared-service build or deployment permission.

See [pilot operations](operations.md#release-and-infrastructure) for the build artifacts, deployment requirements and incident procedures.

### Local route policy

The Rust domain module `adaptive` validates host-supplied local project facts and produces one inclusion decision per catalog role. A proposal can order peers within a phase. It cannot supply executable tasks, remove a required gate or grant permission. Run `cargo test --locked --offline -p factorium-domain --test adaptive` for route selection, rejection and replay checks. The synthetic pilot remains separate.

`adaptive::schedule` derives ready assignments from completed dependencies. One pending provider request prevents another paid claim. Forecasts use integer microdollars and report call, time and funding deficits independently. The sandbox saves local scheduling events inside the encrypted checkpoint alongside settlement. Run `cargo test --locked --offline -p factorium-pilot --example developer_sandbox adaptive_` for the budget and restart fixtures.

The `provider::specialists` adapter accepts catalog IDs and binds an assessment to a context digest. A reply must provide one ordered step per supplied acceptance example and cite the supplied references in order. This checks reference identity. Local tests and independent review still need to establish correctness. Only a technical lead can propose frontend-first ordering. Run `cargo test --locked --offline -p factorium-pilot --lib adaptive_` to exercise the structured contracts using fictional responses.

Direct admission requires an explicit local data classification. The saved run binds the route to the original facts, policy, adapter versions and project instructions. Before continuing, the host recompiles the approved route and checks the current graph against any permitted lead decision. The status view exposes digests of project instructions. A change to the pinned inputs invalidates continuation.

### Local specialist scheduling

The opt-in scheduler freezes an approved proposal before the technical lead and QA lead prepare architecture and test instructions. Client and service work have separate owners. Both can be ready together, with a single paid request in flight. Independent local rendering can overlap the service request. An ordered lead decision disables that overlap. The integration specialist reviews the two choices before the local worker assembles files. The generated client, service and database migration use local templates. A missing or blocked integration report prevents assembly.

A proposed fix that repeats the current field value is an invalid assessment. It leaves the source and observations intact. Recovery checks the number of calls still needed, the remaining slots, time and available funds. An invalid QA response with only one slot left cannot cover both QA and independent review. The saved original stays available for inspection.

An optional repair on the standard specialist route reserves four additional turns for the responsible builder, integration, QA automation and independent review. Reassembly and local checks must run again within the original stage deadline. Each stage allows at most 13 attempts, including invalid replies. A repeat defect, disputed finding or insufficient time stops work.

The specialist preview requires a guide and a creator walkthrough for the same checked source. Private copy drafts are optional and require human review. Changes to accepted versions start a fresh proposal and test a copy of compatible records. Close the preview before requesting a separate Insights report. It uses your fictional observations and a version reference, with explicit consent and a new quote. No monitoring or publishing is enabled. Optional startup measurements use host timings to readiness for the initial and restarted workers. Compatible version changes rehearse reversible field mapping on the host and send only the outcome to specialists. Production performance and disaster recovery remain unverified.

The specialist map uses the Vivid team colors and the original twenty positions. Hover or focus for the current status and dependencies. Select a role to pin its evidence and handoff history. Escape returns to the current task. The host tools below the canvas have their own identities. The reference paths show how teams relate. The inspector lists the dependencies of the selected assignment. A local run cannot approve a pull request, deployment or publication.

The inspector totals recorded intervals across attempts. Service time runs from a claim to its recorded outcome. Waiting time spans the latest dependency or previous attempt to the next claim, including pauses, offline time and approvals. Missing intervals are omitted. A failed response can still have a cost. Use **Full record** or copy the evidence for a closer review.

For the extended local tests, run `PERSONAL_DOCKER_TEST=1 cargo test --locked --offline -p factorium-pilot --example developer_sandbox adaptive_ -- --test-threads=1`. Use the Docker and Chrome setup above. The tests use fictional provider replies. To capture the sample collections on desktop and phone, set `SANDBOX_SCREENSHOTS` to an existing private directory outside version control.

Edit specialist preferences before requesting a quote. Each addition is limited to 480 UTF-8 bytes and applies only to the new project. Compare or reset edits in **Specialist instructions**. The host still enforces the response shape and available tools.
