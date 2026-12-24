import { chromium } from "playwright-core";
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
const { assets, steps = 3 } = JSON.parse(readFileSync("input.json", "utf8"));
const origin = "http://example.invalid";
const browser = await chromium.launch({
  executablePath: process.env.CHROME,
  args: ["--disable-dev-shm-usage"],
});
try {
  const page = await browser.newPage({ serviceWorkers: "block" });
  page.setDefaultTimeout(4000);
  const denied = [];
  await page.context().route("**/*", (r) => {
    const u = new URL(r.request().url());
    const body = assets[u.pathname === "/" ? "/index.html" : u.pathname];
    if (u.origin !== origin || !body || r.request().method() !== "GET") {
      denied.push(true);
      return r.abort();
    }
    return r.fulfill({
      contentType: u.pathname === "/" ? "text/html" : "text/javascript",
      body: Buffer.from(body, "base64"),
    });
  });
  const button = page.getByRole("button");
  await page.goto(origin);
  const read = async () => Number((await button.innerText()).split(" ").at(-1));
  const seen = [await read()];
  for (let i = 0; i < steps; i++) {
    await button.press("Enter");
    seen.push(await read());
  }
  await page.reload();
  seen.push(await read());
  assert.deepEqual(denied, []);
  console.log(JSON.stringify(seen));
} finally {
  await browser.close();
}
