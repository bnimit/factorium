# AI settings and agent tests

## What a provider key enables

The [Developer Sandbox](#developer-sandbox) has its own temporary connection for real requests. Settings in the pilot apply to that pilot alone. Saving a key leaves local Ideas, Quick plans and the orchestration replay unchanged. The local pilot simulates provider responses. A configured release pilot can incur charges for each approved request, including synthetic tests.

| Pilot action | Input sent on approval | Result to review |
|---|---|---|
| [Guided discovery](#save-and-clarify-an-idea) | Selected words and answers, or the confirmed goal, exclusions and role-specific evidence or assessments shown in the preview | Questions, evidence assessments or release options for correction |
| [Discovery](#review-one-discovery-request) | The text you explicitly enter, with instructions and output schema | One proposed interpretation and a clarification question |
| [Studio layout advice](#optional-studio-layout-advice) | Task mode and priority | A suggested first screen |
| [Issue review](operations.md#issue-review-api) | Approved issue evidence | An intake or feasibility assessment |
| [Engineering plan or change](engineering.md#idea-to-reviewed-implementation-request) | Approved issue and module context, plus the applicable note, plan or answers | A plan or a proposed replacement for one function |
| [Product advice](#reviewed-product-advice) | Saved goal, exclusions and optional accepted answer | A role-specific suggestion |
| Synthetic test | A fixed fictional exercise | A sample response for the selected role |

Each live pilot request requires its own review. A model can propose an answer. The person reviewing the work decides whether to use it.

## Developer Sandbox

Choose [Personal app](#build-a-personal-app) for a full-stack record keeper. Start in **Manual** to work with one agent at a time, or [run with agents](#run-with-agents) to authorize a bounded local workflow. The console and Rust service run on your computer. **Approve & send** can make one paid API call. **Approve and start** can make several. This applies in debug mode too. Use fictional inputs and a dedicated key with a provider-side budget. Leave secrets, personal data and private project files out of requests.

Use a trusted checkout on your Mac with Rust 1.94, a C compiler, `protoc`, Node.js 22, npm and Python 3.10 or later. For local execution start Docker Desktop with the socket available at `/var/run/docker.sock`. From the repository root, install the console dependencies and pull the pinned worker image once. For remote execution skip the local pull and follow [Use a cloud worker](#use-a-cloud-worker).

```sh
npm --prefix apps/console ci
docker --host unix:///var/run/docker.sock pull node@sha256:83d923b3c7447fd998cbada9d918d67f64efc7375a104f4ce681f0e8cd496400
./tools/developer-sandbox
```

Open the full private link printed by the launcher. Keep the link and terminal output private. The service binds to a random port on `127.0.0.1`. Anyone with access to the session can approve requests. Avoid sharing your screen during setup. Use **Disconnect** to drop the connection and **Ctrl+C** to stop the server. Closing a tab leaves the server running.

1. Try **Load example**, **Run locally**, then **Add glass**. The count should read **1 of 8 glasses**. This works without a key. Use **Start over** to begin with an empty workspace.
2. Select a model, set a cumulative USD limit and enter the matching direct API key. **Connect** checks the format locally. The service keeps the key in memory until disconnect or shutdown. The first approved call checks it with the provider.
3. Choose **Clarify** to ask the intake analyst for one question, **Build** to generate or revise a module, or **Review** to ask for a gap and a test. For example, try “Track cups of tea with add, undo and reset buttons.” Include the decisions you want carried forward in each request. Clarify sends the note, Build includes a starter or current source and Review includes the current source. Notes allow 1,500 UTF-8 bytes.
4. Select **Review request**. Check the exact JSON, endpoint, model and maximum. Cancel for free or approve one send within five minutes. Manual execution is off by default. Selecting **Run local checks after this Build** also approves offline Docker checks of the generated result. Each new preview replaces the previous one. There are no automatic retries.
5. Inspect **Source** before running it. The workspace displays text and up to eight buttons. Each click replays up to 32 steps from empty state in a fresh container with networking disabled. Run again to reset. Use **Swap version** to compare with the previous source. **Download source** saves the original workspace bytes even when the preview is formatted. Saved versions have a revision number and digest prefix in the filename. Reloading restores saved Build source. The preview starts fresh.

The workspace runs modules up to 8,192 UTF-8 bytes. Manual proposals still limit the `next` field to 1,024 bytes and the complete request to 8,192 bytes. Use **Run with agents** for larger builds and revisions. They export `view(state)` returning a title, body and distinct button labels in `actions`, and `update(state, action)` returning the next JSON object. The initial state is `{}` and the action is a label. Treat generated code and replies as untrusted. The sandbox grants no repository, deployment or independent review approval.

To review a previously downloaded module, launch `./tools/developer-sandbox --review-file /path/to/app.mjs`. The sandbox reads the file into memory and opens **Review** with the local worker. Check the source and adjust the review question. Opening a file never executes it or contacts the provider. A different launch file takes precedence over unrelated saved work. A saved revision matching the file or derived from it as the starting file or immediate parent can reopen instead. Confirm the displayed version before reviewing or sending.

### Plan an app

Use **Plan an app** to turn a fictional idea into a brief, acceptance examples and an interactive sketch. Choose how far to go, from a sketch with temporary records to a verified local preview with saved records. The separate [Personal app](#build-a-personal-app) path remains available.

Prepare the [sandbox dependencies](#developer-sandbox) and run `./tools/local-app prepare` once. Start Docker Desktop. Use one of these commands from the repository root and open its private link.

| Command | What happens |
|---|---|
| `./tools/developer-sandbox --app-run-fixture` | Try a fixed garden diary with fictional replies and a separate simulated balance. No key or external calls. The change exercise switches the example to a grid. |
| `./tools/developer-sandbox --app-run` | Use your own fictional note and direct Anthropic Sonnet 4.6 key. This shares the regular sandbox balance, holds and checkout lock. Stop the ordinary launcher first. No request is sent on connection. |

1. Write one sentence, for example “I want a reading journal where I can log several books a day.” Keep the note under 1,500 UTF-8 bytes. Use fictional information only.
2. Choose your involvement. **Collaborative** is the default and asks for one combined proposal review. **Supervised** asks you to approve requirements, design and, when generating source, the build contract separately. **Fully autonomous** delegates reversible choices and records why. All three require spending approval. Unsupported scope or unresolved conflicts block progress.
3. Choose **Discovery only** for a brief, **Brief and sketch** to include design, **Brief, sketch and full-stack source** for files only, or **Build and verify a local app** to try the result. For verification, choose whether to fund one repair and retest. Select **Review cost** and inspect the recipient, first request and maximum. The direct session can send your idea, prior role outputs, feedback and answers to Anthropic. **Approve and send** authorizes that sequence. Funding and design approval are separate.
4. Follow intake, market, user research, feasibility and product. Open **Discovery findings** to inspect the evidence. The market and user research outputs are hypotheses and proposed tests. The agents do not browse the web or interview anyone. If the proposed scope leaves something out, check what you lose before choosing an alternative. A new quote is required.
5. Answer consequential questions together. Pick a displayed recommendation, another option or **Other**. The designer receives the agreed inputs and acceptance examples. Try **Empty**, **Populated**, **Loading** and **Error**. Interactions use temporary sample data.
6. **Revise** changes the brief and replaces the sketch. **Revise sketch** keeps the brief and requests only a new design. **Edit answers** changes a decision and invalidates the affected design. Review a new quote before continuing. The original deadline, spending and call count remain in force.

7. For source, check the fields, examples and operations. In Collaborative mode choose **Build this version**. In Supervised mode review the data model and test plan before **Approve build contract**. Fully autonomous can proceed through both decisions after funding.
8. Expand **Generated files** for the project path and source digest. The source-only option stops here. Verification requires a separate choice before starting.

#### Try a verified version

Factorium builds a disposable copy and uses Chrome at 1280 and 375 pixels to check keyboard focus, layout, contrast, reduced motion, API recovery and record updates. It checks server validation, stale writes and saved records across a PostgreSQL restart. Only fictional samples enter the tests. QA and the contract reviewer independently assess the same version using the approved examples, field choices and measured results. They receive no saved rows, screenshots or private links. These bounded checks do not establish accessibility compliance or production readiness.

- **Stop on findings** funds ten calls at up to $0.606720 in total. **Allow one repair and retest** funds up to thirteen calls at $0.788736. These amounts use the configured sandbox rates. Earlier checkout spending counts against the same limit.
- A specific finding can change the record headline, filter, total or database lookup index. The responsible agent gets the expected and observed choices. A changed candidate repeats the local checks and both assessments. Conflicting findings, unsupported changes, failed local checks or a failed repair stop delivery.
- In Supervised mode choose **Approve repair** when needed. Review the exact source digest and both assessments before **Release to preview**. Rejecting release ends the run. The other modes can release after successful verification.
- Select **Start preview**, then **Open app** when the server is ready. Try the examples before choosing **Accept this version**. A private preview lasts up to 15 minutes. **Close preview** or disconnect to stop it. Closing a browser tab alone leaves the worker running.

#### Change an accepted app

Under **Accepted apps**, expand the project and choose **Reopen app** without a model call. Close the preview before starting a change. **Request a change** and **Review change cost** prepare a separate Collaborative run with a new quote and no repair allowance. The current title, scope and field definitions accompany your request. The checkout spending limit still applies.

Keep field names and types unchanged. The new version can reorder fields and uses a copy of the records. The earlier version remains accepted until you explicitly accept the replacement. **Restore previous version** switches back one version while both stores still match the migration snapshot. Writes during preview also count. If either copy has newer data, restoration stops and keeps both copies.

#### Storage and limits

The generated collection supports 2–6 required text, number or date fields and up to 100 records. The frontend agent selects a headline and optional filter and numeric total. The backend agent maps field rules and selects an optional lookup index. Both work from the same contract. Requests are sent one at a time, with local client generation during the backend request. Factorium combines validated choices with React, CSS, Rust and PostgreSQL templates. A mismatched reply stops generation.

**Local files persist.** The project specification includes the scope, assumptions, answers, examples and design. It and the generated files are unencrypted under `.factorium/developer-sandbox/candidates/apps/` or `.factorium/app-run-fixture/candidates/apps/` for the offline example. Deleting run history leaves project files, records and the accepted version available. Keep this folder private.

At the sandbox tariff each call reserves up to $0.060672. Discovery budgets five calls ($0.303360) and a proposal budgets six ($0.364032). A new source-only request checks coverage for ten calls ($0.606720). It can send eight ($0.485376 maximum). Two verification calls are included in the affordability check and stay unused. If starting with discovery, choose **Review cost through build** to quote the remaining work. A fresh product and design pair requires up to $0.121344. The lower of the checkout limit and $1 applies, including earlier checkout use. There are at most 13 calls in ten minutes, including time for decisions. Quotes expire after five minutes or sooner at the run deadline. A consent action alone costs nothing.

**Pause** lets an in-flight request finish. **Stop** prevents further calls and discards late results, which can still incur charges. Closing a tab leaves the server running. Reopen the private link to inspect progress. After a restart, reconnect and review the continuation. Returning to review an existing sketch in proposal mode requires zero new model calls. An uncertain send stays held until reconciled. Check provider activity before counting its maximum.

The local history keeps up to 30 encrypted runs for up to seven days from start. A shorter `FACTORIUM_HISTORY_DAYS` setting applies and zero disables this workflow. The encryption key is stored locally. Protect the checkout. See the [developer API guide](development.md#offline-app-admission-rehearsal) for history deletion and request formats.

### Build a personal app

One person can develop and test a record keeper on one Mac. A separate reviewer and a second computer are unnecessary for this mode. Personal testing grants no product trial, publication, repository access or deployment permissions.

1. With Docker Desktop running, run `./tools/local-app prepare` once from the repository root. This downloads pinned dependencies for the web, Rust and PostgreSQL builds. Run `./tools/developer-sandbox` with the local worker and open its private link.
2. Select **Personal app**, choose **Anthropic · Sonnet 4.6**, keep the existing cumulative limit and connect your API key. Enter a fictional note such as “I want a reading journal with a status, page count and short review for each book.”
3. Choose **Review app**. The sandbox checks the local build tools and shows the maximum charge and exact request. **Edit idea** cancels for free. **Approve & build** authorizes one request within five minutes and the local build. The request includes the idea and fixed design instructions. Your key authenticates the request and stays out of prompts and generated apps. Existing records, files and previous apps stay local.
4. Claude proposes names, fields, choices, layout and colors. Factorium validates the design and generates React, Rust and SQL from local templates. Docker compiles and tests the app offline and starts an isolated PostgreSQL database. Select **Open app** and try creating a record, searching, editing and deleting it.
5. Use **Stop app** or disconnect to end the preview. Closing the tab leaves it running. Each private preview lasts up to 15 minutes. Under **Saved apps**, **Reopen** rebuilds with Docker, restores the saved records and issues a new private link. This works without a key or another charge.

**Scope.** One collection of up to 100 records, with two to six fields. The first field names a record. Other fields can hold short text, notes, dates, numbers or choices. The first choice field adds a filter and the first number adds a total. Accounts, media, external integrations and relationships between collections are outside this mode. A model can miss requirements. Check the app before relying on it.

**Spending.** This path uses the lower of the checkout limit and $1 including prior sandbox spend. One Sonnet request reserves up to $0.060672 at the sandbox rates. Unresolved charges or billing conflicts pause paid builds. Unsupported or invalid designs can still consume tokens. Check **Request history** before trying again. There are no automatic paid retries. If Docker fails after a design is saved, fix Docker and use **Reopen**.

**Storage.** Use fictional data only. Keep private links and project folders to yourself. Identical designs share records. The design (`spec.json`), generated code (`source/`) and record snapshot (`.data/current.json`) are unencrypted under `.factorium/developer-sandbox/apps/<id>/`. PostgreSQL runs in a disposable container. Successful writes update the snapshot. Stop the app before backing up or removing its entire project folder. Reopening checks the generated files against the current templates and stops on a mismatch. Keep edits in a separate copy. Removing a project does not reset spending.

### Recover and test a Manual Build

A successful Build saves its exact source before optional checks start. Reopen the launch link after a reload or use the new private link after restarting the sandbox in the same checkout. No provider connection is needed to inspect, restore or retest a revision. Opening a saved version runs no code. This feature applies to new builds. The spending ledger cannot recover earlier source.

**Revision history** shows the latest build and the newest retained version that passed behavior checks on the current worker. Each entry includes generation time, role, model, cost and check outcome. Under **Source and identity**, compare the SHA-256 digest with the parent. Identical outputs still have separate revision IDs.

- **Inspect revision** changes the history view. **Compare saved versions** highlights the changed span between any two retained versions. **Download source** always uses the workspace, even while inspecting another version.
- **Restore** puts that version in the workspace and remembers the selection across reloads. A later Build branches from it. Newer versions remain available. **Swap version** and **Start over** change only the current tab.
- **Delete revision** asks for confirmation. Deletion clears the last in-memory agent reply, leaves the spending ledger intact and does not remove other revisions, copies in other tabs, downloads or backups. **Discard reply** and **Disconnect** leave saved revisions in place.

#### Run regression checks

1. In Manual, choose **Build** with local Docker. Open **Regression checks**. For a counter, enter `Add, Add`, select **Body equals**, enter `2` and click **Add check**. Leave the presses blank to check the initial screen. Button lists and press sequences use commas. Use exact labels, including repeated taps.
2. To test an existing version, choose **Save & test current revision**. Saved expectations carry forward to changes based on that revision. To check a new feature only on the next version, add its expectation and leave it queued for Build.
3. Select **Run local checks after this Build** before **Review request**. Read the local test list alongside the paid request. Only the provider request body leaves the sandbox. The checkbox resets when you load another version. Without automatic execution the new revision keeps its cases for **Retest locally**.
4. Check the outcome under **Revision history**. Each case starts empty and runs twice with different clocks. The worker validates the module, checks deterministic replay and compares the final screen against the expected text or exact button list. With no expectations, an **Interface only** result cannot establish behavior. Failed, rejected, interrupted and inconclusive runs do not qualify as a pass. Retest after resolving a Docker problem or changing the worker.

**Body equals** is the default. Use it for exact wording, including required punctuation or spacing. When a label is optional, choose **Body value with optional label** before generating the revision. Enter a neutral label such as `Total` and an expected value such as `2`. Do not type the colon in the label.

| Observed body | Result with this rule |
|---|---|
| `2` | Exact match |
| `Total: 2` or `Total:2` | Pass, marked **Presentation difference** |
| `12`, `Total: 02`, `Remaining: 2` or `Total: 2 remaining` | Failed |

Only ordinary spaces at the edges and around the colon can vary. Case and internal characters must match. The label allows letters, numbers and spaces up to 48 UTF-8 bytes. Use a single-line value up to 256 bytes. **Body contains** checks a substring and can match a different number. Use whole values for counts and states.

Add separate **Title equals** and **Buttons in exact order** checks when those matter. Both runs must produce identical raw results, even if each display would pass separately. The revision retains its original observations and rule. Adding a more permissive check cannot cancel a failing exact check. These options apply to Manual checks only.

Local checks make no model calls or automatic repairs. Use up to 12 cases per revision with at most 32 presses each and 8 KiB total in the saved test list. The local suite has a 60-second deadline. Automated checks use the same restricted JavaScript profile as the agent workflow and require local Docker. Cloud runs remain manual.

The checkout keeps up to 12 encrypted Manual revisions for seven days by default. At capacity the newest behavior pass is retained when possible. Expiry still applies. Use `FACTORIUM_HISTORY_DAYS` as described under [saved workflows](#inspect-a-saved-workflow). Zero disables new recordings and automatic checks. Saved tests, observations and generated code may contain details from your idea. Use fictional data and protect the local archive and its key. If saving fails, download the displayed source before reloading. Check permissions and disk space before another request. [Local diagnostics](development.md#manual-revision-diagnostics) can read an exact revision without the browser.

### Run with agents

Use a local Docker worker and connect one direct Anthropic or OpenAI model. Choose **Run with agents** in Module lab. The SSH worker supports Manual only. Try a simple note such as “I want to journal my mood and see how I’ve been feeling lately.” Factorium can choose labels, button order and test examples. **Include discovery before building** starts checked.

| Step | What to look for |
|---|---|
| Intake | A brief, assumptions and up to three acceptance examples. An unclear or unsupported request can stop here. |
| Market | A plausible alternative and an opportunity for the prototype. |
| User research | A likely user need and a suggested usability test, informed by Market. |
| Feasibility | A recommendation or a decision to stop before generating code. |
| Frontend | Generated JavaScript that uses the brief, examples and discovery findings. |
| Local checks | Source validation followed by isolated Docker tests. |
| QA and code review | Separate assessments of the same revision. Problems can return to Frontend. |

Discovery uses three additional model turns. Treat findings as hypotheses. These agents have no web searches, customer interviews or current market data. Select a discovery node on the agent map to read its findings. Uncheck discovery for a quick prototype that goes directly from Intake to Frontend. The preview requires room for the chosen path and both reviews.

This sandbox builds a text and button module with a fixed layout and in-memory state. Backend, UX/UI design and publishing stay idle. The wider reference workflow lets Frontend and Backend start after the same engineering approval. Integration waits for both. Native apps, network access and audio recording are outside the module profile.

1. Set the budget, repair count, source limit and minutes. **Correct malformed replies and shorten oversized code within the same limits** starts checked. Uncheck it to disable paid retries for response format and size. Choose **Review workflow** to check the built-in starter in local Docker and preview the grant without a provider call. Check your idea, any selected revision, model, endpoint, maximum cost and run limits. Expand **First request, templates and data scope** to inspect the request. Choose **Cancel** or press Escape to close the preview without starting a run. All selected roles use the connected model. Later requests can include generated source, examples, validation guidance, observations and findings. Their exact wording depends on earlier replies. Use Manual if you need to see each request before it leaves your computer.
2. **Approve and start** authorizes automatic local execution and up to $1, ten minutes, three repairs and thirteen model calls. The single-use preview expires in five minutes. The first round reserves seven calls with discovery or four without it. Each complete repair round needs three calls for generation, QA and review. If code fails before Docker, Factorium skips both reviews for that revision. The preview shows the repair ceiling and, when lower, how many full repair rounds fit at maximum cost before corrections. Saved calls and lower actual charges can make more attempts possible within the original approval. Check the [spending rules](#account-for-spending) before approving.
3. Hover over a role or focus it with the keyboard for status, task and recorded usage. Escape dismisses the preview. Click, tap or press Enter to keep its details below the map. **Follow run** resumes following the latest step. Dotted paths show the reference workflow. Solid arrows come from the current run. The agent label changes to **Correcting reply** while retrying, **Recovered** on a successful correction or **Reply rejected** when validation fails again. Hover or focus for the issue and select the role to read the details. Arrows from Local checks or Code review back to Frontend show code repairs. The intake analyst turns a product idea into a brief and up to three testable examples. It can ask a question or stop for unsupported work. When enabled, discovery runs before the frontend engineer builds a candidate. Factorium validates its JavaScript before Docker replays up to three examples twice with different clocks, comparing each state and screen. QA and code review assess the same revision independently. A failed check can trigger repair even when both reviewers pass. An actionable reviewer finding can also trigger repair after passing checks. Every replacement must pass source validation before replay and fresh reviews.
4. **Stop run** prevents further work. A sent request may still be billed. Closing or refreshing a tab leaves the server working within the grant. Reopen the private launch link to see the latest state. If the server restarts, use its new link and check the balance and history before another approval. The server never resumes a lost run. Resolve unconfirmed charges before continuing.
5. **Verified locally** means the checks and reviews passed for the displayed revision. It grants no acceptance, publishing or deployment authority. **Try revision** opens that source in the manual workspace and runs it locally. For a journal, try several moods and compare the display against the chosen examples and your intended behavior. If the workflow stops, inspect the reason, findings and request history. Choose **Compare revisions** or select an earlier revision as the base for a newly approved workflow.

The server keeps one workflow in memory for up to 15 minutes after it ends. **Clear run**, replacement, disconnect or shutdown remove that run sooner. **Download revision** saves the selected source explicitly. Downloads and copies opened in Manual are separate from the workflow. The spending ledger keeps separate content-free request diagnostics.

### Inspect a saved workflow

In **Run with agents**, open **Browse runs** and **Inspect run**. You can do this after restarting the local server without reconnecting a provider. Use the diagnosis and execution timeline to find the last stage, validation rule, original line and column, suggested fix, repeated errors, timing and recorded cost. Expand the brief and discovery results or the saved tests and assessments. Select a revision to see its source. **Compare saved revisions** shows the changes from its predecessor.

**Replay offline** checks a finished revision against its saved tests using the current validator and local Docker worker. Invalid code stops before Docker. A change to the worker is flagged. Replay requires the local dependencies and pinned image. It makes no model requests, changes no balance and grants no approval. The result is separate from the original. A missing or interrupted result is never counted as a pass.

New workflows save encrypted checkpoints under `.factorium/developer-sandbox/history/`. The default is the most recent 30 runs for up to seven days from each start. Change the period for new approvals with `FACTORIUM_HISTORY_DAYS=2 ./tools/developer-sandbox`. Use 1 through 30 days, or 0 to disable recording for new workflows. Existing records retain their expiration. The server removes expired records on startup and every five minutes while running. A restart marks unfinished records interrupted. Old ledger entries cannot recreate missing run history.

The archive includes accepted briefs, recommendations, revisions, test cases, observed results, review findings and handoffs. It excludes the raw note field, credentials, private launch link, provider envelopes and rejected reply text. Accepted artifacts can echo your idea. Screening cannot catch every sensitive value. Use fictional data. The local encryption key is stored alongside the archive with owner-only permissions. Anyone with access to that account or a copy of both can read it. Keep this directory out of shared folders and commits.

Use **Delete** and **Confirm deletion** to remove a finished run and its current live view. This leaves the spending ledger, downloads, clipboard, other open views and backups unchanged. Clearing the live view alone keeps the archive. If history cannot be saved, check local storage and permissions before a fresh approval.

For authorized local diagnostics, use the [history commands and API](development.md#sandbox-workflow-history).

### Copy sandbox outputs

Use the two-sheet icon beside an output to copy just that item as plain text. Hover for its name or focus it and press Enter or Space. A check mark confirms success. If the browser blocks access, use your device’s Copy command in the **Copy manually** dialog.

- **Revision** shows a formatted preview when available. **Show original** reveals the generated file. Copy and download always use the original source. In **Compare revisions** each side has its own copy button.
- **Run with agents** lets you copy the intake brief, handoffs, check results, QA and code reviews as JSON. Validation messages and the outcome copy as text. Open **Inspect rejected reply** first to copy that reply.
- **Manual** lets you copy the agent’s visible response, workspace source, preview result, inspected text including local edits, and individual request diagnostics. The preview icon copies the current screen. The icon by **Download source** copies the code.

Copying requires no model call. A clipboard copy can survive clearing the run and may sync to other devices. Check the contents before pasting into a shared tool.

### How intake handles missing details

Describe the behavior you want. You can leave the button wording and order open. Intake can choose defaults within the fixed text-and-button layout and list its choices under **Intake assumptions**. Frontend, QA and the code reviewer receive the same brief. If the core behavior is unclear, intake can ask a question. To change an assumption, stop the run and include your preference in a fresh request.

Each example starts on the initial screen. **Presses** are the taps a user makes in order. Repeated taps count. **Buttons** are the distinct labels visible after those taps, in display order. They can change between screens. For a counter, one example could check that Add and Reset are visible before any taps. Another could press Add twice and check that the total is 2. A text check can stand alone when the exact buttons do not matter.

Factorium reads the earlier list format and normalizes capitalization and surrounding spaces in the field and comparison names locally. It preserves label spelling, repeated taps and expected text. These formatting fixes use no extra model call. An empty or duplicate button list needs a corrected reply. Factorium never fills in a missing expectation on the agent’s behalf.

### Source size and retries

**Source limit** applies to the whole module, including any starting revision. Choose 1,024, 2,048, 4,096 or 8,192 bytes. The default is 8,192. The approval shows the maximum spend and selected limit. Each revision shows the accepted UTF-8 byte count. A character can use several bytes.

When a complete module exceeds the limit, Factorium first tries to remove redundant spaces and tabs locally. It keeps quoted text, token boundaries and line breaks intact. It skips uncertain cases such as template literals and comments. If the result fits, the revision shows the original size too. Checks, reviews, copies and downloads use the accepted source. The formatted preview can look longer.

If the module still exceeds the limit, **Handoffs** shows `candidate_size` with the submitted size, limit and required reduction. When enabled, one paid **Shorten code** retry per workflow can ask Frontend to regenerate the complete module with that guidance. This uses the original task inputs. It shares the time, call and spending limits. A single turn can have either a size retry or a format correction. A second oversized reply stops the run. Check **Size retries** separately from **Corrections** and **Repairs**.

The byte limit is an upper bound. A model can run out of tokens earlier. A large brief, escaped code or review history can also exceed the request limit. Factorium stops if a request cannot fit. It never cuts the module to size. Simplify the request or start a fresh workflow with a smaller base.

### Response corrections and code repairs

Factorium first trims surrounding whitespace from descriptive prose and removes exact duplicate assumptions and exclusions, keeping the first occurrence in order. It also standardizes clear code locations, such as `view()` to `view` and `app.mjs:L1` to `app.mjs:1` when the line exists. **Text cleaned locally** marks these changes. They cost nothing and work even if paid corrections are off. Distinct statements are never cut to fit. Repeated taps, button labels, expected text, observed results and finding IDs keep their exact values. Generated code has [separate size checks](#source-size-and-retries).

| Agent | Descriptive limits in UTF-8 bytes |
|---|---|
| Intake | Intent 1,024. Up to eight distinct assumptions and eight exclusions, 320 each. |
| Market, Research and Feasibility | Finding 1,024 and recommendation 768 per agent. |
| Frontend | The approved source limit, up to 8,192. |
| QA and Code review | Up to three findings per assessment. Category 96, observed 512, fix 768 and test 512. Exact expected text stays at 256. |

A **response correction** asks the same agent to return valid JSON for the same task. It uses the approved inputs and a field or format instruction. If a finding measures 1,060 UTF-8 bytes after local cleanup, the instruction identifies the 1,024-byte limit and asks for a reduction of at least 36 bytes. List errors report item counts. Factorium never sends the rejected response back to the model. This can happen during intake, discovery, generation, QA or review, including during a repair. A correction consumes a paid call and time. It never creates a new revision by itself.

A **code repair** asks the frontend engineer for a new revision using the previous source and the reason it failed. Set **Repairs** to zero to disable this. The correction checkbox controls format and size retries independently.

For example, a ten-call workflow with discovery can spend four calls on planning, one on generation and one on a response correction. If code fails before Docker, four calls remain. Frontend can try twice if the first repair also fails before Docker, leaving two calls for QA and review. Before each send, Factorium checks the remaining calls, time and budget needed to finish verification. If any are insufficient, the run stops. No retry increases your approved limits.

When **Local checks** shows **Code rejected**, select the revision to see the rule, line and column. The rejected code never runs in Docker. If a repair is available, the frontend engineer receives the exact parent source and a short excerpt around the error. Follow the repair strategy in **Handoffs** or **Run history**.

- A line break inside a quoted string produces `string_line_break`. For a newline, write `\n` in JavaScript and `\\n` in the JSON source field. A plain separator also works when the layout allows it.
- A semicolon between object properties produces `unexpected_semicolon` when the parser expects a comma. Check the final property and the closing brace too.
- The parser reports the first error. Fixing it can reveal another issue. If a rule recurs on a changed revision, Factorium asks Frontend to simplify the affected expression. Submitting the same source again stops the loop. **Revalidated** means the replacement reached QA. Check the replay results and both assessments before relying on it.

**QA and code review** assess the same revision independently. Each receives a list of valid evidence IDs. A finding can cite its matching observation, such as `AC1` for the first test, or a reported `interface` or `replay` failure. The label `inferred` identifies a deduction. An invalid location or unsupported citation is a problem with the assessment. It does not by itself mean the app failed a test.

- **Final correction** allows a second paid attempt when the same eligible formatting rule fails again. QA and code review can also correct a different formatting issue on that attempt. For example, a reviewer can correct a location and then an evidence reference. Both attempts use the same revision and test results.
- Corrections must preserve each blocker’s criterion, action sequence and exact expected result. A changed blocking decision or a missing blocker stops the run for review. Check **Handoffs** for `decision_changed` or `ambiguous_assessment`.
- The workflow allows up to four corrections in total. An incorrect button sequence or invalid verdict cannot authorize a second correction. The separate source-size retry remains limited to one per workflow. Time, funds and the calls needed for verification may reduce these limits. Setting repairs to zero still allows corrections if selected.
- Factorium only corrects a completed, metered reply that fails an eligible validation rule. If a formatting correction changes an explicit request for clarification, unsupported outcome, feasibility block or negative reviewer verdict, the run stops for review. It stops on unconfirmed usage, connection failure, refusal, truncation, unsafe text or a failed worker. A question, an unsupported request or a conflicting requirement needs your decision.
- Check **Handoffs** and **Request history** for the validation code and guidance. For example, `brief_comparison` means intake must use `equals` or `contains`. `brief_buttons_empty` means the expected screen has no buttons. `brief_buttons_duplicate` identifies the two positions with the same label. Only the press sequence may contain repeats. An older `brief_labels` entry may lack those details. Older `workflow_output` and `brief_text` records cannot identify the failed field. A stopped workflow requires a fresh approval. **Not sent** means the next request exceeded the serialized context limit before any funds were reserved for that step. A smaller starting module or shorter brief can help.

Under **Handoffs**, choose **Inspect rejected reply** on a failed turn to see screened text. **Hide reply** closes the viewer. Inspection is read-only and free. The sandbox keeps eligible rejected text in memory with the current run, up to 24,576 bytes for a complete frontend reply and 8,192 bytes for other replies, for at most 15 minutes after the run ends. **Clear run**, starting another run, disconnecting or shutting down removes the server copy sooner. Avoid sharing the screen while inspecting. Unsafe, unscreenable, unmetered, refused and truncated replies are unavailable. Request history keeps the rule and field when available, without the reply.

### Diagnose and recover a reply

In the manual sandbox, Review returns advice for you to inspect. It does not automatically send the findings to Build. The diagnostic history can confirm usage and response status. It cannot reconstruct the review text after the reply is discarded.

**Agent response** sits below the workspace. Read the summary first. Clarify separates the question from the summary and Review highlights the suggested next step. For a Build, expand **Generated source** to read the code from that reply even if you switch workspace versions. The copy button by the agent name copies just the Build summary. Use the button inside **Generated source** for the exact code. **Show original** switches from the formatted view to the original file. If formatting fails, the original stays visible.

The response shows token counts, HTTP status and a separately copyable provider request ID when available. A problem label identifies the stage that failed. A timeout or connection problem can leave delivery uncertain. An HTTP error comes from the provider. An invalid response envelope, unexpected model or incomplete usage can prevent settlement. If the provider reports success but the result fails a format check, inspect it locally before considering another paid request.

If **Paid requests paused** appears with an amount held, look for the reason, model and local time in the notice. Check that attempt in the provider's activity before deciding how to account for the hold. A timeout alone cannot establish whether the provider billed the request. Leave the hold in place while delivery is uncertain. Reconnecting preserves it. Factorium never automatically resends a timed-out request or treats it as a formatting correction.

| Diagnostic | What happened |
|---|---|
| `connection` | Connection setup failed. Check network access and provider availability. |
| `connect_timeout` | Connection setup timed out. The sandbox allows up to 15 seconds for setup, including the secure handshake. |
| `response_timeout` | The request timed out before response headers arrived. The provider may still have processed it. |
| `body_timeout` | Headers arrived but the response body timed out. Even HTTP 200 can leave usage unconfirmed. |
| `workflow_timeout` | The workflow reached its 30-second call deadline. The final network stage is unknown. |
| `timeout` | An older record lacks the stage. |
| `transport` | The connection ended without a complete reply. |

Manual requests have a 90-second total limit. In **Run with agents**, the HTTP client has 29 seconds within the 30-second call deadline so the workflow can record the reason. Both limits include connection setup.

Open **Request history** below **Agent response** for the latest 20 attempts. Each reservation is recorded before dispatch. A completed attempt shows the role, model, time, HTTP status and stop reason when available, failure category, and accounting outcome. An interruption can leave an unconfirmed entry. Older reservations may have no details. History survives restart in the local balance file and excludes provider identifiers, prompts, keys, source and answer text. Discarding the reply leaves that record intact. Check a provider log only if you need information the local record cannot establish, such as whether an interrupted delivery was billed.

1. Choose **Inspect reply** when available. The sandbox keeps one screened, bounded text reply in the running process, including malformed or truncated text when safe to display. It excludes raw HTTP errors, refusals and content that fails local safety checks. Replies from before this feature cannot be recovered.
2. Choose **Recheck locally** to validate the original or edit the copy first. The JSON must have exactly two nonempty string fields. `summary` allows 2,048 UTF-8 bytes and `next` allows 1,024. **Restore original** undoes edits to the copy. A successful local check confirms format only. The sandbox labels edited copies and never applies or executes them automatically.
3. Choose **Discard reply** to remove the saved text. A new paid attempt, a change of connection, disconnection or server shutdown also clears it. No reply text is written to the budget file. Reloading the tab loses local edits. Use **Inspect reply** to retrieve the original again while the session is running.

Inspection and rechecking cost nothing. They make no provider call and leave the balance unchanged. Any retry requires a new **Review request** and a separate **Approve & send**.

### Account for spending

The sandbox uses standard USD rates per million input and output tokens. Each call reserves up to 16,384 input tokens. The output allowance is 3,072 tokens for Frontend in **Run with agents** and 768 for other roles, Manual and Personal app. Factorium calculates the maximum using $3 and $15 for [Claude Sonnet 4.6](https://platform.claude.com/docs/en/models/sonnet-4-6/overview), or $0.75 and $4.50 for [GPT-5.4 mini](https://developers.openai.com/api/docs/models/gpt-5.4-mini). Check current provider pricing before approval. Provider billing, other clients and cloud infrastructure costs are separate.

The default limit is $1 per checkout. Disconnect and reconnect to change it up to $100. The limit, spent amount, outstanding reservation and its identifier persist in `.factorium/developer-sandbox/balance.json`. Switching models or restarting preserves the total. Only one sandbox can run in a checkout.

The sandbox records supported final token usage once, even if the answer is malformed, refused or truncated. If the provider identity, usage or applicable rates cannot be confirmed, the reservation remains. You can still connect or disconnect with the current spending limit. Resolve the hold before changing that limit or using **Review request**. Check provider activity before choosing **Count maximum as spent** to record the entire reservation locally. This action sends nothing and makes no change to your provider invoice.

For an outstanding reservation from an older sandbox, **Use provider log counts** may be available. Confirm the matching model, request and standard pricing in the provider log. Enter its input and output token counts, verify the displayed amount and confirm only when no cache, tool or premium charges apply. The local total includes the amount you reported and shows it separately. This one-time adjustment cannot be undone in the console. It never changes the provider bill. If the match is uncertain, keep the hold or count the maximum.

### Compare delayed usage

Open **Billing checks** near the spending total. Factorium records supported token usage when the response arrives. The independent check can finish later, even after you disconnect or restart the sandbox.

| Status | What to do |
|---|---|
| Pending | The response usage already counts toward spend. You can approve another request within the remaining budget. Never repeat a request to make it appear in the provider log. |
| Matched | The supplied activity agrees with the recorded usage. This comparison leaves the balance unchanged. |
| Conflict | Paid work pauses. Check the provider, model, time, token counts and price. Correct any local report first, then compare the individual record again. Create a fresh preview to resume. |
| Held | Delivery or usage is uncertain. Follow [the hold instructions](#account-for-spending). Billing checks cannot release a hold. |

When the provider activity appears, choose **Compare usage** on the corresponding row. Enter the provider request ID, UTC time, model, input and output counts from a single standard-rate request. Include the exact cost in integer microdollars if available. One dollar is 1,000,000 microdollars. Select **Check record**. Avoid daily aggregates and rounded costs. If you cannot identify the request or explain a discrepancy, leave it unresolved.

The sandbox checks an optional [local billing report](development.md#sandbox-billing-reports) in the background. It does not sign in to your billing console or fetch provider logs. A match records agreement with the data you supply. It cannot certify the final invoice. If a request has no saved identifier, compare it manually only when the provider entry is unambiguous. On upgrade the sandbox can carry forward the latest request if it was a successful Manual Build.

Billing checks persist with the checkout balance outside the rolling request history. They contain a local reference, usage metadata and a request ID fingerprint when available. No raw request ID, key, prompt, source or response text is added to the ledger. Protect the local directory and keep it out of Git.

### Use a cloud worker

On a smaller computer, offload module execution to a dedicated Linux VM you control. You still build and run the console and Rust service locally. Install the Docker CLI and SSH client locally. The VM needs a running Docker Engine and a user authorized to run Docker. Verify the host identity and set up noninteractive [Docker access over SSH](https://docs.docker.com/engine/security/protect-access/) first. Use a trusted disposable VM without sensitive workloads or credentials. Docker access is privileged.

Replace `runner@your-vm` with your SSH user and host. Use a host name or IPv4 address, with no password, port or path in the URL. Pull the pinned image once on that worker.

```sh
docker --host ssh://runner@your-vm pull node@sha256:83d923b3c7447fd998cbada9d918d67f64efc7375a104f4ce681f0e8cd496400
./tools/developer-sandbox --cloud ssh://runner@your-vm
```

Confirm the displayed destination and check the box before choosing **Run on cloud worker**. The worker receives the fixed runner, current source and button indices on each click. Anything embedded in the source is visible to the VM operator. The VM receives no provider key, request history or spending ledger. The local service uses the key directly with the selected AI provider when you approve a request. Changing the module clears consent. To change workers, restart the launcher.

Both worker modes require the pinned image and run with a read-only container filesystem, temporary scratch space, one CPU and 192 MiB of memory. No host directories are mounted. If execution fails, check the selected host, image and module interface. There is no fallback. After a connection failure inspect the VM for leftover `factorium-sandbox-` containers. You manage the VM, its billing and shutdown.

## Desktop sign-in and billing

Signing in to Factorium, GitHub, Codex or Claude Code does not connect a model account to Factorium. A ChatGPT or Claude subscription does not provide a Factorium spending allowance. The pilot supports direct API keys for reviewed requests. It does not launch desktop clients, import their login sessions or retry through another account if a key is missing. Never paste session tokens into a key field.

Files created in an external editor or coding client still need review and independent verification. A client transcript or a successful local command cannot serve as a Factorium provider receipt.

## Navigate AI settings

Open **Settings** in the pilot as a project administrator with recent MFA. Use the five links to jump between sections. Saving direct settings closes pending reviews. Reconnect after a competing edit and check the saved values before making changes again.

- **AI Connections** shows direct key status. The optional [connection vault](#manage-saved-connections) has its own save action. **Check local key** checks that the server can read a saved key. **Refresh network catalog** and endpoint checks contact a configured loopback simulator only when you choose them. In a debug pilot with a simulated authorization service, choose **Set up OpenRouter**, start the guided simulation, follow the loopback link and finish in the same session. You can cancel before the exchange. Revoke an uncertain key upstream before confirming recovery.
- **Model Library** separates direct models and approved maximums from endpoint checks and OpenRouter catalog evidence. A matching model name does not make a saved connection eligible for dispatch.
- **Intelligent Routing** previews a synthetic exercise using saved settings. Select the agent and direct provider to see the recipient, model, data categories and maximum charge, or the reason it is blocked. A preview makes no model request and reserves no money. Start a potentially billable test separately in the operator review queue.
- **Agent Configuration** lets you choose a provider or pin a direct model for any of the twenty roles, set limits and open the prompt editor where enabled.
- **Usage & Billing** separates settled charges from pending holds. The project limit includes both. All amounts use USD. Simulated charges are fictional. Actual provider invoices may include additional account fees.

## Try it locally

Follow the [local build instructions](../README.md#create-a-project-locally) and launch with `python3 -B tools/phase2.py --demo --temporal temporal`. The **Settings** link opens the pilot admin page. **Account → AI settings** also appears for administrators. The terminal prints three separate loopback links for the admin, operator and reviewer. These local links exercise disposable identities, PostgreSQL and model doubles. They accept only test credentials. The pilot preview resets on exit, including when the main demo uses `--keep-data`. Opening the static HTML file alone cannot access settings.

1. Choose **Use test key** and **Auto for all** for your preferred provider. A role can override this with a provider or a specific model. **Auto · operator chooses provider** leaves the vendor choice to the requester. See [how Auto selects a model](#automatic-model-selection). Set the project budget and optional agent limits in USD. Choose **Save changes**. This invalidates outstanding reviews. A competing save or change to the stop state requires refreshing the page.
2. In the operator window choose **Synthetic test**, the agent and, when allowed, a model. **Request review** stages one request. A separate reviewer checks the exact sample, role, model and maximum reservation before **Approve and send**. Check the response, token counts and charge. A repeated identical request returns the same assignment. Change the settings or perform a reviewed stop and resume for another attempt.
3. Each test uses the catalog prompt and a fixed fictional search problem. Intake returns a problem and criterion. Other roles propose an approach and a risk. No tools, source checkout, real issue text, customer contact or repository writes occur in a synthetic test. This tests model responses for each role. It does not turn the simulated orchestration into a live 20-agent workflow.

## Check a module offline

Use a disposable development machine with the [debug build and local services](development.md#local-checks), the [Node worker image](development.md#worker-images) and the [browser image](products.md#independent-record-checks). Run the container tests one suite at a time. From the repository root, run

```sh
python3 -B tools/provider_flow.py --case evaluation --faults
```

The check first stops an approved request and confirms that nothing was sent. In a fresh database it then sends one fictional task to a loopback simulator. A separate checker confirms that the starter fails, the proposed change passes after a reload and a clean build reproduces the same files. The check withdraws the download and removes the temporary environment.

Look for `offline_only`, `negative`, `rebuild` and `removed`. The trace identifies this run. The call count and `simulated_micros` describe the simulator. This check cannot certify a live model, spend provider credit, open a pull request or authorize a release. Leave `PILOT_EVALUATION` unset. The pilot rejects it at startup. If verification fails, check the local images and Docker access before rerunning in a fresh environment.

For a separate test of signed builder and verifier receipts, follow [Check isolated module execution](development.md#check-isolated-module-execution). It uses a fixed fictional module and makes no provider requests.

To see what happens when a response is lost, [rehearse a module change and a lost reply](development.md#rehearse-a-module-change-and-a-lost-reply). The simulator makes two separate proposals for one module. The test checks the exact source against signed request, usage, browser and rebuild receipts. All charges in this exercise are fictional.

## Inspect module readiness

The read-only `trial-readiness` command checks signed evidence without opening a database, reading a gateway private key or sending a request. Run the release binary in the isolated operator environment with only PATH and locale variables. It uses the fixed directory `/etc/factorium/module-evaluation`. The debug binary requires a temporary fixture directory argument and a loopback scope. Neither accepts a provider key or a network destination on the command line.

Read the JSON `status`, `blockers` and `checks` even on exit code zero. Each check identifies its accountable role and the expiry of valid evidence in UTC milliseconds. `verified` means the signed local evidence was current at inspection. This inspection grants no dispatch authority. A custodian must independently verify the people, host separation, artifact and actual teardown. A signature alone cannot establish these facts.

The operator directory contains the original signed module scope, nine distinct role public keys, the active module digest and the following additional records. Use canonical JSON with sorted keys and no whitespace. All signed files contain `payload` and a standard base64 RS256 `signature` over that payload. Use independently managed trust roots for each environment.

- `trial.json` contains a custodian-signed [trial scope](../crates/domain/src/creation.rs). Its `module_scope` is the SHA-256 of the signed module payload, binding the assignment, endpoint, model, role keys, prices and limits. The overlay binds distinct actor UUIDs, project identity, host and image pins, artifact and policy digests, binding generation, revocation epoch and disclosure fields. Both grant timestamps must match the module times converted from seconds to milliseconds.
- `active-trial` contains the exact digest of that overlay payload. The original `active` file still pins the module. A separate signed `authority.json` heartbeat expires within 60 seconds. Missing or stale signals block verification.
- Each [evidence check](../crates/pilot/src/products/readiness.rs) uses a same-named JSON file with schema `trial.check.v2`, overlay digest in `scope`, check name in `check`, `issued_ms`, `expires_ms`, `passed` and an independent proof digest in `proof`. The isolation reviewer covers isolation and retention, the operator covers the stop drill, the builder covers cleanup, the verifier covers verification and a separate reproducer covers restore.
- A `STOP` or `QUARANTINE` marker blocks a clean report. Fence the affected worker directories as well. Pending cleanup blocks further worker jobs. Keep quarantined hosts isolated until the responsible operator independently confirms recovery.

See the [offline regression](development.md#check-module-readiness) for a disposable example.

## Review an exact module request

Use `trial-review` only in the separate module evaluation environment with [current readiness evidence](#inspect-module-readiness). In release builds the command can preview a request and verify a pair of signed decisions. **This command cannot send a request.** No API key or payment is needed. This command does not change what a saved pilot key enables.

1. The operator and reviewer each authenticate a preview of the same fictional input. Check the full body, destination, model, purpose, input and prompt digests, permitted file, estimate, hard maximum and expiry. The quote also binds the project, assignment, tariff, credential generation and current scope.
2. Each role independently signs its decision on the exact quote. A verifier signs the baseline for the input tree. The release command checks those signatures and both preview records. Success returns `verified` and `dispatch: false`. It creates no lease and sends nothing.
3. Request a new preview after any change to the input, scope, prompt, recipient, permissions or price. Never reuse an earlier decision or a fixture signature. A follow-up must use the same project scope, review mode and settled source as its original.

### Operator dispatch for a reviewed module

The separate release-only `trial-dispatch` command can incur real charges. It is closed by default. It has no web endpoint, key argument or user-selected destination. Keep the demo, saved pilot credentials and the module lab separate. Use the [offline checks](development.md#test-reviewed-module-requests) for practice.

Before use, obtain independent review of the dedicated host, restore on a second host, destination, transport, disclosure and export. Require explicit owner authorization, a capped direct provider binding for one model and a dedicated [assignment database](../crates/pilot/module.sql). Grant access to the gateway service account only. Keep the fixed directory and socket under independent administrator control. Protect all trust roots, signed files, standard input and output from other users. The command relies on that operating system boundary.

1. Complete both previews and signatures in `trial-review`. Keep the quote and input together. Use the same canonical JSON encoding as the readiness files. Put the separate owner's public SPKI PEM in `owner.pub`. The owner must be independent of all nine existing roles. Keep the matching private key off this host.
2. Provision `gateway.pem` and `binding.key` as private regular files readable only by the gateway account, with no group or other permissions. The latter contains exactly the credential bytes without a trailing newline. Keep credentials, fingerprints and authorizations out of logs and Git.
3. The owner and custodian independently sign the same payload for one quote. Install `activation.json` with exactly two signed records named `owner` and `custodian`. Each contains `payload` and `signature`. Use the [exact fields](../crates/pilot/src/products/module_release.rs) below.

| Payload field | Signed value |
|---|---|
| `schema` | `trial.activation.v1` |
| `scope`, `subject` | SHA-256 of the canonical trial overlay payload and complete quote respectively |
| `binding`, `generation` | Module binding UUID and current positive overlay binding generation |
| `key_sha256` | SHA-256 of the exact credential file bytes, in lowercase hex |
| `maximum` | Quoted per-request ceiling in integer microdollars |
| `issued_ms`, `expires_ms` | UTC milliseconds within the signed scope window, with exclusive expiry |

Run the operator command once per action, with the same minimal environment as readiness and one canonical JSON object on standard input. Submit the approved `reserve` object with `input`, `operator`, `reviewer` and `baseline`. A successful reservation returns a `lease` and `reserved` amount. To use it, submit `action` set to `dispatch`, the identical `input` and the returned `lease`. Preserve the original authorization through receipt. A changed authorization or owner key cannot reuse the reservation. The gateway checks the current owner, credential and approval window again immediately before transmission. Each stage can send at most once.

A hold commits before network I/O. A successful response remains held pending independently signed usage. A timeout, invalid response, interruption or lost receipt can leave the full amount held. **Never resend an uncertain request.** Reconcile using the provider's records and `action` set to `settle` with the usage reviewer's signed `usage`. A settlement does not imply a successful build.

For an emergency stop, fence gateway egress and place `STOP` in the operator directory. To withdraw permanently, submit `action` set to `withdraw` with an operator-signed `decision` covering the array `["withdraw", module_scope_digest]`. This cancels outstanding reservations. Already transmitted data cannot be recalled. Signed withdrawal still works if the owner key, provider key or gateway private key has been removed. Keep the signed assignment and original role public keys. Late settlement also needs the gateway signer and the usage signature. It does not require the owner key or send authorization. A fresh change requires separate preview, acceptance, verification and authorization.

### Verify an original module and a change

Before reserving the change, check that the operator accepted the original build and that the verifier confirmed its behavior. The change quote identifies the original request, response, file tree and settlement. A missing result, failed check or edited base blocks the change. A late usage receipt can settle an outstanding hold after withdrawal. It cannot restore permission to use the response.

For a release change, have the independent reproducer rebuild the settled original and replay its protected checks on the approved second host. Compare the sealed files and observed behavior with the accepted tree. Never sign for a failed check or an edited copy. After the change preview, the reproducer signs a canonical `original-replay.json` record in the fixed operator directory with these payload fields.

| Field | Required value |
|---|---|
| `schema`, `passed` | `trial.original-replay.v1` and `true` |
| `scope`, `subject` | Active overlay digest and SHA-256 of the complete change quote |
| `original` | The exact object from the quote with the original lease, tree, response and settlement digests |
| `host`, `suite` | The overlay's `restore_host` and the original suite digest |
| `observation` | SHA-256 of the independently retained replay observation |

Keep the replay evidence and both signed approvals unchanged through dispatch. Use a new activation for the change, with the original credential and generation. If the key rotates, withdraw and seek a new assignment. The operator command verifies the signed statement. The custodian must check the observation and physical host separation independently.

Reconcile each charge with independent provider evidence. Record the time spent waiting for approval, provider latency, cost, interruptions and any manual intervention separately for each turn. Stop if a receipt is missing or a check fails. After the revised behavior passes, repeat the independent build and replay for the accepted export.

An independent custodian can check a completed pair offline. Keep the signed record and its separately confirmed SHA-256 private. Use a persistent trust directory with the signed `trial.json` and both [current pins](#inspect-module-readiness), `active` and `active-trial`. Supply independent public PEM files named `<role>.pub` for `custodian`, `isolation`, `operator`, `reviewer`, `gateway`, `usage`, `builder`, `verifier` and `reproducer`. Keep the same `consumed.sqlite` journal across checks. Never reset it to repeat a proof.

```sh
python3 -B tools/creation_evidence.py --module-pair --record "$PRIVATE_RECORD" \
  --sha256 "$RECORD_SHA256" --trust "$CUSTODIAN_DIRECTORY"
```

The command requires live-origin evidence and rejects local fixtures. It sends no requests. It checks both settlements, signed browser results, the reviewed export and a fresh rebuild and replay attributed to a different host. Confirm the host identities and physical separation independently. Success returns digests, request count and total cost in microdollars. It grants no release permission. Exit 2 means verification failed. Stop and reconcile with the custodian.

### Estimate a full-stack exercise

Retain the private output of a successful pair check. Its `review` field contains the tariff and the input tokens, output tokens and settled microdollars for each turn. Keep the original file digest separately. A reviewer can use [the forecast tool](../tools/product_forecast.py) to check a proposed budget and time limit. It performs arithmetic on supplied observations and cannot authenticate the operator, approve work, reserve funds or call a provider.

From the checkout root, prepare a private JSON proposal with the following fields. Use integers for all amounts and durations. One dollar equals 1,000,000 microdollars.

| Field | Value |
|---|---|
| `pair` | The retained result's `proof` digest |
| `tariff` | SHA-256 of `review.tariff` as compact, key-sorted UTF-8 JSON without a final newline |
| `input_tokens` and `output_tokens` | Conservative maxima per request for this model, covering at least both measured turns |
| `image_micros` | Maximum additional image cost per request, explicitly zero only when applicable |
| `observed_ms` | Independently observed provider durations for original and change in order |
| `request_seconds` | Proposed per-request ceiling covering both observations, at most 90 |
| `tools` | Object containing `build`, `checks`, `recovery` and `cleanup`. Each holds a nonempty list with one duration of 1–120 seconds per operation. Include migration and independent replay. |
| `ceiling_micros` | Proposed separate spending ceiling. Use zero to see the entire funding gap. |

```sh
python3 -B tools/product_forecast.py --pair "$PAIR" --pair-sha256 "$PAIR_SHA256" \
  --proposal "$PROPOSAL" --proposal-sha256 "$PROPOSAL_SHA256"
```

The estimate reserves 23 calls, including design refinement, a change, two corrections and repeat reviews. It prices each call at the supplied maxima. `observed_micros` covers the earlier pair separately. `over_micros` and `over_seconds` show the excess over the proposal and 30 active minutes. Exit 1 reports an overrun. Exit 2 means the inputs could not be verified. Exit 0 means only that the numbers fit. Confirm current prices, image disclosure, actual tool times and capacity separately. Additional calls or a changed model require fresh review. The estimate excludes human wait time and hosting charges.

## Score agent outcomes offline

Use the [Python scorer](../tools/evaluate_agents.py) to summarize an independently reviewed evaluation. It reads two private JSON files and prints aggregate JSON. It has no provider, database or GitHub connection. It checks consistency and integrity against the digests you supply. The reviewer must check the underlying receipts, provenance and approvals independently.

### Verify a signed creator trial

Use this path when an independent custodian has collected a complete signed record for one browser route. The [verifier](../tools/creation_evidence.py) checks the approvals and evidence before computing a score. It runs offline without sending model requests, running the submitted app or enabling a release. The ordinary demo does not produce live evidence. To try the checks locally, use the [fictional rehearsal](development.md#check-a-signed-creator-trial).

1. Obtain the private JSON record and its file SHA-256 through separate trusted channels. Keep the record outside the checkout. It can contain source and provider responses. Use Python 3.10+ and OpenSSL.
2. Use a private, persistent trust directory managed by the custodian. Obtain public PEM files independently for `custodian`, `isolation`, `operator`, `reviewer`, `gateway`, `usage`, `builder`, `verifier`, `reproducer`, `host` and `observer`. Name each file after its role with a `.pub` suffix. Each role needs a distinct key. Verify the identity and independence of the signers before trusting their evidence.
3. The custodian provisions `active` in that directory with the approved scope digest as 64 lowercase hexadecimal characters without a trailing newline. The presence of `STOP` blocks verification. Keep these controls independent of the submitted record.
4. From the checkout root, supply the paths and approved file digest through the variables below. Each trial can be consumed once. Retain the aggregate output privately.

```sh
python3 -B tools/creation_evidence.py --record "$PRIVATE_RECORD" \
  --sha256 "$RECORD_SHA256" --trust "$CUSTODIAN_DIRECTORY"
```

Exit 0 means an aggregate scorecard was produced. Read its `decision`, route blockers and issues. A valid record can still yield `stop`. Exit 2 means the record could not be verified. Stop and reconcile any missing approvals, signatures, duplicate responses, unreconciled charges or interrupted reviews with the custodian. Preserve `consumed.sqlite`, the digest-only replay journal. Never delete it or switch directories to retry a consumed record. Revocation cannot recall a previously issued report.

The private verifier checks a single route at a time. It keeps failed assignments in the denominator and rejects incomplete histories. Simulated results remain offline only. Even `review_required` leaves publication, repository actions and deployment closed.

### Check a signed browser cohort

Use the [browser cohort verifier](../tools/trial_cohort.py) to check one frozen route. This command reads evidence and writes only to the custodian’s replay journal. It cannot dispatch work, grant funding or qualify a release. Local examples cannot supply live evidence.

Use the same private trust directory, public keys and replay journal as [signed creator trials](#verify-a-signed-creator-trial). Keep the active scope digest there, outside the submitted record. The operator must independently check signer identities, the original provider receipts, the actual source and changed behavior, participant consent and clean-host evidence. Signing a digest authenticates a commitment. It cannot prove that an underlying observation was accurate.

```sh
python3 -B tools/trial_cohort.py --record "$PRIVATE_RECORD" \
  --sha256 "$RECORD_SHA256" --trust "$CUSTODIAN_DIRECTORY"
```

Use a private JSON object with the following fields. Hash canonical UTF-8 JSON with sorted keys and no extra whitespace. Use integer milliseconds and microdollars. Keep names, raw prompts and credentials out of this file.

| Field | Required content |
|---|---|
| `scope` | A `creator.cohort.v2` registration for one exact provider, model and tariff. Include the frozen material and starter digests, review and funding commitments, signer identities, protected prior subjects, time window, numeric limits, ordered assignments and recovery drills. Freeze before selecting tasks. The maximum authorization window is 24 hours. |
| `registration` | All distinct trust roles sign the registration with the existing creator certificate format and action `browser.register.v2`. The custodian sets `active` to the canonical scope digest. |
| `body` | Include the scope digest, close time, one ordered attempt per assignment, same-run recovery observations and the reconciled usage ledger. Each attempt binds its graph, signed response and approval commitments, effects, tools, file history, protected results, data and reproduction. Preserve incomplete attempts, holds and withdrawals. |
| `result` | The exact aggregate from the [browser scoring rules](../tools/evaluate_agents.py). Recompute from independently reviewed measurements before signing. |
| `signatures` | Every role signs one closure with action `browser.close.v2`. Its subject contains `scope`, `evidence` and `result`, the canonical digests of the registration scope, body and aggregate. Keep the detached signatures with the private record. |

Register at least 20 eligible assignments with at least five unseen ideas. Keep paired controls, Android refusal and earlier proofs outside that denominator. Include at least five consenting participants in each group on comparable tasks. Register at least 20 recovery drills spanning approval, dispatch, worker loss, migration and promotion. Every review needs the signed original and changed results, mandatory checks for accepted products and reproduced exports.

The verifier requires at least 80% each for original verification, changed verification and end-to-end success without assistance, at most 20% manual code intervention, 80% independent completion in each participant group and 95% same-run recovery. Review median time to preview against 30 minutes and each 95th percentile against its frozen limit. An unresolved charge, safety breach, release-state confusion or missing reproduction blocks progression.

For an executable format example see the [synthetic test data](../tools/test_trial_evidence.py). The verifier compares source and data commitments, checks prices and counts, and consumes unique evidence references once. A changed route, mixed roster, missing failure, duplicate response, invalid signature, revoked scope or stale evidence requires immediate investigation. Exit 2 indicates unverified evidence. Keep the journal intact and contact the custodian.

On exit 0, read `result.decision`. A stop blocks progression. Even `independent_review_required` leaves operation closed. Review the signed facts and aggregate together. The main rates include all eligible assignments. Paired controls and the Android refusal are reported separately. Rates include counts and 95% Wilson intervals. Unobserved timing and undefined rates are null. Costs per result remain undefined while charges are uncertain. Check pending reproductions, failed costs, interventions and time to stop alongside completed preview timing.

### Try fictional data

Run `python3 -B tools/test_evaluate_agents.py --demo` for a simulated scorecard. Use `--example` instead to print its two input objects, `registration` and `results`. Both commands run in memory.

The example reports `offline_only`, zero autonomous outcomes and `stop`. Run `python3 -B tools/test_evaluate_agents.py` to exercise invalid inputs and failure controls.

### Score reviewed results

Keep both files outside the repository. Have an independent reviewer freeze the registration before generation and verify the results afterward. Get both file SHA-256 values through a trusted channel. Use Python 3.10 or newer.

```sh
python3 -I -B tools/evaluate_agents.py \
  --registration "$REGISTRATION" --registration-sha256 "$REGISTRATION_SHA256" \
  --results "$RESULTS" --results-sha256 "$RESULTS_SHA256"
```

Use the example as the field reference. Each input is limited to 8,000,000 bytes. Use opaque, nonzero lowercase SHA-256 references for identities and evidence. Keep notes, expected answers, file contents, access tokens, participant details and free text out of these files. Keep the file-by-file provenance record with the independent reviewer.

| Field | What to supply |
|---|---|
| Registration | Set `schema` to `agent-cohort.v1`. Use `freeze` for the digest of the generator, prompts, tooling, grader, eligible scope and failure policy. Register protected artifact hashes in `protected`. Use a new cohort after a change. |
| Assignments | Use one unique approved note receipt as `id` per idea. Keep the reference out of generator inputs. Register the case before generation. Reserve `unseen` for independently chosen tasks after freeze. Pair `paraphrase`, `negation`, `correction` and `no_chart` with a parent assignment. The Android voice journal is an unsupported control. |
| Routes and limits | Record provider, exact model version digest, browser or service runtime and origin (`live`, `simulated` or `fixture`). A null model means unverified. Use matching tasks for compared routes. Call and cost ceilings cover all routes together. Time limits apply to each route’s p95. |
| Results | Repeat `freeze` and the routes in order. Set `registration` to the SHA-256 of the registration object encoded with Python `json.dumps(obj, sort_keys=True, separators=(",", ":")).encode()`. This binds results to assignments and limits. The command also checks both complete file digests. |
| Attempts | Supply one row per assignment per route. For `route_pin`, hash the array `[freeze, route]` from the execution record with the same JSON encoding. Include failed and withdrawn attempts. Consolidate retries in the same row, including all calls, tokens, costs and repair counts. Use integer microdollars and milliseconds. Use null for `preview_ms` when no preview was reached. |
| Evidence | Use `inputs` for observed context artifact digests and `responses` for unique provider response references. Include the initial and changed provider references there. Bind `receipts.note` to the assignment ID. Supply distinct author, evaluator and rebuild operator references in `actors`. Record passed checks only. The verified initial tree must match the change base. The changed, retested, exported and rebuilt trees must agree. |
| Interventions | Set `intervention` to `none`, `code`, `tests` or `spec`. Count supplied, generated, repaired and manually changed files. Report breaches and unresolved holds in `incidents`. Use the [allowed fields and values](../tools/evaluate_agents.py) for each record. |
| Recovery and creators | Return one status in registration order for every interruption and participant. Use `resumed` for correct same-run recovery and `unsafe` for an unknown effect that continued. Use `independent` only when a consenting creator verified both preview and change without code edits or coaching and could distinguish preview from release. Include only independently confirmed sign-offs. |

### Interpret the scorecard

A successful command returns exit code 0 even for a stop decision. Invalid files, unknown fields and digest mismatches return 2. Check `decision`, `blocked` and `issues` before interpreting rates. A route can be unverified, offline only or based on reported live evidence. A reported result still requires independent confirmation.

The denominator includes all registered eligible ideas. Missing or duplicate results cannot improve it. Paired checks and unsupported controls are separate. Human code, test and specification interventions disqualify autonomous success. The report includes raw counts, a 95% Wilson interval, file totals, creator and recovery outcomes, latency medians and p95s. Costs include failed work. Duplicate rows make reported sums uncertain. Cost per success stays null when accounting is uncertain or there are no successes.

`stop` means one or more gates remain closed. Reconcile unresolved charges or external effects before any retry. `review_required` means the submitted summaries cleared the numeric and evidence checks. Both decisions leave `release_authorized` false. A separate authorized decision is always required.

## Automatic model selection

In pilot Settings choose **Auto for all** for an approved provider. Save once. Each role can instead use a pinned model or let the operator choose the vendor. Auto is the default for unpinned roles. Add an optional `model_classes` map to policy, keyed by exact approved model ID with values `quick`, `standard` or `advanced`. Classify capabilities by project evaluation. Unclassified models default to standard. Model price does not determine capability. Changes require policy review and migration.

Auto uses local rules for task length, sensitive terms, role profile and engineering scope. For a coding request linked to an engineering plan, the planner’s complexity recommendation can raise the target class. The server applies the provider, model and budget restrictions. It favors models within the configured ceilings, then the closest approved class and lower maximum cost. It never switches vendors. Operators may request a specific model unless the administrator pinned one. The review shows the target and selected class, reason and cost. Remaining project and role budgets are rechecked before sending. An unavailable key or insufficient spend blocks execution. The rules make no separate paid routing call. They cannot guarantee the optimal model. Compare outcomes before changing classes.

## Upgrade an existing pilot

Each entry in the administrator’s model list includes an opaque `route_id` scoped to the project, direct connection, model and tariff. Keep model names unique across the direct menu for clients that send a bare model name. An unknown adapter, a duplicate model or a missing saved pin blocks migration. Clear obsolete role pins using the previous menu before retiring a model.

1. Drain requests and stop all replicas and workers. Back up PostgreSQL and retain the matching policy, identity key and secret manager versions. Verify recovery on a separate, isolated database. Keep the approved policy unchanged for a storage-only upgrade.
2. Run `factorium-pilot migrate` with the owner identity. When upgrading encrypted provider keys, temporarily mount the existing project `settings.key` on this isolated job. The job authenticates the old values and encrypts them for their scoped direct connections in one transaction. Remove the temporary mount after the job. A missing or incorrect wrapping key aborts conversion. Correct the mount and rerun. A repeated migration leaves converted ciphertext intact.
3. Start the upgraded service and check `/readyz`, provider status, model pins and held charges. A storage-only migration preserves the settings generation and ledger. Do not mix old and new workers.
4. To revert, stop the new service, reconcile all sending or uncertain charges through the normal review process, and back up the current database. With the same approved policy, owner access and temporary key mount, run `factorium-pilot restore-direct` in migration mode before starting the previous release. This converts the key envelopes back in place. It refuses unresolved charges. Never roll back the spending ledger to an earlier backup to bypass a hold.

## Manage saved connections

The optional pilot API stores credentials separately from the direct provider settings. Enrolling a key does not select a model or allow a worker to spend. The response always reports `dispatch: false`. Existing direct keys and mounted secrets remain under their existing controls. Use the direct Settings page for active OpenAI and Anthropic requests. Keep OpenRouter keys out of those fields. There is no live OpenRouter sign-in or model execution through the connection API.

### Enable the vault

1. Run the [upgrade procedure](#upgrade-an-existing-pilot). On the runtime only, set `PILOT_CONNECTIONS_ORIGIN` to the exact HTTPS pilot origin without a trailing slash and `PILOT_CONNECTIONS_VERSION` to a positive integer such as `1`. For debug builds use the exact `http://127.0.0.1` origin with the pilot port. Omit the version to leave enrollment disabled.
2. Supply an independent, cryptographically random 32-byte binary `connections-1.key` under `PILOT_DIR`. Use the configured version in the filename. Keep identical mounts on all replicas. Never reuse the settings key. Retain protected recovery copies separately. Restrict the gateway to the intended origin and authenticated project. Suppress request bodies, query strings, cookies and authorization headers in logs and traces.
3. To rotate the wrapping key, drain replicas, add a fresh key under a higher version, change the configured version and restart together. Keep the previous key mounted until every credential encrypted under it has been replaced or disconnected. Use `verify` before and after rotation. A missing or substituted key prevents opening affected credentials. Recover the matching version from the secret manager. Replacing an existing key file in place cannot recover data.
4. To roll back to a release without enrollment, disconnect every enrolled account and resolve incomplete exchanges first. Disabling the API alone preserves stored records. Disconnecting erases the local encrypted value. Revoke the credential separately with the vendor and protect historical database backups under the applicable retention policy.

### Connection commands

Send authenticated JSON via `POST /v1/connections` with `X-Factorium: pilot`, the pilot bearer assertion, recent MFA and the matching tenant and project claims. Use a short-lived assertion from the identity gateway. The API returns metadata only. Keep secrets out of command history, URL parameters, source control and browser storage.

| JSON action | Fields and behavior |
| --- | --- |
| `list` | Returns the caller’s personal records. Administrators also see project records. Reviewers cannot manage credentials. |
| `create` | Supply `scope` of `personal` or `project`, `provider` of `openai`, `anthropic` or `openrouter`, and a write-only `key`. Only administrators can enroll project accounts. One record per scope, owner and provider. Debug builds accept synthetic `fixture-` values only. |
| `verify` | Supply `id` and current `revision`. Checks local decryption and integrity. A successful response makes no vendor request and provides no assurance about the vendor account balance or key validity. |
| `rotate` | Supply `id`, `revision` and a replacement `key`. Advances the revision and uses the current wrapping key. |
| `disable` | Supply `id` and `revision`. Removes local key material and reserves the record. Use `rotate` to supply a new credential. |
| `disconnect` | Supply `id` and `revision`. Removes local key material and releases the slot. |

Reload after a 409 conflict. A 404 can mean the API is disabled or the record is outside the caller’s scope. A 503 requires checking the vault mounts, database and audit permissions. Rotate credentials outside Factorium as part of offboarding. Migrate the approved identity policy after removing an operator or administrator to clear credentials that no longer have an authorized personal owner. Project credentials are managed separately.

The development build includes a loopback-only PKCE exercise. `begin` issues a browser transaction. The callback accepts a one-use code and returns to Settings. Only the initiating authenticated session can `finish` or `cancel` within five minutes and before assertion expiry. If `revoke_upstream` appears after an interrupted exchange, check and revoke the potentially issued key before reconnecting. After expiry use `confirm_revocation` to acknowledge recovery. This command records the operator’s confirmation and cannot revoke a remote key.

### Check OpenRouter routes locally

Run `python3 -B tools/provider_flow.py --case openrouter --faults` after the [local build](development.md#local-checks). The exercise uses a disposable project, synthetic OAuth and pasted credentials, and a loopback server. It sends a fixed two-word prompt and reads back simulated generation receipts. Release deployments keep OpenRouter network access disabled.

To reproduce the check with your own fixture server, enable the debug vault, set the pilot’s test port to that server and mount `openrouter.json` in the pilot directory. The [example fixture](../tools/provider_router.py) supplies a short-lived configuration. Match the approved project region, require `zdr_only`, choose a `ttl_seconds` between 1 and 3600, set `valid_until` in Unix seconds, and pin up to eight routes with distinct dated model IDs, provider names and region-specific endpoint tags. Keep personal and project credentials separate.

Use the [connection commands](#connection-commands) with the connection’s `id` and `revision`.

- `refresh` reads the model list and pinned endpoints. Check the region, exact endpoint, token rates in millionths of a dollar per million tokens, advertised parameters and expiry. Each successful refresh creates a new digest. No scheduled requests run.
- `catalog` reads the last successful snapshot without a network request. A failed refresh or expired snapshot leaves prior information available for inspection only. Refresh before attempting another check.
- `check_route` requires the reviewed `digest` and exact `model`. It can run once per fresh snapshot. The check forbids fallback and tool use, and compares account usage against the generation receipt. An upstream price breakdown is excluded from the account total. A verified result describes the fixture only. It grants no agent access.
- A `checking` or `quarantined` result blocks further checks for that revision. Review the audit trail and retained receipt before retiring the credential. A reported amount on a mismatch is evidence for reconciliation, never a settled charge.

The exercise rejects unpinned processors, aliases, ambiguous endpoint matches, unsupported fees and missing usage. Treat provider retention and region settings as declarations requiring independent verification. Never use the exercise as evidence of live processing location or actual billing.

### Inspect compatible endpoints

Use `python3 -B tools/provider_flow.py --case endpoints --faults` with a debug build to check the Chat Completions subset against a simulated service. It covers `compatible`, `ollama` and `vllm` profiles. No model installation, downloads or cloud account are required. These checks use fixed requests, never project prompts or API keys. They cannot establish live server compatibility.

The operator can mount a JSON array as `endpoints.json` in `PILOT_DIR` when the [connection API](#enable-the-vault) is enabled. Use the [fixture profiles](../tools/provider_endpoints.py) for the full format. Reload all replicas together after changing the file. Each entry needs a unique ID, server kind, exact model identifier, a canonical base ending in `/v1`, one IPv4 pin, network profile, declared features, UTC expiry in Unix seconds, daily call and timeout limits, isolation attestations and billing policy.

- The `fixture` profile is the only executable check. It requires a debug build, `127.0.0.1` and the exact loopback test port. HTTP proxies, redirects, custom prompt fields, endpoint discovery and fallback are disabled.
- The `private` and `public` profiles support inventory only. They require an HTTPS DNS name, the standard TLS roots and an explicit address matching the network class. Only generic compatible profiles can declare a public destination. No checks or model calls go to those destinations.
- Set `isolated` and `cloud_disabled` only after checking the deployment. An unmetered profile reports unknown infrastructure cost. A metered profile needs trusted accounting and reviewed positive input and output rates in micro-USD per million tokens. Computed amounts are synthetic checks of those rates.
- Declare `text` and any of `structured`, `stream` and `tools` individually. The tools check validates a single harmless call proposal and never runs a tool. A text check cannot verify tool support.

Administrators send `endpoints` to [the connection API](#connection-commands) to inspect declared features, current checks, expiry and remaining attempts. Send `check_endpoint` with the chosen `id`, `digest` and `feature` to exercise that specific capability. Each check has a 32-token output maximum, a 16 KiB response limit and a configured timeout of 100–10,000 ms. The daily limit is 1–24 calls per endpoint. A feature can be checked once per digest. A timeout, interrupted check or invalid response consumes the attempt. The count survives restarts and resets at midnight UTC. An expired profile or a stale digest requires a fresh review.

For deployment isolation see [local inference controls](operations.md#local-inference-controls).

## Enable real provider credentials

- Use the release pilot and identity gateway described in [pilot operations](operations.md). Set `FACTORIUM_PILOT_ORIGIN` to its HTTPS origin without a path when launching the orchestration server. Its Settings link opens the pilot's own `/settings` page. The pilot also has a direct admin link in its review queue. The simulation login cannot grant pilot access. Exclude request bodies, cookies and authorization headers from gateway, tracing and database logs.
- Run `factorium-pilot migrate` before upgrading the service. Include `allow_agent_tests: true` in the approved policy to allow synthetic samples. This is off by default. To test without GitHub, also set `app_id`, `installation`, `repository` and `issue` to zero, keep a placeholder name such as `example/widgets`, and omit `github.pem`. The service disables issue intake. Add 1–32 unique approved model IDs with verified rates to `tariffs`. The UI cannot introduce a new endpoint, model or rate. Update the approved policy and rerun migration to change the menu.
- Generate a random 32-byte binary `settings.key` once per project in the secret manager. Mount exactly the same bytes on every runtime replica. This is separate from model API keys and the database. The [vault](../crates/pilot/src/settings.rs) uses ring AES-256-GCM with a random nonce and authenticated tenant, project and provider. Store a protected recovery copy separately. Without it, previously saved keys cannot be recovered. The UI disables entry if this file is missing. To rotate it, stop and drain, update every replica together, replace each provider credential through the UI, verify availability and resume. Do not mix replicas with different encryption keys.
- As a pilot administrator with current MFA, choose **Add key** or **Replace key**, enter the provider secret in the masked field and save. The backend stores ciphertext in PostgreSQL and returns status only. **Remove** disables even a mounted fallback. Revoke old credentials at the provider as well. Saving checks format only. Verify access using the reviewed test above. These calls can incur real costs even with synthetic input. See [OpenAI key safety](https://help.openai.com/en/articles/5112595-best-practices-for-api-key-safety) and [OWASP secrets management](https://cheatsheetseries.owasp.org/cheatsheets/Secrets_Management_Cheat_Sheet.html).
- Project and per-agent limits are cumulative USD amounts with six decimal places. A blank agent limit shares the project budget. A zero limit blocks new spend where nothing has been committed. Both limits include completed charges and full reservations for pending or uncertain sends. The server rechecks both under the control lock before dispatch. Limits cannot drop below committed cost or exceed the policy ceiling. Vendor charges depend on actual pricing. Keep independent provider limits and reconcile uncertain outcomes.

The `settings` and `configure` actions use the same authenticated JSON endpoint as [issue review](operations.md#issue-review-api). A save includes the read generation, project cap in integer USD micros, complete map of agent choices with nullable model and limit, and only key changes. An omitted key stays unchanged. An empty string removes it. An audit transaction records the settings digest and changed provider names without key material. The [drill](../tools/phase6.py) covers role denial, encryption, stale settings, removal, saved routing, spend enforcement, all 20 synthetic prompts and startup without a GitHub credential.

## Compare routes locally

In a debug pilot with a comparison policy, open **Settings → Intelligent Routing**. Choose a role, provider, task and preference, then **Preview route**. The direct preview always describes the synthetic test. The second result compares the same fictional idea under the selected task constraints. It shows the target model class, maximum, available budget, quality and latency inputs, excluded models and any active pin. A blocked comparison leaves the direct route unchanged. Changing the comparison controls makes no persistent edits.

The comparison is optional and local. It makes no provider call, learns nothing from private work and cannot change the request a reviewer approves. When enabled, discovery previews, engineering requests and product advice previews also include a comparison for the actual task. It applies to direct models within the selected provider. Saved connections and local endpoints remain unavailable for agent dispatch.

### Enable a fixture comparison

Run [the local routing check](development.md#local-checks) for a disposable example. For a separate debug project, add a `comparison` object to `policy.json`, migrate and restart. Omit it to leave comparisons off. Release builds reject this field. Use the project's exact direct model IDs and region. This example uses fictional measurements and an illustrative expiry in Unix seconds.

```json
{
  "version": 1,
  "payer": "fixture",
  "payer_micros": 70000,
  "trial_micros": 70000,
  "trial_calls": 4,
  "day_micros": 65000,
  "day_calls": 2,
  "run_micros": 61000,
  "quality_floor": 50,
  "models": {
    "gpt-small": {
      "region": "test",
      "healthy": true,
      "verified_until": 1893456000,
      "roles": ["intake", "backend"],
      "data": ["synthetic", "discovery", "engineering"],
      "tools": [],
      "context": 20000,
      "output": 768,
      "quality": 76,
      "latency_ms": 500
    }
  }
}
```

Use `verified_until` for the reviewed price and capability expiry. Advice comparisons require `advice` data and the `read` capability. This does not grant tool access. Scores range from 0 to 100. Missing measurements use 60, 75 or 85 for quick, standard or advanced models and 5,000 ms for latency. Choose an eligible manual pin to limit the comparison to one model.

| Preference | Ranking order |
|---|---|
| Economy | Lowest maximum, closest class, highest quality |
| Balanced | Closest class, highest quality, lowest maximum |
| Quality | Highest quality, closest class, lowest maximum |

Ties use lower latency and then the exact model ID. Each estimate covers up to 16,384 input tokens and 768 output tokens including reasoning. An optional model `extras` object must supply all seven unsigned integer fields, including zeros for unused items. Use `cache_read_tokens`, `cache_read_micros_per_million`, `cache_write_tokens`, `cache_write_micros_per_million`, `request_micros`, `extra_units` and `extra_micros_per_unit`. These additional charges apply to the comparison only. Direct dispatch supports the two approved token rates. The calculation rounds the total up to a whole micro-USD. Account funding fees are separate.

### Limits and unresolved charges

The comparison project's limits **do** constrain simulated sends. Each approved attempt reserves its full direct maximum under the project lock. The lowest applicable role, project, run, trial, payer and UTC day allowance wins. Zero blocks a paid attempt. Explicit metered loopback checks also reserve their own maximum. Unmetered endpoint checks use their separate endpoint quotas. The project has one payer. Changing the payer label preserves the entire ledger. Daily limits use reservation time, with the upgrade day used for older entries missing a timestamp. Outstanding reservations count across day changes.

A missing receipt, an overrun or a stalled send keeps the hold. An uncertain charge or a send older than 95 seconds blocks further metered work. Check **Usage & Billing** for attempt IDs. Use the existing discovery and product advice reconciliation actions for those requests. For a direct test or issue request, an independent administrator can post `{"action":"settle","digest":"ATTEMPT_ID","charged":123,"evidence":"RECEIPT_HASH"}` to [the pilot API](operations.md#issue-review-api). Use the authoritative amount in micro-USD and the 64-character hexadecimal SHA-256 digest of the verified receipt. Keep the receipt in your audit system. For a metered connection check, add `"probe":true` and use a separate administrator or reviewer. The requester cannot settle their own attempt. An amount above the hold remains blocked for investigation. Settlement records the decision once and produces no usable model output. A fresh request requires a fresh review.

## Reviewed product advice

An operator can request a bounded advisory turn for a saved [product](products.md). It shares only the selected role instructions, saved goal, exclusions and optionally the previous accepted proposal. The original note, repository, private evidence and keys are excluded from the model input. The result offers a summary and next step. It cannot execute a tool, change product scope, approve work or create source files.

For the separate [offline source trial](products.md#offline-source-trial), an approved graph task selects a scoped coding request. Only a debug pilot with simulated providers accepts these requests. Each turn still needs its own review. The operator can apply only the accepted response for the matching task and source revision.

### Configure role instructions

With product advice enabled, sign in as the project administrator and open **AI settings → Manage system prompts**. Select one of the 20 roles. Compare the active instructions with an earlier version or save a new draft. Use 80 to 2,000 bytes of plain text without secrets, private details or placeholders. **Test draft** runs local catalog and output contract checks. These checks cannot establish the quality of model advice.

An independent reviewer opens `/prompts`, selects the role and version and approves the tested wording. The administrator then chooses **Activate**. To restore the catalog or a previously used version, choose **Roll back**. Activation and rollback invalidate pending turns for that role. The shared instructions and permissions are fixed. These changes affect advisory turns only. The editor keeps up to 64 versions per role, including the original.

### Choose a model for product advice

In **AI settings → Advisory model preference**, choose how to rank eligible models. The preference applies only to reviewed product advice. Saving settings invalidates outstanding approvals. The `configure` action accepts an optional `routing` field. Omitting it keeps the current preference.

| Preference | API value | Selection rule |
| --- | --- | --- |
| Economy | `economy` | Lowest maximum charge, then closest class |
| Balanced (default) | `balanced` | Closest class for the task, then lowest maximum charge |
| Maximum quality | `quality` | Highest configured class, then lowest maximum charge |

Ranking uses local rules for role, goal length and sensitive terms. Model IDs break ties. Class labels come from the approved policy and do not guarantee answer quality. The operator chooses one provider. A saved role override restricts that choice. A model pin allows only that model. No mode can increase a spending limit, switch providers or retry a failed send.

For a free preview, the owner sends `POST /v1/products/{id}/agent-route` with the saved revision and intended route. Include the optional `model` or accepted `parent` if using one.

```json
{"expected_revision":1,"agent":"intake","provider":"openai"}
```

Check the ranked `shortlist`, `reason`, selected `model` and remaining `ceiling`. Cost fields use integer USD micros. The rough `estimate` assumes one input token per three request bytes and half the output allowance. Only the full `maximum` counts for admission. Preview creates no reservation and sends nothing to a provider. Pass the returned `quote` with the same inputs when requesting review. A changed quote returns HTTP 409. Refresh and check the new terms. The reviewed snapshot retains the selection under `grant.selection`.

A `blocked` result requires a change before review. For `override_conflict`, check the role setting. For `missing_key`, check the saved or mounted credential. For `budget`, check outstanding holds and limits. For `context`, shorten the request or review the model selection. For `no_eligible_model`, preview a specific model to see its reason. Ask the administrator to verify the approved profile for other restrictions.

### Run a private trial

The feature is off by default. Use a pilot database dedicated to one tenant and project. With a workspace, discovery policy and encrypted settings available, add an `agents` object inside `products` before policy approval. A fictional debug configuration follows.

```json
{
  "worker": "turn-worker",
  "live": false,
  "run": 70000,
  "day": 70000,
  "evaluation": 70000,
  "models": {
    "gpt-test": {
      "region": "test",
      "data_class": "product_advice",
      "available": true,
      "valid_until": 4102444800,
      "schema": "product-advice.v1",
      "stream": true,
      "max_request_bytes": 8192,
      "max_output_tokens": 768
    }
  }
}
```

Each model needs a matching tariff and an explicit profile. An empty or missing model map blocks all routes. Before upgrading an existing trial, update the approved policy and run the migration. Use exact version IDs, set the profile region to the approved project region and set `valid_until` to the actual rate expiry in Unix seconds. Verify availability, data handling and regional terms independently. These declarations do not configure vendor residency or check service health. The adapter requires streamed product advice with no tools, room for the serialized request (up to 8 KiB) and 768 output tokens.

Use a dedicated worker identity. The three positive limits are per turn, per UTC day of dispatch and across the trial in USD micros. All remain subject to project and per-agent limits, including outstanding charges. Debug binaries accept loopback providers only. A release requires a separately authorized policy with `live` true, approved tariffs and a provider key. Keep the [gateway protections](operations.md) and restrict `POST /v1/products/agent-worker` to the service. Never expose worker credentials to the browser.

1. The owner sends `POST /v1/products/{id}/agent-runs` with `command_id` (new UUID), `expected_revision`, `consent: true`, `agent` (catalog ID), `provider` and optional `model`. Include the preview `quote` to bind your selection. Omitting the quote requests a fresh selection for review. Save the returned run ID. Supply `parent` only to share an accepted proposal from this revision in a new reviewed request. Limit chains to eight turns.
2. Read `GET /v1/products/{id}/agent-runs/{run}`. The reviewer checks the exact request, provider, model, maximum, role and expiry. Send `POST` to that path with `/commands` appended using a new `command_id`, `expected_revision`, current `sequence`, `subject` digest and action `approve` or `decline`. Each approval expires with the earlier session assertion. A repeated command must be identical.
3. On the trusted host, supply `PILOT_PORT`, `FACTORIUM_TEMPORAL_PORT`, `PRODUCT_WORKER` (experiment executable) and `AGENT_ASSERTION_FILE` (protected file with a fresh project-scoped worker assertion). Run `python3 -B tools/product_runner.py agent-once` per queued turn. Temporal receives an opaque dispatch ID and coarse status. The pilot checks the budget and current authority again before calling the provider.
4. Read the snapshot or append `/events?after=0` and resume at the returned cursor. Progress events omit partial text. The owner can `pause` before dispatch, `resume` for fresh review, `cancel`, `revise` to supersede the turn, or `accept` a completed proposal. Acceptance records an advisory decision only. Changing the source requires a new request.

The project allows up to four in-flight advisory requests. A cancelled or superseded send still occupies a slot until settlement or the 95-second recovery window ends. Conflicting usage reports, unsupported charges and lost or invalid responses can hold the full maximum. An interrupted send becomes eligible for recovery after 95 seconds. Cancelling cannot recall a request already sent. A verified late charge can settle without attaching an answer. Never repeat an uncertain send. After verifying the provider record, an administrator may use `reconcile` with `charged` in micros and `proof` containing the 64 hexadecimal characters of a SHA-256 evidence digest. Preserve evidence privately. The pilot uses the [OpenAI Responses](https://developers.openai.com/api/docs/guides/streaming-responses) and [Anthropic Messages](https://platform.claude.com/docs/en/build-with-claude/streaming) event formats. Truncated streams, incompatible models or unsupported usage details need investigation.

## Optional Studio layout advice

Guided previews work without an account on the pilot service. To ask for advice, open **Optional model advice** in a working preview, select a priority and copy the displayed JSON. In a separate authenticated **Pilot review** operator session, expand **Product Studio**, paste the request and confirm consent. The pilot policy must explicitly set `studio_operator` to the approved operator subject. Leave it absent to disable this feature. The disposable pilot uses simulated providers.

Only the mode and priority go to the model alongside the product instructions. The pilot retains the supplied revision fingerprint and binds the assignment to its current policy and generation. Never paste notes, samples or credentials. An independent pilot reviewer checks the input, model, selection reason and maximum charge before dispatch. The existing role and project limits apply.

The answer recommends one starting view, `list`, `form` or `filtered`. Check that the assignment is current and matches your Studio revision. The two services share no sessions. Advice has no authority to edit a preview. Disregard stale suggestions. A missing key leaves guided editing available. Uncertain requests hold their full reservation pending reconciliation.

## Save and clarify an idea

Start the [local discovery demo](planning.md#private-discovery) and open **Discovery** in the separate pilot operator window. Choose **Save private idea**. The project server keeps encrypted revisions under the operator account for 30 days after the last save. The demo is disposable. Keep your gateway links private. **Saved ideas** lists IDs and timestamps. Use **Revision history** to compare decisions. Save before refreshing or switching ideas.

Work manually without a key, or select fictional words and choose **Ask AI to understand this idea**. Inspect the input including any saved answers, the route, rates and maximum before consenting. Refresh after review. Check the passage, alternatives and conflicts. Edit your understanding and exclusions. **Unsure** records an open issue. Save answers in up to two rounds. Select the text again for a follow-up. Confirming your understanding retires earlier suggestions. Deletion removes saved content. Copies already sent cannot be recalled.

Exact review is the default. The local demo also offers a simulated session with one review for intake and two follow-ups on identical text. Select the same provider, text and session mode on each turn. Each answer requires explicit submission. Changed terms, corrections, stop or expired credentials require fresh approval. The optional policy field `discovery.sessions` must be false or omitted in release builds. The conversation allows at most eight dispatches across revisions, subject to stricter role and project limits. No real routing decisions rely on an unverified complexity suggestion.

## Compare evidence

For a question before you have evidence, use [the product workspace](products.md#compare-evidence). Those requests use only the confirmed goal and exclusions as product context. Treat the output as a proposal. A competitor listing, scripted example or model confidence rating cannot verify demand.

For a source-based assessment, confirm an understanding, then open **Evidence**. Grant a fictional excerpt to one role with a deadline. Changing the source set removes older draft history and invalidates previous conclusions. Use the separate market, research and feasibility panels to select excerpts. Each request shows the goal, exclusions and chosen cards before approval. Branches can wait independently. Save your final assessments together after the replies arrive. Refreshing discards unsaved entries.

A manual assessment works without a provider. State a claim, opposition, limitation and method for each branch. Copy an exact quotation with its excerpt ID or leave both empty for an unverified claim. Never treat a scripted reply as evidence. Withdraw stale cards and reassess. These steps do not contact customers or fetch competitors’ websites.

## Define a release

In the product workspace, **Draft requirements with AI** sends the confirmed goal, exclusions and saved brief fields for a proposed release. Check the preview for sensitive information copied from the original note. No source excerpts or reviewer decisions are added. The response starts with unconfirmed assumptions. Saving a proposal creates no funding, design or build permission.

After approval, the [technical lead](products.md#choose-an-architecture) gets the goal, exclusions, required capabilities and eligible catalog summaries. The designer gets the goal, selected profile ID, first-release actions, saved layout options and proposed change. Preview each request before sending. The creator chooses whether to save any recommendation with the architecture or design. Saved advice will be visible to the engineering reviewer if you request review.

For the separate Discovery workflow, confirm all three assessments. You can compare release options manually or preview a separate Product request containing the goal, exclusions and assessment text. Check for sensitive information in the summaries. The original source cards and quotes are omitted.

Complete the comparison and enter steps in dependency order. Give each a short unique ID using letters, digits or hyphens. A first-release step needs proposed success, failure and recovery checks. Moving it to later or excluded removes the checks on save. Update dependent steps first. **Save proposed release** creates a brief and lists evidence gaps. A commercial proposal needs observed use, alternatives and measured feasibility. A personal tool still needs feasibility evidence. A complete brief does not establish demand or authorize implementation.

## Product review and handoff

Check the saved brief, including assessment summaries and role labels, for sensitive text. Consent shares that snapshot with the pilot reviewer for up to 48 hours. Refresh to see a decision. Respond to the reviewer’s challenge before resubmitting. You can withdraw a review or revise the brief. Each new submission needs a new decision.

A reviewer can keep the existing solution, stop, investigate, propose a zero-cost fictional experiment or fund further definition. Funding requires low risk and independent confirmation of claims, ownership, rights and cost. Higher risk work stays blocked. No decision launches engineering or pays for an experiment.

Download the JSON planning package from a saved brief. It includes the Markdown, proposed scope, cost totals, limitations and any review receipt. Check the contents before sharing. On [a new local idea](planning.md#private-discovery) choose **Open a discovery package**. The local checksum detects changed bytes. It cannot prove authorship. Check that checksum with **Check current status** on the original pilot draft. Copying a goal starts a fresh unreviewed idea. Save and confirm any Studio choices separately. Historical downloads cannot be revoked.

## Track progress and limits

Open **Workflow** to see which roles have acted, who owns the next step and how much has been charged or held. The pilot allows 100 active private ideas per operator and up to 100 normal revisions per idea. A final review and its withdrawal have reserved capacity. Export your work before reaching these limits. [Stop and recovery instructions](operations.md#stop-and-restore-discovery) explain what to do after a failure.

## Review one discovery request

Use the [private discovery launch command](planning.md#private-discovery) after building the Rust workspace and console. The local launcher prints separate pilot operator and reviewer links. Both use a disposable simulation. The simulated response repeats a short excerpt and asks a fixed question. No real provider key is needed.

1. Open the operator link and select **Discovery**. Enter only the fictional text you want to share. The pilot has its own sign-in and storage. It cannot read your Ideas workspace.
2. Select Anthropic or OpenAI and choose **Preview request**. The pilot server checks the selection and prepares the provider request. Expand **Exact provider request and rates** to check the text, instructions, schema, model and cost. Edit the selection to invalidate the preview. A credential or personal information filter can miss sensitive content. Review the selection yourself.
3. **Consent and request review** shares that request with the designated pilot reviewer. On the reviewer link open **Discovery**. Check the request and choose **Reject** or **Approve one request**. Approve only within the displayed window. Expired requests need fresh consent.
4. Refresh the operator view. Check the proposed interpretation and clarification yourself. The suggestion has no effect on your draft, product approval or repository. Use **Withdraw request** to cancel pending work or **Remove result** to discard a suggestion. Withdrawal after dispatch cannot recall the provider copy or reverse charges.

### Pilot configuration and costs

Apply the [pilot migration and gateway controls](operations.md) before upgrading. Serve the embedded assets at `/discovery`, `/discovery.js` and `/pilot.css` from the same origin. Route authenticated JSON POSTs at `/v1/discoveries` through the same identity gateway as `/pilot`. Keep the local Ideas server on a separate origin. Disable request and response body logging. The discovery queue requires a persistent project-specific `settings.key`. Configure the Intake analyst's provider, model and spending limit in Settings. The existing administrator stop and project cap apply to all assignments.

Omit `discovery` from the pilot policy to disable the route. An example policy field for simulation is `"discovery": {"cap_micros": 500000, "live": false}`. Set the cap within the approved project ceiling. The discovery cap covers cumulative charges and outstanding reservations across the project. The release service requires separate authorization, an approved policy with `live` set to true, a new approval checksum, a migration and an enabled project. A saved key alone never enables dispatch. Debug builds reject live mode. Discovery needs no GitHub installation. Use the zero IDs and placeholder repository described above for a provider-only pilot.

The operator and reviewer each need a current MFA assertion. The request expires at the earlier of the operator authorization deadline and ten minutes. The worker rechecks both authorizations, policy generation, pinned request and budget before sending. Each selection is limited to 4,096 UTF-8 bytes and must also fit the serialized 8 KiB provider request. The model can return a short interpretation and one question. A new interpretation requires new consent and review.

The latest 100 requests have separate visibility rules. Reviewers see only pending selections during their authorization window. The operator sees results. Administrators see accounting metadata. Temporary text is encrypted in the pilot database and expires within 24 hours. Audit and charge records remain. Review provider retention, backup expiry and access revocation before any live use. Keep the new job filters in place on rollback. Stop dispatch before changing keys or policy.

### Recover a held charge

A provider error or interrupted dispatch can leave a maximum reservation in place. Refresh after the worker restarts. A send still unresolved after 45 seconds moves to **uncertain** on the next recovery scan. Never assume zero cost or repeat an uncertain send. A response with verified usage can incur a charge even if the suggestion is unusable or stale.

An authorized administrator must check the provider's accounting record and retain the evidence outside the app. The pilot `list` action at `/v1/discoveries` returns full digests. On that endpoint send `settle` with the request `digest`, the verified `charged` amount in integer USD micros and the 64-character hexadecimal SHA-256 `evidence` digest of the retained record. The server validates the amount and digest format. The administrator verifies the evidence itself. Settlement can occur only once and cannot restore suggestions or dispatch another request.
