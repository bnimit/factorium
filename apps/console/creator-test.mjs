import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
const { origin, token, stage } = JSON.parse(readFileSync(0, "utf8"));
assert.match(origin, /^http:\/\/127\.0\.0\.1:\d+$/);
const browser = await chromium.launch({ channel: "chrome" });
try {
  const context = await browser.newContext({
    viewport: { width: 375, height: 824 },
    extraHTTPHeaders: { authorization: "Bearer " + token },
  });
  await context.route("**/*", (r) =>
    new URL(r.request().url()).origin === origin ? r.continue() : r.abort(),
  );
  const page = await context.newPage();
  page.setDefaultTimeout(6500);
  const click = async (name) =>
    page.getByRole("button", { name, exact: true }).click();
  await page.goto(origin + "/products");
  await page
    .getByRole("link", { name: "Create a product", exact: true })
    .click();
  const note = "Journal with Android voice notes and group them automatically";
  await page.getByLabel("Your idea").fill(note);
  await click("Save my idea");
  await page.waitForURL(/product=/);
  await page.getByText(note, { exact: true }).waitFor();
  assert(
    !/Lend & return|Book a time|Track progress/.test(
      await page.locator("body").innerText(),
    ),
  );
  const other = await context.newPage();
  other.setDefaultTimeout(5500);
  await other.goto(page.url());
  await other.getByLabel("Who is this for?").fill("Stale author");
  await page.getByLabel("Who is this for?").fill("Journal owners");
  await click("Save brief");
  await page.getByText("Saved · v2").waitFor();
  await other.getByRole("button", { name: "Save brief", exact: true }).click();
  await other.getByText(/Newer version available/).waitFor();
  await page.reload();
  assert.equal(
    await page.getByLabel("Who is this for?").inputValue(),
    "Journal owners",
  );
  await click("Pause saved draft");
  await page.getByText("Draft paused").waitFor();
  await page.reload();
  await click("Resume draft");
  await page.getByLabel("Who is this for?").waitFor();
  assert(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= innerWidth,
    ),
  );
  console.log(
    "PASS creator entry, manual privacy, stale second tab and mobile resume",
  );
} finally {
  await browser.close();
}
