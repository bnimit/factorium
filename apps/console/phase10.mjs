import assert from "node:assert/strict";
import { chromium } from "playwright-core";
const browser = await chromium.launch({ channel: "chrome", headless: true });
try {
  const page = await browser.newPage({
    viewport: { width: 375, height: 850 },
    reducedMotion: "reduce",
  });
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.setDefaultTimeout(12000);
  const button = (name) => page.getByRole("button", { name, exact: true });
  const click = (name) => button(name).click();
  await page.goto("http://127.0.0.1:" + process.argv[2]);
  await click("Start local session");
  await page
    .getByLabel("Your idea")
    .fill("Lend equipment to neighbors and send reminders");
  await click("Save idea");
  await page.getByText(/Real reminders/).waitFor();
  await page.getByLabel("Which rule").selectOption("unsure");
  assert(await button("Continue with this task").isDisabled());
  await page.getByLabel("Which rule").selectOption("one");
  await click("Continue with this task");
  await page.getByLabel("Who will use").fill("Library volunteers");
  await click("Review task");
  await page.getByText("AC2 · Prevent conflicts", { exact: true }).waitFor();
  assert(await button("Start discovery").isDisabled());
  await page.getByLabel("I confirm the rules").check();
  await click("Start discovery");
  await page
    .getByText("Gather more evidence", { exact: true })
    .waitFor({ timeout: 22000 });
  await click("Switch to demo reviewer");
  await page
    .getByLabel("Product decision reason")
    .fill("Allow an isolated trial only");
  assert(await button("Fund definition").isDisabled());
  await click("Test the idea");
  await page.getByText(/Return to the operator/).waitFor();
  await click("Switch to demo operator");
  await button("Reopen discovery").waitFor();
  await page.getByText(/Limited experiment approved/).waitFor();
  assert(
    await page.evaluate(() => document.documentElement.scrollWidth <= 375),
  );
  assert.deepEqual(errors, []);
  console.log(
    "PASS mobile note to limited trial, clarification, consent and reviewer controls",
  );
} finally {
  await browser.close();
}
