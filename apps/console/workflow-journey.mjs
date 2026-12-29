// Only the Rust integration test creates this isolated session and loopback provider.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { chromium } from "playwright-core";
import { mkdtempSync, rmSync, symlinkSync } from "node:fs";
import { tmpdir } from "node:os";
import { resolve, join } from "node:path";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { createInterface } from "node:readline";
async function appJourney(browser, proposalOnly = false, adaptive = false) {
  const dir = mkdtempSync(join(tmpdir(), "factorium-journey-"));
  for (const name of ["apps", "tools", "fixtures", "config"])
    symlinkSync(resolve("../..", name), join(dir, name));
  const proc = spawn(
    resolve("../../target/debug/examples/developer_sandbox"),
    [adaptive ? "--adaptive-fixture" : "--app-run-fixture"],
    {
      cwd: dir,
      env: { PATH: process.env.PATH, HOME: process.env.HOME },
      stdio: ["ignore", "pipe", "inherit"],
    },
  );
  const page = await browser.newPage({ reducedMotion: "reduce" });
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.setDefaultTimeout(16000);
  const button = (name) => page.getByRole("button", { name, exact: true });
  const projects = new Set();
  let last;
  page.on("response", async (res) => {
    if (res.request().resourceType() !== "fetch") return;
    const r = (await res.json().catch(() => null))?.app_run;
    if (r && (!last || last.cursor < r.cursor)) last = r;
  });
  try {
    const [line] = await once(createInterface({ input: proc.stdout }), "line", {
      signal: AbortSignal.timeout(10000),
    });
    await page.goto(line.split(" ").at(-1));
    await page.getByRole("heading", { name: "Build an app" }).waitFor();
    if (process.env.SANDBOX_SCREENSHOTS)
      await page.screenshot({
        path: join(process.env.SANDBOX_SCREENSHOTS, "draft.png"),
        fullPage: true,
      });
    for (const [mode, gates] of [
      ["Collaborative", ["Build this version"]],
      ["Fully autonomous", []],
      [
        "Supervised",
        [
          "Approve requirements",
          "Approve design",
          "Approve build contract",
          "Release to preview",
        ],
      ],
    ]) {
      if (proposalOnly && mode !== "Collaborative") continue;
      if (projects.size) await button("New draft").click();
      assert.equal(
        await page.getByLabel("Your idea").inputValue(),
        "Keep a fictional garden diary",
      );
      assert.equal(
        await page.getByLabel("Work to approve").inputValue(),
        adaptive ? "proposal" : "verify",
      );
      const level = page.getByRole("button", { name: new RegExp(mode) });
      if (mode === "Collaborative")
        assert.equal(await level.getAttribute("aria-pressed"), "true");
      else await level.click();
      const correction = page.getByRole("checkbox", {
        name: /Allow one response correction/,
      });
      assert.equal(await correction.isChecked(), false);
      if (proposalOnly)
        await page.getByLabel("Work to approve").selectOption("proposal");
      else if (mode === "Collaborative") await correction.check();
      await button("Review cost").click();
      if (!proposalOnly && mode === "Collaborative")
        await page.getByText(/11 calls at most/).waitFor();
      await button("Start rehearsal").click();
      if (proposalOnly) {
        await button("Approve proposal").click();
        await page
          .getByText("Proposal complete", { exact: true })
          .first()
          .waitFor();
        const prior = last;
        assert.equal(prior.calls, 6);
        await page.reload();
        const proceed = button("Build this version");
        await proceed.waitFor();
        await page.getByText("Needs approval", { exact: true }).waitFor();
        assert.equal(
          await page.getByText(/0 left|ends before engineering/).count(),
          0,
        );
        const next = page.getByRole("region", { name: "Next step" });
        assert.equal(
          await next
            .getByRole("button", { name: "Build this version" })
            .count(),
          1,
        );
        assert.ok(
          (await proceed.boundingBox()).y <
            (await page.locator(".build-map").boundingBox()).y,
        );
        if (process.env.SANDBOX_SCREENSHOTS)
          await page.screenshot({
            path: join(process.env.SANDBOX_SCREENSHOTS, "proposal.png"),
          });
        await page.setViewportSize({ width: 375, height: 812 });
        assert.ok(
          await page.evaluate(
            () => document.documentElement.scrollWidth <= innerWidth,
          ),
        );
        if (process.env.SANDBOX_SCREENSHOTS)
          await page.screenshot({
            path: join(process.env.SANDBOX_SCREENSHOTS, "proposal-phone.png"),
          });
        await proceed.press("Enter");
        const quote = page.locator(".plan-quote");
        await quote
          .getByText(
            adaptive
              ? /9 calls at most.*0.546048/
              : /4 calls at most.*0.242688/,
          )
          .waitFor();
        assert.ok(
          await page.evaluate(
            () => document.documentElement.scrollWidth <= innerWidth,
          ),
        );
        await button("Cancel").click();
        await proceed.waitFor();
        assert.equal(last.calls, 6);
        assert.equal(last.revision, prior.revision);
        await page.setViewportSize({ width: 1280, height: 900 });
        await proceed.click();
        await button("Start rehearsal").click();
        await button("Start preview").waitFor({ timeout: 290000 });
        assert.equal(last.run, prior.run);
        assert.equal(last.project, prior.project);
        assert.deepEqual(last.sketch, prior.sketch);
        assert.deepEqual(last.brief, prior.brief);
        assert.deepEqual(
          last.turns.slice(6).map((t) => t.role),
          adaptive
            ? [
                "lead",
                "qa",
                "frontend",
                "backend",
                "integration",
                "automation",
                "review",
                "docs",
                "uat",
              ]
            : ["frontend", "backend", "automation", "review"],
        );
      }
      for (const gate of proposalOnly ? [] : gates)
        await button(gate).click({
          timeout: gate === "Release to preview" ? 290000 : 26000,
        });
      await button("Start preview").waitFor({ timeout: 290000 });
      if (process.env.SANDBOX_SCREENSHOTS)
        await page.screenshot({
          path: join(process.env.SANDBOX_SCREENSHOTS, "app.png"),
          fullPage: true,
        });
      assert.equal(last.calls, adaptive ? 15 : 10);
      assert.equal(last.state, "ready");
      assert.equal(last.checks.assessments.length, 2);
      assert.deepEqual(
        last.checks.measurements.map((m) => m.width),
        [1280, 375],
      );
      assert(!projects.has(last.project));
      projects.add(last.project);
      const map = page.locator(".build-map");
      assert.equal(await map.locator("[data-agent]").count(), 20);
      if (adaptive) {
        assert.equal(last.delivery.source, last.engineering.source_digest);
        assert.equal(await map.locator("[data-tool]").count(), 3);
        assert.equal(Object.keys(last.route.plan.roles).length, 20);
        if (process.env.SANDBOX_SCREENSHOTS)
          await map.screenshot({
            path: join(process.env.SANDBOX_SCREENSHOTS, "map.png"),
          });
      } else assert.equal(await map.locator("[data-handoff]").count(), 14);
      await button("Zoom in").click();
      assert.equal(await button("Reset zoom").innerText(), "110%");
      await button("Reset zoom").click();
      await map.locator('[data-stage="automation"]').press("Enter");
      await page.locator(".build-proof pre").waitFor();
      assert(
        (await page.locator(".build-proof pre").innerText()).includes(
          last.engineering.source_digest,
        ),
      );
      await page.setViewportSize({ width: 375, height: 812 });
      assert(
        await page.evaluate(
          () => document.documentElement.scrollWidth <= innerWidth,
        ),
      );
      await page.setViewportSize({ width: 1280, height: 900 });
      console.log("PASS", mode, "through verified release");
    }
    assert.deepEqual(errors, []);
  } finally {
    proc.kill("SIGTERM");
    if (proc.exitCode === null && proc.signalCode === null)
      await once(proc, "exit");
    rmSync(dir, { recursive: true, force: true });
  }
}

const browser = await chromium.launch({ channel: "chrome", headless: true });
try {
  if (process.argv[2] === "--recovery") {
    const page = await browser.newPage();
    page.setDefaultTimeout(10000);
    const button = (name) => page.getByRole("button", { name, exact: true });
    const quote = page.locator(".plan-quote");
    await page.goto(readFileSync(0, "utf8").trim());
    await page.getByText("Continue from feasibility").waitFor();
    assert.equal(await page.locator(".rejected-turn pre").count(), 0);
    await button("Inspect rejected reply").click();
    await page.locator(".rejected-turn pre").waitFor();
    assert.equal(await page.locator(".rejected-turn pre").textContent(), "{}");
    await button("Hide reply").click();
    await button("Review recovery cost").click();
    await quote.getByText(/2 calls at most/).waitFor();
    await button("Cancel").click();
    await page
      .getByRole("checkbox", { name: /Allow one response correction/ })
      .check();
    await button("Review recovery cost").click();
    await quote.getByText(/3 calls at most/).waitFor();
    await button("Start rehearsal").click();
    await button("Review cost through verification").click();
    await quote.getByText(/5 calls at most/).waitFor();
    await button("Cancel").click();
  } else if (process.argv[2] === "--adaptive")
    await appJourney(browser, true, true);
  else if (process.argv[2] === "--proposal") await appJourney(browser, true);
  else if (process.argv[2] === "--apps") await appJourney(browser);
  else {
    const { url, note } = JSON.parse(readFileSync(0, "utf8"));
    const page = await browser.newPage();
    page.setDefaultTimeout(15000);
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    const actions = [];
    await page.route("**/*", (route) => {
      const req = route.request();
      if (new URL(req.url()).origin !== new URL(url).origin) {
        errors.push("Unexpected origin");
        return route.abort();
      }
      if (req.method() === "POST") {
        const data = req.postDataJSON();
        if (data.action === "revisions") {
          assert.deepEqual(data.query, { op: "list" });
          actions.push("list revisions");
        } else actions.push(data.control?.kind ?? data.action);
      }
      return route.continue();
    });
    const button = (name) => page.getByRole("button", { name, exact: true });
    await page.goto(url);
    await button("Run with agents").click();
    await page.getByLabel("Your idea", { exact: true }).fill(note);
    await button("Review workflow").click();
    await page
      .getByRole("dialog")
      .getByText(/13 model calls/)
      .waitFor();
    assert.match(await page.getByRole("dialog").innerText(), /Seven agents/);
    assert.match(
      await page.getByRole("dialog").innerText(),
      /Encrypted history/,
    );
    assert.match(
      await page.getByRole("dialog").innerText(),
      /second correction/i,
    );
    assert.match(
      await page.getByRole("dialog").innerText(),
      /different formatting/i,
    );
    assert.match(await page.getByRole("dialog").innerText(), /saved calls/i);
    await button("Approve and start").click();
    await button("Stop run").waitFor();
    // Wait for server confirmation, not the optimistic start indicator.
    await page.locator("[data-event]").first().waitFor({ timeout: 15000 });
    await page.reload();
    await page
      .getByText(/Verified locally|Workflow stopped/)
      .first()
      .waitFor({ timeout: 95000 });
    assert.equal(
      await page.locator(".wf-status h2").innerText(),
      "Verified locally",
      await page.locator(".wf-status").innerText(),
    );
    assert.match(await page.locator(".wf-status").innerText(), /Test fixture/);
    assert.equal(await page.locator("[data-event]").count(), 15);
    assert.match(await page.locator(".wf-stats").innerText(), /12 \/ 13/);
    assert.equal(
      await page.locator('[data-handoff="intake/intake"]').count(),
      0,
    );
    assert.match(
      await page.locator('[data-agent="intake"]').innerText(),
      /Recovered/,
    );
    assert.match(
      await page.locator(".wf-stats").innerText(),
      /Corrections\s*1 \/ 4/,
    );
    assert.match(
      await page.locator(".wf-stats").innerText(),
      /Repairs\s*2 \/ 3/,
    );
    assert.match(
      await page.locator(".wf-log").innerText(),
      /brief_buttons_empty/,
    );
    assert.match(
      await page.locator(".wf-log").innerText(),
      /Correct reply · Intake/,
    );
    assert.equal(
      await page.locator('[data-handoff="worker/frontend"]').count(),
      1,
    );
    assert.match(
      await page.locator(".wf-log").innerText(),
      /JSON\.stringify is unsupported/,
    );
    for (const edge of [
      "intake/market",
      "market/research",
      "research/feasibility",
      "feasibility/frontend",
    ]) {
      assert.equal(
        await page.locator('[data-handoff="' + edge + '"]').count(),
        1,
      );
    }
    assert.equal(
      await page.locator('[data-handoff="intake/frontend"]').count(),
      0,
    );
    await button("Browse runs").click();
    await button("Inspect run").click();
    await page.getByText("Execution timeline").waitFor();
    assert.equal(await page.locator(".archive-steps li").count(), 15);
    await button("Compare saved revisions").click();
    assert.equal(await page.locator(".wf-archive del").count(), 1);
    await page
      .getByLabel("Saved revision", { exact: false })
      .first()
      .selectOption("0");
    await button("Replay offline").click();
    await page.getByText("Replay · rejected").waitFor();
    await page
      .getByLabel("Saved revision", { exact: false })
      .first()
      .selectOption("2");
    await button("Replay offline").click();
    await page.getByText("Replay · passed").waitFor({ timeout: 60000 });
    await button("Close history").click();
    const revisions = page.getByLabel("Select revision");
    await revisions.selectOption("1");
    await page
      .locator(".wf-source")
      .getByText(/Code rejected before Docker/)
      .waitFor();
    await page
      .locator(".wf-source")
      .getByText(/app.mjs line 1, column/)
      .first()
      .waitFor();
    await revisions.selectOption("3");
    await button("Try revision 3").click();
    const screen = page.locator(".screen");
    await page
      .getByText(/Fixture · revision 3 · local checks passed/)
      .waitFor();
    await screen
      .getByText("Happy 0, Neutral 0, Sad 0", { exact: true })
      .waitFor();
    for (const mood of ["Happy", "Sad", "Neutral", "Happy", "Happy", "Sad"])
      await button(mood).click();
    await screen
      .getByText(
        "Happy 3, Neutral 1, Sad 2. Recent Sad, Happy, Happy, Neutral, Sad",
        { exact: true },
      )
      .waitFor();
    assert.deepEqual(
      actions.filter(
        (a) => !["status", "inspect", "run", "history"].includes(a),
      ),
      ["list revisions", "preview", "start", "list revisions"],
    );
    assert.deepEqual(errors, []);
  }
} finally {
  await browser.close();
}
