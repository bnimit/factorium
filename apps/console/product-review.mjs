import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
const { origin, token, path, stage } = JSON.parse(readFileSync(0, "utf8"));
assert.match(origin, /^http:\/\/127\.0\.0\.1:\d+$/);
const browser = await chromium.launch({ channel: "chrome" });
try {
  const ctx = await browser.newContext({
    viewport: { width: 320, height: 780 },
    reducedMotion: "reduce",
    extraHTTPHeaders: { authorization: "Bearer " + token },
  });
  const external = [];
  await ctx.route("**/*", (r) => {
    if (new URL(r.request().url()).origin !== origin) {
      external.push(true);
      return r.abort();
    }
    return r.continue();
  });
  const page = await ctx.newPage();
  page.setDefaultTimeout(8000);
  await page.goto(origin + "/products?product=" + path.slice(1));
  if (stage === "profile") {
    await page.getByText("Where should it run?", { exact: false }).waitFor();
    await page.getByText(/Ask the technical lead/).click();
    await page.getByText("Refresh advice").click();
    await page.getByText("Unconfirmed suggestion").waitFor();
    await page
      .getByLabel("Why is this the right choice?")
      .fill("Keep views separate");
    await page.getByRole("button", { name: "Choose Separate views" }).click();
    await page.getByText(/Selected · Separate views/).waitFor();
  }
  assert(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= innerWidth,
    ),
  );
  assert.deepEqual(external, []);
  console.log("PASS product browser", stage);
} finally {
  await browser.close();
}
