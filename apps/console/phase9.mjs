import { readFileSync } from "node:fs";
import { chromium } from "playwright-core";
import { execFileSync } from "node:child_process";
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
  await page.context().setOffline(true);
  await page.getByText(/Offline · Your unsaved/).waitFor();
  await page.context().setOffline(false);
  await page.getByText(/Offline · Your unsaved/).waitFor({ state: "hidden" });
  assert.equal(
    await page.getByLabel("Who needs this most?").inputValue(),
    "My parents",
  );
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
  await page.getByText(/Security owner ·/).waitFor();
  const admin = await browser.newPage();
  admin.setDefaultTimeout(8000);
  await admin.context().addCookies([
    {
      name: "factorium",
      value: readFileSync(0, "utf8").split("=")[1],
      url: base,
    },
  ]);
  await admin.goto(page.url());
  await admin
    .getByLabel("Readiness review reason")
    .fill("Verified local boundaries");
  await admin.getByLabel("I checked scope").check();
  await admin.getByRole("button", { name: "Approve security scope" }).click();
  await admin.getByText(/Security reviewed by/).waitFor();
  await admin.close();
  await click("Switch to demo reviewer");
  await page
    .getByLabel("Readiness review reason")
    .fill("Checked independent QA and rollout");
  await page.getByLabel("I checked scope").check();
  await click("Approve planning handoff");
  await page.getByText("Reviewed", { exact: true }).waitFor();
  await click("Switch to demo operator");
  await page.getByText("Verification receipt").click();
  const receipt = await page.locator("[data-receipt]").innerText();
  await page.getByText("Download reviewed handoff").click();
  async function download(name) {
    const job = page.waitForEvent("download");
    await click(name);
    return (await job).path();
  }
  execFileSync("python3", [
    "-B",
    "tools/verify_idea.py",
    await download("Download JSON"),
    "--receipt",
    receipt,
    "--markdown",
    await download("Download Markdown"),
  ]);
  assert(
    await page.evaluate(() => document.documentElement.scrollWidth <= 375),
  );
  console.log(
    "PASS keyboard preview, G2 review, JSON and Markdown verified against receipt",
  );
  assert.deepEqual(errors, []);
  console.log("PASS mobile, 20 roles, resume and guided answers");
} finally {
  await browser.close();
}
