# Engineering pilot

The pilot tests a change to one CommonJS function. Planning, code generation, branch creation and the draft pull request each have their own approval. The [planning workspace](planning.md) does not start these actions.

For an idea without an approved repository, use [private discovery](planning.md#private-discovery) or the [discovery pilot](ai.md#review-one-discovery-request). An engineering plan draws on an issue and a specific source module. Its acceptance criteria describe how to check the proposed change. They provide no evidence of customer demand.

## Local walkthrough

To try the engineering example, follow the [local prerequisites](../README.md#create-a-project-locally), install Chrome for browser tests, start Docker and prepare the [pinned Node image](development.md#worker-images). Use a disposable checkout without external credentials or gateway overrides.

```sh
export CARGO_TARGET_DIR="$PWD/target"
cargo build --workspace --locked
npm --prefix apps/console ci
npm --prefix apps/console run build
python3 -B tools/phase2.py --demo --factory --engineering --temporal temporal
```

Keep the printed loopback addresses private. Anyone who can reach them can assume the demo identities. The launcher discards this data on exit.

1. Enter the local session and select **Open engineering pilot** or open the printed operator URL. This separate service receives no draft, credentials or approval from the planning workspace. During authorized deployment, `FACTORIUM_ENGINEERING_ORIGIN` links to the HTTPS pilot gateway. The gateway authenticates every role.
2. Use the prefilled distance example and choose **Request a plan**. Open the reviewer URL, refresh and inspect the request before **Approve and send**. The demonstration always returns the same example. In the operator window refresh, answer the question about zero and request code generation. Repeat the independent review.
3. The local runner tests both implementations in Docker. Refresh the operator window to see the result. After a pass, request branch review. In the reviewer window inspect the change, enter a reason and approve. Repeat for the draft PR after simulated CI succeeds. All GitHub and model responses here are local doubles. The pilot never merges.
4. To test routing, use the printed admin Settings link. Save Auto for a provider or override one role. Changing settings invalidates pending reviews. Start a new request and inspect the selection reason and maximum charge.

After [test setup](development.md#local-checks), run `python3 -B tools/phase7.py --browser` for both planning paths and `python3 -B tools/phase8.py --browser --demo-browser` for engineering and the simulated delivery walkthrough. The drill intentionally runs a failing candidate to confirm that a regression blocks delivery. See [the fixture](../tools/phase8.py) for synthetic source, tests, policy and identities. Replace every binding through a reviewed deployment before real use.

## Configure a repository

Start with the [pilot deployment and API requirements](operations.md). Model selection and budgets are managed in [AI settings](ai.md). Only enable repository access with the repository owner’s authorization.

Add an optional `engineering` object to the approved pilot policy containing `source`, `source_sha256`, `tests` and `tests_sha256`. Paths are repository relative with no hidden or parent components. Hash the exact approved UTF-8 bytes using SHA-256, lowercase hexadecimal. The source is a `.cjs` module and tests are a `.json` array with 1–16 objects containing `input` and `expected`. Each file is limited to 3,072 bytes. The operator sends `{"action":"inspect"}` to `POST /pilot` with the existing pilot headers. Inspection reads tree metadata and only the two approved regular blobs. It fails closed on a truncated tree, unexpected permissions, source mismatch or unsupported file. Treat outputs and stored job data as private. Inspecting does not call a model.

## Approved code generation

With engineering enabled, an operator can request `backend` with a configured provider and model. The reviewer sees the exact issue and module before approving the use of the model. The service re-inspects the source, checks policy generation and rate limits, and reserves the configured maximum before sending. The two supported transports are Anthropic Messages and OpenAI Responses. The request includes the catalog backend instructions, source path, source text and approved issue fields. Test vectors remain server-side. The only allowed output fields are `replacement` and `rationale`. A complete response is a proposal only. Tool requests, incomplete or malformed responses and timeouts retain the reservation. Do not retry uncertain sends automatically.

## Independent verification

Prepare the [pinned Node image](development.md#worker-images) on a dedicated disposable runner. Run [the verifier](../tools/engineering_runner.py) outside the API service. Give this host access to its isolated Docker daemon and a separate PostgreSQL login named `pilot_runner`. Restrict it to the following grants after migration. Use PostgreSQL service configuration with verified TLS, a protected password file and the normal libpq environment. No provider, repository or API credentials belong on this worker.

```sql
GRANT SELECT ON pilot_pending TO pilot_runner;
GRANT EXECUTE ON FUNCTION pilot_record_check(text,jsonb) TO pilot_runner;
```

Run `python3 -B tools/engineering_runner.py` once per candidate or schedule it on that host. One invocation checks one eligible job. The database accepts only the first report for an enabled current-generation candidate. A crash before recording permits another isolated run. The runner is a trusted verifier. Its identity and host need independent protection.

Each approved input runs first against the original and then the proposed module in fresh unprivileged containers. The runner passes one JSON value into a synchronous CommonJS function. It compares returned JSON outside the container and records boolean results, image and content digests. A passing repair must fix an observed mismatch and pass every case. Missing output, process errors, timeouts, oversized output and unchanged files cannot pass. These examples cannot establish overall correctness or replace protected CI. No repository command or module executes on the host.

## Branch and draft PR approvals

Publishing is disabled unless the policy owner adds `engineering.delivery` with `operator_login`, `operator_id`, `reviewer_login`, `reviewer_id`, `check` and `check_app`. Bind each verified gateway subject to the corresponding GitHub identity and numeric user ID during policy approval. The pilot uses these explicit mappings, separate from [account linking](github.md). Both must still have write or higher access. Configure an installation for one repository with scoped contents, checks, issue and pull request permissions. Require branch protections and isolated, secret-free push checks for untrusted contributions. Creating the branch can start CI before a PR exists.

1. The operator posts `propose` with the completed job digest and kind `branch`. The server requires current generation, fresh issue, matching file hashes and a passing independent report. Review the entire proposed replacement against the original.
2. A distinct reviewer posts `decide` with job digest, exact proposal subject, boolean approve and reason. Approval spends a durable one-use claim before the first write. The integration uses [Git trees](https://docs.github.com/en/rest/git/trees) and [references](https://docs.github.com/en/rest/git/refs) to create one new branch. It never updates an existing ref.
3. After push CI, request kind `draft` and review again. The branch commit, parent, file, returned blob and [latest checks](https://docs.github.com/en/rest/checks/runs) must match. The named check must come from the approved app. All latest checks must be complete and successful within one page. Approval binds both commits, check ID, title, body and candidate. Only a [draft pull request](https://docs.github.com/en/rest/pulls/pulls) is permitted.
4. A rejected or expired proposal needs a fresh review. A sending record can mean the service lost a response. Use `reconcile` with the job digest and subject. It performs read-only checks. Investigate missing, ambiguous or mismatched receipts manually. Never repeat a write on uncertainty. A stop cannot recall in-flight operations. GitHub accepts branch names, so final verification detects residual ref races after a write. No automatic merge, release or deployment.

## Request a change

In the pilot review console choose **Repository change** for the backend role. Request independent review, inspect the issue and code, then approve or reject. Refresh after the verifier runs. A passing job with publishing enabled exposes **Request branch review**, followed by **Request draft PR review** after branch confirmation and CI. A different authenticated reviewer handles each write.

## Idea to reviewed implementation request

In an engineering-enabled pilot, enter an idea in ordinary language. The project administrator has already approved the repository, issue and data-sharing boundaries. **Request a plan** creates a Product assignment for review. An independent reviewer checks the actual model input and maximum cost before sending. The structured response covers the outcome, acceptance criteria, testable steps, questions, risks and implementation complexity. Confirm the proposal and answer questions, or submit a revised note. If the idea cannot be implemented within the approved module, stop and revisit scope.

The API accepts a request with product role and intent `{"kind":"idea","note":"Show distances as positive values"}`. The next request uses backend role with `{"kind":"build","plan":"<completed job digest>","answers":"Keep zero unchanged"}`. Both need a provider and independent approval. The service rechecks policy, generation, issue, source and branch and attaches the stored plan and answers. For automatic coding requests a planner recommendation can raise the target from standard to advanced. Sensitive terms also raise the target. The model cannot grant itself a vendor, price, spending limit or GitHub action. A direct repository change from an existing issue remains available for experienced operators.
