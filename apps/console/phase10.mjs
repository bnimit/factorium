import assert from "node:assert/strict";
import { chromium } from "playwright-core";
const browser = await chromium.launch({ channel: "chrome", headless: true });
try {
  const context = await browser.newContext({
    viewport: { width: 375, height: 850 },
    reducedMotion: "reduce",
  });
  const page = await context.newPage();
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
  await click("Open working preview");
  const preview = page.getByRole("region", { name: "Working preview" });
  await preview.getByText("Drill", { exact: true }).waitFor();
  const stale = await page.context().newPage();
  await stale.goto(page.url());
  await stale
    .getByRole("button", { name: "Lend", exact: true })
    .first()
    .click();
  await stale.getByLabel("Borrower").fill("Alex");
  await stale.getByLabel("Due date").fill("2026-05-13");
  await button("Lend").first().press("Enter");
  await page.getByLabel("Borrower").fill("Sam");
  await page.getByLabel("Due date").fill("2026-05-12");
  await page.route(
    "**/previews",
    async (route) => {
      if (route.request().method() !== "POST") return route.continue();
      const res = await route.fetch();
      assert.equal(res.status(), 200);
      await route.abort("failed");
    },
    { times: 1 },
  );
  await click("Lend item");
  await click("Retry save");
  await preview.getByText("Sam", { exact: true }).waitFor();
  await stale.getByRole("button", { name: "Lend item" }).click();
  await stale.getByText(/A newer save exists/).waitFor();
  await stale.close();
  // Fix the display clock independently of the machine running the API.
  await page.route("**/previews", async (route) => {
    if (route.request().method() !== "GET") return route.continue();
    const response = await route.fetch();
    await route.fulfill({
      response,
      json: { ...(await response.json()), today: "2026-05-13" },
    });
  });
  await page.reload();
  await preview.getByText("Sam", { exact: true }).waitFor();
  await button("Lend").click();
  await page.getByLabel("Borrower").fill("Today");
  await page.getByLabel("Due date").fill("2026-05-13");
  await click("Lend item");
  await preview.getByText("Today", { exact: true }).waitFor();
  await click("Overdue");
  await preview.getByText("Sam", { exact: true }).waitFor();
  assert.equal(await preview.getByText("Ladder", { exact: true }).count(), 0);
  assert(
    await page.evaluate(() => document.documentElement.scrollWidth <= 375),
  );
  await click("Record return");
  await preview.getByText("Nothing overdue.").waitFor();
  await click("Catalog");
  assert.equal(await button("Lend").count(), 1);
  await click("Record return");
  await preview
    .getByText("Today", { exact: true })
    .waitFor({ state: "hidden" });
  assert.equal(await button("Lend").count(), 2);
  await preview.getByText(/Edit & compare/).click();
  await page
    .getByLabel("Describe a change")
    .fill("Show me what is due this week too");
  await click("Propose change");
  await preview.getByText(/Sunday inclusive/).waitFor();
  await click("Apply revision");
  await button("Due this week").waitFor();
  assert(
    await page.evaluate(() => document.documentElement.scrollWidth <= 375),
  );
  for (const [name, day] of [
    ["Past", 12],
    ["Current", 13],
    ["Sunday", 17],
    ["Monday", 18],
  ]) {
    if (day > 13) {
      await page.getByLabel("New Tool").fill("Tool " + day);
      await click("Add to catalog");
      await preview.getByText("Tool " + day, { exact: true }).waitFor();
    }
    await button("Lend").first().click();
    await page.getByLabel("Borrower").fill(name);
    await page.getByLabel("Due date").fill("2026-05-" + day);
    await click("Lend item");
    await preview
      .getByRole("heading", { name: "Catalog", exact: true })
      .waitFor();
    const borrowers = await preview
      .locator(".trial-row div span:first-of-type")
      .allTextContents();
    assert.equal(
      borrowers.filter((text) => text === name).length,
      1,
      JSON.stringify(borrowers),
    );
  }
  async function checkWeek() {
    await click("Due this week");
    assert.deepEqual(
      await preview
        .locator(".trial-row div span:first-of-type")
        .allTextContents(),
      ["Current", "Sunday"],
    );
  }
  await checkWeek();
  await preview.getByText(/Edit & compare/).click();
  await click("Undo last edit");
  await click("Apply revision");
  await button("Due this week").waitFor({ state: "detached" });
  await preview.getByText("Monday", { exact: true }).waitFor();
  await preview.getByText(/Edit & compare/).click();
  await page.getByLabel("Restore revision").selectOption("1");
  await click("Apply revision");
  await checkWeek();
  await click("Catalog");
  console.log("PASS inclusive UTC week and non-destructive undo and restore");
  await page.setViewportSize({ width: 1280, height: 900 });
  await page.getByLabel("New Tool").fill("Saw");
  await click("Add to catalog");
  await preview.getByText("Saw", { exact: true }).waitFor();
  page.once("dialog", (d) => d.accept());
  await click("Reset sample");
  await preview.getByText("Sample restored.").waitFor();
  assert.equal(await preview.getByText("Saw", { exact: true }).count(), 0);
  console.log(
    "PASS working preview, lost response, conflicting tabs, reload, keyboard, mobile, overdue, return and reset",
  );
  await preview.getByText("Behavior checks · Untested").click();
  await click("Run behavior checks");
  await preview.getByText("Behavior checks · Passed").waitFor();
  await preview.getByLabel("Save my simulated").check();
  await click("Start practice");
  await click("Show a hint");
  await page
    .getByRole("dialog")
    .getByRole("button", { name: "Record return" })
    .click();
  await preview.getByText(/Completed with help/).waitFor();
  await click("Withdraw simulation");
  await preview.getByText("Behavior checks · Untested").waitFor();
  console.log("PASS isolated checks, assisted simulation and withdrawal");
  const startTrial = async (note, rule) => {
    await page.goto("http://127.0.0.1:" + process.argv[2] + "/?page=ideas");
    await page.getByLabel("Idea note").fill(note);
    await click("Save idea");
    await page.getByLabel("Which rule").selectOption(rule);
    await click("Continue with this task");
    await click("Review task");
    await page.getByLabel("I confirm the rules").check();
    await click("Start discovery");
    await page
      .getByText("Gather more evidence", { exact: true })
      .waitFor({ timeout: 22000 });
    await click("Switch to demo reviewer");
    await page
      .getByLabel("Product decision reason")
      .fill("Bounded local usability check");
    await click("Test the idea");
    await page.getByText(/Return to the operator/).waitFor();
    await click("Switch to demo operator");
    await click("Open working preview");
  };
  await startTrial("Reserve a meeting room for the workshop", "overlap");
  await button("Book").first().click();
  await preview.getByLabel("Guest").fill("Robin");
  await preview.getByLabel("Start · UTC").fill("2026-05-13T10:00");
  await preview.getByLabel("End · UTC").fill("2026-05-13T11:00");
  await click("Book time");
  await preview.getByText("1 scheduled").waitFor();
  await click("Schedule");
  await preview.getByText("Robin").waitFor();
  await click("Cancel booking");
  await preview.getByText("No bookings yet.").waitFor();
  await startTrial("Track homework deadlines", "unique");
  await click("New item");
  await preview.getByLabel("Item name").fill("Read chapter 1");
  await preview.getByLabel("Due date").fill("2020-10-15");
  await click("Add item");
  await preview.getByText("Read chapter 1").waitFor();
  await preview
    .getByRole("group", { name: "Preview screens" })
    .getByRole("button", { name: "Overdue", exact: true })
    .click();
  await click("Complete");
  await preview.getByText("Nothing overdue.").waitFor();
  console.log("PASS booking and task tracking across all three screens");
  await preview.getByText("Preview handoff & downloads").click();
  await click("Inspect handoff");
  await preview.getByText("Unreviewed draft", { exact: true }).waitFor();
  assert.equal(await button("Reviewed JSON").count(), 0);
  const download = page.waitForEvent("download");
  await click("Draft JSON");
  const file = await (await download).path();
  await page.goto("http://127.0.0.1:" + process.argv[2] + "/?page=ideas");
  await page.getByText("Open a Studio JSON copy").click();
  await page.getByLabel("Preview file").setInputFiles(file);
  await preview.getByText("Unreviewed copy · Temporary").waitFor();
  await preview.getByText(/AC2 passed/).waitFor();
  await click("New item");
  await preview.getByLabel("Item name").fill("New isolated entry");
  await preview.getByLabel("Due date").fill("2026-05-01");
  await click("Add item");
  await preview.getByText("New isolated entry").waitFor();
  await click("Close local copy");
  console.log(
    "PASS unreviewed download, compatible fresh replay and isolated interaction",
  );
  await page.goto(
    "http://127.0.0.1:" +
      process.argv[2] +
      "/?page=ideas&idea=" +
      encodeURIComponent(process.argv[3]),
  );
  await preview.getByText("Behavior checks · Untested").click();
  await click("Run behavior checks");
  await preview.getByText("Behavior checks · Passed").waitFor();
  await preview.getByText("Preview handoff & downloads").click();
  await click("Inspect handoff");
  await page.getByLabel("I checked this scope").check();
  await click("Submit for handoff review");
  await preview
    .getByText("Waiting for independent review", { exact: true })
    .waitFor();
  await click("Switch to demo reviewer");
  await page.getByText("Review Studio handoff", { exact: true }).click();
  await click("Inspect handoff");
  await page
    .getByLabel("Handoff reason")
    .fill("Fictional task and capacity checked");
  await page.getByLabel("I checked this scope").check();
  await click("Approve handoff");
  await page
    .getByText("Decision recorded. Return to the operator.", { exact: true })
    .waitFor();
  await click("Switch to demo operator");
  await preview.getByText("Preview handoff & downloads").click();
  await click("Inspect handoff");
  await preview.getByText(/Current receipt/).waitFor();
  const reviewed = page.waitForEvent("download");
  await click("Reviewed Markdown");
  assert((await reviewed).suggestedFilename().endsWith(".md"));
  console.log("PASS independent Studio handoff and reviewed download");
  const saveNote = async (note) => {
    await page.goto("http://127.0.0.1:" + process.argv[2] + "/?page=ideas");
    await page.getByLabel("Idea note").fill(note);
    await click("Save idea");
    await page.locator(".idea-scope").waitFor();
    assert.equal(await page.locator(".studio-modes").isVisible(), false);
  };
  await page.setViewportSize({ width: 375, height: 850 });
  await saveNote("Android audio diary with automatic tagging and grouping");
  assert.deepEqual(
    await page.locator(".scope-choice strong").allTextContents(),
    [
      "Capture voice notes on Android",
      "Keep a daily journal",
      "Automatically label entries",
      "Automatically group entries",
    ],
  );
  await page.getByLabel(/Automatically group entries/).uncheck();
  await click("Draft a plan from this idea");
  const criteria = await page.getByLabel("What should work").inputValue();
  assert.match(criteria, /recording on Android/);
  assert.match(criteria, /relevant label/);
  assert.doesNotMatch(criteria, /unrelated|overdue|booking/);
  await click("Return to saved idea");
  assert(!(await page.getByLabel(/Automatically group entries/).isChecked()));
  assert(
    await page.evaluate(() => document.documentElement.scrollWidth <= 375),
  );
  await saveNote("Compare recipes from cookbooks and books about food");
  await page.getByLabel("Who needs this most?").fill("Home cooks");
  await click("Next question");
  await page
    .getByLabel("How will you know it helped?")
    .fill("Compare two alternatives side by side");
  await click("Save answers");
  await click("Draft a plan from this idea");
  assert.equal(
    await page.getByLabel("What should work").inputValue(),
    "Compare two alternatives side by side",
  );
  assert.equal(
    await page.getByLabel("Who is this for?").inputValue(),
    "Home cooks",
  );
  await saveNote(
    "Track voice recordings of interviews without sharing or reminders",
  );
  assert.equal(await page.locator(".scope-choice").count(), 1);
  await click("Set a privacy preference");
  await page
    .getByLabel("What should we avoid?")
    .fill("Keep audio on the device");
  await click("Save answers");
  await click("Draft a plan from this idea");
  assert.equal(
    await page.getByLabel("Anything to leave out?").inputValue(),
    "Keep audio on the device",
  );
  await saveNote("Lend tools and reserve rooms");
  console.log(
    "PASS planning from a note, scope selection, manual outcomes, unrelated and ambiguous ideas",
  );
  assert.deepEqual(errors, []);
  console.log(
    "PASS mobile note to limited trial, clarification, consent and reviewer controls",
  );
} finally {
  await browser.close();
}
