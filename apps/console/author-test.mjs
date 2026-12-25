import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
const { origin, token, id } = JSON.parse(readFileSync(0, "utf8"));
assert.match(origin, /^http:\/\/127\.0\.0\.1:\d+$/);
const browser = await chromium.launch({ channel: "chrome" });
try {
  const p = await browser.newPage({
    viewport: { width: 375, height: 820 },
    extraHTTPHeaders: { authorization: "Bearer " + token },
  });
  await p.route("**/*", (r) =>
    new URL(r.request().url()).origin === origin ? r.continue() : r.abort(),
  );
  p.setDefaultTimeout(8000);
  await p.goto(origin + "/products?product=" + id);
  await p.getByText("3 of 3 tasks integrated").waitFor();
  await p.getByText(/Source inventory ·/).click();
  await p
    .locator("details[open] strong")
    .filter({ hasText: "src/main.tsx" })
    .waitFor();
  assert(
    await p.evaluate(() => document.documentElement.scrollWidth <= innerWidth),
  );
  const b = p.getByRole("button", { name: "Request local build" });
  assert(await b.isDisabled());
  await p.getByLabel(/Run the locked type check/).check();
  await b.press("Enter");
  await p.getByText("Local build · queued").waitFor();
  console.log(
    "PASS source inventory, mobile approval and explicit local build",
  );
} finally {
  await browser.close();
}
