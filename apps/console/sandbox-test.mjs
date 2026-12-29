import {
  discoveryBrowser,
  discoveryJourney,
  isolateClipboard,
  workflowBrowser,
} from "./workflow-test.mjs";
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
import { revisionBrowser } from "./revision-test.mjs";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, symlinkSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { createInterface } from "node:readline";

const dir = mkdtempSync(join(tmpdir(), "factorium-local-"));
for (const name of ["apps", "tools", "fixtures", "config"])
  symlinkSync(resolve("../..", name), join(dir, name));
const browser = await chromium.launch({ channel: "chrome", headless: true });
async function exercise(cloud, review = false, paused = false) {
  if (paused) {
    const history = [
      "timeout",
      "connection",
      "response_timeout",
      "body_timeout",
      "workflow_timeout",
      "connect_timeout",
    ].map((problem, index) => ({
      time: 1800000000 + index,
      role: "frontend",
      model: "claude-sonnet-4-6",
      micros: 60672,
      problem,
      resolution: problem === "connect_timeout" ? "held" : "maximum",
    }));
    writeFileSync(
      join(dir, ".factorium/developer-sandbox/balance.json"),
      JSON.stringify({
        limit: 1000000,
        spent: 303360,
        held: 60672,
        hold_id: "fixture",
        current_format: true,
        history,
      }),
    );
  }
  if (review) {
    writeFileSync(
      join(dir, ".factorium/developer-sandbox/balance.json"),
      JSON.stringify({
        limit: 1000000,
        spent: 2000,
        held: 60672,
        hold_id: "example-hold",
      }),
    );
    writeFileSync(join(dir, "sample.mjs"), "export const sourceForReview = 1;");
  }
  const proc = spawn(
    resolve("../../target/debug/examples/developer_sandbox"),
    review
      ? ["--review-file", "sample.mjs"]
      : cloud
        ? ["--cloud", "ssh://builder@cloud.example"]
        : [],
    {
      cwd: dir,
      env: { PATH: process.env.PATH, HOME: process.env.HOME },
      stdio: ["ignore", "pipe", "inherit"],
    },
  );
  try {
    const [line] = await once(createInterface({ input: proc.stdout }), "line", {
      signal: AbortSignal.timeout(9000),
    });
    const url = line.split(" ").at(-1);
    const { origin, hash } = new URL(url);
    const page = await browser.newPage({
      viewport: { width: 1320, height: 920 },
    });
    page.setDefaultTimeout(15000);
    const copied = await isolateClipboard(page);
    const errors = [];
    page.on("pageerror", (e) => errors.push(String(e)));
    const external = [];
    page.on("request", (req) => {
      if (!req.url().startsWith(origin)) external.push(req.url());
    });
    for (const headers of [
      { Origin: origin },
      { Origin: "https://wrong.example", "x-sandbox-token": hash.slice(1) },
    ]) {
      const res = await page.request.post(origin + "/api", {
        headers,
        data: { action: "status" },
      });
      assert.equal(res.status(), 403);
    }
    if (cloud) {
      for (const worker of [
        "ssh://builder@cloud.example",
        "unix:///var/run/docker.sock",
      ]) {
        const res = await page.request.post(origin + "/api", {
          headers: { Origin: origin, "x-sandbox-token": hash.slice(1) },
          data: {
            action: "run",
            worker,
            source: "export const n=0;",
            steps: [],
          },
        });
        assert.equal(res.status(), 400);
      }
    }
    if (!cloud && !review && !paused) await discoveryBrowser(browser, url);
    if (!cloud && !review) await workflowBrowser(browser, url);
    await page.goto(url);
    const btn = (name) => page.getByRole("button", { name, exact: true });
    if (paused) {
      const notice = page
        .locator(".message")
        .filter({ hasText: "Paid requests paused" });
      await notice.waitFor();
      assert.match(await notice.innerText(), /Connection timed out/);
      assert.match(await notice.innerText(), /provider activity/i);
      assert(await btn("Review request").isDisabled());
      await page.locator("details.history summary").click();
      const history = await page.locator("details.history").innerText();
      for (const reason of [
        "stage is unknown",
        "Could not connect",
        "waiting for response headers",
        "reading the response body",
        "workflow call deadline",
      ])
        assert(history.includes(reason), reason);
      assert.deepEqual(external, []);
      assert.deepEqual(errors, []);
      await page.close();
      return;
    }
    if (review) {
      await page
        .getByText("export const sourceForReview = 1;", { exact: true })
        .waitFor();
      assert.equal(await btn("Review").getAttribute("aria-pressed"), "true");
      assert(await btn("Review request").isDisabled());
      await page
        .getByLabel("API key", { exact: true })
        .fill("sk-ant-fictional-browser");
      assert(await btn("Connect").isEnabled());
      assert(await page.getByLabel("Limit · USD").isDisabled());
      await btn("Connect").click();
      await btn("Disconnect").waitFor();
      assert(await btn("Review request").isDisabled());
      await page.getByText("Use provider log counts").click({ timeout: 2500 });
      await page.getByLabel("Input tokens").fill("500");
      await page.getByLabel("Output tokens").fill("200");
      await page.getByRole("checkbox").check();
      await btn("Record $0.0045 locally").click();
      await page
        .getByText("Includes $0.0045 reported", { exact: false })
        .waitFor();
      assert(await btn("Review request").isEnabled());
      await btn("Review request").click();
      await btn("Cancel").click();
      await page.reload();
      await page
        .getByText("Includes $0.0045 reported", { exact: false })
        .waitFor();
      await page
        .getByText("Request history", { exact: false })
        .click({ timeout: 2500 });
      await page.getByText("Operator reported", { exact: false }).waitFor();
      assert.equal(await btn("Count maximum as spent").count(), 0);
      assert.deepEqual(external, []);
      assert.deepEqual(errors, []);
      await page.close();
      return;
    }
    await btn("Load example").waitFor();
    assert(!page.url().includes(hash));
    if (process.env.SANDBOX_SCREENSHOTS)
      await page.screenshot({
        path: join(
          process.env.SANDBOX_SCREENSHOTS,
          cloud ? "cloud.png" : "desktop.png",
        ),
      });
    await btn("Load example").click();
    if (cloud) {
      await page
        .getByText("ssh://builder@cloud.example", { exact: false })
        .first()
        .waitFor();
      assert(await btn("Run on cloud worker").isDisabled());
      await page.getByRole("checkbox").check();
      assert(await btn("Run on cloud worker").isEnabled());
    } else {
      await btn("Run locally").click();
      await btn("Add glass").click();
      await page.getByText("1 of 8 glasses", { exact: true }).waitFor();
      if (process.env.SANDBOX_SCREENSHOTS)
        await page.screenshot({
          path: join(process.env.SANDBOX_SCREENSHOTS, "frame.png"),
        });
      await btn("Source").click();
      await page
        .getByText("export function view", { exact: false })
        .first()
        .waitFor();
    }
    assert.equal(await btn("Run with agents").count(), cloud ? 0 : 1);
    if (!cloud)
      assert.equal(await btn("Manual").getAttribute("aria-pressed"), "true");
    await page
      .getByLabel("API key", { exact: true })
      .fill("sk-ant-fictional-key-for-browser");
    await btn("Connect").click();
    if (cloud) assert.equal(await btn("Personal app").count(), 0);
    else {
      await btn("Personal app").click();
      assert(await btn("Review app").isDisabled());
      const idea = "Track my reading list.";
      await page.getByLabel("App idea").fill(idea);
      const seen = [];
      const intercept = async (route) => {
        const data = route.request().postDataJSON();
        if (!data.action.startsWith("personal_")) return route.continue();
        seen.push(data);
        if (data.action === "personal_preview")
          return route.fulfill({
            json: {
              id: "single",
              maximum: 60672,
              endpoint: "https://api.anthropic.com/v1/messages",
              body: { messages: [{ content: idea }] },
            },
          });
        return route.fulfill({
          json: {
            problem: "unsupported",
            reason: "Example outside local scope.",
          },
        });
      };
      await page.route(origin + "/api", intercept);
      await btn("Review app").click();
      await btn("Approve & build").waitFor();
      assert.deepEqual(seen, [{ action: "personal_preview", note: idea }]);
      assert.match(await page.locator(".personal").innerText(), /0.060672/);
      await btn("Approve & build").click();
      await page
        .getByText("Example outside local scope.", { exact: false })
        .waitFor();
      assert.deepEqual(seen[1], { action: "personal_approve", id: "single" });
      assert.equal(seen.length, 2);
      await page.unroute(origin + "/api", intercept);
      await btn("Manual").click();
    }
    await page.getByLabel("Your request").fill("A tiny water tracker");
    await btn("Review request").click();
    await btn("Approve & send").waitFor();
    assert(
      !(await page.locator("body").innerText()).includes(
        "sk-ant-fictional-key-for-browser",
      ),
    );
    await btn("Cancel").click();
    // Keep the browser exercise offline. The Rust tests cover both provider adapters.
    let replies = 0;
    await page.route(origin + "/api", async (route) => {
      const request = route.request().postDataJSON();
      if (request.action === "inspect")
        return route.fulfill({ json: { answer: "broken" } });
      if (request.action === "recheck") {
        assert.equal(request.id, "bad");
        assert.equal(
          request.answer,
          '{"summary":"local","next":"check totals"}',
        );
        return route.fulfill({
          json: { edited: true, result: JSON.parse(request.answer) },
        });
      }
      if (request.action === "discard") return route.fulfill({ json: {} });
      if (request.action !== "approve") return route.continue();
      if (replies === 2) {
        replies++;
        return route.fulfill({
          json: {
            id: "reviewed",
            role: "review",
            model: "claude-sonnet-4-6",
            result: {
              summary: "The counter starts at zero.",
              next: "Press Add twice.\nCheck for <2>.",
            },
            http: 200,
            input: 400,
            output: 50,
            micros: 1950,
          },
        });
      }
      if (replies === 1) {
        replies++;
        return route.fulfill({
          json: {
            role: "review",
            id: "bad",
            model: "claude-sonnet-4-6",
            problem: "invalid_json",
            inspectable: true,
            input: 500,
            output: 200,
            micros: 4500,
            http: 200,
            request_id: "req_fixture",
          },
        });
      }
      replies++;
      return route.fulfill({
        json: {
          role: "frontend",
          id: "built",
          model: "claude-sonnet-4-6",
          http: 200,
          request_id: "req_build_fixture",
          inspectable: true,
          result: {
            summary: "Added a counter",
            next: `export function view(s){return {title:"Cups",body:String(s.n||0),actions:["Add cup"]}}
export function update(s){return {n:(s.n||0)+1}}`,
          },
          input: 100,
          output: 50,
          micros: 1050,
        },
      });
    });
    await btn("Review request").click();
    await btn("Approve & send").click();
    await page.getByText("Added a counter", { exact: true }).waitFor();
    assert.equal(await copied("build summary"), "Added a counter");
    const sourceText = await copied("workspace source");
    assert.match(sourceText, /export function update/);
    const response = page.locator(".agent-reply");
    await response.getByText("Generated source", { exact: true }).click();
    await response.getByText(/Formatted preview/).waitFor();
    assert.equal(await copied("generated source"), sourceText);
    assert.match(await response.locator("pre").innerText(), /\n  return/);
    await response.getByText("Generated source", { exact: true }).click();
    assert.match(await response.innerText(), /100 input/);
    assert.match(await response.innerText(), /50 output/);
    if (process.env.SANDBOX_SCREENSHOTS && !cloud) {
      for (const width of [1320, 375]) {
        await page.setViewportSize({ width, height: 920 });
        await response.screenshot({
          path: join(
            process.env.SANDBOX_SCREENSHOTS,
            "agent-" + width + ".png",
          ),
        });
        assert(
          await page.evaluate(
            () => document.documentElement.scrollWidth <= innerWidth,
          ),
        );
      }
      await page.setViewportSize({ width: 1320, height: 920 });
    }
    assert.doesNotMatch(sourceText, /sk-ant-|127\.0\.0\.1/);
    await page.evaluate(() => (window.blockCopy = true));
    await btn("Copy workspace source").press("Enter");
    const manual = page.getByRole("dialog", { name: "Copy manually" });
    await manual.waitFor();
    assert.equal(await manual.locator("textarea").inputValue(), sourceText);
    await page.keyboard.press("Escape");
    await page.evaluate(() => (window.blockCopy = false));
    assert.equal(replies, 1);
    if (cloud) {
      assert(!(await page.getByRole("checkbox").isChecked()));
      assert(await btn("Run on cloud worker").isDisabled());
    } else {
      await btn("Run locally").click();
      await btn("Add cup").click();
      await page.getByText("1", { exact: true }).waitFor();
      assert.equal(JSON.parse(await copied("preview result")).body, "1");
      const download = page.waitForEvent("download");
      await btn("Download source").click();
      assert.equal((await download).suggestedFilename(), "app.mjs");
    }
    await btn("Swap version").click();
    await page.getByText("s.glasses", { exact: false }).first().waitFor();
    await btn("Review").click();
    await btn("Review request").click();
    await btn("Approve & send").click();
    await page
      .getByText("req_fixture", { exact: false })
      .waitFor({ timeout: 3500 });
    await btn("Inspect reply").click();
    const copy = page.getByLabel("Reply copy");
    await copy.fill('{"summary":"local","next":"check totals"}');
    assert.equal(
      await copied("reply text"),
      '{"summary":"local","next":"check totals"}',
    );
    await btn("Recheck locally").click();
    await page.getByText("Edited copy passed", { exact: false }).waitFor();
    await btn("Discard reply").click();
    await btn("Inspect reply").waitFor({ state: "detached" });
    assert.equal(replies, 2);
    await btn("Review request").click();
    await btn("Approve & send").click();
    await response.getByText("Suggested next step").waitFor();
    assert.equal(
      await copied("agent response"),
      "The counter starts at zero.\n\nPress Add twice.\nCheck for <2>.",
    );
    assert.equal(replies, 3);
    await btn("Disconnect").click();
    await page.setViewportSize({ width: 375, height: 810 });
    assert(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= innerWidth,
      ),
    );
    if (process.env.SANDBOX_SCREENSHOTS)
      await page.screenshot({
        path: join(process.env.SANDBOX_SCREENSHOTS, "phone.png"),
        fullPage: true,
      });
    assert.deepEqual(external, []);
    assert.deepEqual(errors, []);
    await page.close();
  } finally {
    proc.kill("SIGTERM");
    if (proc.exitCode === null && proc.signalCode === null)
      await once(proc, "exit");
  }
}
async function billingExercise() {
  const sandbox = join(dir, ".factorium/developer-sandbox");
  const record = {
    time: 1800000000,
    model: "claude-sonnet-4-6",
    input: 500,
    output: 200,
    micros: 4500,
  };
  const log = { ...record, request_id: "req_demo" };
  writeFileSync(
    join(sandbox, "balance.json"),
    JSON.stringify({
      limit: 1000000,
      spent: 4500,
      held: 0,
      hold_id: "",
      current_format: true,
      history: [
        {
          ...record,
          role: "frontend",
          http: 200,
          stop: "end_turn",
          resolution: "verified",
        },
      ],
    }),
  );
  const proc = spawn(
    resolve("../../target/debug/examples/developer_sandbox"),
    [],
    {
      cwd: dir,
      env: { PATH: process.env.PATH, HOME: process.env.HOME },
      stdio: ["ignore", "pipe", "inherit"],
    },
  );
  const page = await browser.newPage({ viewport: { width: 375, height: 810 } });
  const external = [];
  const errors = [];
  page.on("pageerror", (e) => errors.push(String(e)));
  try {
    const [line] = await once(createInterface({ input: proc.stdout }), "line", {
      signal: AbortSignal.timeout(9000),
    });
    const url = line.split(" ").at(-1);
    page.on("request", (r) => {
      if (!r.url().startsWith(new URL(url).origin)) external.push(r.url());
    });
    page.setDefaultTimeout(9000);
    await page.goto(url);
    const btn = (name) => page.getByRole("button", { name, exact: true });
    await page.getByText("1 pending · 0 matched · 0 conflicts").click();
    await page
      .getByLabel("API key", { exact: true })
      .fill("sk-ant-fictional-browser");
    await btn("Connect").click();
    await page.getByLabel("Your request").fill("Change one button");
    await btn("Review request").click();
    await btn("Cancel").click();
    await btn("Compare usage").click();
    await page.getByLabel("Provider request ID").fill(log.request_id);
    await page
      .getByLabel("Provider time")
      .fill(new Date(record.time * 1000).toISOString().slice(0, 19));
    await page.getByLabel("Provider input tokens").fill("500");
    await page.getByLabel("Provider output tokens").fill("200");
    await page.getByLabel("Provider model").selectOption(record.model);
    await btn("Check record").click();
    await page.getByText("0 pending · 1 matched · 0 conflicts").waitFor();
    writeFileSync(
      join(sandbox, "billing-report.json"),
      JSON.stringify([{ ...log, input: 501 }]),
    );
    await page.getByText("0 pending · 0 matched · 1 conflict").waitFor();
    assert(await btn("Review request").isDisabled());
    assert(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= innerWidth,
      ),
    );
    await page.reload();
    await page.getByText("0 pending · 0 matched · 1 conflict").waitFor();
    assert.deepEqual(errors, []);
    assert.deepEqual(external, []);
  } finally {
    proc.kill("SIGTERM");
    if (proc.exitCode === null && proc.signalCode === null)
      await once(proc, "exit");
    await page.close();
  }
}
try {
  if (process.env.PERSONAL_DOCKER_TEST === "1")
    await discoveryJourney(browser, dir);
  await exercise(false);
  await exercise(true);
  await exercise(false, true);
  await exercise(false, false, true);
  await billingExercise();
  await revisionBrowser(browser);
  console.log(
    "PASS sandbox launch, access, local module, cloud consent, quote and cancellation",
  );
} finally {
  await browser.close();
  rmSync(dir, { recursive: true, force: true });
}
