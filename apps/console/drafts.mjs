import { chromium } from "playwright-core";
import assert from "node:assert/strict";
const base = "http://127.0.0.1:" + process.env.FACTORIUM_PORT;
const browser = await chromium.launch({ channel: "chrome" });
async function workspace(cookie, width) {
  const p = await browser.newPage({ viewport: { width, height: 860 } });
  p.setDefaultTimeout(6000);
  await p
    .context()
    .addCookies([
      { name: "factorium", value: cookie.split("=")[1], url: base },
    ]);
  await p.goto(base + "/?account=github");
  return p;
}
try {
  const op = await workspace(process.env.CREATOR, 1100);
  await op.getByLabel("Open issue number").fill("7");
  await op.getByLabel("Existing head branch").fill("feature-browser");
  await op.getByLabel("PR title").fill("Handle failed imports");
  await op.getByLabel("PR description").fill("Keep a retry log");
  await op.getByLabel("UAT evidence").fill("Tested import in staging");
  await op.getByLabel("Cost").fill("8000");
  await op.getByRole("button", { name: "Request review" }).click();
  await op.getByText("Handle failed imports", { exact: true }).waitFor();
  assert.equal(await op.getByText("Approve and create draft PR").count(), 0);
  const reviewer = await workspace(process.env.REVIEWER, 390);
  const row = reviewer
    .locator("details")
    .filter({ hasText: "Handle failed imports" });
  await row.locator("summary").click();
  await row.getByText(/Keep a retry log/).waitFor();
  assert(
    await reviewer.evaluate(
      () => document.documentElement.scrollWidth <= window.innerWidth,
    ),
  );
  await row.getByLabel("Decision reason").fill("Checked both commits");
  await row
    .getByRole("button", { name: "Approve and create draft PR" })
    .click();
  await reviewer
    .locator('a[href="https://github.com/example/widgets/pull/103"]')
    .waitFor();
} finally {
  await browser.close();
}
