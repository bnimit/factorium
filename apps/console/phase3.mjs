import { chromium } from "playwright-core";
import assert from "node:assert/strict";
const browser = await chromium.launch({ channel: "chrome" });
try {
  const base =
    "http://127.0.0.1:" +
    process.env.FACTORIUM_PORT +
    "/?run=" +
    process.env.RUN;
  const page = await browser.newPage();
  page.setDefaultTimeout(6000);
  for (const identity of ["EDITOR", "REVIEWER"]) {
    await page.goto("about:blank");
    await page.goto(base + "#" + process.env[identity]);
    await page.locator('[data-connection="Live"]').waitFor();
    await page.getByText("Discovery evidence", { exact: false }).click();
    await page
      .getByText("market:1 · Synthetic comparison", { exact: false })
      .first()
      .waitFor();
    await page.getByText("Verified patch", { exact: false }).click();
    await page.getByText("Network egress denied", { exact: false }).waitFor();
    await page.getByText("System prompt").click();
    await page.getByLabel("Prompt version").waitFor();
    await page
      .getByLabel("Prompt change reason")
      .fill("Check the local contract");
    if (identity === "EDITOR") {
      const prompt = page.getByLabel("Versioned system prompt");
      await prompt.fill(
        (await prompt.inputValue()) + "\nPreserve independent checks.",
      );
      await page.getByText("Save and evaluate").click();
      await page.getByText("Saved v4 for review").waitFor();
    } else {
      assert.equal(await page.getByLabel("Prompt version").inputValue(), "4");
      await page.getByText("Activate for future runs").click();
      await page.getByText("Run v1 · Active v4").waitFor();
      await page.getByLabel("Prompt version").selectOption("1");
      await page.getByLabel("Prompt change reason").fill("Rollback");
      await page.getByText("Activate for future runs").click();
      await page.getByText("Run v1 · Active v1").waitFor();
    }
  }
  assert.equal(await page.locator(".node:not(.gate)").count(), 20);
  await page.getByText("Run plan · feature", { exact: false }).click();
  await page.getByText("19 validated reports", { exact: false }).waitFor();
  await page.goto(base.replace(process.env.RUN, process.env.DISCOVERY));
  await page.locator('[data-connection="Live"]').waitFor();
  assert.equal(
    await page.locator(".node:not(.gate)[data-state=outside]").count(),
    15,
  );
  await page.locator("#backend").click();
  await page.getByText("Discovery ends at G1").first().waitFor();
  console.log("PASS browser registry draft, review and rollback");
} finally {
  await browser.close();
}
