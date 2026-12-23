# Product workspace

Open **Product workspace** on the pilot home page as the operator. Enter an idea, the outcome someone needs and anything you want to exclude. Wait for **Saved** before leaving. Confirm the goal when it reads correctly. No model key or connected repository is needed for manual planning.

**Open discovery** continues the same draft. Preview the selected text, model and maximum charge there before asking for help. You can withdraw a pending request or continue manually after rejection. Reviewers use their own Discovery sessions. The local demo uses simulated identities and replies. Use fictional data.

**Inspect history** shows saved versions. A conflict keeps your edit on screen. Open the comparison link and copy any changes you need before reloading. Changing the original note clears answers and evidence. Replacing sources retires older content. Revisions are retained for up to 30 days each. Save limits are 100 drafts and 100 normal revisions per draft.

To reuse a discovery file, open it in a new idea, verify the checksum, select the proposed goal and review the exact words to copy. Remove sensitive details. Enter exclusions yourself and confirm again. File contents never grant approval.

## Compare evidence

After confirming a goal, expand **Research plan**. Write down how buying, adapting, waiting and building would work for you. Identify evidence that would change your mind. Personal tools can skip commercial demand claims.

Use **Add evidence** to enter an excerpt, choose the assessment allowed to see it and record a claim, counterpoint and uncertainty. Keep reported, measured, observed and synthetic examples separate. The next step reflects how you classified the evidence. A contrary finding calls for resolving the disagreement first. These prompts do not establish demand.

Manual entry works without a connection to a source. If your administrator has enabled public feeds, you can authorize one read of the displayed destination. No idea or query text is sent. A feed can supply a reported excerpt only. Review the saved quotation before using it in Discovery. Use **Withdraw all sources** to retire dependent assessments and approvals. Use Discovery to clear expired evidence. Withdrawal cannot recall copies already sent.

## Define a product

After confirming a goal, open **Draft definition**. Describe who will use the product, the journey, business rules, stored data, access and offline behavior. Set accessibility needs separately from access permissions. Give performance a positive numeric target and a unit. Use **Save definition** even if you still have questions. Save each section before switching to another one.

Give each first-release action an observable success, failure and recovery example. You can add up to 12 requirements, choose later or excluded scope, and require earlier steps. **Backlog and proposed checks** connects each saved example to its requirement and the original goal revision. These checks describe expected behavior. They have not run.

Use **Open discovery** to assess the evidence and share the proposed release for independent review. Personal plans need measured feasibility. Commercial plans also need evidence of alternatives and observed demand. Resolve contrary findings explicitly. Returning from review, check the draft details, use current Discovery steps and targets if needed, confirm each requirement and save again.

**Approve this saved definition** accepts that exact version for planning only. It requires current funding, matching reviewed scope, no blocking conflicts or critical questions, and Web or Browser as the platform. You can keep a readable Android draft. A stop, experiment or expired review cannot approve a definition. Editing creates another version needing approval. An accepted definition never starts a build or spends money.

The commands endpoint accepts `define` with a [structured specification](../crates/domain/src/product.rs) and `approve_definition` with the current digest and explicit consent. The server derives the check IDs, discovery source and digest. The digest covers compact UTF-8 JSON with sorted keys, excluding the digest, approval and current staleness flag. Read current approval from the authenticated product endpoint. Historical copies are for comparison only.

## Choose an architecture

In **Runtime needs**, confirm the local defaults or check every required capability before saving the definition. These boxes are the authoritative requirements. Review the free text for contradictions. An older definition without these choices needs a new save and approval. Native Android, automatic transcription, audio classification and third-party integrations remain unavailable. Choosing a browser alternative requires an explicit scope revision and review.

After approval, compare a single screen with separate views for a private device. Both use local storage. A shared online product requires independent member accounts and concurrency checks. The technical plan lists toolchain pins, data handling, migrations, checks and limitations. Record a reason to choose one eligible plan. Selecting a plan installs nothing.

**Ask the technical lead** optionally compares the filtered choices using a reviewed discovery call. Inspect the model request and cost before consenting. Use **Refresh advice** after independent approval. Only your selection changes the architecture. Existing discovery limits still apply. Changing the definition resets the choice.

## Try the design

Choose an architecture to open **Try the design**. Use **Guided steps** to focus on one task or **Overview** to switch between tasks. Each first-release requirement has a screen. In **Edit screens and style**, rename screens, move steps earlier when their dependencies allow it, choose an input and accent color, and set the width at which the overview stacks. Use short plain-text labels and fictional data.

Try the controls with the keyboard. Switch **Preview state** to see loading, empty, error, permission and recovery examples. **Save example** only updates the on-screen example count. It cannot record audio, take payment, send a message or start a build. Reloading clears the examples.

Use **Save design** to keep your layout. Compare up to five previous designs for the selected architecture. Restoring one makes a new revision. For optional help, describe a change, open **Ask the designer** and preview the request. It uses the saved design, current goal and first-release actions. Check the model and cost before requesting independent approval. After approval, refresh the advice, try the suggestion and save only if it fits.

## Request a build review

Review the saved design before agreeing to share the specification, architecture, design and checks with the engineering lead. **Request build review** freezes the proposed examples, profile checks, performance target, screen states and a private set of test scenarios. Expand **Protected checks and approval scope** to inspect the exact version, permissions, expiry and limits. The checks have not run.

The engineering lead opens `/products?engineering-review` under a separate identity, tries the screens, reviews the scope, records a reason and grants or declines. Reload the product when prompted to see the decision. The approval covers a fictional $0 trial only. There is no build runner in this workspace.

A review lasts up to one hour and ends sooner if source rights or discovery approval expire. A changed policy, price or stop can park a decision. Editing the design retires that decision. Changing upstream requirements or the architecture clears dependent work. Recheck the current version and request fresh approval before proceeding.

## Operator setup

Enable discovery and add `"products":{"workspace":true}` to the pilot policy. Apply the pilot migration before starting the service. Build the console assets first. A standalone release needs `products.js` and `products.css` in `/opt/factorium/`. Serve `/products` and both assets on the same pilot origin. Require the gateway to inject short-lived MFA assertions with a matching `project` claim for **all** pilot API requests including GET. Strip incoming credentials and require same-origin requests and `X-Factorium: pilot`. An admin stop locks the workspace. Renew access and reconnect to resume.

For build reviews, configure `"products":{"workspace":true,"engineering_lead":"separate-identity","trial_build_cap_micros":0}` with a lead distinct from the operator, administrator and discovery reviewer. For this role, route same-origin GET and POST requests to `/v1/products/engineering-review` with the same project and MFA requirements. The lead receives only pending review packages. In the [local demo](../README.md#quick-start), use the printed **Pilot simulation engineer** address. The demo simulates role separation on one machine.

The product commands `design` and `accept_design` require the current architecture or design digest respectively. Acceptance also requires `consent: true` and `cap_micros: 0`. To decide a pending request, POST `grant` or `decline` as the action to the engineering endpoint with its product `id`, review `digest`, `reason`, `consent: true`, `command_id` and `expected_revision`.

POST JSON with `action` set to `create` at `/v1/products` or `edit` at `/v1/products/{id}/commands`. Send a fresh UUID as `command_id`, `expected_revision` (zero on create), `note`, `goal` and `excluded`. Creation always starts unconfirmed. Only send `confirmed: true` on explicit confirmation. Retry identical requests with the same ID. A 409 requires reviewing the current state. Read the draft at `/v1/products/{id}`. Poll its `/events?after=N` endpoint with the last cursor to detect changes without transferring draft text.

For optional research add a `sources` array inside `products`. Default is empty. Only configure approved, no-cost endpoints for public excerpts. The release accepts up to eight exact HTTPS addresses with public IPv4 resolution, no query or credentials and no redirects. Limit outbound access to those destinations. Debug builds accept only explicit loopback test ports. Each successful GET must return HTTP 200 and `application/json` with exactly `as_of` (Unix seconds within the last day) and `excerpt` (plain text up to 600 bytes), within 4096 bytes total. Permission ends at the earlier of the selected expiry or one day after the feed timestamp. Failed reads need fresh authorization.
