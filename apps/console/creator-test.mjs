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
  const note =
    stage === "grounded_scope"
      ? "Track seed packets in my shed"
      : "Journal with Android voice notes and group them automatically";
  await page.getByLabel("Your idea").fill(note);
  await click("Save my idea");
  await page.waitForURL(/product=/);
  await page.getByText(note, { exact: true }).waitFor();
  assert(
    !/Lend & return|Book a time|Track progress/.test(
      await page.locator("body").innerText(),
    ),
  );
  if (stage === "grounded_scope") {
    const fill = async (name, value) =>
      page.getByLabel(name, { exact: true }).fill(value);
    for (const [name, value] of [
      ["Who is this for?", "Gardeners"],
      ["What do they need to do?", "Count seed packets"],
      ["What should change for them?", "Avoid duplicates"],
      ["Which devices will they use?", "One laptop"],
      ["What information will they keep?", "Inventory"],
      ["Where must it run?", "Browser"],
      ["What must it leave out?", "Sharing"],
    ])
      await fill(name, value);
    await click("Confirm brief");
    await page.getByText(/Unvalidated hypothesis/).waitFor();
    await click("Plan first release");
    for (const [name, value] of [
      ["What could they use instead?", "Paper"],
      ["What would you ask a potential user?", "How do you count them?"],
      ["What might go wrong?", "Data loss"],
      ["Example input and expected result", "Two plus three gives five"],
      ["How will data be stored and deleted?", "Private, clear from browser"],
      ["What can wait?", "Sharing"],
    ])
      await fill(name, value);
    await click("Review release");
    const approve = page.getByRole("button", { name: "Approve scope" });
    await approve.waitFor();
    assert(await approve.isDisabled());
    await page.getByLabel(/I accept this/).check();
    await approve.click();
    await page.getByText(/Scope · approved/).waitFor();
    await page.reload();
    await page.getByText(/Scope · approved/).waitFor();
    await click("Add evidence");
    await fill("Source name", "Garden notes");
    await fill("Supplied excerpt", "🌱 Counted seeds today.");
    await fill("Exact supporting words", "Wrong quote");
    await fill("What remains uncertain?", "One example");
    await page.getByLabel(/I have permission/).check();
    assert(
      await page.getByRole("button", { name: "Save evidence" }).isDisabled(),
    );
    await fill("Exact supporting words", "Counted seeds");
    await click("Save evidence");
    await page.getByText("Counted seeds", { exact: true }).waitFor();
    assert.equal(await page.getByText(/Scope · approved/).count(), 0);
    // Advance the tab clock independently. Returning to the tab must hide stale content.
    await page.evaluate(() => {
      const future = Date.now() + 31 * 86400000;
      Date.now = () => future;
      document.dispatchEvent(new Event("visibilitychange"));
    });
    await page.getByText(/Evidence permission expired/).waitFor();
    assert.equal(
      await page.getByText("Counted seeds", { exact: true }).count(),
      0,
    );
    await page.reload();
    page.once("dialog", (dialog) => dialog.accept());
    await click("Withdraw evidence");
    await page.getByText(/Unvalidated hypothesis/).waitFor();
    assert(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= innerWidth,
      ),
    );
    console.log(
      "PASS mobile scope review, consent, invalid citation and withdrawal",
    );
  } else {
    const other = await context.newPage();
    other.setDefaultTimeout(5500);
    await other.goto(page.url());
    await other.getByLabel("Who is this for?").fill("Stale author");
    await page.getByLabel("Who is this for?").fill("Journal owners");
    await click("Save brief");
    await page.getByText("Saved · v2").waitFor();
    await other
      .getByRole("button", { name: "Save brief", exact: true })
      .click();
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
  }
} finally {
  await browser.close();
}
