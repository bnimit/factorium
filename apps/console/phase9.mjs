import { chromium } from "playwright-core";
import assert from "node:assert/strict";
const browser = await chromium.launch({ channel: "chrome", headless: true });
try {
  const page = await browser.newPage({
    viewport: { width: 375, height: 850 },
    reducedMotion: "reduce",
  });
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.setDefaultTimeout(8000);
  const click = (name) =>
    page.getByRole("button", { name, exact: true }).click();
  const base = "http://127.0.0.1:" + process.argv[2];
  await page.goto(base);
  await click("Start local session");
  await page.getByLabel("Your idea").fill("Help my parents track bills");
  await click("Save idea");
  await page.getByLabel("Summary").fill("Family tracker");
  await page.getByLabel("Who needs this most?").fill("My parents");
  await click("Next question");
  await click("I’m unsure");
  await click("Save changes");
  await page.getByRole("heading", { name: "Family tracker" }).waitFor();
  await page.reload();
  await page.getByLabel("How do they do it now?").waitFor();
  assert.equal(await page.locator(".squad button").count(), 20);
  assert(
    await page.evaluate(() => document.documentElement.scrollWidth <= 375),
  );
  assert.deepEqual(errors, []);
  console.log("PASS mobile, 20 roles, resume and guided answers");
} finally {
  await browser.close();
}
