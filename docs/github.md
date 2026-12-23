# GitHub integration

Start with [local accounts](accounts.md). To try the connector without contacting GitHub, follow the [test setup](development.md#local-checks) and run `python3 -B tools/github_phase.py`. It uses simulated services and a disposable key. The configuration below is for an explicitly authorized GitHub App. Keep secrets out of version control and use the minimum permissions for the operation.

For private app exports, see [optional private GitHub delivery](products.md#optional-private-github-delivery). That pilot uses separate credentials and one approval per action.

## GitHub sign-in

Register a GitHub App with callback `http://127.0.0.1:4210/v1/github/callback`. Set `FACTORIUM_GH_MODE=github`, `FACTORIUM_GH_CLIENT_ID` and `FACTORIUM_GH_CLIENT_SECRET` in the launch environment. Use `python3 -B tools/phase2.py --demo --keep-data --temporal temporal --port 4210`. Choose an unused port and match the registered URL exactly. The test-only mode accepts only a loopback port and uses fixed disposable OAuth credentials.

1. Sign up or sign in locally. Open **Account → Link GitHub** and authorize the app. A registered local account and an explicit link are required. There is no email matching, automatic membership or linking to a seeded role.
2. Sign out and choose **Sign in with GitHub**. The [GitHub App authorization flow](https://docs.github.com/en/apps/creating-github-apps/authenticating-with-a-github-app/generating-a-user-access-token-for-a-github-app) uses a one-use, browser-bound five-minute state, S256 PKCE and a server-side code exchange. The user token is used transiently for the authenticated user lookup. The stable GitHub ID and app realm select the existing enabled account. A successful login issues the usual Factorium session.
3. **Unlink GitHub** removes the binding and expires other sessions. Password recovery remains local. This login is independent of organization SAML enforcement and GitHub App installations.

HTTP routes use `/v1/github` as the prefix. GET the root for capabilities and linkage. POST `/start` with `link` true or false, follow the returned authorization URL and let GitHub redirect to GET `/callback`. POST `/unlink` to disconnect the identity. Browser writes use the same X-Factorium header as account management.

## Repository onboarding

For an authorized GitHub App installation, supply `FACTORIUM_GH_INSTALLATION` (one numeric ID), `FACTORIUM_GH_REPOSITORIES` (comma-separated repository IDs, up to 100) and `FACTORIUM_GH_KEY_FILE` (path to a protected RSA PEM). The app needs Issues read and Metadata read. Omit these variables for identity-only mode.

An administrator opens **Account → GitHub workspace** and selects **Connect repository**. Each operation uses a [signed App JWT](https://docs.github.com/en/apps/creating-github-apps/authenticating-with-a-github-app/generating-a-json-web-token-jwt-for-a-github-app) and requests a [repository-specific installation token](https://docs.github.com/en/apps/creating-github-apps/authenticating-with-a-github-app/generating-an-installation-access-token-for-a-github-app). The connector checks the granted permissions and exact repository ID, and rejects archived or disabled repositories. Revalidate after a rename or branch change. Disconnect blocks future operations locally even if GitHub is unavailable. Remove the installation separately in GitHub to revoke upstream access.

GET `/repositories` lists the allowed IDs and existing bindings for project administrators, operators, editors and approvers. Only admins can POST `connect` or `disconnect` with `action`, `repository`, `expected` version (initially zero) and a unique `key`. The binding is scoped to the current project, GitHub App realm, installation and repository ID. Changing app configuration does not transfer previous bindings. Avoid granting elevated project roles to untrusted users.

## Issue synchronization

In **GitHub workspace**, admins and operators choose **Sync issues**. Editors and approvers can refresh the local list. GET and POST `/repositories/{id}/issues` respectively read and synchronize the inbox. The service verifies the live installation scope and bound name and default branch before returning cached records. A full sync requests open and closed records in pages of 100, up to 1,000 entries including PRs. Larger imports fail atomically. [GitHub's issue list](https://docs.github.com/en/rest/issues/issues#list-repository-issues) also returns PRs, which the importer skips.

For push updates configure Issues events, JSON delivery and a random `FACTORIUM_GH_WEBHOOK_SECRET` of at least 32 characters. The loopback endpoint is POST `/v1/github/webhook`. A real delivery needs a separately approved HTTPS ingress exposing only this endpoint. The handler [validates the signature](https://docs.github.com/en/webhooks/using-webhooks/validating-webhook-deliveries) over the original bytes, checks installation and repository and records the delivery ID and digest together with the update. The body limit is 512 KiB. Retry failed deliveries from GitHub. Repeated identical deliveries have no effect. Conflicting IDs return 409.

The server fetches canonical issue metadata on notification. Signed deletion or transfer events remove the item from the list. Older observations cannot overwrite newer revisions. Absence from a list is insufficient to infer deletion. History retains title, IDs, state and source timestamp. The inbox shows the latest 1,000 issue numbers. Text stays untrusted. There is no automatic agent dispatch, comment or body import, outbound issue editing or update of the synthetic example issue. Determine retention before connecting private sources.

## Independently approved draft PRs

Keep draft creation disabled until a repository owner authorizes the exact installation, repositories, CI source and reviewer. In addition to the permissions for repository onboarding, grant the installation Contents read, Checks read and Pull requests write. Enable all four settings in the control plane's launch environment.

| Setting | Required value |
|---|---|
| `FACTORIUM_GH_DRAFTS` | `enabled` |
| `FACTORIUM_GH_REVIEWER` | Numeric GitHub user ID of the independent maintainer |
| `FACTORIUM_GH_CHECK_APP` | Numeric GitHub App ID producing the trusted check |
| `FACTORIUM_GH_CHECK` | Exact check run name on the proposed head commit |

Use a check whose definition is protected against modification by the proposed change. Factorium checks the reported result and producing app. It cannot assess CI quality or prove what the workflow tested. The single-project demo uses one reviewer and check policy across the allowlist. The fixture workflow, its grants and its policy on external effects stay separate. This connector can [open a draft](https://docs.github.com/en/rest/pulls/pulls#create-a-pull-request). It has no branch creation, push, merge or deployment route.

1. An administrator assigns **operator** and **editor** to two different registered accounts under **Project members**. Each person links their own GitHub account, then signs out and signs in through GitHub. Seeded sessions and local passwords cannot submit or approve a draft.
2. In **Account → GitHub workspace**, the operator syncs issues, enters an open issue number, a same-repository head branch that already exists, title, description, UAT evidence and cost in micros. Choose **Request review**. This saves a proposal for 30 minutes. The cost is checked against the project cap. The cost and UAT statements are supplied by the operator and require human verification.
3. The designated editor refreshes drafts, expands the proposal, compares commits and inspects the exact text, issue, CI evidence, cost and request digest. Enter a reason and choose **Reject** or **Approve and create draft PR**. Approval requires current GitHub write or higher repository access. The PR is attributed to the installation. Local audit records identify the humans.
4. A changed binding, project generation, policy, issue revision, commit or required check invalidates approval. All returned latest checks must be complete and successful, within a single page of 100. Exactly one must match the configured name and app. Review a fresh proposal after changes. Reject obsolete requests.

### API and recovery

GET `/repositories/{id}/drafts` returns the latest 50 requests and available controls. POST there with a unique `key`, `issue`, `head`, `title`, `body`, `uat` and `cost_micros`. The submitted body includes an issue reference and a per-request marker. POST to `/repositories/{id}/drafts/{uuid}` with the original `digest`, a nonempty `reason` and `action` of `approve`, `reject` or `reconcile`. An identical repeated approval reads the existing status. A conflicting or expired approval returns 409.

The durable `sending` claim spends approval. A project stop or disconnect after this point cannot recall an in-flight request. GitHub accepts branch names, so a branch can still move during creation. An unverified response may mean a PR exists. Never resubmit blindly. Use **Reconcile with GitHub** to look up the exact draft by branch pair, repository, marker, title, body and both SHAs. Reconciliation performs no PR write. A missing or ambiguous match requires manual investigation, including a crash before the outbound request. The branch stays blocked during uncertainty. A confirmed revision is protected against duplicate dispatch even if the remote list is stale.

Correlate `github_drafts.id` with the audit detail ID for `github.draft_proposed`, `github.draft_approved`, `github.draft_rejected`, `github.draft_blocked`, `github.draft_reconciled` and `github.draft_result`. The local audit table and issue history are development evidence. Decide retention, trusted hosting, real membership policy and protected audit export before production use.

For generating a change and creating a new branch, use the separately authorized [engineering pilot](engineering.md).
