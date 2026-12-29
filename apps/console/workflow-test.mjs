import assert from "node:assert/strict";
import { join, resolve } from "node:path";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { createInterface } from "node:readline";

// Exercise clipboard calls without replacing the developer's clipboard.
export async function isolateClipboard(page) {
  await page.addInitScript(() => {
    window.writes = [];
    Object.defineProperty(navigator, "clipboard", {
      value: {
        writeText: async (text) => {
          if (window.blockCopy) throw new Error("blocked");
          window.writes.push(text);
        },
      },
    });
  });
  return async (name) => {
    const before = await page.evaluate(() => window.writes.length);
    const button = page.getByRole("button", {
      name: "Copy " + name,
      exact: true,
    });
    await button.click();
    await page.waitForFunction((n) => window.writes.length === n + 1, before);
    return page.evaluate(() => window.writes.at(-1));
  };
}

export async function workflowBrowser(browser, url) {
  const context = await browser.newContext({
    viewport: { width: 1320, height: 950 },
  });
  const page = await context.newPage();
  page.setDefaultTimeout(4200);
  const copied = await isolateClipboard(page);
  const moduleText =
    'export function view(s){return {title:"Counter",body:String(s.n||0),actions:["Add"]}}export function update(s,a){return {n:(s.n||0)+1}}';
  const stages = [
    "intake",
    "frontend",
    "worker",
    "automation",
    "review",
    "frontend",
    "worker",
    "automation",
    "review",
  ];
  const events = stages.map((stage, i) => ({
    stage,
    effect: "PRIVATE_FIXTURE_ID",
    sequence: i + 1,
    revision: i === 0 ? 0 : i < 5 ? 1 : 2,
    elapsed_ms: i * 1000,
    micros: stage === "frontend" ? 4500 : undefined,
  }));
  let starts = 0,
    dismissals = 0,
    count = 0,
    disconnect = false,
    state = "idle",
    cursor = 0,
    mode = "normal";
  let releaseStart;
  const blocked = new Promise((resolve) => {
    releaseStart = resolve;
  });
  const errors = [];
  page.on("pageerror", (e) => errors.push(String(e)));
  await context.route("**/api", async (route) => {
    const data = route.request().postDataJSON();
    const control = data.control;
    const send = (json) => route.fulfill({ json });
    if (data.action === "revisions") {
      assert.equal(data.query.op, "list");
      return send({ version: "", days: 7, rows: [] });
    }
    if (data.action === "status") {
      if (disconnect) return route.abort();
      if (mode === "restart")
        return route.fulfill({ status: 403, body: "Launch link expired" });
      let transitions = events.slice(0, count);
      if (mode === "intake") {
        const rejected = {
          ...events[0],
          problem: "brief_exclusions",
          guidance: "exclusions must have at most 8 entries.",
          inspectable: true,
        };
        transitions = [
          rejected,
          {
            ...(state === "sending" ? events[0] : rejected),
            sequence: 2,
            correction: true,
          },
        ];
      }
      if (mode === "size") {
        const failed = {
          ...events[1],
          problem: "candidate_size",
          guidance:
            "Source is 2200 UTF-8 bytes. Limit 2048. Reduce by at least 152 bytes.",
        };
        transitions = [
          events[0],
          failed,
          {
            ...(state === "sending" ? events[1] : failed),
            sequence: 3,
            resize: true,
          },
        ];
      }
      if (mode === "validation") {
        transitions = [
          events[0],
          events[1],
          {
            ...events[2],
            validation: true,
            problem: "json_stringify",
            guidance:
              "app.mjs line 1, column 44. JSON.stringify is unsupported.",
          },
          ...events
            .slice(5, count + 2)
            .map((e, i) => ({ ...e, sequence: i + 4 })),
        ];
      }
      if (mode === "unsent") {
        transitions[5] = {
          ...events[5],
          unsent: true,
          problem: "context_limit",
          guidance: "Request exceeds the limit.",
        };
      }
      if (mode === "reverse") transitions.reverse();
      if (mode === "duplicate") transitions.splice(2, 0, events[1]);
      if (mode === "gap") transitions.splice(1, 1);
      if (mode === "old") transitions = events.slice(0, 2);
      return send({
        worker: "unix:///var/run/docker.sock",
        model: "claude-sonnet-4-6",
        balance: { limit: 1000000, spent: 31000, held: 0, history: [] },
        workflow: {
          cursor: mode === "old" ? 1 : ++cursor,
          run: state === "idle" ? undefined : "local-" + starts,
          state,
          fixture: true,
          active: state === "sending",
          transitions,
          calls: count,
          call_limit: 13,
          repair_limit: 3,
          corrections: 0,
          correction_limit: 4,
          maximum: 926976,
          source_limit: 2048,
          size_retries: 0,
          run_spent: 31000,
          held: 0,
          available: 969000,
          seconds_left: 391,
          versions: count > 6 ? 2 : count > 2 ? 1 : 0,
          note: "Count taps",
          brief: {
            intent: "Count taps",
            assumptions: ["Use Add as the increment label."],
            examples: [],
          },
          verified: state === "verified" ? { revision: 2 } : undefined,
        },
      });
    }
    assert.equal(data.action, "workflow");
    if (control.kind === "preview")
      return send({
        run: "local-" + (starts + 1),
        id: "once",
        discovery: control.discovery,
        history_days: 7,
        calls: 13,
        source_limit: control.source_limit,
        repairs: 3,
        full_repairs: 2,
        correction_limit: control.correct ? 4 : 0,
        corrections_per_turn: control.correct ? 2 : 0,
        maximum: 926976,
        seconds: 600,
        expires_in: 300,
        retention_seconds: 900,
        base: control.base,
        note: control.note,
        scope: {
          tariff: { model: "claude-sonnet-4-6" },
          endpoint: "https://api.anthropic.com/v1/messages",
        },
        inputs: ["brief", "source", "check results", "QA and review findings"],
      });
    if (control.kind === "start") {
      starts++;
      state = "sending";
      count = 5;
      if (starts === 2) await blocked;
      return send({});
    }
    if (control.kind === "cancel") {
      if (starts === 0) {
        assert.equal(control.run, "local-1");
        dismissals++;
        return send({});
      }
      assert.equal(control.run, "local-2");
      state = "cancelled";
      return send({});
    }
    if (control.kind === "inspect_rejected") {
      assert.equal(control.run, "local-2");
      assert.equal(control.sequence, 2);
      return send({ answer: "<b>Private fixture</b>" });
    }
    if (control.kind === "inspect") {
      const rev = control.revision;
      return send({
        revision: rev,
        digest: "source-" + rev,
        source_limit: 2048,
        generated_bytes: rev === 1 ? 2150 : moduleText.length,
        source: rev === 1 ? "return 2" : moduleText,
        addressed: rev === 1 ? [] : ["review-1"],
        checks: {
          failed: rev === 1 ? ["AC1"] : [],
          observations: [rev === 1 ? "2" : "1"],
        },
        review: {
          verdict: rev === 1 ? "revise" : "pass",
          resolved: rev === 1 ? [] : ["review-1"],
          findings:
            rev === 1
              ? [
                  {
                    criterion: "AC1",
                    severity: "blocker",
                    location: "update",
                    fix: "Increment once <b>only</b>",
                    test: "Add once",
                    expected: ["Add", "Undo"],
                    observed: "2",
                    actions: ["Add"],
                  },
                ]
              : [],
        },
      });
    }
    throw Error("unexpected command " + control.kind);
  });
  const btn = (name, p = page) => p.getByRole("button", { name, exact: true });
  try {
    await page.goto(url);
    await btn("Run with agents").click();
    const idea =
      "Build a mood journal with Happy, Neutral and Sad buttons. Show individual totals and the last five moods, newest first. Start with zero entries and keep state in memory.";
    await page.getByLabel("Your idea", { exact: true }).fill(idea);
    assert(await page.getByLabel(/Correct malformed/).isChecked());
    assert(await page.getByLabel(/Include discovery/).isChecked());
    await page.getByLabel(/Include discovery/).uncheck();
    const size = page.getByLabel("Source limit");
    assert.equal(await size.inputValue(), "8192");
    await size.selectOption("2048");
    await btn("Review workflow").click();
    await page
      .getByRole("dialog")
      .getByText(/Closing.*tab/i)
      .waitFor();
    await page
      .getByRole("dialog")
      .getByText(/4 response corrections/)
      .waitFor();
    const approval = page.getByRole("dialog");
    await approval
      .getByRole("heading", { name: "What happens when you approve" })
      .waitFor();
    assert.equal(
      await approval
        .getByRole("list", { name: "Run limits" })
        .getByRole("listitem")
        .count(),
      4,
    );
    assert.equal(await approval.getByText(idea, { exact: true }).count(), 1);
    assert.match(await approval.innerText(), /\$0\.926976/);
    assert.match(await approval.innerText(), /2,048 bytes/);
    for (const [width, height] of [
      [1320, 950],
      [375, 740],
    ]) {
      await page.setViewportSize({ width, height });
      assert(await approval.evaluate((d) => d.scrollWidth <= d.clientWidth));
      if (process.env.SANDBOX_SCREENSHOTS)
        await approval.screenshot({
          path: join(
            process.env.SANDBOX_SCREENSHOTS,
            "approval-" + width + ".png",
          ),
        });
    }
    await approval.locator("summary").click();
    await approval.locator("pre").waitFor();
    assert(
      await approval
        .locator("pre")
        .evaluate((e) => e.scrollWidth <= e.clientWidth),
    );
    for (const name of ["Cancel", "Approve and start"]) {
      const bounds = await btn(name).boundingBox();
      assert(
        bounds.y >= 0 &&
          bounds.y + bounds.height <= 740 &&
          bounds.x >= 0 &&
          bounds.x + bounds.width <= 375,
      );
    }
    assert.equal(starts, 0);
    await approval.locator("summary").click();
    await page.setViewportSize({ width: 1320, height: 950 });
    await page.keyboard.press("Escape");
    await approval.waitFor({ state: "hidden" });
    const corrections = page.getByLabel(/Correct malformed/);
    await corrections.uncheck();
    await btn("Review workflow").click();
    await approval.getByText("Automatic corrections are off.").waitFor();
    await approval.getByText(/0 response corrections/).waitFor();
    await btn("Cancel").click();
    await approval.waitFor({ state: "hidden" });
    await corrections.check();
    await btn("Review workflow").click();
    await approval.getByText("Each correction is a paid call.").waitFor();
    assert.equal(dismissals, 2);
    assert.equal(starts, 0);
    await btn("Approve and start").click();
    await btn("Stop run").waitFor();
    await page
      .locator(".wf-status")
      .getByText("Use Add as the increment label.")
      .waitFor();
    const graph = page.getByRole("region", { name: "Agent map" });
    assert.equal(await graph.locator("[data-agent]").count(), 20);
    const tip = page.getByRole("tooltip");
    const frontend = graph.locator('[data-agent="frontend"]');
    await graph.scrollIntoViewIfNeeded();
    await frontend.hover();
    await tip
      .getByText(/Revision 1/)
      .first()
      .waitFor();
    assert.match(await tip.innerText(), /Frontend/);
    assert.match(await tip.innerText(), /0\.0045 recorded/);
    if (process.env.SANDBOX_SCREENSHOTS)
      await page
        .locator(".wf-scroll")
        .screenshot({ path: join(process.env.SANDBOX_SCREENSHOTS, "map.png") });
    await page.keyboard.press("Escape");
    await tip.waitFor({ state: "hidden" });
    await graph.locator('[data-agent="market"]').focus();
    assert.match(await tip.innerText(), /Idle/);
    assert.equal(await graph.locator("[data-checkpoint]").count(), 6);
    assert.equal(await graph.locator("[data-handoff]").count(), 4);
    await graph.locator('[data-agent="review"]').focus();
    assert.match(await tip.innerText(), /Usage pending/);
    await page.keyboard.press("Enter");
    await page.keyboard.press("Escape");
    await page.mouse.move(1, 1);
    await page
      .getByText("Increment once <b>only</b>", { exact: true })
      .waitFor();
    assert.equal(
      await page.locator("b").getByText("only", { exact: true }).count(),
      0,
    );
    if (process.env.SANDBOX_SCREENSHOTS)
      await page.screenshot({
        path: join(process.env.SANDBOX_SCREENSHOTS, "handoffs.png"),
        fullPage: true,
      });
    const log = await copied("handoff history");
    assert.equal(JSON.parse(log).length, 5);
    assert.doesNotMatch(log, /PRIVATE_FIXTURE_ID|local-1|127\.0\.0\.1/);
    assert.equal(await copied("revision 1 source"), "return 2");
    assert.match(
      await page.locator(".wf-source").innerText(),
      /8 of 2,048 bytes/,
    );
    assert.match(
      await page.locator(".wf-source").innerText(),
      /Compacted from 2,150 bytes/,
    );
    assert.match(
      await page.locator(".wf-finding").innerText(),
      /Expected buttons.*Add, Undo/,
    );
    assert.deepEqual(
      JSON.parse(await copied("code review")).findings[0].expected,
      ["Add", "Undo"],
    );
    assert.match(await copied("code review"), /Increment once <b>only<\/b>/);
    assert.deepEqual(JSON.parse(await copied("check results")), {
      failed: ["AC1"],
      observations: ["2"],
    });
    await page.getByText("Idea and acceptance examples").click();
    assert.equal(JSON.parse(await copied("intake brief")).intent, "Count taps");
    await page.emulateMedia({ reducedMotion: "reduce" });
    assert.equal(
      await graph
        .locator(".wf-move")
        .evaluate((e) => getComputedStyle(e).animationName),
      "none",
    );
    await page.reload();
    await btn("Stop run").waitFor();
    const tab = await context.newPage();
    await tab.goto(url);
    await btn("Stop run", tab).waitFor({ timeout: 4000 });
    const history = page.locator("[data-event]");
    for (const test of ["duplicate", "reverse", "old", "gap"]) {
      mode = test;
      await page.waitForTimeout(1050);
      assert.equal(await history.count(), 5);
      assert.equal(
        await graph.locator("[data-current=true]").getAttribute("data-agent"),
        "review",
      );
      assert.equal(
        await page.locator(".wf-source pre").textContent(),
        "return 2",
      );
      assert.match(await page.locator(".wf-stats").innerText(), /\$0.031/);
      assert.match(
        await page.locator(".wf-finding").innerText(),
        /Increment once/,
      );
    }
    mode = "normal";
    disconnect = true;
    await page
      .getByText(/Connection lost/)
      .first()
      .waitFor();
    disconnect = false;
    count = 9;
    state = "verified";
    await btn("Try revision 2").waitFor();
    assert.equal(await history.count(), 9);
    await btn("Show original").waitFor();
    assert.match(
      await page.locator(".wf-source pre").innerText(),
      /\n  return/,
    );
    if (process.env.SANDBOX_SCREENSHOTS)
      await page.locator(".wf-source").screenshot({
        path: join(process.env.SANDBOX_SCREENSHOTS, "revision-copy.png"),
      });
    assert.equal(await copied("revision 2 source"), moduleText);
    await page
      .getByRole("status")
      .filter({ hasText: "Copied revision 2 source" })
      .waitFor({ state: "attached" });
    await btn("Show original").click();
    assert.equal(
      await page.locator(".wf-source pre").textContent(),
      moduleText,
    );
    await btn("Show formatted").click();
    await btn("Compare revisions").click();
    assert.equal(await copied("revision 1 source"), "return 2");
    assert.match(
      await page.locator(".wf-source").innerText(),
      /135 of 2,048 bytes/,
    );
    assert.doesNotMatch(
      await page.locator(".wf-source").innerText(),
      /Compacted from/,
    );
    assert.equal(await copied("revision 2 source"), moduleText);
    await page.getByText("return 2", { exact: true }).first().waitFor();
    await btn("Zoom in").click();
    await btn("Zoom out").click();
    await page.emulateMedia({ reducedMotion: "reduce" });
    await page.setViewportSize({ width: 375, height: 812 });
    assert(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= innerWidth,
      ),
    );
    if (process.env.SANDBOX_SCREENSHOTS)
      await page.screenshot({
        path: join(process.env.SANDBOX_SCREENSHOTS, "handoffs-phone.png"),
        fullPage: true,
      });
    await graph.locator('[data-agent="review"]').click();
    await graph.locator('[data-agent="automation"]').hover();
    await page.keyboard.press("Escape");
    assert.equal(
      await graph.locator('[data-agent="review"]').getAttribute("aria-pressed"),
      "true",
    );
    await btn("Follow run").click();
    await page.getByLabel("Select revision").selectOption("1");
    await btn("Use revision 1 as base").click();
    assert(
      await page
        .getByLabel("Your idea", { exact: true })
        .evaluate((el) => document.activeElement === el),
    );
    mode = "restart";
    await page.getByText(/server restarted/).waitFor();
    assert(await btn("Review workflow").isDisabled());
    await tab.reload();
    await tab.getByText("Launch link expired").waitFor({ timeout: 4000 });
    assert.equal(await tab.locator("[data-event]").count(), 0);
    assert.equal(starts, 1);
    // Stop must work independently of the outstanding long-running start.
    mode = "normal";
    await page.getByText(/server restarted/).waitFor({ state: "hidden" });
    await page
      .getByLabel("Your idea", { exact: true })
      .fill("Count taps again");
    await btn("Review workflow").click();
    await btn("Approve and start").click();
    await page.locator('[data-current=true][data-agent="review"]').waitFor();
    await btn("Stop run").click();
    await page.getByText(/Stopped. In-flight/).waitFor();
    assert.equal(starts, 2);
    releaseStart();
    mode = "intake";
    count = 2;
    state = "sending";
    await page.reload();
    const intake = graph.locator('[data-agent="intake"]');
    await intake.getByText("Correcting reply").waitFor();
    state = "correction_limit";
    await intake.getByText("Reply rejected").waitFor();
    assert.equal(
      await graph.locator('[data-handoff="intake/intake"]').count(),
      0,
    );
    await page.setViewportSize({ width: 1320, height: 950 });
    assert.match(await copied("workflow outcome"), /correction_limit/);
    await intake.focus();
    await tip.getByText(/exclusions must have/).waitFor();
    await intake.click();
    if (process.env.SANDBOX_SCREENSHOTS) {
      await graph.scrollIntoViewIfNeeded();
      await page.locator(".wf-map").screenshot({
        path: join(process.env.SANDBOX_SCREENSHOTS, "reply-rejected.png"),
      });
    }
    await page
      .locator(".wf-detail")
      .getByText(/exclusions must have/)
      .first()
      .waitFor();
    assert.equal(await page.getByText(/Private fixture/).count(), 0);
    assert.equal(await btn("Copy rejected reply 2").count(), 0);
    assert.match(await copied("validation issue 2"), /exclusions must have/);
    await btn("Inspect rejected reply 2").click();
    assert.equal(await copied("rejected reply 2"), "<b>Private fixture</b>");
    await page.getByText("<b>Private fixture</b>", { exact: true }).waitFor();
    assert.equal(
      await page.locator("b").getByText("Private fixture").count(),
      0,
    );
    await btn("Hide reply 2").click();
    assert.equal(await page.getByText(/Private fixture/).count(), 0);
    assert.equal(starts, 2);
    mode = "size";
    count = 3;
    state = "sending";
    await page.reload();
    await frontend.getByText("Shortening code").waitFor();
    assert.match(
      await page.locator(".wf-stats").innerText(),
      /Repairs\s*0 \/ 3/,
    );
    state = "source_limit";
    await frontend.getByText("Source too large").waitFor();
    await page
      .locator(".wf-status")
      .getByText(/152 bytes/)
      .waitFor();
    mode = "validation";
    count = 4;
    state = "sending";
    await page.reload();
    const localChecks = graph.locator('[data-stage="worker"]');
    await localChecks.getByText("Code rejected").waitFor();
    await graph
      .locator('[data-agent="frontend"]')
      .getByText("Repairing code")
      .waitFor();
    await localChecks.focus();
    await tip.getByText(/JSON.stringify is unsupported/).waitFor();
    await page.keyboard.press("Escape");
    if (process.env.SANDBOX_SCREENSHOTS) {
      await page.locator(".wf-map").screenshot({
        path: join(process.env.SANDBOX_SCREENSHOTS, "repair.png"),
      });
    }
    count = 7;
    state = "verified";
    await localChecks.getByText("Revalidated").waitFor();
    mode = "unsent";
    count = 6;
    state = "context_limit";
    await page.reload();
    await frontend.getByText("Not sent").waitFor();
    assert.match(
      await page.locator(".wf-stats").innerText(),
      /Repairs\s*0 \/ 3/,
    );
    assert.deepEqual(errors, []);
  } finally {
    releaseStart();
    await context.close();
  }
}

// Synthetic API data exercises creator controls without a key, images or Docker.
export async function discoveryBrowser(browser, url) {
  const page = await browser.newPage({
    viewport: { width: 1280, height: 860 },
  });
  page.setDefaultTimeout(5500);
  const errors = [];
  page.on("pageerror", (e) => errors.push(String(e)));
  const calls = [];
  const question = {
    topic: "frequency",
    question: "How many visits per day?",
    recommendation: "Keep every visit",
    consequence: "Compare visits on one day.",
    alternative: "One daily entry",
    tradeoff: "Replace the earlier note.",
  };
  const brief = {
    title: "Garden diary",
    scope: "Capture changes in a garden.",
    assumptions: ["One gardener."],
    examples: [{ id: "AC1", action: "Add a visit", expected: "See it first." }],
    questions: [question],
  };
  const sketch = {
    title: "Garden diary",
    action: "Add visit",
    accent: "green",
    layout: "list",
    reason: "Compare recent visits.",
    fields: [
      { label: "Plant", sample: "Basil", kind: "text" },
      { label: "Note", sample: "Leaves", kind: "text" },
    ],
    empty: "Start your garden.",
    loading: "Loading visits…",
    populated: "Recent visits",
    error: "Could not load visits.",
  };
  let model = "claude-sonnet-4-6";
  let cursor = 0;
  let run = { origin: "loopback_fixture", state: "idle" };
  await page.route("**/api", async (route) => {
    const data = route.request().postDataJSON();
    const c = data.control;
    if (data.action === "status")
      return route.fulfill({
        json: {
          worker: "local",
          balance: { limit: 1000000, spent: 0, held: 0 },
          model,
          app_run: { ...run, cursor: ++cursor },
        },
      });
    if (data.action !== "app_run") return route.fulfill({ json: { rows: [] } });
    calls.push(c);
    if (c.op === "build_proposal")
      return route.fulfill({
        json: {
          ...c,
          from_proposal: true,
          scope: "verify",
          calls: 4,
          maximum: 242688,
          shortfall: 1,
          seconds: 600,
          retention_days: 7,
          expires: Math.floor(Date.now() / 1000) + 300,
        },
      });
    if (c.op === "preview")
      return route.fulfill({
        json: {
          ...c,
          id: "quote",
          run: "garden",
          revision: 0,
          maximum: 364032,
          real_cost: 0,
          shortfall: 0,
          calls: 6,
          seconds: 600,
          retention_days: 7,
          endpoint: "loopback",
          body: { model: "fixture" },
          disclosure: "Fixed replies only.",
        },
      });
    if (c.op === "start")
      run = {
        ...run,
        run: "garden",
        note: "Garden diary",
        revision: 10,
        decision: "question",
        state: "awaiting_input",
        gate: "clarification",
        brief,
        calls: 5,
        spent: 16500,
        prior: {},
        feedback: [],
      };
    if (c.op === "decide")
      run = {
        ...run,
        gate: "proposal",
        revision: 11,
        decision: "design",
        state: "awaiting_approval",
        answer: { frequency: "Keep every visit" },
        sketch,
      };
    if (c.op === "revise")
      run = {
        ...run,
        revision: 12,
        state: "paused",
        decision: null,
        sketch: null,
        reason: "revision_needs_quote",
      };
    if (c.op === "stop")
      run = { ...run, state: "stopped", reason: "creator", revision: 13 };
    return route.fulfill({ json: run });
  });
  const btn = (name) => page.getByRole("button", { name, exact: true });
  try {
    await page.goto(url);
    await page.getByRole("heading", { name: "Build an app" }).waitFor();
    assert.equal(
      await page.getByLabel("Work to approve").inputValue(),
      "verify",
    );
    await page.getByLabel("Work to approve").selectOption("proposal");
    await btn("Review cost").click();
    await btn("Start rehearsal").click();
    assert.equal(calls[0].autonomy, "collaborative");
    assert.equal(calls[1].quote, "quote");
    await page.getByText(question.consequence, { exact: true }).waitFor();
    await btn("Go to decision").click();
    assert(
      await page
        .locator("#build-decision")
        .evaluate((e) => e === document.activeElement),
    );
    await btn("Other").click();
    await page.getByLabel("Your answer").fill("Keep two");
    await btn("Use your recommendation").click();
    await btn("Confirm answers").click();
    await page.getByRole("heading", { name: "Interactive sketch" }).waitFor();
    assert.deepEqual(JSON.parse(calls[2].choice.answer), ["Keep every visit"]);
    assert.equal(calls[2].decision, "question");
    for (const [label, copy] of [
      ["Empty", sketch.empty],
      ["Loading", sketch.loading],
      ["Error", sketch.error],
      ["Populated", sketch.populated],
    ]) {
      await btn(label).click();
      await page.getByText(copy, { exact: true }).waitFor();
    }
    await page.setViewportSize({ width: 375, height: 810 });
    assert(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= innerWidth,
      ),
    );
    await btn("Revise").click();
    await page.getByLabel("What should change?").fill("Include a date");
    await btn("Save revision").click();
    await btn("Review continuation").waitFor();
    assert.equal(calls.at(-1).feedback, "Include a date");
    assert.equal(calls.at(-1).decision, "design");
    assert.equal(await btn("Approve proposal").count(), 0);
    await btn("Stop").click();
    await page.getByText("Stopped", { exact: true }).waitFor();
    run = {
      ...run,
      revision: 14,
      state: "failed",
      reason: "local_checks_failed",
      gate: null,
    };
    const failed = page.locator('.build-node[data-stage="local_checks"]');
    await failed.getByText("Error").waitFor();
    await failed.click();
    await page.locator(".build-proof [role=alert]").waitFor();
    model = null;
    run = {
      ...run,
      origin: "anthropic",
      revision: 15,
      state: "blocked",
      scope: "proposal",
      reason: "proposal_complete",
      sketch,
      calls: 9,
      call_ceiling: 60672,
      proposal_build: { calls: 4, capacity: 4 },
    };
    const build = btn("Build this version");
    await page.getByText("Connect above to review the cost.").waitFor();
    assert(await build.isDisabled());
    model = "claude-sonnet-4-6";
    await build.click();
    await page.getByText(/Short by .*0.000001/).waitFor();
    assert.equal(await btn("Approve and send").count(), 0);
    assert.equal(calls.at(-1).op, "build_proposal");
    await btn("Cancel").click();
    run = {
      ...run,
      revision: 16,
      calls: 10,
      proposal_build: { calls: 4, capacity: 3 },
    };
    await page.getByText(/13-call limit/).waitFor();
    assert(await build.isDisabled());
    assert.deepEqual(errors, []);
    console.log(
      "PASS discovery, sketch edits, stop and proposal funding limits",
    );
  } finally {
    await page.close();
  }
}

// Optional real Rust + browser journey. Use only the test launcher and its own ledger.
export async function discoveryJourney(browser, dir) {
  for (const mode of [
    "collaborative",
    "reopen",
    "verified",
    "supervised",
    "fully_autonomous",
  ]) {
    const proc = spawn(
      resolve("../../target/debug/examples/developer_sandbox"),
      ["--app-run-fixture"],
      {
        cwd: dir,
        env: { PATH: process.env.PATH, HOME: process.env.HOME },
        stdio: ["ignore", "pipe", "inherit"],
      },
    );
    const page = await browser.newPage({
      viewport: { width: 1280, height: 910 },
    });
    page.setDefaultTimeout(30000);
    const btn = (name) => page.getByRole("button", { name, exact: true });
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    try {
      const [line] = await once(
        createInterface({ input: proc.stdout }),
        "line",
        { signal: AbortSignal.timeout(10000) },
      );
      await page.goto(line.split(" ").at(-1));
      await page.getByRole("heading", { name: "Build an app" }).waitFor();
      if (mode !== "collaborative") {
        await btn("Reconnect rehearsal").click();
        await btn("Disconnect").waitFor();
      }
      if (mode === "verified") {
        let lastStep;
        page.on("response", async (response) => {
          if (response.request().resourceType() !== "fetch") return;
          const run = (await response.json().catch(() => null))?.app_run;
          if (!run) return;
          const step = [run.state, run.gate, run.reason, run.calls].join(" ");
          if (step !== lastStep) console.log("Fixture", step);
          lastStep = step;
        });
        await btn("New draft").click();
        await page.getByRole("button", { name: /Supervised/ }).click();
        await page.getByLabel("Work to approve").selectOption("verify");
        await btn("Review cost").click();
        await btn("Start rehearsal").click();
        await btn("Approve requirements").click();
        await btn("Approve design").click();
        await btn("Approve build contract").click();
        await btn("Release to preview").waitFor({ timeout: 250000 });
        assert.equal(await btn("Start preview").count(), 0);
        await page.getByText("Local checks passed").waitFor();
        await btn("Release to preview").click();
        await btn("Start preview").click();
        const link = page.getByRole("link", { name: /Open app/ });
        await link.waitFor({ timeout: 160000 });
        const app = await browser.newPage();
        try {
          await app.goto(await link.getAttribute("href"));
          assert.equal(await app.locator(".record").count(), 0);
          await app.getByLabel("Plant", { exact: true }).fill("Primrose");
          await app
            .getByLabel("Observation", { exact: true })
            .fill("Yellow flowers");
          await app.getByRole("button", { name: "Add visit" }).click();
          await app.locator(".record").waitFor();
          await btn("Accept this version").click();
          await page.getByText("Accepted", { exact: true }).waitFor();
          await btn("Close preview").click();
          await page
            .locator("summary")
            .filter({ hasText: /Project / })
            .first()
            .click();
          await page
            .getByLabel("Request a change")
            .fill("Keep the garden diary and change the layout to a grid.");
          await btn("Review change cost").click();
          await btn("Start rehearsal").click();
          await btn("Build this version").click();
          await btn("Start preview").waitFor({ timeout: 250000 });
          await btn("Start preview").click();
          await link.waitFor({ timeout: 160000 });
          await app.goto(await link.getAttribute("href"));
          await app.locator(".cards .record").getByText("Primrose").waitFor();
          await btn("Accept this version").click();
          await page.getByText("Accepted", { exact: true }).waitFor();
          await btn("Close preview").click();
          await page
            .locator("summary")
            .filter({ hasText: /Project / })
            .first()
            .click();
          await btn("Restore previous version").click();
          await page.getByText(/Previous version restored/).waitFor();
          await btn("Disconnect").click();
          const project = page
            .locator("summary")
            .filter({ hasText: /Project / })
            .first();
          if (!(await btn("Reopen app").isVisible())) await project.click();
          await btn("Reopen app").click();
          await link.waitFor({ timeout: 160000 });
          await app.goto(await link.getAttribute("href"));
          await app.locator(".list .record").getByText("Primrose").waitFor();
          await btn("Close preview").click();
          await page.getByText("Accepted apps", { exact: true }).waitFor();
        } finally {
          await app.close();
        }
        assert.deepEqual(errors, []);
        continue;
      }
      if (mode === "reopen") {
        await btn("Review continuation").click();
        await btn("Return to review").click();
        await btn("Approve proposal").click();
      } else {
        if (mode !== "collaborative") {
          await btn("New draft").click();
          await page
            .getByRole("button", {
              name: mode === "supervised" ? /Supervised/ : /Fully autonomous/,
            })
            .click();
        }
        await page
          .getByLabel("Work to approve")
          .selectOption(mode === "supervised" ? "build" : "proposal");
        await btn("Review cost").click();
        await btn("Start rehearsal").click();
        if (mode === "supervised") await btn("Approve requirements").click();
        await page
          .getByRole("heading", { name: "Interactive sketch" })
          .waitFor();
        if (mode === "collaborative") {
          await btn("Approve proposal").waitFor();
          await page.setViewportSize({ width: 375, height: 812 });
          assert(
            await page.evaluate(
              () => document.documentElement.scrollWidth <= innerWidth,
            ),
          );
          await btn("Empty").click();
          await btn("Add visit").click();
          await page.getByText("Recent visits", { exact: true }).waitFor();
          assert.deepEqual(errors, []);
          continue;
        }
        if (mode === "supervised") {
          await btn("Approve design").click();
          await btn("Approve build contract").click();
          await page.getByText("Source generated", { exact: true }).waitFor();
          await page.getByText("Generated files", { exact: true }).click();
          await page.getByText(/candidates\/apps/).waitFor();
          await page.setViewportSize({ width: 375, height: 812 });
          assert(
            await page.evaluate(
              () => document.documentElement.scrollWidth <= innerWidth,
            ),
          );
          assert.deepEqual(errors, []);
          continue;
        }
      }
      await page.getByText("Proposal complete", { exact: true }).waitFor();
      await btn("Revise sketch").waitFor();
      assert.deepEqual(errors, []);
    } finally {
      await page.close();
      proc.kill("SIGTERM");
      if (proc.exitCode === null && proc.signalCode === null)
        await once(proc, "exit");
    }
  }
  console.log("PASS offline proposal, restart, sketch and all autonomy levels");
}

export async function adaptiveMap(browser, url) {
  const page = await browser.newPage({
    viewport: { width: 1280, height: 920 },
    reducedMotion: "reduce",
  });
  page.setDefaultTimeout(5000);
  let mutations = 0,
    cursor = 5;
  const run = {
    origin: "loopback_fixture",
    adaptive_enabled: true,
    run: "example",
    state: "failed",
    reason: "invalid_reply",
    revision: 12,
    calls: 12,
    spent: 8000,
    scope: "verify",
    autonomy: "collaborative",
    feedback: [],
    note: "Garden",
    recoverable: true,
    recovery: { calls_left: 1, calls_needed: 2, allowed: false },
    turns: [
      {
        role: "automation",
        time: 1,
        valid: false,
        issue: { field: "expected", reason: "No change" },
        strategy: "field",
      },
    ],
    route: {
      base: 0,
      options: {},
      outputs: {
        lead: {
          summary: "Use a local collection",
          steps: ["AC1 Save a record"],
          decision: "proceed",
        },
      },
      plan: {
        digest: "abc",
        roles: {
          lead: { selected: true, reason: "Plan" },
          integration: { selected: true, reason: "Separate assignment" },
          automation: { selected: true, reason: "Candidate review" },
          review: { selected: true, reason: "Independent review" },
        },
        nodes: {
          lead: { role: "lead", after: [], phase: 8 },
          integration: { role: "integration", after: ["lead"], phase: 9 },
          automation: { role: "automation", after: ["lead"], phase: 11 },
          review: { role: "review", after: [], phase: 11 },
        },
      },
      state: {
        done: { lead: "plan", integration: "independent" },
        events: [
          {
            task: "lead",
            at: 1,
            state: "complete",
            reference: "plan",
            micros: 0,
          },
          {
            task: "automation",
            at: 4,
            state: "claimed",
            reference: "qa1",
            micros: 0,
          },
          {
            task: "automation",
            at: 12,
            state: "invalid",
            reference: "failed",
            micros: 8000,
          },
        ],
      },
    },
  };
  await page.route("**/api", (route) => {
    const data = route.request().postDataJSON();
    if (data.action !== "status") {
      mutations++;
      return route.fulfill({ json: {} });
    }
    return route.fulfill({
      json: {
        worker: "local",
        balance: { limit: 1000000, spent: 8000, held: 0 },
        model: "claude-sonnet-4-6",
        app_run:
          cursor++ === 5
            ? { ...run, cursor: 5 }
            : { ...run, state: "running", cursor: 3 },
      },
    });
  });
  try {
    await page.goto(url);
    const map = page.locator(".specialist-map");
    await map.waitFor();
    assert.equal(await map.locator("[data-agent]").count(), 20);
    assert.equal(await map.locator('[data-agent="integration"]').count(), 1);
    await page.getByText(/2 calls needed, 1 left/).waitFor();
    assert.equal(await page.getByText("Review recovery cost").count(), 0);
    await map.locator('[data-agent="automation"]').press("Enter");
    assert.equal(
      await map
        .locator('[data-handoff="integration-automation"]')
        .getAttribute("class"),
      "sm-out",
    );
    assert.match(await map.locator(".sm-proof").innerText(), /8s in service/);
    assert.match(await map.locator(".sm-proof").innerText(), /3s waiting/);
    await map.locator('[data-agent="lead"]').press("Enter");
    await map.getByText("AC1 Save a record", { exact: true }).waitFor();
    await map.getByRole("button", { name: /Copy .* evidence/ }).waitFor();
    await map.locator('[data-agent="automation"]').press("Enter");
    await map
      .getByText(/No change/)
      .first()
      .waitFor();
    await map.locator('[data-agent="review"]').hover();
    assert.match(
      await map.locator('[data-agent="automation"]').innerText(),
      /Invalid/,
    );
    assert.match(
      await map.locator('[data-agent="review"]').innerText(),
      /Blocked/,
    );
    for (const width of [320, 375]) {
      await page.setViewportSize({ width, height: 800 });
      assert(
        await page.evaluate(
          () => document.documentElement.scrollWidth <= innerWidth,
        ),
      );
    }
    await page.getByText(/Only the flagged field will be requested/).waitFor();
    assert.equal(mutations, 0);
    run.can_recheck = true;
    run.turns = [
      { role: "design", issue: { field: "reason", reason: "Too long" } },
    ];
    run.recovery.allowed = true;
    cursor = 5;
    await page.reload();
    const local = page.getByRole("button", {
      name: "Recheck saved design locally",
    });
    await local.waitFor();
    assert.equal(await page.getByText("Review recovery cost").count(), 0);
    const sent = page.waitForRequest(
      (req) =>
        req.url().endsWith("/api") && req.postDataJSON().action === "app_run",
    );
    await local.click();
    const request = (await sent).postDataJSON();
    assert.equal(request.control.op, "recheck_design");
    assert.equal(request.control.revision, 12);
    run.can_recheck = false;
    run.recoverable = false;
    run.state = "awaiting_approval";
    run.turns[0].strategy = "rechecked";
    run.turns[0].adjustments = ["reason shortened"];
    cursor = 5;
    await page.reload();
    await page.getByText(/passed a local recheck/).waitFor();
    await page.getByText(/Local formatting · reason shortened/).waitFor();
    assert.equal(await local.count(), 0);
    assert.equal(mutations, 1);
  } finally {
    await page.close();
  }
}
