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
  await click("Continue");
  await page.getByRole("alert").waitFor();
  await label("GitHub repository").fill("example/warehouse");
  await label("Project name").fill("Fast inventory");
  await label("Problem statement").fill("Find items with the keyboard.");
  await label("Acceptance criteria").fill("Enter opens the first item");
  await page
    .locator("input[type=file]")
    .setInputFiles({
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
  assert.deepEqual(errors, []);
  console.log("PASS intake, mobile, attachment, persistence and launch");
} finally {
  await browser.close();
}
