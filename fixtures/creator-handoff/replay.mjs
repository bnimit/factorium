import assert from "node:assert/strict";
import { once } from "node:events";
import { readFileSync } from "node:fs";
import { chromium } from "playwright-core";
import { start, origin, manifest, digest } from "./serve.mjs";
const server = start();
await once(server, "listening");
let browser;
try {
  browser = await chromium.launch({ executablePath: process.env.CHROME });
  const ctx = await browser.newContext({
    serviceWorkers: "block",
    permissions: [],
  });
  const page = await ctx.newPage();
  page.setDefaultTimeout(3000);
  let safe = true;
  ctx.on("page", () => {
    safe = false;
  });
  page.on("pageerror", () => {
    safe = false;
  });
  page.on("websocket", () => {
    safe = false;
  });
  await ctx.route("**/*", (r) => {
    if (new URL(r.request().url()).origin === origin) return r.continue();
    safe = false;
    return r.abort();
  });
  await page.goto(origin);
  const check = async (n) => {
    await page.waitForFunction(
      (v) => document.querySelector("output")?.textContent === v,
      n,
    );
    assert.equal(await page.locator("output").textContent(), n);
  };
  const input = page.locator("input");
  await input.fill("41");
  await page
    .getByRole("button")
    .filter({ hasNotText: /^Add one$/ })
    .press("Enter");
  await check("41");
  await page.reload();
  await check("41");
  await page
    .getByRole("button", { name: "Add one", exact: true })
    .press("Enter");
  await check("42");
  await page.reload();
  await check("42");
  assert(safe && page.url() === origin + "/");
  console.log(
    JSON.stringify({
      schema: "creator-replay.v1",
      tree: manifest.tree,
      distribution: manifest.distribution,
      receipt: manifest.receipt,
      manifest: digest(readFileSync("manifest.json")),
      replay: "passed",
      independent: "pending",
    }),
  );
} finally {
  await browser?.close();
  server.close();
}
