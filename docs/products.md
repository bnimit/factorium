# Product workspace

Open **Product workspace** on the pilot home page as the operator. Start with a single note in **Idea**. Wait for **Saved** before leaving. You can also enter a goal and exclusions directly and select **Confirm goal**. Manual planning needs no model key or repository.

## Run the local journal

Try **Daylight** on a single-user development machine. The dedicated creator workspace builds a signed example using the offline builder. The screens, code and behavior come from the example files. This run does not generate a new application from a note, access a provider or publish anything.

Use a non-root account on macOS or Linux. Install Rust 1.94, Node.js 22, npm, Python 3.10+, Git with SHA-256 repository support and Docker with Linux containers. On Mac, start Docker Desktop and enable its default socket at `/var/run/docker.sock`. Use a trusted local checkout and fictional entries. Run these commands from the project root.

```sh
./tools/local-app prepare
./tools/local-app
```

Preparation downloads pinned images, Rust crates and JavaScript dependencies. Run it again after a dependency update or cache removal. Normal startup compiles the local tools and console and builds the example offline. Leave the terminal open. The app and workspace use different loopback ports. The links grant access to anyone who has them on your machine. Keep them private.

1. Open the private creator link in your terminal. Select **Start offline demo**, then **Open app**.
2. Pick a mood and add an optional fictional note. Select **Save check-in**. Choose another day in the seven-day strip to backfill a check-in. Select an entry to correct it. Each date holds one entry.
3. If a save is unconfirmed, keep the tab open and try the same save again. Changes in another tab can cause a conflict. Copy any unsaved text before reloading.
4. Return to the creator workspace and select **Stop and save**. Select **Reopen demo** and **Open app** to check the history in a fresh runtime. Closing a browser tab alone leaves the preview running. Its lease lasts up to 15 minutes. Use Ctrl+C in the terminal to stop the workspace. Run `./tools/local-app` again to reopen it.
5. To erase the example, stop it and confirm **Delete local data**. Checkpoints and the local key are stored under `.factorium/local-app` in the same account. The encrypted snapshot expires seven days after the first opening. Cleanup runs while the launcher is active or when it next starts. Delete the data before leaving a shared computer.

If setup fails, check Docker Desktop, available memory, the default socket and dependency preparation. A failed restore or unconfirmed cleanup pauses the demo. Preserve the local folder if you need to investigate. Check Docker for leftover `factorium-local-` containers and their private network. Verify the exact worker name in `.factorium/local-app/unconfirmed` before removing any leftover resources. Only delete local data if you are ready to lose the journal. Expired links require a new preview.

## Create a product from a note

In the [local product demo](../README.md#quick-start), choose **Start with an idea** in the factory or **Create a product** in the Product workspace. Describe one fictional idea. **Save my idea** starts a private draft without calling a model or creating a build. For an existing workspace idea, choose **Review this note for a new product**, check the exact text and permit the copy. Only the note is copied. Legacy Ideas and the orchestration replay stay separate.

Use **Save brief** for partial answers. Keep the original note visible as you correct the brief. Choose a target such as Browser or Android and mark required capabilities explicitly. **Confirm brief** checks available profiles. Native apps, microphone capture, automatic audio classification and shared services stay in planning. For example, preserve a voice-only journal as a native Android requirement. Changing it to a web form requires your own decision.

**Pause saved draft** keeps saved answers. Reopen it from **Saved ideas** to resume or delete it. If another tab saves first, compare its version before retrying. The local demo loses its database when stopped.

The standard demo uses manual entry. Debug workspaces with both the creator and simulated agent policies can preview an exact intake request, keep it private or request independent review. A separate test reviewer and worker must process that request. Refresh it, inspect the reply, accept it and choose **Add to draft**. Answer, skip or mark one question unsure at a time. Three skips or unsure answers leave a provisional brief. Resolve conflicts before confirming. The simulator cannot make paid requests.

### Rehearse a product handoff

Use the [local product demo](../README.md#quick-start) with a fictional idea. This exercise uses signed example replies, a built-in design guide and simulated saving. It costs $0. The standard demo ends with reviewed file assignments. To open a working app afterward, start [the local studio](#build-and-open-a-local-app) before saving the note. [Daylight](#run-the-local-journal) is a separate journal with durable checkpoints.

1. Choose **Start with an idea** in the factory. Enter **Mood journal** or **Split a bill** and select **Save my idea**. Open the saved idea to resume it later. Use a new note without an edited brief. Extra requirements, unsupported wording or a request for Android voice recording can stop the exercise at feasibility. Keep the note and use manual discovery in that case.
2. In **Guided discovery**, set **Planning mode** to **Offline product rehearsal**. Read the disclosure and select **Confirm note and start**. Choose the number of recent days or people. **Skip for now** keeps the proposed number visible as an assumption.
3. Review the goals, checks, tradeoffs and exclusions. The research is hypothetical. No participants have been interviewed. If the scope fits, accept it and choose **Approve scope**, then **Allow offline design**.
4. Try **Phone** and **Desktop**. Choose **Simulate save error**, then save and choose **Retry save**. Save a second entry. In the journal, correct the latest mood and check the trend. For a bill, try Lunch at 10.00 and Tea at 2.01 split three ways. Expect 4.01, 4.00 and 4.00. **Simulate reload** restores the fictional entries in the sketch. A real page refresh clears sample entries.
5. To compare the other layout, expand **Try another layout**, give a reason and reverse the order once. Repeat the task on the new version. You can also decline. Approval shares the sketch, examples and design constraints with the configured engineering lead. The lead opens `/products?engineering-review` under a separate identity, tries the design and records a decision. Without a separate reviewer the exercise stops at the sketch.
6. After engineering accepts, inspect **API, storage and file ownership**. Approving the plan and authorizing the offline handoff are separate choices. The handoff records parallel frontend and backend inputs followed by integration. It creates no application files and sends no model requests.

The simulated budget reserves 23 turns. Repeating discovery after changing an answer counts earlier turns too. If the total exceeds 24, the revised scope remains available for inspection only. Changing an answer clears earlier approvals. A change to the source, prompt or policy can invalidate the review. A rehearsal expires after 24 hours. **Withdraw rehearsal** removes its versions and keeps the original idea. Demo data disappears when the demo services are removed.

### Build and open a local app

Use fictional data on a single-user development machine. Install the [quick start prerequisites](../README.md#quick-start), Docker with the default socket and Chrome. From the checkout root run the following commands. Preparation downloads pinned dependencies. Repeat it after changing the starter or clearing caches.

```sh
./tools/local-app prepare
./tools/local-app studio
```

Open the printed **Factory** URL, start a local session and [rehearse a product handoff](#rehearse-a-product-handoff) with **Mood journal** or **Split a bill**. The demo prints a separate engineer URL for feasibility review. The demo identities are for practice. Keep all links private and on this computer.

After authorizing the offline handoff, choose **Build local app · $0**. This extra decision starts the build. Watch the frontend and backend checks run together. Integration waits for both, builds the combined project, starts a temporary database and tests invalid entries, repeated requests and concurrent changes. The QA worker then checks the app in Chrome. A separate offline reviewer compares the results and source with the signed example. **Open app** appears only after both pass. It opens a private local address in another tab.

- **Daily reflections** saves one mood and an optional short note per day. Pick another date to add history. Select a recent day to correct it. Reload the app tab to confirm your entries.
- **Split the bill** records up to 50 items for the approved group. The server divides whole cents and assigns any remainder in order. Reload to see the saved items and shares.

The worker serves one preview at a time. Close an earlier preview before starting another. A build request expires after five minutes. A running preview lasts up to 15 minutes. **Stop build**, **Close preview**, pause, withdrawal, expiry or shutdown invalidates access. A first build starts empty. Closing a preview removes its database. The studio saves accepted records separately while the rehearsal is available. Closing the app tab alone leaves the preview running. Press Ctrl+C in the studio terminal to end the demo.

If a build fails, inspect **Build history** for the affected team. Check Docker and the prepared dependencies, then authorize a fresh build. Rebuilding reruns both teams’ tests. These offline examples use reviewed source templates. The studio does not generate arbitrary projects from free text, publish code or use an API key.

#### Review quality and try a correction

**QA and review** shows measured build, browser and storage setup times, asset size, JavaScript heap use and the results of 21 comparisons. Each measurement appears beside its limit. An **Over limit** result blocks the preview. QA exercises seven states at phone, tablet and desktop widths. It checks keyboard focus, contrast, reduced motion, narrow layouts, saving, error recovery and the stored result. The reviewer uses fixed rules for these signed examples. The exercise sends no screenshots to a model. It does not certify accessibility or production readiness.

To see a failure, expand **Try a repair exercise** and choose **Build with a clipped button · $0**. QA stops the affected version and identifies the control, screen size and responsible team. Choose **Approve correction · $0** to restore the affected file from the signed example and repeat the complete build and verification. Reload the creator page to resume. **Build history** shows the earlier finding and file fingerprints. At most two corrections are allowed per rehearsal. A failed check without a matching correction or a disagreement with review stops the workflow. Start a new rehearsal to reconsider the scope.

Open the verified app, try your own fictional examples, then choose **Accept this version** in Factorium to record your decision. Acceptance saves the verified version and its records in the encrypted trial history. Each subsequent successful save to the accepted app updates that snapshot. **Reopen accepted app** rebuilds it in a fresh database and repeats verification. Unaccepted changes are temporary. A closed or expired draft cannot be promoted.

#### Change a journal and undo

1. Create two fictional entries on different dates. Wait for the saved record count in Factorium, then choose **Accept this version**.
2. Expand **Change this journal**. The only change offered in this example is an optional tag and a filter for recent days. Choose **Build with tags and filters · $0**. This closes the original preview and migrates a copy. The original remains available.
3. Open the verified change. Tag one day, save it, and use the tag button to filter the list. **All days** clears the filter. Old entries have no tag. Select **Accept tagged version** in the studio to keep this version. Closing the draft instead leaves the original accepted.
4. To undo, expand **Review recovery**, check the record counts and choose **Restore original and keep tagged copy**. Reopen the accepted app. You can switch back to the tagged copy, including later edits, from the same panel. The copies keep separate histories.

If a different tab writes first, refresh the studio and review the latest counts before approving. Keep previews short. The demo allows 100 trial revisions including approvals, builds and saves. Leave room for recovery and download. The studio uses disposable storage. Restarting a preview or refreshing a tab preserves accepted records. Ending the studio demo deletes the workspace. Rehearsal access also expires after 24 hours or earlier if approval changes. Use only fictional entries.

#### Download an accepted project

For either example, expand **Take your project** and choose **Authorize source download**. Check the accepted version, then choose **Download project**. Accepting a different version or restoring another copy clears the download permission. The tar file contains the accepted source, migrations, tests, pinned dependencies in lockfiles, sample input and a startup guide. It omits your entries, credentials, trial evidence and local dependency caches.

Check the archive with `shasum -a 256` against the displayed digest before extracting into a new folder. For a prepared Mac, point the project at the absolute path to the dependency directory containing `local-vendor` and `product-cache`. The preparation command above creates them in `.factorium`. On another machine, follow the included README to prepare a separate directory and load the three pinned Docker images.

```sh
python3 -B project.py run /path/to/dependencies
```

Use the printed private link. Stop with Ctrl+C. Unlike the studio, the downloaded project saves fictional records in a private **unencrypted** `.data` directory. With the app stopped, use `python3 -B project.py backup ../copy.json` or `python3 -B project.py restore ../copy.json`. Restore keeps the displaced copy. Protect backups and exclude them from version control and sharing. A copy of the source does not publish the app or authorize a deployment.

#### Check a studio download on another machine

After authorizing the export, choose **Download project** and **Download receipt**. Keep both files unchanged. Give the reviewer the displayed **Receipt SHA-256** through a separate trusted channel. The receipt ties the archive and manifest to the approved source and build. It omits journal entries, launch links and billing information.

For an inventory check, the reviewer needs Python 3.10+ and trusted copies of [replay_local.py](../tools/replay_local.py) and [verify_product.py](../tools/verify_product.py) side by side. Keep these tools separate from downloads. In the following examples, substitute your paths and the separately retained digest.

```sh
python3 -I -B review/replay_local.py app.tar app.receipt.json --receipt-sha256 "$RECEIPT_SHA256"
```

Look for `archive_verified`. This reads the archive without extracting or running it. A mismatch stops the check. Compare the receipt with the creator before trying again.

**Optional browser replay for the tagged journal** requires an isolated workstation with Chrome, Node.js 22, Docker, the three pinned images and the [prepared dependencies](../fixtures/local-build/portable/README.md#prepare-once). Place the trusted [browser check](../apps/console/portable-test.mjs) beside the verifier and copy `apps/console/node_modules/playwright-core` from the matching locked console installation to `review/node_modules/playwright-core`. The review machine needs no studio, Factorium checkout, account or AI key.

```sh
python3 -I -B review/replay_local.py app.tar app.receipt.json --receipt-sha256 "$RECEIPT_SHA256" \
  --replay /path/to/dependencies --report replay.json
```

Replay uses disposable files and fictional entries. It builds the app, checks the trend and tag filters, backs up the records, simulates loss, restores and verifies the same records after a restart. Use a new report path each time. Return the report and communicate the printed `report_sha256` separately. Check the report without executing the app again with the following command.

```sh
python3 -I -B review/replay_local.py app.tar app.receipt.json --receipt-sha256 "$RECEIPT_SHA256" \
  --compare replay.json --report-sha256 "$REPORT_SHA256"
```

`offline_report_matched` confirms that the fingerprints and reported checks agree. The files are unsigned. Confirm the operator's identity, actual host separation and observed results independently. These commands grant no permission to publish or run AI.

### Guided discovery

In the local demo, open a saved note and select **Confirm note and start** under **Guided discovery**. Manual mode uses local question prompts. For example, a voice journal prompts questions about recording offline, transcription, privacy and grouping. Confirming the summary cannot generate an app or approve a model request. Device features stay in planning.

The original note stays visible. **Correct summary** starts the questions again. Select **Skip for now** when unsure. After three skips, use **Resolve open questions** in the provisional summary. Check **Source and answers** before confirming. **Pause discovery** keeps your saved answers. Open the same note revision to resume. Saving a new version of the source draft starts a separate plan.

If a reviewer has accepted a simulated intake suggestion and you have added it to the draft, you can reuse its question and quotes without another call. Selecting the unavailable live option keeps the plan manual. **Withdraw and erase** removes the plan's content and leaves the source note. The server retains command receipts and activity metadata. A local demo ends when its disposable database stops.

#### Research and feasibility

After **Confirm summary**, use **Add hypothesis** for an assumption you still need to test. The evidence gap stays visible until you cite a source. This manual review runs no search and sends nothing to a model.

1. Choose **Add snapshot**. Name a fictional source, select observation, reference or participant feedback and paste a short permitted excerpt. Exclude identifying details. Supply the actual retrieval time and choose discovery or feasibility. Only approve a period you have permission for, either 24 hours or seven days from retrieval. Feedback also requires participant consent.
2. Select **Cite this source**. Copy a unique passage exactly. Record what it supports or challenges and what remains uncertain. Matching the words cannot establish that the finding is true. Compare conflicting findings yourself.
3. Under **Feasibility**, select any required device or service features and choose **Check feasibility**. Only citations permitted for feasibility count. A browser candidate still needs testing. A native app or microphone requirement keeps the idea in planning. This check never authorizes a build.

**Withdraw source** works while paused. Confirming withdrawal erases the excerpt and its citations. Expired evidence drops out automatically. Recheck feasibility whenever the evidence changes. Correcting the summary clears attached research. Saving a new version of the original draft removes the previous plan’s snapshots and citations.

#### Check a first release

After **Check feasibility**, review **First release**. The local planner treats positive sentences in the confirmed summary as goals. It carries forward explicit exclusions such as “No chart” and shows the other answers as constraints. Review the wording, units and rules yourself. Use **Correct summary** if a rule misses your intent. To remove an earlier exclusion, withdraw the plan and start again with the intended note.

Give each goal an example with the result you expect. The local checker can preserve text, add whole amounts or split an amount. For a split of 1,001 cents, enter `1001:101` when only the first and third people shared the item. The expected shares are `501,0,500`. Extra cents go to the first eligible people. With no eligible recipients, expect `reject`. These checks cover just those rules.

Choose how long to keep records, describe a smaller alternative and state a risk. Select **Check examples and save**. Compare the goals, exclusions and checks under **Trace requirements and checks** before confirming the numbered revision. Editing scope or changing evidence requires a fresh decision. Confirmation spends nothing and starts no build.

#### Try a sketch

After confirming a revision, choose **One at a time** or **All together** and select **Create sketch**. A sketch shows the expected results from your examples. It runs no generated application and saves no sample entries. Try the empty state, select an input and use **Try example**. Use Tab and Enter to navigate. **Reset example** clears the selection.

Check the exclusions, constraints, storage lifetime, risks, interfaces and locked dependencies. The sketch supports up to 12 goals with short, plain labels and examples. Device or service requirements, conflicting findings and incompatible storage can keep a plan in review. Correct the scope before proceeding.

Approving the sketch shares the displayed package with the configured engineering lead. It can include your words from the note and answers. Review it before sharing. The separate **engineer** link opens **Engineering review**, where the reviewer can try the same sketch, give a reason and accept feasibility or request changes. The demo simulates separate identities. The owner can withdraw the sketch or revise the scope. Review expires within 24 hours or sooner if evidence permission expires. Neither decision authorizes code generation.

### Review engineering work

After the creator and engineering lead approve the same sketch, select **Plan engineering work**. Read down the list to see which tasks can start together, who owns each file and which checks apply. Expand **Model recommendations and prompt versions** to check the proposed routes. A missing qualification leaves the role unassigned.

**Confirm plan for local checks** authorizes a local preflight only. The panel shows recorded costs, remaining allowance, the time and calls reserved through handoff and what is blocking execution. An operator can run a local worker to check the queue. Without one, the review stays local. No provider request, charge, build or publication occurs. Changes to the design, prompts or routing policy require a fresh review. Open the activity history to investigate a run without repeating its actions.

#### Choose local storage

For a reviewed browser app with local storage, choose **Plan with related records** when entries refer to one another, for example a bill and the people sharing it. **Plan engineering work** keeps the original single-record starter. Existing plans keep their starter. Neither choice enables shared accounts, network storage or device features.

The related-records starter supplies local validation, calendar dates, search and revision checks. App authors define the fields and business rules. A snapshot holds up to 2,000 rows and 512,000 characters. The browser may run out of space earlier. A conflicting edit or failed write leaves the stored copy unchanged. Refresh and review the current data before retrying. Remove references before confirming a deletion.

Use a separate storage scope per app on an origin you control. This requires browser storage and Web Locks. Keep a private backup before clearing browser data or changing schema. Confirm a restore only for the same scope and schema. A migration validates both versions, preserves record identity and returns the old snapshot. Apps must expose their own backup and restore controls. Never share a real backup in a trial.

#### Inspect source history

**Source history** starts with a blank browser project. In a signed offline exercise the backend and frontend authors work from the same starting files. Integration receives the combined result. Expand **File history** to see which files came with the starter and which role, model, prompt version and submission produced each change. A revised version keeps the original visible. Unchanged files retain their earlier attribution.

**Offline test data** identifies a rehearsal with synthetic results. A recorded tree identifies the exact files. It still needs independent checks before you can rely on its behavior. This view cannot send a prompt, run code, approve a release or publish an app.

#### Read independent results

A separate evaluator rebuilds the same files twice and checks the app in narrow and wide browser windows. **Independent verification** shows results for the creator examples, additional inputs, invalid entries, keyboard access, layout, storage, resource limits and unexpected requests. The evaluator keeps private test cases and expected results out of author instructions.

Only a complete passing report for the current version permits a preview. The critic can flag a concern but cannot certify the app. A passing offline report covers the tested interactions only. It does not grant permission to publish.

#### Review a repair

When independent checks find a defect, the service identifies an affected file and asks for a signed diagnosis. In **Repair review**, check the problem, file and responsible role. **Approve one-file repair** limits the proposed change to that file on the failed version. The author still needs a separately reviewed request. This control cannot spend funds or start a model call.

The previous source remains in the encrypted history. A replacement must pass the complete independent check again. The last verified tree stays visible during a change. Two repairs are available across the original and revised versions together. A repeated failure, a safety issue or an exhausted allowance stops repairs. Clarify an ambiguous requirement or ask the operator to inspect a grader failure before starting new work.

A worker interruption allows one request to recheck the same files without changing code. A provider rejection stops that request. If a charge is uncertain, the maximum remains held. Do not resubmit the request. Have the operator reconcile the charge separately. This workflow cannot release a hold.

#### Try a verified version

**Agent handoffs** shows all 20 roles. Zoom or select a role with the keyboard to inspect recorded work. **Review activity** lists saved events and timing. If the history is incomplete, reload and ask the operator to check the audit trail before continuing. Simulated costs describe the offline exercise.

After a pass, **Open private preview** lets you try fictional inputs. Each result comes from the rebuilt app running in an isolated browser. Only the resulting text appears here. A separate offline evaluator must be running to answer. Check the version and expiry above the input. **Close preview** discards the current session. Pausing, withdrawing or changing the reviewed version also ends access. Inputs remain in encrypted history until removal. A preview is private and has no deployment URL.

#### Accept a result and request a change

Try a valid example in **Verified preview** and choose **Accept this version**. Factorium saves an encrypted snapshot of the fictional inputs, result and exact version. For a local app, describe one new rule, give an input that distinguishes it and enter the expected result. Confirm which details can be shared for local review. New permissions or services require a new scope review. The request starts no model call.

For example, ask to record a partial payment on a shared bill. Compare the original shares with the remaining balances. The independent evaluator must show that the original fails the new example, the updated app preserves the old result during migration, and the new field and outcome survive reopening. A separate evaluator must provide checks for the requested change. An unsupported request cannot pass by changing only a label.

Try the new example before accepting. If another tab changed the data, refresh and compare before continuing. **Back up current version** keeps a copy in this workspace. To roll back, review what will be replaced and confirm **Restore original**. The original becomes active and the newer snapshot remains in the backup. Deleting the trial removes access to both.

#### Download an accepted change

In a signed offline exercise, **Private handoff** appears after you accept the revised app and the operator enables signing. Compare the source, archive and acceptance fingerprints under **Verification details**. **Approve private source export** records your decision for those exact files. Download the signed archive and keep the fingerprints separately. The archive includes a private-use licence, dependency details, guide, public tests, locked source and manifest. Review generated files before sharing them. Approval finalizes this trial’s export. Review any rollback first.

**Allow separate data export** makes a second download available for replay. It contains both versions’ fictional inputs, results and private identifiers. Keep this file separate from the archive. Deleting the trial cannot recall downloaded copies. A local replay leaves independent reproduction pending. Even an attested offline exercise cannot publish or deploy the app.

### Choose the first release

After you confirm a supported browser brief, choose **Plan first release**. Compare an alternative, write a question to test the idea with a user, record a risk and describe the smallest useful feature. Include an example, a measurable result, how records are stored and deleted, and what can wait. The proposed profile is the first compatible local option in the [profile catalog](../config/product-profiles.json). Expand **Inspect profile and review reference** to see the choice and exact review identifier.

You can start without evidence. Factorium labels the plan **Unvalidated hypothesis**. To add a source, select **Add evidence**, name a fictional source, paste one permitted excerpt and copy the exact supporting words. Include what remains uncertain. The app records when you supplied it and limits permission to 30 days. No search or source retrieval runs. A matching quote verifies the words only. Demand remains unverified.

In a simulated agent workspace, you can separately preview and request market, research, feasibility and product advice in that order. Each step uses its own reviewer decision. Check the selected words, uncertainty, previous proposals and note in the preview. You can also fill in the release yourself. Reconfirm the brief if settings invalidate previous suggestions.

Choose **Review release** to save your proposal. An explicit overlap between a required item and an exclusion or deferred item can block review. Check for conflicts in meaning yourself. Use **Edit or narrow release** to change it. Choose **Decline scope** or acknowledge the evidence limits and select **Approve scope**. Approval covers only this planning decision at $0. It starts no build or deployment.

**Revise brief** reopens the inputs. Saving changes clears previous advice and decisions. **Withdraw evidence** removes the source, dependent suggestions and release decision, and retires earlier draft content. Save a fresh proposal to proceed. Clear expired evidence before continuing.

### Review a local record design

After **Approve scope**, choose **Draft design** if the whole requirement is to save one text value or whole number in this browser and see it again after reload. For example, save “Iris” as a plant name. The walkthrough uses sample data in memory. The proposed app would keep the record on this device in IndexedDB until site data is cleared. Use fictional data only. If you need more behavior, narrow the release or stay in planning.

1. Choose two views or a step-by-step flow. Name the field, action and list. Describe the empty state and how to correct invalid input. Add an example. **Data names** lets you customize the record and property. In a workspace with simulated agents, you can first review separate design, technical lead and QA suggestions in order.
2. Choose **Save design**. Try an invalid entry and the example. Inspect **How we’ll check success** and **Technical contract** for the required behavior, edge cases, runtime and review identifiers. Check for conflicts in meaning with the release and exclusions yourself.
3. Confirm the check covers the whole requirement and choose **Request design review**. The local worker opens headless Chrome and checks the blank starter, an example that loses data and a working reference. Only commitments to private examples and control outcomes return. A passing control check tells you the evaluator can distinguish these examples.
4. Open the separate **engineer** link printed by the demo. Inspect the scope, exclusions, walkthrough and tests. Record a reason. Decline incomplete coverage or confirm coverage and choose **Approve design**. Reload the creator page to see the decision.

The review costs $0 and ends at a design decision. It grants no permission to generate code, spend money or publish. Editing the design clears its review. Review expires within an hour or sooner if the evidence expires. If checks stall, verify Chrome and the console dependencies, rebuild the debug pilot and save a new design. Stopping the demo erases the private examples.

### Review engineering work

A workspace with simulated agent turns can plan work after independent design approval. Open **Engineering work** and preview the technical lead request. An independent reviewer must allow the request. After a worker replies, inspect and accept the proposal and add it to the draft. The ordinary manual demo stops when no simulated agent worker is configured.

Compare **Planned**, **Skipped** and **Blocked**. Expand a task to inspect file ownership and the complexity rationale. The lead proposes dependencies and objectives. Factorium checks the allowed tools, file boundaries, coverage of the public acceptance check and order of integration. A new plan replaces the previous approval.

The maximum includes two passes, review, bounded repairs, revision planning and documentation. These are simulated model prices. **Approve work plan** records the exact task list and routes. It sends no request and spends $0. Recheck a blocked plan after updating limits, prompts or model choices. If the underlying design is stale, renew its approval first.

### Build the reviewed local source

For a creator workspace with simulated agent turns, local generation and a dedicated build broker, **Local source** appears after work plan approval. The default manual demo stops earlier. Start with fictional data. You can run the [offline example](development.md#rehearse-creator-source) without provider credentials.

1. Preview the request for the next task. Check the visible criteria, file list, dependencies and simulated maximum. An independent reviewer approves the request before dispatch. Each simulated author receives only its assignment and the public inputs, including source from its declared dependencies.
2. Inspect the proposed files. Accept and add them to the draft. Repeat for the remaining tasks. Each accepted task changes the input tree. If another edit wins or a proposal conflicts, review a fresh plan. Replacing the plan discards dependent source and approvals.
3. Expand **Source inventory** to see the tree, checksums and origins. Supplied files come from a pinned blank React shell. The simulated authors write validation, local persistence, a component, styles, an entry point and author tests.
4. Confirm and select **Request local build**. The build broker runs the author tests separately from the locked TypeScript and Vite build. Reload for status. An interrupted build needs a fresh work plan. A failed author check permits one manual correction through the API and requires fresh build consent. An **unverified** build has passed author checks only. It has no permission for preview, export, repository writes or deployment.

### Verify a local build

After **Request local build**, open **Independent verification**. This option requires [a separate local evaluator](development.md#check-a-creator-build-independently). The default demo stops before this step.

1. Preview the reviewer's request. It contains the public acceptance rule and source. Review the proposed critique. A critical finding stops the process immediately. Otherwise, adding it to the draft queues a fresh build and offline checks. The simulated reviewer's opinion alone cannot verify an app.
2. Reload to see **Check results · AC1**. The evaluator compares the rebuilt files with the submitted build and tries saving one text value or whole number. It checks public and private examples, invalid inputs, keyboard operation, denied storage, restart and unexpected browser activity at narrow and wide screen sizes.
3. If you see **repair**, inspect the proposed replacement for the listed file. Only that file can change. After applying the repair, confirm a new build and repeat the critique and checks. Results from the previous build no longer apply.
4. **Escalated** requires human review. Check the worker configuration for unavailable results. Revisit the plan for critical findings, repeated failures or an exhausted two-repair allowance. A stopped worker cannot approve a version after its lease expires.

**Verified locally** covers the approved record task and the exact version shown. A new plan retains the previous successful revision in history and starts without a verdict.

## Try a creator app

In a simulated creator workspace, open **Creator activity** on your saved draft. **Team** shows all 20 roles. Select a role with the mouse or keyboard to inspect recent work, the model used and simulated costs. Zoom in to follow a handoff or use **History** for a text list of recent events. During reconnect, wait for **Synced**. If another tab advanced the draft, save any unsent text elsewhere before choosing **Load latest version**.

With [private preview enabled](development.md#try-a-creator-revision) and a verified build, select **Try app** and then **Open private preview**. Use fictional values only. The console shows the approved controls. A separate offline browser runs the generated app for each action. The owner and the local evaluator can access the saved value. Factorium keeps it out of agent requests.

1. Save a text value or count and choose **Check saved value**. Wait for the worker after each action. The session lasts up to ten minutes. Reopen the same version after expiry to recover the value.
2. For a count, explain why you want an **Add one** button. Leave out private information and saved values. Choose **Prepare Add one revision**. This is the only supported change. You can **Reject change** before acceptance to keep the original.
3. In **Engineering work**, inspect and approve the revised work, review the frontend edit, rebuild and repeat independent verification. The new checks exercise the button, persistence and the upper limit of 999999.
4. Return to **Try app**. Choose **Test a fresh copy** and compare the saved count with the copy. If the original changes, both values remain available. Test a fresh copy again before accepting. Confirm the displayed version and data, then choose **Accept this version**.
5. Try **Add one**. To switch back, choose **Undo version change**. The worker tests the original with a copy of the latest count, including edits since acceptance. A failed check leaves the current version and saved value in place.

Use **Cancel action** for a stuck worker. **Pause preview** cancels pending work and hides the value until you resume. **Revoke preview access** permanently erases the preview value and backups for this version after confirmation. Downloads require separate consent. Acceptance grants no repository or deployment access.

## Download an accepted counter

After accepting **Add one**, open **Try app** while the updated version is active. In a workspace with [export signing configured](development.md#configure-and-verify-a-creator-download), choose **Review signed package**. The manual demo stops before this step.

1. Check the files and keep the archive SHA-256, acceptance pin and signing key fingerprint separately. Obtain the trusted public key and verifier from your operator through an independent channel.
2. Confirm the code download and choose **Download signed app**. The TAR contains source, public tests, locked dependencies, license details, guides and a local server. It excludes your saved count. Revoking a preview cannot recall downloaded files.
3. If you also want the count, give separate consent and choose **Download count**. Protect this plain-text JSON file. Enter its `value` manually in a fresh profile to restore it. Check the number after saving and reloading.
4. Have your operator [verify the download before extracting](development.md#configure-and-verify-a-creator-download). Follow the enclosed README on an isolated machine. Open the address printed by the server. Save a number, select **Add one** and reload. Keep using that exact address and browser profile. Moving to another origin requires a backup and import first.

**Independent reproduction pending** means the app has no matching pair of trusted operator and host signatures. A local check alone leaves this pending. An attestation applies only to this exact archive. Neither status authorizes publication. If the preview expires, reopen it and review the download again. Undo or revocation stops further downloads of the updated version.

## Clarify a note

1. In **Clarify your idea**, answer one question at a time. Choose **I’m unsure** or **Skip** to leave something open. After three unanswered questions, pause or review a provisional brief. **Pause** leaves the saved draft available under **Saved ideas**.
2. For optional help, expand **Ask AI about this note**. Select a provider and **Preview request**. Review the full saved note, saved answers, model and maximum cost. Use Discovery instead to select fewer words. **Request independent review** asks a separate reviewer to approve. Keep the page open for the result or reopen the saved idea. In the local simulation you can opt into a reviewed session of up to three requests. Each follow-up still requires a preview and your decision to send.
3. Check the quoted passage against your note. Confidence is the model’s own assessment. An unmatched quote prevents use in the workspace. The local simulation uses scripted suggestions. You can always write your own answers.
4. Select **Review brief**. Correct the outcome, audience, constraints and exclusions. Keep unresolved details under **Still unknown**. **Save provisional brief** leaves the goal unconfirmed. To continue, check the confirmation box and select **Confirm brief**. The approved audience, constraints and open decisions help fill the definition editor.

Saving a manual answer or a brief retires pending discovery work for the old version. A request already in flight may still incur a charge. To change the original note, discard any unsaved section edits first. Previously reviewed replies cannot attach to a corrected version.

**Open discovery** continues the same draft. Preview the selected text, model and maximum charge there before asking for help. You can withdraw a pending request or continue manually after rejection. Reviewers use their own Discovery sessions. The local demo uses simulated identities and replies. Use fictional data.

**Inspect history** shows saved versions. A conflict keeps your edit on screen. Open the comparison link and copy any changes you need before reloading. Changing the original note clears answers and evidence. Replacing sources retires older content. Revisions are retained for up to 30 days each. Save limits are 100 drafts and 100 normal revisions per draft.

To reuse a discovery file, open it in a new idea, verify the checksum, select the proposed goal and review the exact words to copy. Remove sensitive details. Enter exclusions yourself and confirm again. File contents never grant approval.

## Compare evidence

After confirming a goal, expand **Research plan**. Compare buying, adapting, waiting and building. Include competitors, how you might charge, what you need to integrate, running costs and privacy concerns. Describe the smallest useful experiment and a result that would make you stop. Write “Unknown” for assumptions you still need to check. Personal tools can skip commercial demand claims.

For optional help, open **Plan a research question with AI**. Choose a market analyst, user researcher or feasibility engineer. Preview the goal, exclusions, model and spending limit before requesting an independent review. This request includes no evidence cards or original note field. Check whether the goal repeats private details before sending. Each specialist proposes a question and assumptions. **Use question in my plan** copies the wording into the editor. You decide whether to save it. This does not run a search or contact anyone.

Use **Add evidence** to enter an excerpt, choose the assessment allowed to see it and record a claim, confidence level, counterpoint and uncertainty. Each saved excerpt shows its source, time, permitted assessment and expiration. Keep reported, measured, observed and synthetic examples separate. The next step reflects how you classified the evidence. A contrary finding calls for resolving the disagreement first. These prompts do not establish demand.

Manual entry works without a connection to a source. If your administrator has enabled public feeds, you can authorize one read of the displayed destination. No idea or query text is sent. A feed can supply a reported excerpt only. Review the saved quotation before using it in Discovery. Use **Withdraw all sources** to retire dependent assessments and approvals. Use Discovery to clear expired evidence. Withdrawal cannot recall copies already sent.

## Define a product

After confirming a goal, open **Draft requirements with AI** to preview a Product manager request. Read the first release, deferred story, assumptions and examples. Choose **Confirm stories and save draft** or **Edit proposed definition**. A simulated response uses fictional data. Check every suggestion against your goal.

To work manually, open **Draft definition**. Describe who will use the product, the journey, business rules, stored data, access and offline behavior. Set accessibility needs separately from access permissions. Give performance a positive numeric target and a unit. Use **Save definition** even if you still have questions. Save each section before switching to another one.

Give each first-release action an observable success, failure and recovery example. You can add up to 12 requirements, choose later or excluded scope, and require earlier steps. **Backlog and proposed checks** connects each saved example to its requirement and the original goal revision. These checks describe expected behavior. They have not run.

For a release plan, give each story a permitted evidence source or an explicit assumption. Describe risk, success and release order. Clear open conflicts and critical questions only after resolving them. Review changes against the last saved definition.

Choose **Prepare scope for review**. Check which sources were selected, the sharing audience and every example before choosing **Share with independent reviewer**. Return after funding, reconfirm the reviewed requirements and save any changes for fresh review. For an existing assessment you can also use **Open discovery**. Personal plans need measured feasibility. Commercial plans also need evidence of alternatives and observed demand. Resolve contrary findings explicitly. Returning from review, check the draft details, use current Discovery steps and targets if needed, confirm each requirement and save again.

**Approve this saved definition** accepts that exact version for planning only. It requires current funding, matching reviewed scope, no blocking conflicts or critical questions, and Web or Browser as the platform. You can keep a readable Android draft. A stop, experiment or expired review cannot approve a definition. Editing creates another version needing approval. An accepted definition never starts a build or spends money.

**Download planning copy** saves the latest plan as JSON, including your answers, assumptions and source IDs. It omits raw evidence and the original note. Check for sensitive details before sharing. If work stops, you can still download from Discovery while access and evidence permissions remain current. A copy grants no permissions.

The commands endpoint accepts `define` with a [structured specification](../crates/domain/src/product.rs) and `approve_definition` with the current digest and explicit consent. The server derives the check IDs, discovery source and digest. The digest covers compact UTF-8 JSON with sorted keys, excluding the digest, approval and current staleness flag. Read current approval from the authenticated product endpoint. Historical copies are for comparison only.

## Choose an architecture

In **Runtime needs**, confirm the local defaults or check every required capability before saving the definition. These boxes are the authoritative requirements. Review the free text for contradictions. An older definition without these choices needs a new save and approval. Native Android, automatic transcription, audio classification and third-party integrations remain unavailable. Choosing a browser alternative requires an explicit scope revision and review.

After approval, compare a single screen with separate views for a private device. Both use local storage. A shared online product requires independent member accounts and concurrency checks. The technical plan lists toolchain pins, data handling, migrations, checks and limitations. Record a reason to choose one eligible plan. Selecting a plan installs nothing.

**Ask the technical lead** optionally compares the filtered choices using a reviewed discovery call. Inspect the model request and cost before consenting. Use **Refresh advice** after independent approval. Check the suggested stack, storage schema, migration and API against **Technical plan and checks**. Choose **Use suggested reason** to copy the comparison, then choose the recommended profile to include the advice with your decision. The catalog controls the actual stack and permissions. Choosing another profile uses the reason you enter without attaching advice. Existing discovery limits still apply. Changing the definition resets the choice.

Microphone capture and shared services are planning only. You can compare layouts and test simulated denial and recovery. You cannot request an engineering trial for either. To proceed with manual entry or private on-device storage, update the requirements and seek fresh review.

## Try the design

Choose an architecture to open **Try the design**. Use **Guided steps** to focus on one task or **Overview** to switch between tasks. Each first-release requirement has a screen. In **Edit screens and style**, rename screens, move steps earlier when their dependencies allow it, choose an input and accent color, and set the width at which the overview stacks. Use short plain-text labels and fictional data.

Try the controls with the keyboard. Switch **Preview state** to see loading, empty, error, permission and recovery examples. **Save example** only updates the on-screen example count. It cannot record audio, take payment, send a message or start a build. Reloading clears the examples.

Use **Save design** to keep your layout. Compare up to five previous designs for the selected architecture. Restoring one makes a new revision. For optional help, describe a change, open **Ask the designer** and preview the request. It uses the saved design, current goal and first-release actions. Check the model and cost before requesting independent approval. After approval, choose **Refresh advice** to inspect the latest proposal for the saved revision, including keyboard navigation and error recovery. **Try suggestion** previews the proposed controls. Saving includes the advice with your choice. Manual layout changes keep only your edits. To ask for another revision, save the current design and describe the change you want.

## Request a build review

Expand **What will be tested?** to check the acceptance examples, performance target, screen widths and profile checks. Review the saved design before agreeing to share the specification, architecture, design and checks with the engineering lead. **Request build review** freezes the proposed examples, profile checks, performance target, screen states and a private set of test scenarios. Expand **Protected checks and approval scope** to inspect the exact version, permissions, expiry and limits. The checks have not run.

For API clients, pass the current suggestion digest as optional `proposal` in `select_profile` or `design`. The selected profile or proposed layout, title, control and palette must match the reviewed reply. On an eligible saved design, read `qa.plan` and send `qa.digest` as `qa` with `accept_design` alongside the design digest, zero cap and consent. This is required for release plans. Reload after any edit. Superseded review requests cannot be granted.

The engineering lead opens `/products?engineering-review` under a separate identity, tries the screens, reviews the scope, records a reason and grants or declines. Reload the product when prompted to see the decision. The approval covers a fictional $0 trial only. Only an enabled browser starter offers a separate project creation step.

A review lasts up to one hour and ends sooner if source rights or discovery approval expire. A changed policy, price or stop can park a decision. Editing the design retires that decision. Changing upstream requirements or the architecture clears dependent work. Recheck the current version and request fresh approval before proceeding.

### Review the engineering plan

For a release plan, inspect **Engineering plan** before consenting. First-release stories expand into backend and frontend tasks and a final integration step. The technical lead may recommend doing the backend first. The server preserves story dependencies and both reviews. The longest sequence counts tasks, not elapsed time. The displayed $0 estimate and ceiling cover the local trial. No paid generation is authorized.

**Task responsibilities** shows the roles, stories and file boundaries. Up to twelve stories can be batched into at most twelve tasks. The plan is included in the QA digest. After a starter build, `GET /v1/products/{id}/changes` returns the graph bound to its measured source tree and approval deadline. Each node references success, failure and recovery checks.

To add ordering constraints, post `replan` to the same endpoint with the current `base`, `version`, `expected_revision`, new UUID `command_id`, `consent: true` and the full ordered node array as `operation`. Only append predecessor IDs to `after` on unfinished tasks. Cycles and broader permissions are rejected. For a scope change revise the definition and obtain fresh approvals. Keep the builder and server on the same version for the separate graph workflow queue.

## Create a local project

After engineering approval, reload the saved product and select **Create local project**. This is available for **Single screen** and **Separate views** when local generation is enabled. Shared services and native apps remain unavailable. Manual planning and design work without a builder.

The builder starts without a repository. It creates a private Git tree with React, TypeScript, Vite, an IndexedDB migration, a locked dependency list, settings placeholders and local build instructions. Only approved screen labels, first-release requirements, record settings, entity descriptions and rules enter the starter as data. The original note, research, reviewer identities and hidden checks stay out. No paid model or repository service is contacted.

**Build manifest** identifies the source tree, commit, files, image and output digests. The builder compares two offline builds in fresh containers. It tests the IndexedDB migration with a test double and restores a disposable SQLite probe across containers. A successful scaffold still needs feature implementation, browser persistence verification and independent acceptance testing. No public repository or live preview is created.

While queued or building, use **Cancel build** to prevent the result from attaching. An administrator stop, revised design or expired permission also fences the work. Refresh to see the latest status after a disconnect. A cancelled or blocked run needs a revised design and fresh approval. A lost response can be retried with the same command ID.

### Try it on localhost

Complete the [quick start](../README.md#create-a-project-locally) and use a dedicated development machine with Git supporting SHA-256 repositories, Docker at `/var/run/docker.sock` and the [pinned Node worker image](development.md#worker-images). The preparation command uses the npm registry to audit and cache locked Linux dependencies with lifecycle scripts disabled. Run it again after dependency updates. The build itself runs offline.

```sh
python3 -B tools/product_runner.py prepare
FACTORIUM_PRODUCTS=visualizer-import-pilot FACTORIUM_GENERATION=visualizer-import-pilot \
  python3 -B tools/phase2.py --demo --factory --temporal temporal
```

Use the printed **Pilot simulation operator**, **reviewer** and **engineer** addresses for the separate decisions. The demo automatically runs the broker. Identity and provider replies are simulated. Container builds and Git tree creation are real. Use only fictional data on an isolated local host. Stop the demo to discard its database and sealed source bundles. The package cache stays in `.factorium/product-cache`.

## Operator setup

Enable discovery and add `"products":{"workspace":true}` to the pilot policy. Apply the pilot migration before starting the service. Build the console assets first. A standalone release needs `products.js` and `products.css` in `/opt/factorium/`. Serve `/products` and both assets on the same pilot origin. Require the gateway to inject short-lived MFA assertions with a matching `project` claim for **all** pilot API requests including GET. Strip incoming credentials and require same-origin requests and `X-Factorium: pilot`. An admin stop locks the workspace. Renew access and reconnect to resume.

For build reviews, configure `"products":{"workspace":true,"engineering_lead":"separate-identity","trial_build_cap_micros":0}` with a lead distinct from the operator, administrator and discovery reviewer. For this role, route same-origin GET and POST requests to `/v1/products/engineering-review` with the same project and MFA requirements. The lead receives only pending review packages. In the [local demo](../README.md#quick-start), use the printed **Pilot simulation engineer** address. The demo simulates role separation on one machine.

For the local browser builder, add `"generation":true` and `"build_broker":"dedicated-builder"` inside `products` before review. The broker needs a distinct identity. A policy or catalog change can retire earlier approvals. The pilot owns the queue and stores encrypted Git bundles alongside scoped run metadata. Withdrawal or deletion purges derived bundles during cleanup. Source retention is at most 30 days from the underlying revision.

GET `/v1/products/{id}/build` for the current approved version. POST to the same path with `action` set to `create_project`, the admission `digest`, `expected_revision` and a new UUID `command_id`. A 202 response returns the run ID. For `cancel`, include the same `run` and a new command ID. Reuse an ID only for an identical retry.

### Review record changes

For a single first-release requirement, choose **Private records** in the definition before approval. Choose text with a count (1–500 UTF-16 code units per trimmed entry), or positive amounts with a date and monthly totals. Set the maximum whole-unit amount and a three-letter unit. Amounts have at most two decimal places. Each option supports saving, editing and deleting entries in this browser. The local generator implements those settings only. It cannot infer extra behavior from free text. Leave **Starter only** selected for other kinds of work.

After the starter builds, use **Prepare changes**. Inspect the files under each task. Minus lines show the previous file and plus lines show its replacement. Approve one version per task, resolving any competing changes, then choose **Integrate approved changes**. This runs the builder again with the combined changes and generated tests. You can cancel while queued or building. The original starter stays separate. A created candidate still needs independent checks.

Owners can read and submit changes at `/v1/products/{id}/changes`. Use a fresh command UUID, current revision as `expected_revision`, and the returned `base` and `version`. Use action `prepare` to fill missing tasks or `propose` with a returned task's `operation` (variant `standard` or `reverse`). Operations describe predefined changes only. Use `integrate` with `consent: true` and an array of approved proposal digests in `selection`, or `cancel` to stop a pending candidate. Refresh after a conflict.

### Independent record checks

To include verification in the local demo, pull the pinned browser image and add the evaluation flag to the [local demo command](#try-it-on-localhost). Keep both the product and generation flags. Use fictional data throughout.

```sh
docker pull mcr.microsoft.com/playwright@sha256:6446946a1d9fd62d9ae501312a2d76a43ee688542b21622056a372959b65d63d
FACTORIUM_PRODUCTS=visualizer-import-pilot FACTORIUM_GENERATION=visualizer-import-pilot \
  FACTORIUM_EVALUATION=visualizer-import-pilot \
  python3 -B tools/phase2.py --demo --factory --temporal temporal
```

**Independent checks** shows results for the current candidate. Inspect any check for its expected outcome, observed status, duration and evidence digest. The evaluation record includes the source tree, execution conditions and receipt. The demo simulates distinct identities on one machine. The container builds and browser interactions are real.

The evaluator checks the private record contract, storage and recovery, denied operations, dependencies, credential patterns and keyboard interaction. It compares reload screenshots and checks for horizontal overflow at 320 and 1280 pixels. Visual checks cover repeatability on that browser. They cannot determine whether the design looks right. Save latency measures one offline keyboard save on the local host, with a maximum of two seconds or the approved target if lower.

For this limited record workflow, the executable success, failure and recovery examples are **Saved**, **No space** and **Retry** respectively. They cover a saved record, a simulated full store without a partial write, and retry with the input preserved. The metric is **Save latency** in **seconds**, with a numeric target. Use these only when they describe your actual requirement. Other examples or metrics remain **untested**. Any failed, skipped, untested or unavailable check prevents a pass. A pass covers these local technical checks only. Human acceptance, accessibility review and release approval are separate.

If a repair is available, compare the replacement with the current files before choosing **Approve repair and rebuild**. This authorizes one predefined change for the indicated role and requires fresh checks. Repeated failures, safety findings or two used rounds stop repair. An unresolvable or blocked result needs investigation and a revised approval. No preview or publication follows automatically.

### Try a verified version

For the local demo, add `FACTORIUM_PREVIEW=visualizer-import-pilot` to the [independent checks command](#independent-record-checks) with the other three flags. Use the prepared cache and both pinned images. After the candidate passes, switch from **Changes** to **Preview**. Choose **Start private preview** to allow the local evaluator to handle fictional records.

The console shows a screen capture and keyboard-accessible controls. Enter a value and choose **Save entry**. Use **Manage all entries** for edits and deletion. Wait for the new screen after each action. Each interaction rebuilds the verified files and runs the actual app in a fresh, offline Chromium container. A separate virtual origin identifies the lease. The console receives an image and text. No candidate JavaScript, shared cookies, device permissions, public URL or live network are needed.

- **Health** shows build duration, costs, check results and recent owner and browser activity. **Orchestration** shows the roles and approval dependencies. The views share the selected version and refresh after reconnect.
- **Pause preview** cancels a pending interaction. Resume to reopen the last committed data. Renewal creates a new lease and restores the records at a fresh origin. Leases last at most ten minutes and cannot outlast approval. Pausing does not extend this time.
- Keep up to 20 small fictional entries within 11 KB of serialized record data. **Restore previous data** swaps the current and previous snapshot. Download an encrypted backup before stopping, expiry or changing versions. Stop and expiry invalidate the session and clear its temporary data. The worker may finish an in-flight disposable render but cannot attach its result. The backup is bound to this product, owner, source tree and pilot key. Restore only into an empty compatible preview. A discarded demo key cannot recover a backup.
- **Accept this version** or **Reject this version** records a final decision for that exact verified tree. Acceptance does not publish anything.
- In **Conversation**, try “Add a category filter”. Review the affected requirement, screen, files, checks and migration. Undo the proposal or stop the preview and start a linked definition. Approve it through the normal design, engineering and verification steps. Existing entries start uncategorized. To reverse the change, request “Remove category filter” and keep the earlier backup before restoring a copy without categories. The filter affects the list. The total still covers the selected month.

For a separate local worker, set `"preview":true` with generation and evaluator enabled before approval. Restrict `POST /v1/products/preview-worker` to that service. With the same environment as the evaluator, run `python3 -B tools/product_preview.py once` for each queued interaction. The owner polls `GET /v1/products/{id}/preview` for the current version and submits commands there with a unique command ID, expected revision, version and lease. There is no public attachment link. Only use a trusted, isolated local host. Lease records are encrypted in the pilot database. Decisions and action history follow source retention.

### Export a verified product

After **Accept this version**, open **Export**. Check the included product settings and files, confirm your rights and choose **Download product**. Save the displayed SHA-256 separately. The browser checks the archive before saving. You can download again while the same approval and source remain current. Keep your copy private. A downloaded copy cannot be recalled.

The tar archive includes the exact app source, tests, IndexedDB migration, locked dependencies and license inventory, configuration example, instructions for another coding assistant and a private-use license. Read the root README first. The app runs locally without Factorium, model keys or GitHub. Its data stays in that browser profile. Preview records, backups, internal reviews, prompts and evidence are excluded. Screen labels and approved requirements travel with the app. Automated screening cannot identify every personal detail. Review these fields yourself.

With Python 3, use the [standalone verifier](../tools/verify_product.py) and a new destination directory. Replace the filename and digest with your own.

```sh
python3 -B tools/verify_product.py product.tar --sha256 "$ARCHIVE_SHA256" --extract ./private-app
```

This checks the archive and file inventory without running app code. In a matching Factorium checkout with the [prepared builder cache](#create-a-local-project) and pinned Node image, add `--build` to test in an offline container and compare the source tree and distribution digest. To use the extracted package independently, follow its root README in a disposable environment. Supply a matching npm cache or approve a one-time download from the npm registry, then run `sh verify.sh` from the package root. The archive contains no dependency cache.

### Optional private GitHub delivery

This live path is restricted to the record-based product above. The source trial only supports a local delivery rehearsal. The standalone booking example has no repository connection.

Downloading works independently of GitHub. Delivery is disabled in the demo. For an authorized pilot with private previews enabled, configure `products.delivery` **before** review. Pin one organization, owner ID, App ID, installation and two separate identities. This example uses fictional IDs for a local test fixture.

```json
{
  "account": "example",
  "owner_id": 81,
  "app_id": 82,
  "installation": 83,
  "maintainer": "release-maintainer",
  "broker": "delivery-service",
  "live": false
}
```

The local test uses a fake forge and temporary Git repositories. Live use requires a release binary, explicit authorization, `live: true` and a separate organization GitHub App. Keep the existing sign-in connector unchanged. Route the maintainer to `/products?release-review=PRODUCT_ID` with a fresh scoped MFA assertion. Restrict `POST /v1/products/{id}/forge` to the delivery service.

1. Download first. In **Optional GitHub delivery**, select the organization, private repository name and one action. **Create empty repository** only reserves a new repository. **Initial push** needs its numeric ID and an unused branch in an empty repository.
2. For an existing repository, **Create new branch** requires its ID, default branch and exact base commit. The new commit contains the complete export. Review the full replacement diff before any later merge. **Open draft pull request** also requires a distinct branch and exact head commit containing that package on the specified parent.
3. For each request, the independent maintainer checks the destination, action and digest, downloads the package using **Inspect package** and approves or declines. Grants expire within ten minutes and cannot outlast the trial approval. The owner can inspect requests and receipts under **Export**.
4. Only after authorization, run the separate worker with the matching checkout, Docker cache, `PILOT_PORT`, `DELIVERY_ASSERTION_FILE` and `PRODUCT_APP_JWT_FILE`. Use protected files with a fresh broker assertion and short-lived App JWT. Run `python3 -B tools/product_delivery.py --live PRODUCT_ID SUBJECT` once for that exact approved subject. Keep credentials outside the app, repository and builder.

The worker requests an [installation token](https://docs.github.com/en/rest/apps/apps#create-an-installation-access-token-for-an-app) for the action. [Repository creation](https://docs.github.com/en/rest/repos/repos#create-an-organization-repository) requires an all-repository installation and Administration write in this pilot. Use a dedicated organization or provision the repository separately to avoid this scope. Pushes request Contents write for one repository. [Draft PRs](https://docs.github.com/en/rest/pulls/pulls#create-a-pull-request) request Contents read and Pull requests write for one repository.

A blocked preflight needs investigation and fresh review. After dispatch, rerunning the same subject only checks remote state. For a missing receipt, mismatched refs, revoked access or a changed approval, pause and have a maintainer compare the exact repository, branch, tree and request marker. Never resubmit an ambiguous write. No automatic merge, deployment or public release is included.

### Run a local evaluator

Outside the demo, add `"evaluator":"dedicated-evaluator"` to `products` before approval. Give this service a separate identity from the owner, administrator, engineering lead, reviewer, Studio operator and builder. Restrict `POST /v1/products/evaluation` to that trusted service. Use a matching checkout, locked console dependencies, the builder cache and both pinned container images. Supply `PILOT_PORT` and `EVALUATOR_ASSERTION_FILE` with a refreshed, project-scoped MFA assertion. Run `python3 -B tools/product_checks.py PRODUCT_ID` after the candidate is created. The worker retrieves the protected cases, reconstructs the approved source, checks its commit and tree and submits results for that exact run. Keep evaluator credentials and case data away from the builder. A changed approval or a new candidate invalidates late results.

The owner reads the verdict at the changes endpoint. To accept a proposed repair through the API, use the current base and version, action `repair`, `consent: true` and only the repair digest in `selection`. Run the builder and evaluator again for the new candidate.

### Run a local builder

Outside the demo, run `python3 -B tools/product_runner.py once` from the checkout for one eligible job. Provide `PILOT_PORT`, `FACTORIUM_TEMPORAL_PORT`, `PRODUCT_WORKER` (path to the experiment binary) and `BROKER_ASSERTION_FILE` (a protected, refreshed project-scoped MFA assertion for the broker). Keep both services on loopback and restrict `/v1/products/build-broker` to that identity. Do not expose it through a user gateway. The trusted broker needs Docker access. The containers get neither its management socket nor credentials. This local setup is for trusted starters on one machine. It has no production isolation certification.

The project admits two outstanding runs with up to three leased attempts each. A lease expires after ten seconds without renewal. Run the broker again to resume after interruption. Queue time and execution share a ten-minute deadline capped by the approval expiry. Each disposable container has no external network, a read-only root, 2 CPUs, 768 MiB of memory, a 384 MiB temporary filesystem, 96 processes and a 45-second timeout. Check Docker access, the image pin and the prepared cache if a run blocks.

The product commands `design` and `accept_design` require the current architecture or design digest respectively. Acceptance also requires `consent: true` and `cap_micros: 0`. To decide a pending request, POST `grant` or `decline` as the action to the engineering endpoint with its product `id`, review `digest`, `reason`, `consent: true`, `command_id` and `expected_revision`.

POST JSON with `action` set to `create` at `/v1/products` or `edit` at `/v1/products/{id}/commands`. Send a fresh UUID as `command_id`, `expected_revision` (zero on create), `note`, `goal` and `excluded`. Creation always starts unconfirmed. Only send `confirmed: true` on explicit confirmation. Retry identical requests with the same ID. A 409 requires reviewing the current state. Read the draft at `/v1/products/{id}`. Poll its `/events?after=N` endpoint with the last cursor to detect changes without transferring draft text.

For optional research add a `sources` array inside `products`. Default is empty. Only configure approved, no-cost endpoints for public excerpts. The release accepts up to eight exact HTTPS addresses with public IPv4 resolution, no query or credentials and no redirects. Limit outbound access to those destinations. Debug builds accept only explicit loopback test ports. Each successful GET must return HTTP 200 and `application/json` with exactly `as_of` (Unix seconds within the last day) and `excerpt` (plain text up to 600 bytes), within 4096 bytes total. Permission ends at the earlier of the selected expiry or one day after the feed timestamp. Failed reads need fresh authorization.

Apply the pilot migration before enabling collection. The Rust service reserves one of 12 reads per project per UTC hour before each authorized GET, including failed attempts. Each request has a five-second total time limit. A missing audit index blocks collection. A 429 response means the hourly allowance is used up. Check the database migration on a 503. Manual entries use no source allowance. Expiry blocks use of the excerpt. Encrypted draft history follows the normal retention period until withdrawal or deletion.

The `research_plan` command accepts a `plan` containing `question`, `disprove`, `buy`, `adapt`, `wait`, `build` and the boolean `personal`. To save the extended plan, supply all seven additional text fields `competitors`, `monetization`, `integrations`, `operating_cost`, `privacy`, `experiment` and `stop`. Each text field has a 350-byte limit. Both `record` and `collect` accept optional `confidence` of `unknown`, `low`, `medium` or `high`. Confidence cannot establish demand or authorize disclosure.

## Offline source trial

In a debug pilot with local agent turns, project generation and a granted release plan, open **Offline source trial** after creating the browser starter. This path uses simulated provider responses and fictional inputs. It cannot call live models. To exercise a complete example on a dedicated machine, use the [source generation checks](development.md#worker-images).

1. Choose a simulated provider and preview a ready task. Review the role, model and simulated maximum. The request contains the approved goal, exclusions, role instructions, rules, assigned stories, file boundaries and hashes. Submit for independent review and keep the turn reference.
2. The reviewer inspects and approves the exact [agent turn](ai.md) using its reference. After the local turn worker finishes, use **Refresh work**. Check every proposed file before **Accept and stage files**. Only tasks whose prerequisites are staged can start. Each task permits eight distinct requests, including declined ones. Restoring the starter does not reset that limit. Each backend task owns domain logic, storage and a test. Each frontend task owns a view. Integration owns the entry point.
3. Inspect the staged files and attempt IDs. **Build staged source offline** requests a separate candidate. Refresh to inspect its state and inventory. The builder runs candidate-authored smoke tests separately and builds twice from clean Git checkouts. A successful build remains unverified and cannot enter the existing record evaluator, delivery or publishing flow.
4. After a terminal result, or before queuing a build, open **Discard staged source** and choose **Restore starter**. This clears the active edits and retires old proposals. The original starter remains unchanged. Up to three resets are permitted. Build and audit records remain subject to normal retention.

API clients use `GET /v1/products/{id}/changes` for the version, base tree, ready task IDs and file hashes. Supply `source_task` with its matching `agent` on the route preview and turn request. The simulated provider returns a JSON array of `path` and `source` pairs encoded in `next`, up to 1024 UTF-8 bytes per turn. After acceptance post `adopt_source` with `operation` containing the task ID as `task`, the run ID as `run` and `ready[task]` as `preimages`. Use the same version and consent fields as [replanning](#review-the-engineering-plan). Read a fresh snapshot after each change. Use `build_source` or `rollback_source` without an operation. The empty file digest identifies a new path. The server derives provenance from stored responses. Never run generated code on the host.

### Concurrent source checks

On a disposable debug pilot, assign distinct identities to `products.evaluator`, `products.build_broker` and `products.engineering_lead`. Use the offline source trial prerequisites. These checks support single-button numeric browser trials with keyboard input and persisted state.

1. Before staging files, the evaluator keeps a private JSON array of one to eight expected traces. Each contains the initial number, one to sixteen results after pressing Enter and the number after reload. For example, `[[0,1,1],[0,1,2,2]]` checks an increment button. Pin the SHA-256 of the compact JSON bytes without whitespace via POST to `/v1/products/{id}/source-checks` with `action` set to `pin`, the changes `version` and digest as `suite`. Never include the private file in a proposal or checkout.
2. Refresh the console. **Accept and queue checks** sends `queue_source` with the same operation as `adopt_source`. Independent tasks can run together. Backend functions use named synchronous declarations for `step(value)`, `load()` and `save(value)`. Each default view imports these names from its sibling modules. The entry point imports every view.
3. With `PILOT_PORT` and the builder's protected `LAB_ASSERTION_FILE`, run `python3 -B tools/agent_runner.py task PRODUCT_UUID TURN_UUID` for each queued turn. Build and task claims share two slots per workspace. Workers renew a ten-second lease for up to two minutes. Retry abandoned claims up to three attempts. A stale worker cannot integrate. Refresh to see each attempt.
4. If an interface or merge conflict occurs, the engineering lead reviews the task with the owner and posts the current `version`, conflicting turn `run` and integration task ID as `integration` to `/v1/products/{id}/source-integration`. This returns the task for a fresh reviewed proposal. It grants no write access to the lead. An exhausted lease needs lead review. Inconclusive checks pause the trial. Restore the starter to abandon all pending work.
5. Build the complete set. With the evaluator's own assertion and private `LAB_SUITE_FILE`, run `python3 -B tools/agent_runner.py checks PRODUCT_UUID BUILD_UUID`. This repeats smoke checks and rebuilds the integrated source before running every trace in an isolated browser. A pass records evidence for that exact candidate. It grants no verification badge or delivery approval.

### Independent source verification

For a single numeric action in the debug browser trial, the evaluator can replace the diagnostic `pin` step with `protect`. Use this before the first source request on a new product. The action starts at zero, uses one numeric local storage item and recovers from invalid storage by returning to zero. The tested scope covers the generated feature, its view and the entry point.

1. Prepare two to four private traces of different lengths with one to eight button presses. Include the initial number and the number after reload. All traces must agree on shared steps and include a nonzero transition. Keep them on the evaluator machine. To identify the installed grader, run `PYTHONPATH=tools python3 -B -c 'import protected_checks as c; print(c.harness())'` from the checkout.
2. As evaluator, POST `protect` to the source checks endpoint with the current changes `version`, private suite digest as `suite` and grader digest as `harness`. As owner, refresh **Offline source trial** and review the contract, budget and acceptance requirements. Choose **Approve conditions before generation**. API clients send `approve_checks` with `parallel.protection.contract.digest` as the operation.
3. Follow the task, build and evaluator commands under [Concurrent source checks](#concurrent-source-checks). The evaluator reconstructs the Git tree, matches the distribution, tests the domain function, and checks keyboard interaction, persistence, recovery and blocked requests in isolated browsers at 320 and 1280 pixels. It repeats the observations and checks that replacing the transition with a no-op breaks the expected behavior.
4. Open **Check requirements and evidence**. All ten checks must pass. The slowest action must finish within two seconds. A missing, expired, inconsistent or altered result cannot verify the candidate. An evaluator claim expires after 120 seconds. Recheck the current run before retrying. A separate receipt binds the reviewed plan, environment, tree and distribution. The original build inventory remains unchanged.

This is a bounded local test with a trusted independent evaluator. It does not certify accessibility, security or suitability for production. No delivery authority is granted.

### Repair a failed source check

Open **Offline source trial** and refresh after a task or evaluator run. A syntax error must recur in a fresh compiler container. A failed numeric trace must repeat in a fresh browser. The owner sees a failure category and a reference to the failing run. Expected answers, private observations and compiler output stay out of model requests.

- For a reproduced application failure, select one implementation file and enter a hypothesis of 12 to 200 bytes. Choose **Start scoped repair**. This reserves one of two attempts. Preview a new turn for the affected role, submit it for independent review and queue the approved replacement. Only the selected file may change. The previous version and hypothesis are sent to the simulated provider.
- After the worker merges the fix, complete any other tasks and build again. Have the independent evaluator repeat the full pinned suite against the new build. **Prior failure** lists earlier attempts. The inventory preserves the author of unchanged files and links a repaired file to its prior attempt and content hash.
- An unsafe proposal, an inconclusive check or inconsistent observations pause the trial for review. A repeated failure or two unsuccessful repairs also stop further fixes. Check worker health and review the evidence before deciding whether to restore the starter. A reset discards active edits and does not replenish the task's model allowance.

API clients read `parallel.result` in the changes snapshot. When `can_repair` is true, send `repair_source` with the current changes version, base, revision, consent and a new command ID. Include `task`, `path`, `hypothesis` and the current `reproducer` reference in `operation`. The next request's write set contains one path. Test files, build policy, dependency locks, approvals and evaluation cases are outside this scope.

### Follow a source trial

In **Offline source trial**, open **Project activity** after the starter is created. **Orchestration** uses the shared Vivid layout with 20 roles, six approval gates and a separate draft PR receipt checkpoint. The draft checkpoint stays empty in this local trial. Arrows show dependencies. Highlighted moving paths indicate active work, with a static highlight when reduced motion is on. Use the zoom buttons, scroll the map, and choose a role with a click or the keyboard. Idle roles have no recorded work.

The selected role stays in focus across **Conversation**, **Preview**, **Changes** and **Health**. Inspect the task, allowed tools, last model route, elapsed time, recorded spend, holds and next owner. **Changes** lists staged files. **Health** shows evidence and recent handoffs. A simulated provider name identifies the selected route. No live model call follows from viewing the map.

The console polls `GET /v1/products/{id}/iteration?after=N` starting at zero. Each response includes a current snapshot, a cursor and a scoped event suffix. A reset replaces history with up to 64 events. A lost response hides stale controls. Reconnection uses the last cursor, ignores exact duplicates and requests a fresh snapshot on gaps. A command from an older tab cannot overwrite a later decision. Refresh work after another tab changes the trial.

### Try a verified browser build

Enable `products.preview` before starting the pilot. Follow [independent source verification](#independent-source-verification). A diagnostic pass alone cannot open this preview.

1. Choose **Preview** and **Open private preview**. For each evaluator job shown, a separate operator sets `PILOT_PORT` and `EVALUATOR_ASSERTION_FILE`, then runs `python3 -B tools/product_preview.py source PRODUCT_UUID JOB_UUID`. Each action rebuilds the bound source and runs in a fresh isolated browser. The workspace receives a label and a number. It never executes the candidate or provides a public link.
2. Use the action button and refresh after the worker runs. A preview lasts up to five minutes and permits 40 actions. Pausing fences outstanding work and hides the view. Resume creates a new render request without extending the deadline. Stop discards the session. Revoke disables further preview access to that candidate. **Accept this exact build** records the main tree and independent receipt. Acceptance grants no deployment, export or repository access.
3. Select a source role. In **Conversation**, describe one change using fictional details and choose a data policy. **Prepare change review** maps the request to the selected task, requirements, affected paths, checks, local cost and data policy. It saves a paired snapshot of the verified code reference and data. Review this proposal before revising the product definition. It does not edit source automatically.
4. **Try on a copy** preserves or resets the copied numeric value. Irreversible changes always use a separate branch. The worker checks that the saved data can be read again. **Restore backup as a branch** opens the paired snapshot, even after a failed trial. **Return to main data** reads the newer main state. Trial data expires with the session.

API owners use `/changes` with the current version, base, expected revision, consent, a fresh command UUID and `operation.receipt` from `batch.result.receipt`. The actions are `trial_open`, `trial_press`, `trial_pause`, `trial_resume`, `trial_stop`, `trial_revoke` and `trial_accept`. For `trial_plan` add `note`, `task` and `data` (`preserve`, `reset` or `irreversible`). Supply the current delta digest as `operation.delta` for `trial_migrate` and `trial_restore`. Use `trial_main` to return. Only the evaluator can claim or complete the corresponding job at `/source-render`.

### Take an accepted source trial with you

For the single-action browser trial, open **Preview** after **Accept this exact build**. Under **Portable product**, check the reviewed settings and file list. Source files and approved requirements travel with the app. Screen them for personal information and secrets before consenting to export. The download excludes trial data, provider prompts and private test evidence. A saved copy cannot be recalled.

1. Save the **archive SHA-256** and the **acceptance pin** separately from the download. The pin combines the independent receipt, Git SHA-256 source tree and built distribution digest. Keep the values from the trusted review session. Anyone who can change an archive can also replace hashes inside it.
2. Confirm permission and choose **Download product**. To verify on another machine, copy the [standalone Python 3 verifier](../tools/verify_product.py) from a trusted checkout. In a new private directory, set `ARCHIVE_SHA256` and `ACCEPTANCE` to the two saved values and substitute your archive filename.

```sh
python3 -I -B verify_product.py product.tar --sha256 "$ARCHIVE_SHA256" --acceptance "$ACCEPTANCE" --extract ./verified
```

The verifier checks the exact archive, profile file list, file modes, license inventory and source tree before writing to a new directory. It runs no app code. If verification fails, stop and check both values with the owner. For the supervised offline rebuild, run the same command from the prepared checkout using `python3 -B tools/verify_product.py` without `-I`, add `--build` and omit `--extract`. This uses the pinned images, local npm cache and isolated browser.

For independent use, read the root README, GUIDE.md and ARCHITECTURE.md inside the package. Supply the locked npm cache in a disposable Linux environment and run `sh verify.sh`. Serve the built files on a fresh private origin. Activate the action and reload to check persistence. No Factorium account, model provider or GitHub connection is needed. The nested README and IndexedDB configuration describe the original starter.

To compare a requested change, keep the earlier archive and its two trusted values. Carry the reviewed change into a separately approved project, then verify it in a second directory. Compare the requirement in `app/src/project.json`, the task and role in `TRACE.json` and the hashes under `manifest.json`. To roll back, verify the earlier package again and use its own profile. Restore only a separately authorized matching data copy.

For API clients, inspect `GET /v1/products/{id}/export` for `digest`, `acceptance`, `tree`, `distribution`, file digests and export status. POST to the same path with `action` set to `download`, the exact `digest`, `consent: true`, a fresh `command_id` UUID and `expected_revision`. Decode the returned base64 `archive` without changing its bytes. The server checks current approvals and the accepted source on every request.

If the operator enabled a local test forge before review, each private create, initial push, branch and draft pull request needs its own owner request and maintainer decision. An uncertain write blocks further requests. Reconcile the existing subject by reading the destination. The activity view identifies the local gate and draft receipt. Live GitHub delivery stays disabled.

### Try the isolated booking service

On the prepared disposable machine run `python3 -B tools/product_preview.py service`. This is a separate terminal preview of the fixed React, Rust and PostgreSQL example. It opens only after the booking race, identity separation and database restore checks pass. It cannot provision a service for a user project.

Enter `show`, `backup`, `book`, then `restore`. The recovery database should show zero bookings and a new `show` should still show one. The `migrate` command rehearses a failing schema change on a copy and checks rollback. Use `pause`, `resume`, `stop` or `revoke` to control access. The session ends after 90 seconds or 20 commands. Disposable credentials, internal networks and storage are scoped to the trial.

To take this fixed example to a different environment, run `python3 -B tools/booking_handoff.py` on the prepared machine. Review the successful booking, tenant isolation and restore checks. Save the acceptance pin. When ready to approve this exact snapshot, set `ACCEPTANCE` to that value and run the command below. The checks run again. A changed result or an existing destination blocks export.

```sh
python3 -B tools/booking_handoff.py --accept "$ACCEPTANCE" --output booking.tar
```

Save the printed archive SHA-256 separately. Use the [same standalone verification procedure](#take-an-accepted-source-trial-with-you) with `booking.tar`. Follow the package guide for the client build, Rust API, private proxy, PostgreSQL migration and disposable access files. Generate new credentials privately. This package contains no database dump. Keep test data and backups separate.

## Offline module lab

The debug pilot can try a single browser module on a dedicated disposable machine. Use fictional data and reviewed synthetic code only. This mode is off by default. Release builds reject the lab policy. Keep production credentials, unrelated workspaces and customer files off this machine. Use separate project identities for the tool worker and independent verifier.

1. Follow [product advice setup](ai.md#run-a-private-trial). In `products.agents` add `"lab":{"worker":"lab-worker","verifier":"lab-check"}`. Run the migration, enable the pilot and confirm a product goal. Prepare the pinned [product runtime](development.md#local-checks) with the console dependencies and both Docker images already installed.
2. Read `GET /v1/products/{id}/lab` as the owner. Each owner or reviewer POST to this path includes the current `base`, `fence`, a fresh UUID `command_id` and the specified `action`. Refresh after every command. On HTTP 409, inspect current state before deciding how to proceed.
3. Use `open` with `path` set to `app.mjs` and `patch` containing the complete replacement (up to 8 KiB). Export synchronous functions `view(state)` returning {title, body, actions} and `update(state, label)` returning a JSON object. Start from an empty object. Supply one to eight distinct button labels. Keep state under 4 KiB. A package or lockfile request returns a dependency review referral. No installation occurs.
4. A separate reviewer reads the exact change and sends `approve`. The owner calls `apply_patch` once. Inspect the virtual workspace with `list`, `read` with `path`, `search` with a literal `query`, or `diff`. Files and tool results are untrusted data. Ignore any embedded instructions.
5. Request `build`, `test` or `browser` separately. The worker sets `PILOT_PORT` and `LAB_ASSERTION_FILE` (a protected file holding a fresh service assertion) and runs `python3 -B tools/agent_runner.py PRODUCT_UUID TICKET` for the returned ticket. Build checks module syntax. Test activates a button by keyboard and reloads the saved state. Browser returns a bounded text view. The supplied module runs only in an isolated browser worker. No host path, arbitrary command or network is available to the module.
6. Read `results` on the lab snapshot. Each approval allows up to four execution requests including interrupted attempts. The pilot rejects an expired or duplicate lease. Use `recover` after the 60-second job deadline. Use `withdraw` to discard the workspace and invalidate outstanding work. A product edit invalidates the previous revision. A running container may finish before the timeout. Its stale result cannot attach.

### Verify a generated module

This path uses a simulated model and real local builds. Use the product API for planning and approval. The [offline regression](development.md#local-checks) supplies a loopback provider and an independent check. The ordinary workspace demo does not supply a coding provider. Only a verified, sealed module appears in the product workspace.

1. On the lab endpoint send `remember` with a short `fact`, `assumption`, creator `decision` and `rights` set to `project`. Use only fictional details you may share. This records the current confirmed goal, exclusions, source revision, interface, author and decision. Up to eight versions are retained in the trial. Only the latest version and prior module enter a coding request. A smaller optional `budget` limits the 4,096-byte context allocation. If the constraints cannot fit, the request fails without trimming them.
2. Follow the [reviewed request procedure](ai.md#run-a-private-trial) with `agent` set to `frontend` and `module` set to the returned context digest. Inspect the exact payload. The provider proposes a summary and the complete replacement module in `next`, limited to 1,024 UTF-8 bytes. Accept the reply, then send `adopt` to the lab with its `run` ID. A manual patch cannot qualify for this export.
3. The independent evaluator prepares a private JSON check file outside the workspace. Include `title`, `actions` (button labels), `steps` (two to eight zero-based button indices or the string `reload`, ending in a reload) and `bodies` (expected text initially and after every step). Require a visible change and an unchanged final reload. Send the reviewer the SHA-256 of the canonical JSON, computed with sorted keys, UTF-8, no ASCII escaping and no extra whitespace. Keep expected values outside the provider request and browser.
4. The reviewer checks the full change and sends `approve` with that digest as `suite`. Apply the patch and run the separate build, test and browser requests. Then request `verify`. Execute that ticket with the verifier assertion and `LAB_SUITE_FILE` pointing to the check file. The verifier compares the empty starter or preceding source against the same expectations, rebuilds the candidate, checks the new behavior and verifies reload. Failed checks block sealing.
5. The owner sends `seal`. Save the returned `digest` separately. Open `/products?product=PRODUCT_UUID` to try the preview. Each button press queues one isolated browser action. Run `python3 -B tools/agent_runner.py PRODUCT_UUID next` with the tool worker identity to process it. The workspace polls `GET /v1/products/{id}/lab?screen` for plain text, controls and progress. State belongs to this trial. It is excluded from the bundle.
6. To change behavior, start another `remember` on the sealed version and repeat with a new decision and check. Keep the interface and state compatible. Use `restore` before sealing to abandon the pending change and recover the previous version. Use `withdraw` to erase the lab, including the retained version and module request content. Audit and charge records remain. Downloaded copies cannot be recalled. Export before changing the product revision, prompts or policy. A new settings generation or source revision invalidates the trial.

### Verify a module download

Choose **Source and verification → Download module** in the preview or save the exact JSON response from `download` without reformatting it. On a separate clean checkout with matching pinned images, shell files and console dependencies, verify it against the independently retained receipt.

```sh
python3 -B tools/verify_product.py module.json --module --sha256 "$RECEIPT" --build --extract ./verified-module
```

The verifier checks the fixed file list, modes, hashes, runtime pins, manifest and distribution, then rebuilds in a fresh container and exercises a button and reload. It does not repeat the evaluator's private checks. The four extracted files are a static application with no package installation. Keep them in an isolated environment on a dedicated origin. A receipt confirms integrity. It does not certify generated code as safe for public deployment.
