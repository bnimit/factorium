# Factorium · Visual multi-agent software factory

[![Factorium build](https://github.com/bnimit/factorium/actions/workflows/build.yml/badge.svg?branch=main)](https://github.com/bnimit/factorium/actions/workflows/build.yml)

Start with a rough idea, choose a first set of features and review a release plan. Try a local preview for lending, booking or task tracking. In the [local studio](docs/products.md#build-and-open-a-local-app), build a working mood journal or bill splitter from signed examples. With [Personal app](docs/ai.md#build-a-personal-app), turn one short note into a working local record keeper using your Anthropic API key. The visual workflow shows 20 roles, their handoffs and the decisions waiting for you.

**v0.1 · Local preview** · [Try the demo](#quick-start) · [Developer Sandbox](docs/ai.md#developer-sandbox) · [How it works](#operating-model) · [Explore the engineering pilot](docs/engineering.md)

![Factorium showing a QA failure returning to the backend engineer on a map of 20 agent roles](design/factorium-replay.png)

*The offline replay shows a failed QA check going back to the backend engineer for repair.*

## Operating model

**Ideas works without a repository or API key.** Local suggestions come from words in your note. The 20-role planning run uses templates and sample data. The separate pilot can send selected text to Anthropic or OpenAI after consent and independent review. In the local demo, provider replies are simulated.

```mermaid
flowchart TD
    A[Save an idea locally] --> P[Optional private feature list]
    DA[Plan an app · opt-in developer session] --> DB[Choose discovery, sketch, source or verification]
    DB --> DC[Review hypotheses and feasibility]
    DC --> DD[Resolve scope and acceptance examples]
    DD --> DE[Inspect or revise an interactive sketch]
    DE -->|Source requested| DF[Freeze fields, operations and test examples]
    DF --> DG[Frontend agent chooses display and summaries]
    DF --> DH[Backend agent maps storage and validation]
    DG --> DI[Generate local full-stack source from templates]
    DH --> DI
    DI -->|Source only| DJ[Inspect generated files]
    DI -->|Verify| DK[Isolated Chrome and PostgreSQL checks]
    DK -->|Pass| DL[QA and independent contract review]
    DL -->|One approved correction| DM[Revise the affected component]
    DM --> DI
    DL -->|Host confirms both assessments| DN[Release under the selected approval policy]
    DN --> DO[Try a private preview and accept explicitly]
    DO --> DP[Reopen locally or request a change on a copy]
    PA[Personal app in Developer Sandbox] --> PB[Describe one collection and approve one Anthropic request]
    PB --> PC[Check the proposed fields and layout automatically]
    PC --> PD[Generate and test React and Rust in Docker]
    PD --> PE[Open the app with local PostgreSQL]
    PE --> PF[Save records and reopen without a model call]
    TR[Confirm a note in Guided discovery] --> TS[Review scope, examples and sketch]
    TS --> TW[Inspect roles and approve local checks]
    TW -->|Local studio| LS[Approve the engineering plan and local build]
    LS --> LC[Check the React client]
    LS --> LA[Check the Rust service and migration]
    LC --> LI[Integrate and test against PostgreSQL]
    LA --> LI
    LI --> LQ[Run independent browser and storage checks]
    LQ -->|Fix available| LR[Review and approve a correction]
    LR --> LC
    LR --> LA
    LQ -->|Pass| LV[Review against the approved sketch and source]
    LV -->|Pass| LP[Open the verified local app in a new tab]
    LP --> LY[Accept the version and its records]
    LY -->|Journal| LZ[Try tags and filters on a copy]
    LZ --> LC
    LZ --> LA
    LY --> LR1[Review recovery and switch between saved versions]
    LY --> LR2[Authorize a source-only project download]
    TW -->|Signed offline exercise| TV[Verify generated browser source]
    TV -->|Defect| TF[Review a bounded repair]
    TF --> TV
    TV -->|Pass| TP[Try and accept a private version]
    TP --> TC[Request a rule and test a copy]
    TC -->|Accept revision| TX[Approve signed source export]
    TC -->|Keep original| TP
    TX --> TRP[Check independent reproduction]
    A --> B[Clarify your goal and review suggested features]
    A -->|Create a product in the local demo| BRIEF[Confirm a browser brief and scope]
    BRIEF -->|One local record| WALK[Try a design and confirm examples]
    WALK --> CTRL[Check starter and evaluator controls]
    CTRL --> REVIEW[Independent design decision]
    REVIEW -->|Approved with simulated agents| WORK[Review tasks and build local source]
    WORK --> VERIFY[Independent browser checks]
    VERIFY -->|Verified| TRY[Try a private record]
    TRY -->|Request a count control| REV[Review a view change and repeat checks]
    REV --> COPY{Test a copy of current data}
    COPY -->|Accepted and current| USE[Use the update or test undo]
    COPY -->|Changed data| TRY
    USE -->|Accepted update and separate consent| TAKE[Download signed source and offline guides]
    TAKE --> REPRO[Rebuild and replay on an independent host]
    B --> C[Quick plan and simulated role reports]
    C --> D[Human reviews and planning handoff]
    A --> E[Choose a supported Studio task]
    E --> F[Confirm rules and review fictional evidence]
    F --> G{Reviewer decision}
    G -->|Experiment or funded example| H[Run local preview and behavior checks]
    G -->|Investigate| B
    G -->|Keep or stop| I[Record decision]
    H --> J[Draft export or eligible handoff review]
    subgraph Pilot [Separate discovery pilot]
      K[Save a private idea or enter selected text] --> L[Inspect model, request and maximum cost]
      L --> M{Consent and independent approval}
      M -->|Approved| N[Review suggestions and clarify your idea]
      M -->|Declined| O[Continue manually]
      N --> P1[Confirm understanding]
      O --> P1
      P1 -->|Optional offline lab| LAB[Review a simulated single-module change]
      LAB --> CHECK[Compare starter and candidate in isolated browsers]
      CHECK -->|Verified| MODULE[Try the module and verify a portable download]
      P1 --> Q[Compare evidence and draft a release with acceptance examples]
      Q --> R{Independent product decision}
      R --> S[Export a planning package]
      R -->|Funded in product workspace| T[Approve a definition and check runtime needs]
      T -->|Unsupported| U[Review scope or stop]
      T -->|Eligible plan| V[Compare architectures and try competing layouts]
      V -->|Microphone or shared service| S
      V -->|Eligible starter scope| TEST[Inspect the proposed QA plan]
      TEST -->|Creator accepts| W{Independent engineering review}
      W -->|Declined| V
      W -->|Granted| X[Record trial approval]
      X -->|Enabled browser starter and owner request| Y[Create a private Git tree and rebuild twice]
      Y -->|Optional record behavior| Z[Review changes and build a candidate]
      Z -->|Separate evaluator| QA[Inspect checks and review any proposed repair]
      QA -->|Verified candidate| UAT[Try a private preview and decide]
      Y -->|Optional offline source trial| SC[Check independent tasks in parallel]
      SC --> SI[Build the integrated source and run private checks]
      SI -->|Reproduced failure and owner approval| SR[Review a single-file repair]
      SR -->|New approved turn| SC
      SI -->|Diagnostic or paused| SE[Inspect evidence]
      SI -->|Protected pass and owner request| SP[Try a disposable preview]
      SP -->|Change request| SD[Review scope and rehearse data changes on a copy]
      SP -->|Owner accepts| SA[Record the exact tree]
      SA -->|Separate download consent| SB[Verify the source and rebuild privately]
      SB -->|Local rehearsal only| SL[Review each simulated delivery action]
      Y --> MAN[Inspect the build manifest]
      UAT -->|Accepted version| PKG[Download and verify the private app]
      PKG -->|Optional| DEST{Review one private GitHub action}
      DEST -->|Owner and maintainer approve| RECEIPT[Check the remote result and record a receipt]
      S -->|Copy goal only| A
    end
```

**Start with your own idea.** For an Android voice journal, you can [save a private feature list](docs/planning.md#private-discovery) or [draft acceptance checks](docs/planning.md#quick-plans). Studio cannot run an Android app. To ask for a model interpretation, [open Discovery in the pilot](docs/ai.md#save-and-clarify-an-idea) and enter only the text you choose. No draft or approval transfers automatically.

**Follow a browser app through review.** [Guided discovery](docs/products.md#guided-discovery) keeps the note, examples and engineering plan together. A separately configured [signed offline exercise](docs/products.md#try-a-verified-version) adds agent handoffs, isolated verification, change review and a private source archive. This uses fictional agent responses and requires local workers. Live execution remains closed.

**Test a small browser application.** The [offline module lab](docs/products.md#offline-module-lab) uses a simulated coding response, a separate source review and real browser checks. The debug pilot can preserve saved state across a reviewed change. Setup and approval use the API. The verified preview and download appear in the product workspace.

**Check work from multiple agents.** The debug pilot can [check independent changes in parallel](docs/products.md#concurrent-source-checks) and [repair a reproduced failure](docs/products.md#repair-a-failed-source-check). Authors use simulated responses. The isolated builds and browser checks run locally. Follow the [project activity and preview](docs/products.md#follow-a-source-trial) to inspect handoffs and try a verified numeric action. You can [take the accepted source with you](docs/products.md#take-an-accepted-source-trial-with-you) and run it privately without an account or AI key. Delivery for these trials is limited to a local test forge.

**Evaluate agent outcomes.** The [offline scorecard](docs/ai.md#score-agent-outcomes-offline) compares reviewed results against a frozen set of tasks. It separates simulated work from reported provider runs, preserves failures and flags missing evidence. It cannot call a provider or authorize a release.

**Try an example.** **Start discovery** in the local workspace compares fictional evidence. It performs no web search or customer interviews. You can [test a Studio preview](docs/planning.md#try-a-working-preview) or [walk through a checklist prototype](docs/planning.md#walkthrough). A passing preview check covers the tested behavior. Customer demand still needs independent evidence.

In the [product workspace](docs/products.md), an approved browser definition can become an interactive design. A trial approval or a download never starts a build. A [repository change](docs/engineering.md) needs a separately configured engineering pilot and its own approvals.

## Quick start

### Try a working local app

Run `./tools/local-app prepare` once, then `./tools/local-app`. Open the private creator link and select **Start offline demo** and **Open app**. [Daylight](docs/products.md#run-the-local-journal) is a fictional mood journal with a React interface, a Rust API and PostgreSQL. It uses a fixed example and makes no AI requests. Save a check-in, stop the app and reopen it to see your records again. Use fictional data only.

To try an approved change, start `./tools/local-app studio` and [build a journal](docs/products.md#build-and-open-a-local-app). Accept it, [add tags on a copy](docs/products.md#change-a-journal-and-undo), then download the tested React, Rust and PostgreSQL project without your entries. This path uses signed examples and local checks. A reviewer can [check the download and replay the tagged journal](docs/products.md#check-a-studio-download-on-another-machine) without a Factorium checkout.

### Plan, verify and open an app

[Plan an app](docs/ai.md#plan-an-app) turns a short note into a brief, acceptance examples and an interactive sketch. Try the fixed offline example or approve a direct Anthropic session. Select **Build and verify a local app** to generate a React, Rust and PostgreSQL project, run browser and database checks, and request separate QA and review assessments. After release, choose **Start preview** and **Open app**. You can accept a working version and request a change on a copy.

### Build your own record keeper

Run `./tools/local-app prepare` once with Docker Desktop running, then `./tools/developer-sandbox`. Open **Personal app**, connect Anthropic and try “I want a reading journal to track my books and short reviews.” Choose **Review app**, check the maximum and select **Approve & build**. When testing finishes, select **Open app**. [See what stays on your computer and how to reopen it](docs/ai.md#build-a-personal-app).

### Try a real agent

Run `./tools/developer-sandbox` after [setting up the sandbox](docs/ai.md#developer-sandbox). Open the private link printed in your terminal. Load a water tracker without a key or approve an Anthropic or OpenAI request to build a small interactive module. You can run the module in local Docker or [send it to a dedicated cloud worker](docs/ai.md#use-a-cloud-worker). For a local Docker workflow, choose [Run with agents](docs/ai.md#run-with-agents) to approve a capped sequence of intake, market and user research, feasibility, generation, automatic checks, QA and code review. The research steps produce hypotheses without external searches or interviews. Disable discovery to go straight from intake to a prototype. Intake can choose labels and button order when you leave them open. Review those choices under **Intake assumptions**. Choose a [source limit](docs/ai.md#source-size-and-retries) up to 8 KiB and check each revision’s byte count. If the source fails validation before Docker, the map shows the rule and the handoff back to the frontend engineer. The engineer receives a short excerpt around the error and a different repair strategy if the rule fails again. Calls saved by skipping reviews of invalid code can fund additional repairs within the approved limits. Hover over an agent to see its current task. Follow handoffs, inspect screened rejected replies and compare revisions. Factorium trims descriptive text and removes duplicate assumptions locally. QA and code review receive evidence IDs for the exact revision they assess. Corrections must preserve blocking findings. Optional [response corrections](docs/ai.md#response-corrections-and-code-repairs) and code repairs share one approved limit. The handoff history distinguishes free cleanup, paid corrections and code repairs. Manual remains the default.

Manual **Build** saves generated source locally. [Revision history](docs/ai.md#recover-and-test-a-manual-build) restores it after a restart, compares changes and keeps the last passing version visible. Add expectations before approving a change to run regression checks automatically in local Docker.

Open [Run history](docs/ai.md#inspect-a-saved-workflow) to see why a workflow stopped, follow each repair, compare revisions or replay the checks offline. History is encrypted locally and kept for seven days by default. You can inspect it without a provider connection.

[Billing checks](docs/ai.md#compare-delayed-usage) let you compare delayed provider activity while you continue working within the sandbox budget. Uncertain charges and conflicting records pause paid work.

### Explore without installing anything

[Download the repository ZIP](https://github.com/bnimit/factorium/archive/refs/heads/main.zip), extract it and open `design/orchestration.html` in a browser. Select **Backend**, zoom in and advance to **Retest** to follow a simulated repair across the team. To enter your own idea, run the local workspace.

### Create a project locally

Use a non-root account on a Unix-like system. Install Rust 1.94, a C compiler, `protoc`, Node.js 22 with npm, Python 3.10+, OpenSSL, PostgreSQL 17 tools and [Temporal CLI 1.11.0](https://github.com/temporalio/cli/releases/tag/v1.11.0). Put `initdb`, `pg_ctl`, `psql` and `temporal` on your PATH.

```sh
git clone https://github.com/bnimit/factorium.git
cd factorium
export CARGO_TARGET_DIR="$PWD/target"
cargo build --workspace --locked
npm --prefix apps/console ci
npm --prefix apps/console run build
python3 -B tools/phase2.py --demo --factory --temporal temporal
```

Open the printed **Factory** URL and select **Start local session**. Use fictional data only. Anyone with access to the demo can switch roles. Keep it on localhost and download your results before stopping it with Ctrl+C.

To try the [product workspace](docs/products.md), prefix the demo command with `FACTORIUM_PRODUCTS=visualizer-import-pilot`. Select [Start with an idea](docs/products.md#create-a-product-from-a-note) in the factory to save a private brief. Try the [offline product rehearsal](docs/products.md#rehearse-a-product-handoff) with “Mood journal” or “Split a bill” to test a sketch and review the proposed API, storage and handoff. It uses signed fictional examples. Run [the local studio](docs/products.md#build-and-open-a-local-app) to build and open either example with a React frontend, Rust API and PostgreSQL database.

For a single text value or count, approve the scope and [try a local design walkthrough](docs/products.md#review-a-local-record-design). The $0 review ends at a design decision. With simulated agents and a local builder, you can separately [review work and build source](docs/products.md#review-engineering-work) from a blank starter. Follow the team through [independent checks and repair](docs/products.md#verify-a-local-build). With the preview worker enabled, [try a verified app and test a count change on a copy](docs/products.md#try-a-creator-app). With signing configured, [take the accepted counter offline](docs/products.md#download-an-accepted-counter). Open **Product workspace** from there to save an idea, compare evidence, [draft a release plan](docs/products.md#define-a-product) and [try different layouts](docs/products.md#try-the-design). Inspect the proposed checks before requesting an independent $0 engineering review. Microphone capture and shared services are planning only. With [local project creation](docs/products.md#create-a-local-project) enabled, you can then create a private React starter and inspect its build manifest. The starter contains your approved screen labels and requirements. The [offline source trial](docs/products.md#offline-source-trial) lets you inspect simulated engineering changes and rebuild an unverified browser candidate. For one private record task you can [review generated changes](docs/products.md#review-record-changes) and build a separate candidate. An optional [local evaluator](docs/products.md#independent-record-checks) rebuilds that candidate, runs Chromium offline and reports the results. [Private previews](docs/products.md#try-a-verified-version) let you try the app with fictional data, back up entries and request a change. Accept a verified version to [download the source, tests and operating guide](docs/products.md#export-a-verified-product). Demo data disappears when the local services stop.

### Try the bill tracker example

> Help my parents track which bills they’ve paid.

1. Enter the sentence and choose **Save idea**. Add a short summary such as “Monthly tracker” and select **Save changes**.
2. Select **Favorable observation**, confirm data sharing and choose **Start discovery**. Read the findings, then switch to the demo reviewer, enter a reason and choose **Fund definition**.
3. Switch back to the operator. Open the prototype, simulate an interrupted save, retry and undo. Record a simulated pass and choose **Prepare technical plan**.
4. Review the tasks and tests. Switch to the reviewer to approve the planning handoff, then return to the operator to download both files.

Try **Conflicting observations** or **Existing option wins** to see how the recommendation changes. The [full walkthrough](docs/planning.md#walkthrough) covers review roles and [package verification](docs/planning.md#verify-an-idea-package).

### Try a working app

Enter “I lend tools to neighbors and want to see what’s overdue.” Save the idea, choose **Lend & return** in **Product Studio**, and confirm one active loan per item. Review the task and start discovery. As the demo reviewer, enter a reason and choose **Test the idea**. Switch back to the operator and choose **Open working preview**. [Try a loan, booking or task list](docs/planning.md#try-a-working-preview).

## What you can try today

| Goal | Where to start |
|---|---|
| Try an app | [Product Studio](docs/planning.md#define-a-task-in-product-studio) supports local lending, booking and task tracking with saved fictional records. |
| Clarify an original idea | [**Discovery** in the pilot](docs/ai.md#save-and-clarify-an-idea) saves a private conversation, compares evidence, and produces a reviewable planning package. The local pilot uses scripted examples. |
| Explore an idea | **Plan only** uses synthetic research and a checklist prototype. The favorable bill tracker scenario supports the complete planning handoff. |
| Plan a feature | [**Draft my plan** or **Detailed setup**](docs/planning.md#quick-plans) opens the planning workflow with editable acceptance criteria, 20 visible roles and human reviews. |
| Choose models and manage spend | [**AI settings**](docs/ai.md) supports Anthropic and OpenAI, automatic model selection, per-role overrides and spending limits in the separate pilot. |
| Check product trial results | [Verify signed evidence offline](docs/ai.md#verify-a-signed-creator-trial) before using aggregate scores. The local rehearsal uses fictional data and cannot authorize a release. |
| Test a repository change | The [engineering walkthrough](docs/engineering.md#local-walkthrough) tests a change to one CommonJS function in Docker. Branch creation and a draft pull request each require approval. |

The demo uses simulated AI responses and GitHub operations. Live services require separate configuration and authorization. Factorium does not yet generate or deploy an entire application from a note.

[Accounts](docs/accounts.md) · [GitHub integration](docs/github.md) · [Pilot operations](docs/operations.md) · [Developer documentation](docs/development.md)
