import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { chromium } from "playwright-core";
import assert from "node:assert/strict";
const browser = await chromium.launch({ channel: "chrome", headless: true });
try {
  const page = await browser.newPage({
    viewport: { width: 1280, height: 1000 },
  });
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.setDefaultTimeout(8000);
  const click = (name) => page.getByRole("button", { name }).click();
  const label = (name) => page.getByLabel(name);
  const base = "http://127.0.0.1:" + process.argv[2];
  await page.goto(base);
  await click("Start local session");
  await click("Detailed setup");
  await click("Continue");
  await page.getByRole("alert").waitFor();
  await label("GitHub repository").fill("example/warehouse");
  await label("Project name").fill("Fast inventory");
  await label("Problem statement").fill("Find items with the keyboard.");
  await label("Acceptance criteria").fill("Enter opens the first item");
  await page.locator("input[type=file]").setInputFiles({
    name: "scope.md",
    mimeType: "text/markdown",
    buffer: Buffer.from("<b>Plain text</b>"),
  });
  await page.waitForFunction(
    () =>
      document.querySelector("textarea:last-of-type") &&
      [...document.querySelectorAll("textarea")].some((x) =>
        x.value.includes("Plain text"),
      ),
  );
  await click("Continue");
  await click("Continue");
  await page.getByRole("alert").waitFor();
  await click("Fill empty fields");
  await page.setViewportSize({ width: 320, height: 760 });
  assert(
    await page.evaluate(() => document.documentElement.scrollWidth <= 320),
  );
  await click("Continue");
  await label("Discovery brief").check();
  await label("I confirm").check();
  await click("Save project");
  await page.waitForURL(/page=projects/);
  await page.getByRole("heading", { name: "Fast inventory" }).waitFor();
  await page.reload();
  await page.getByRole("heading", { name: "Fast inventory" }).waitFor();
  await page.getByText("Project brief").first().click();
  assert(
    (await page.locator("pre").first().textContent()).includes(
      "<b>Plain text</b>",
    ),
  );
  await page.setViewportSize({ width: 1280, height: 1000 });
  await page.getByRole("button", { name: "Start factory" }).first().click();
  await page.waitForURL(/run=factory-/);
  await page.locator("#backend").waitFor();
  page.setDefaultTimeout(25000);
  await page.locator('#G1[data-state="needs_review"]').waitFor();
  assert.equal(await page.locator(".node").count(), 26);
  await page.getByRole("heading", { name: "Fast inventory" }).waitFor();
  assert(!(await page.locator("body").innerText()).includes("GeoJSON"));
  await page.locator("#intake").click();
  assert((await page.locator("#inspector").innerText()).includes("Find items"));
  await page.goto(base + "/?page=approvals");
  await page.getByText("Review package").click();
  await click("Switch to demo reviewer");
  await label("Review reason").fill("Scope and evidence checked");
  await click("Approve G1");
  await page.getByRole("heading", { name: "Handoff ready" }).waitFor();
  await page.reload();
  const download = page.waitForEvent("download");
  await click("Download handoff");
  execFileSync("python3", [
    "-B",
    "tools/verify_package.py",
    await (await download).path(),
  ]);
  const packet = JSON.parse(
    readFileSync(await (await download).path(), "utf8"),
  );
  assert.equal(packet.package.brief.title, "Fast inventory");
  assert.equal(packet.reviews[0].subject, packet.receipt.subject);
  assert.equal(packet.package.reports.length, 5);
  await page.goto(base + "/?page=audit");
  await page
    .getByText(/factory.review/)
    .first()
    .waitFor();
  await click("Switch to demo operator");
  await page.getByRole("button", { name: "Switch to demo reviewer" }).waitFor();
  await page.goto(base);
  await click("Detailed setup");
  await label("GitHub repository").fill(
    "https://github.com/example/search.git",
  );
  await label("Project name").fill("Accessible search");
  await label("Problem statement").fill(
    "Keyboard search needs focus recovery.",
  );
  await label("Acceptance criteria").fill(
    "Escape dismisses search\nFocus returns to the trigger",
  );
  await click("Continue");
  await click("Fill empty fields");
  await click("Continue");
  await label("I confirm").check();
  await click("Start factory");
  await page.waitForURL(/run=factory-/);
  await click("Switch to demo reviewer");
  for (const gate of ["G1", "G2", "G3"]) {
    await page.locator("#" + gate + '[data-state="needs_review"]').waitFor();
    await page.getByRole("button", { name: "Approve " + gate }).waitFor();
    await label("Review reason").fill("Checked local planning package " + gate);
    await click("Approve " + gate);
  }
  await page.getByRole("heading", { name: "Handoff ready" }).waitFor();
  const full = page.waitForEvent("download");
  await click("Download handoff");
  const result = await (await full).path();
  execFileSync("python3", ["-B", "tools/verify_package.py", result]);
  assert.equal(
    JSON.parse(readFileSync(result, "utf8")).package.reports.length,
    19,
  );
  await page.goto(base);
  await click("Switch to demo operator");
  await page.setViewportSize({ width: 360, height: 840 });
  await label("Your idea").fill("A shared shopping list my family can search");
  await click("Draft my plan");
  assert(
    (await label("What should work").inputValue()).includes("matching search"),
  );
  await label("Project name").fill("Shopping list");
  await click("Back");
  await label("Your idea").fill("Remind my family about groceries");
  await click("Draft my plan");
  assert.equal(await label("Project name").inputValue(), "Shopping list");
  const revised = await label("What should work").inputValue();
  assert.match(revised, /reminder/);
  assert.doesNotMatch(revised, /matching search/);
  await label("I used only").check();
  assert(
    await page.evaluate(() => document.documentElement.scrollWidth <= 360),
  );
  await click("Start factory");
  await page.waitForURL(/run=factory-/);
  await page.getByRole("heading", { name: "Shopping list" }).waitFor();
  await page.locator('#G1[data-state="needs_review"]').waitFor();
  assert.equal(await page.locator(".node").count(), 26);
  assert.deepEqual(errors, []);
  console.log(
    "PASS intake, mobile, attachment, persistence, live review, audit and downloaded handoff",
  );
} finally {
  await browser.close();
}
