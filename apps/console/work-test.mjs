import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
const { origin, owner, admin, id } = JSON.parse(readFileSync(0, "utf8"));
assert.match(origin, /^http:\/\/127\.0\.0\.1:\d+$/);
const browser = await chromium.launch({ channel: "chrome" });
async function page(token, path) {
  const p = await browser.newPage({
    viewport: { width: 375, height: 820 },
    extraHTTPHeaders: { authorization: "Bearer " + token },
  });
  await p.route("**/*", (r) =>
    new URL(r.request().url()).origin === origin ? r.continue() : r.abort(),
  );
  p.setDefaultTimeout(8000);
  await p.goto(origin + path);
  return p;
}
try {
  const p = await page(owner, "/products?product=" + id);
  await p.getByText("Work plan · planned").waitFor();
  await p.getByText(/across up to 18 calls/).waitFor();
  const b = p.getByRole("button", { name: "Approve work plan" });
  assert(await b.isDisabled());
  await p.getByLabel(/I reviewed the tasks/).check();
  await b.click();
  await p.getByText("Work plan · approved").waitFor();
  const q = await page(admin, "/settings");
  const row = q.locator('[data-agent="backend"]');
  await row.getByText(/Pinned trial model/).waitFor();
  await row.getByRole("link", { name: "Prompt versions" }).click();
  await q
    .getByText(/Active · v/)
    .first()
    .waitFor();
  assert.equal(await q.getByLabel("Agent role").inputValue(), "backend");
  console.log("PASS plan approval, protected model and role versions");
} finally {
  await browser.close();
}
