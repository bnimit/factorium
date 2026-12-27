import assert from "node:assert/strict";
import { chromium } from "playwright-core";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, symlinkSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { createInterface } from "node:readline";

const dir = mkdtempSync(join(tmpdir(), "factorium-local-"));
for (const name of ["apps", "tools", "fixtures", "config"])
  symlinkSync(resolve("../..", name), join(dir, name));
const browser = await chromium.launch({ channel: "chrome", headless: true });
async function exercise(cloud) {
  const proc = spawn(
    resolve("../../target/debug/examples/developer_sandbox"),
    cloud ? ["--cloud", "ssh://builder@cloud.example"] : [],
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
    await page.goto(url);
    const btn = (name) => page.getByRole("button", { name, exact: true });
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
    await page
      .getByLabel("API key", { exact: true })
      .fill("sk-ant-fictional-key-for-browser");
    await btn("Connect").click();
    await page.getByLabel("Your request").fill("A tiny water tracker");
    await btn("Review request").click();
    await btn("Approve & send").waitFor();
    assert(
      !(await page.locator("body").innerText()).includes(
        "sk-ant-fictional-key-for-browser",
      ),
    );
    await btn("Cancel").click();
    // Keep the browser exercise offline. The Rust tests cover both SSE adapters.
    let replies = 0;
    await page.route(origin + "/api", async (route) => {
      const request = route.request().postDataJSON();
      if (request.action !== "approve") return route.continue();
      replies++;
      return route.fulfill({
        json: {
          role: "frontend",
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
    assert.equal(replies, 1);
    if (cloud) {
      assert(!(await page.getByRole("checkbox").isChecked()));
      assert(await btn("Run on cloud worker").isDisabled());
    } else {
      await btn("Run locally").click();
      await btn("Add cup").click();
      await page.getByText("1", { exact: true }).waitFor();
      const download = page.waitForEvent("download");
      await btn("Download source").click();
      assert.equal((await download).suggestedFilename(), "app.mjs");
    }
    await btn("Swap version").click();
    await page.getByText("s.glasses", { exact: false }).first().waitFor();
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
try {
  await exercise(false);
  await exercise(true);
  console.log(
    "PASS sandbox launch, access, local module, cloud consent, quote and cancellation",
  );
} finally {
  await browser.close();
  rmSync(dir, { recursive: true, force: true });
}
