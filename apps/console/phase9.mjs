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
  await page.getByLabel("Bill tracker simulation").selectOption("supported");
  await page.getByLabel("I used fictional").check();
  await click("Start discovery");
  await page
    .getByText("Test a first release", { exact: true })
    .waitFor({ timeout: 18000 });
  await click("Switch to demo reviewer");
  await page
    .getByLabel("Product decision reason")
    .fill("One bounded experiment");
  await click("Fund definition");
  await page.getByText("Return to the operator", { exact: false }).waitFor();
  await click("Switch to demo operator");
  await click("Open prototype");
  const key = async (name) => {
    const b = page.getByRole("button", { name, exact: true });
    await b.focus();
    await b.press("Enter");
  };
  await key("Add two examples");
  await key("Simulate interruption");
  await page.getByText(/Save interrupted/).waitFor();
  await key("Retry");
  await page.getByText(/1 remaining/).waitFor();
  await key("Undo");
  await page.getByText(/2 remaining/).waitFor();
  await page.getByLabel("Fictional observation").fill("Both records restored");
  await page.getByLabel("Simulation only").check();
  await click("Record pass");
  await page
    .getByText(/Simulated pass/)
    .first()
    .waitFor();
  await click("Prepare technical plan");
  await page
    .getByText(/2–5 days/)
    .first()
    .waitFor();
  await page.getByText(/W-F1/).click();
  await page.getByText(/QA · AC1/).waitFor();
  assert.deepEqual(errors, []);
  console.log("PASS mobile, 20 roles, resume and guided answers");
} finally {
  await browser.close();
}
