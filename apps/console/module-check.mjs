// Only the fixed shell and a single source module reach the isolated page.
import { chromium } from "playwright-core";
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
const { assets, steps, state } = JSON.parse(readFileSync("input.json", "utf8"));
const b = await chromium.launch({
  executablePath: process.env.CHROME,
  args: ["--disable-dev-shm-usage"],
});
try {
  const page = await b.newPage({
    serviceWorkers: "block",
    viewport: { width: 375, height: 740 },
  });
  page.setDefaultTimeout(3600);
  const origin = "http://localhost";
  await page.route("**/*", (r) => {
    const url = new URL(r.request().url());
    const name = url.pathname.slice(1);
    if (url.origin !== origin || !Object.hasOwn(assets, name)) return r.abort();
    return r.fulfill({
      body: assets[name],
      contentType:
        name === "index.html" ? "text/html" : "application/javascript",
      headers: {
        "Content-Security-Policy":
          "default-src 'none'; script-src 'self'; worker-src 'self'; style-src 'unsafe-inline'; connect-src 'none'",
      },
    });
  });
  await page.addInitScript((value) => {
    if (value && !localStorage.getItem("module-state"))
      localStorage.setItem("module-state", value);
  }, state);
  await page.goto(origin + "/index.html");
  const frames = [];
  let rev = 1;
  for (const step of [null, ...steps]) {
    if (step === "reload") {
      await page.reload();
      rev = 1;
    } else if (step !== null) {
      await page.getByRole("button").nth(step).press("Enter");
      rev++;
    }
    await page.locator('main[data-revision="' + rev + '"]').waitFor();
    const title = await page.getByRole("heading").innerText();
    const body = await page.getByRole("status").innerText();
    const actions = await page.getByRole("button").allInnerTexts();
    assert(actions.length > 0 && actions.length <= 8);
    frames.push({ title, body, actions });
  }
  const saved = await page.evaluate(() => localStorage.getItem("module-state"));
  const result = JSON.stringify({ frames, saved });
  assert(Buffer.byteLength(result) < 32768);
  console.log(result);
} finally {
  await b.close();
}
