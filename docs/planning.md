# Planning with Factorium

Use **Ideas** to explore whether to build something. Choose [Quick plans](#quick-plans) when you already have a feature in mind. Both paths work with fictional data in the [local workspace](../README.md#create-a-project-locally). Keep the printed links private. Role changes affect other tabs in the same session. Stopping the disposable demo clears your data.

## Which discovery option should I use?

| If you want to… | Choose | What happens |
|---|---|---|
| Keep a free-form feature list | **Open private discovery** | Local suggestions start unselected. Include, exclude or add a capability. Only saved choices enter this draft. |
| Explore a simulated product decision | **Start discovery** in Ideas or Studio | Share the current input with workspace reviewers and run a fictional evidence scenario. |
| Ask for an interpretation | **Discovery** in the [pilot operator window](ai.md#review-one-discovery-request) | Enter a separate selection, inspect its cost and request one independent approval. The local demo gives a scripted response. |
| Plan a change to an approved repository | [**Request a plan**](engineering.md#idea-to-reviewed-implementation-request) in the engineering pilot | Include the approved issue and module context. The reviewer checks the actual request before dispatch. |

For example, a voice journal may match recording and journal suggestions. If you also want automatic grouping, say so explicitly or add that capability yourself. **Clarify your idea** uses a fixed set of prompts. A skipped question stays unanswered. A missing preview match still lets you write your own goal.

## Private discovery

For a free-form draft, start the local workspace with the optional discovery editor enabled.

```sh
FACTORIUM_DISCOVERY=visualizer-import-pilot python3 -B tools/phase2.py --demo --factory --temporal temporal
```

In Ideas, choose **Open private discovery** as the operator. Start on the blank page or open a saved idea to copy its note. Set an outcome, include or exclude local suggestions, or add your own capability. Choose **Save discovery**. The history keeps up to 100 revisions. Reopen the same idea to resume, or use the blank page for standalone drafts. Changes stay separate from Studio, research and reviews. If another tab saved first, copy your edits before loading its version.

This editor makes no AI calls. Drafts belong to the local operator. Anyone who can switch into that role can see them. Use fictional content only. Delete a discovery to remove its history. Deleting a linked idea removes its discovery too. Drafts expire 30 days after the last save. The local server removes expired drafts at startup and hourly. Stopping a disposable demo removes all drafts. Unset the flag and restart to hide the editor.

To [save a separate guided conversation](ai.md#save-and-clarify-an-idea) or try a single AI interpretation, follow the [pilot discovery instructions](ai.md#review-one-discovery-request). The operator manually selects text for that separate service. Saving in Ideas never sends your draft to a model.

## Define a task in Product Studio

Choose **Save idea**. Studio uses local word matching. Adding an AI key does not change the suggestions or send the note to a provider.

If the note has no clear preview match, check the suggested features. This plan form starts with matches selected. Deselect any that do not belong. Use **Clarify your idea** to describe the audience, intended result and constraints. Save your answers, then choose **Draft a plan from this idea**. Check the editable acceptance criteria before starting a simulated run. Feature selections are temporary until you start or save the plan. The original idea stays separate. **Browse optional sample previews** opens the examples.

For supported workflows, Studio suggests **Lend & return**, **Book a time** or **Track progress**. You can change the task, rename the record or choose **None of these fit** to plan another workflow. Resolve the conflict rule, then enter the intended user and outcome. Select **Review task** to save a private outline with three expected results. Edit it before sharing if the examples do not match your goal.

Select the confirmation box and **Start discovery**. This shares the current idea and answers with workspace reviewers. The local service compares fictional alternatives. No API key or repository is required. The trial is for one operator using fictional records. Real reminders, payments, shared accounts and external integrations are unavailable.

A reviewer can use **Test the idea** with a reason to authorize an experiment when demand is unknown. Use **Switch to demo reviewer** and then **Switch to demo operator** in the disposable demo. An experiment cannot authorize a build. **Reopen discovery** keeps the proposed rules and requires a fresh decision. Editing the original note resets the task and approvals.

To try a simulated funding decision, save this exact note in a fresh project and keep the suggested task, audience and outcome. Choose the single active loan rule and select the fictional study after reviewing the task.

> I lend tools to neighbors. I want to know who has each tool and when it is due back.

The observation applies only to this sample. For the original checklist exercise below, use **Plan only** on a draft without a saved Studio task. For general ideas, expand **Try the checklist discovery simulation** to see it.

## Try a working preview

After discovery, have the reviewer enter a reason and choose **Test the idea**. Return to the operator and select **Open working preview**. This runs the selected task locally with fictional records. It does not generate a standalone codebase or grant permission to deploy.

| Task | What to try |
|---|---|
| Lend & return | Choose **Lend** beside Drill, enter a fictional borrower and yesterday’s date, then **Lend item**. Reload, open **Overdue** and **Record return**. Check that the drill is available in **Catalog**. |
| Book a time | Book a room from 10 to 11 UTC. Try another booking from 10:30 to 11:30 for the same room. Only adjacent or non-overlapping bookings are accepted. Open **Schedule** to cancel. |
| Track progress | Use **New item** to add a named task and a due date. Duplicate names are refused. Mark a task complete to clear it from **Overdue**. |

- **Dates** use UTC. An item due today becomes overdue tomorrow if still open. The date shown is from the last refresh.
- **Recovery** uses a version for each save. Use **Retry save** after a missed response to check the same request. If another tab changed the data, use **Refresh preview**, inspect the records and decide whether the change is still needed.
- **Privacy** applies to the creator’s workspace identity. Reviewers see the task, rules and results expected from the app. Trial rows stay with the creator. Anyone with access to the disposable demo can switch roles, so keep it on localhost and avoid real data.
- **Lifetime** is limited to the running disposable demo. Reloading keeps saved data. Stopping the launcher clears it. Reset restores just the current sample. Reopening discovery, withdrawing, saving edits to the original idea or deleting the idea clears its preview. Expired or revoked approvals block preview access.
- **Limits** are 500 rows per preview, counting catalog entries and closed transactions. Each preview supports one of the three task types and a single operator. An experiment gives you a preview and does not qualify an idea for an engineering handoff.

## Walkthrough

1. Open the printed Factory URL and start a local session. Use **Save idea** with “Help my parents track bills”. Set **New product** and try “Monthly tracker” as a summary. Give the audience, current method and success condition or leave them unknown. Save changes.
2. Select **Favorable observation** for the synthetic bill example. This explicitly chooses a sample dataset. Confirm sharing and start discovery. Review the evidence and cost. No live model, outside search or paid service is involved.
3. Switch to the demo reviewer. Enter a reason and fund definition. Switch back to the operator. Try the prototype, simulated failure, retry and undo. Enter a fictional observation, confirm simulation and record pass. Prepare the technical plan with seven days available and no delay.
4. Check each planned task and the privacy and rollback details. Switch to the reviewer, confirm the readiness checks, give a reason and approve the handoff. Switch to the operator and expand **Download reviewed handoff**. Keep the independently displayed **Verification receipt** to check both downloads. A solo creator can also export an unreviewed draft.
5. Repeat with the existing-option or disputed scenario. Try “Family sharing” under access to trigger the independent administrator review. The disposable role switch intentionally exposes only operator and reviewer. The automated drill uses an isolated third administrator session. A normal workspace needs a separately authenticated administrator to authorize that scope.

Only the author can edit or delete the saved idea. Save before switching pages. Discovery shares the current input with reviewers and uses [sample research](../config/idea-research.json). Other notes may lead to a limited experiment when user evidence is missing. Only the favorable bill scenario supports this full checklist example. Its feature list, effort ranges and planned tests belong to the example. The simulation uses words across your input, including “family” or “yes”, to pick a sharing scenario. Check the displayed scope. This classification grants no data access.

Pause stops new scheduling while work already in progress may finish. Withdrawal clears derived reports and blocks outstanding results. Changing the note or answers requires a new review. The evidence expires after 48 hours.

## Verify an idea package

At the final review an independent reviewer can request a revision or accept the current plan. A changed plan clears its security decision. The fixture maps security review for shared access to the administrator. An operator can retrieve a current package only after another access and evidence check. An unreviewed download has no approval. Reviewed downloads expire at the earlier of the research expiry and 24 hours after approval. Withdrawal or editing invalidates the server version.

Use [the verifier](../tools/verify_idea.py) from the checkout with the current receipt shown in the authenticated workspace, obtained independently from the downloaded files. Replace the filenames and the placeholder below. Omit both optional arguments to check the internal consistency of a draft.

```sh
python3 -B tools/verify_idea.py idea.json --markdown idea.md --receipt CURRENT_WORKSPACE_DIGEST
```

The JSON contains a Markdown copy and the SHA-256 of its exact UTF-8 bytes. The receipt covers the canonical JSON manifest. The offline checker cannot observe a later withdrawal, revoked membership or policy change. Confirm the current server record each time. Previously downloaded copies remain with the recipient. Keep them private. No receipt authorizes an engineering action.

## Change a working preview

Expand **Edit & compare**. Choose a starting view, rename the record or name field, or enter a short request like “Show me what is due this week too”. Select **Propose change**, inspect the changes, then **Apply revision** or **Discard changes**. The weekly filter for loans and tracked items includes today through Sunday in UTC. Overdue and closed records stay out of that list.

**Undo last edit** and **Restore revision** both propose a new version and keep the latest records. Refresh after a conflict and compare again. You can save up to 20 layouts including the original. **Copy idea into a new draft** carries only the original inputs. Changing the scope requires a fresh discovery decision. See [optional layout advice](ai.md#optional-studio-layout-advice) for the separately authorized pilot.

## Check a preview

Expand **Behavior checks** and choose **Run behavior checks**. Factorium runs fixed service examples on fresh fictional data for this revision. Each result includes a step to reproduce. Check entry, conflict, recovery and the weekly date boundary when enabled. Verify the visible screens separately. An edit or sample reset clears the results.

**Practice task** simulates a single closing action on a fresh example. Keep the signed-in device with the owner. Choose whether to save the simulated outcome, then try the task with or without a hint. **Withdraw simulation** deletes the observation and clears the checks. A failed attempt leaves a repeat requirement. Retry after reviewing your layout. Simulations never establish real user validation or demand.

## Export and replay a Studio preview

Open **Preview handoff & downloads** and select **Inspect handoff**. An experiment can export **Draft JSON** and **Draft Markdown** even with missing checks. The package contains your confirmed task, layout, fictional starting records and check status. Check the labels and task for private information. Current sample entries and practice observations stay in the original workspace.

A funded fictional study with all required checks passing can also use **Submit for handoff review**. Review the owner, planned work, dependencies, sample estimates, capacity and recovery. Switch to a reviewer and open **Review Studio handoff**. Inspect the exact submission, record a reason and either request changes or approve. Return to the operator and inspect again for **Reviewed JSON** and **Reviewed Markdown**. Approval ends at the earlier of the research deadline and 24 hours from review. Edits, a reset, new checks or changed practice evidence invalidate it.

The JSON includes the Markdown and a receipt. Verify the file locally and compare the digest with a fresh inspection on the server.

```sh
python3 -B tools/verify_preview.py /path/to/studio-copy.json
```

An offline receipt cannot establish authority or detect later withdrawal. Open **Ideas** without selecting an idea, choose **Open a Studio JSON copy** and load the file. Factorium rechecks the format and content against the installed runtime and reruns the seed examples. Replay starts as an unreviewed, temporary workspace with fresh fictional records and no inherited permissions. Reloading or closing discards the copy. Use the original workspace for changes and new reviews. Limit files to 96 KiB and replay to 100 actions. No package authorizes code execution, repository changes or deployment.

## Quick plans

On **New project**, describe one fictional idea. **Draft my plan** derives a name and editable acceptance checks from local templates. Edit the checks, add an audience and exclusions if helpful, and confirm the use of synthetic data. The default uses the `example/idea` reference, sample onboarding answers and a feature plan with $9.50 in simulated credit. Review the filled fields before sharing a plan. Example answers can appear wherever you left a field blank. Expand **Project settings** to open **Detailed setup** for repository, issue, requirements, profile and cap. Both routes use the same validation, durable run, 20-role canvas, review gates and handoff. The planning demo uses no paid services.

1. For manual control, choose **Detailed setup** on **New project**. Enter a synthetic reference such as `example/widgets`, a title, the problem, and one criterion per line. Optional notes accept plain text or a .txt or .md file up to 16 KiB. In a separately configured [GitHub workspace](github.md), select a synced issue instead. Sync requires the existing installation controls.
2. Fill all onboarding sections. **Fill empty fields with local examples** preserves existing answers. Review them before confirming. Choose discovery or feature planning and set a simulated budget.
3. Save an immutable brief for later or choose **Start factory**. Reopen it in **Projects**. **Approvals** lists runs at review gates. **Audit log** shows recent scoped events. These lists refresh every six seconds and are limited to the latest 100 projects, runs and events respectively. Export or investigate historical events using approved archive access.
4. Open **Replay** for the standalone simulation. Serving the app opens intake at `/` and replay at `/?demo=1`. Direct file opening retains offline replay.

### Review a run and verify its handoff

Open the selected run. The worker stream shows project-specific activity, simulated spend and the 20-role map. The worker builds each role report from your brief and fixed templates. An acceptance check stays untested until someone runs it separately. Select a role to see its report and inspect the brief, pinned plan and review history above the canvas. The map retains all roles. Discovery stops at G1 after five reports. A feature plan has five reports at G1, eight at G2 and nineteen at G3. Insights waits for a separate post-deployment observation. Decisions apply only to this local planning workflow.

Use **Switch to demo reviewer** in the disposable session or an independent seeded approver in the normal local app. Inspect the package and record a reason at each gate. G1 reviews scope, evidence gaps and intended outcomes. G2 reviews design, architecture and the proposed test matrix. G3 reviews all planning outputs, untested criteria, documentation and operational responsibilities. Operators may cancel while waiting. Rejection and cancellation close the run without a receipt. On a frozen connection, wait for the worker to reconnect. Open **Projects** to resume a run after reload.

Choose **Download handoff** after final acceptance. The JSON includes the synthetic brief and notes, plan, role reports, input references, review history, event history, costs and receipt. Keep this file private to the workspace. Use the standard-library verifier with the file path.

```sh
python3 -B tools/verify_package.py /path/to/factory-run.json
```

The verifier checks internal consistency of the plan, role versions, dependencies, brief and per-gate subjects. Compare the displayed subject with the trusted run record. The receipt covers the run ID and package. Ancillary metadata such as reasons, timestamps, cost and event listings is outside that digest. This check cannot authenticate a signer or establish live readiness.
