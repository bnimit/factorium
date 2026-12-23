# Factorium · Visual multi-agent software factory

[![Factorium build](https://github.com/bnimit/factorium/actions/workflows/build.yml/badge.svg?branch=main)](https://github.com/bnimit/factorium/actions/workflows/build.yml)

Turn a rough idea into a working local preview or a first release plan you can review with your team. Factorium shows what each agent found, which features made the cut, and what still needs a human decision.

**v0.1 · Local preview** · [Try the demo](#quick-start) · [How it works](#operating-model) · [Explore the engineering pilot](docs/engineering.md)

![Factorium showing a QA failure returning to the backend engineer on a map of 20 agent roles](design/factorium-replay.png)

*The offline replay shows a failed QA check going back to the backend engineer for repair.*

## Operating model

Start in **Ideas** with one sentence. You can save a private draft without a repository or API key. When you choose **Start discovery**, the local demo compares sample evidence and shows where it conflicts. A reviewer decides whether to keep the current solution, investigate further or explore a first release.

```mermaid
flowchart TD
    A[Save a private idea] --> B[Clarify the audience and goal]
    A --> S[Choose a Product Studio task]
    S --> T[Confirm rules and expected results]
    T --> U{Discovery and independent review}
    U -->|Limited experiment or funded definition| V[Run a local app with fictional data]
    V --> W[Edit, compare and run behavior checks]
    W -->|Revise or restore| V
    W -->|Experiment| X[Save unreviewed draft]
    W -->|Funded and passing| Y{Independent handoff review}
    Y -->|Request changes| V
    Y -->|Approve| K
    X --> Z[Replay as unreviewed local copy]
    K -->|Studio JSON| Z
    W -->|Reopen discovery| T
    U -->|Investigate| F
    U -->|Keep or stop| E
    B -->|Start discovery| C[Review alternatives, user evidence and feasibility]
    C --> D{What does the evidence support?}
    D -->|Keep or stop| E[Record the decision]
    D -->|Investigate| F[Collect missing evidence]
    F --> B
    D -->|Fund a first release plan| G[Try a clickable prototype]
    G --> H{Can the user complete the task?}
    H -->|Revise| G
    H -->|Proceed| I[Review scope, estimates and planned tests]
    I --> J{Ready for handoff?}
    J -->|Revise| I
    J -->|Approve| K[Download Markdown and JSON]
```

**Product Studio** runs a private local preview. [Compare layouts, run behavior checks and replay a handoff](docs/planning.md#change-a-working-preview). Reopening discovery clears its sample records. The planning workflow ends at the handoff. The package includes the product brief, evidence, prioritized features, technical tasks, acceptance checks and review history. You can also export an unreviewed draft. Neither export spends money or starts a build.

## Quick start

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
| Explore an idea | **Plan only** uses synthetic research and a checklist prototype. The favorable bill tracker scenario supports the complete planning handoff. |
| Plan a feature | [**Draft my plan** or **Detailed setup**](docs/planning.md#quick-plans) opens the planning workflow with editable acceptance criteria, 20 visible roles and human reviews. |
| Choose models and manage spend | [**AI settings**](docs/ai.md) supports Anthropic and OpenAI, automatic model selection, per-role overrides and spending limits in the separate pilot. |
| Test a repository change | The [engineering walkthrough](docs/engineering.md#local-walkthrough) tests a change to one CommonJS function in Docker. Branch creation and a draft pull request each require approval. |

For open-ended ideas, try the optional [private discovery editor](docs/planning.md#private-discovery) and the separate [AI request review](docs/ai.md#review-one-discovery-request). The demo uses simulated AI responses and GitHub operations. Live services require separate configuration and authorization. Factorium does not yet generate or deploy an entire application from a note.

[Accounts](docs/accounts.md) · [GitHub integration](docs/github.md) · [Pilot operations](docs/operations.md) · [Developer documentation](docs/development.md)
