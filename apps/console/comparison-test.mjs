import { chromium } from "playwright-core";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
const { origin, admin } = JSON.parse(readFileSync(0, "utf8"));
assert.match(origin, /^http:\/\/127\.0\.0\.1:\d+$/);
const browser = await chromium.launch({ channel: "chrome" });
try {
  const page = await browser.newPage({
    viewport: { width: 360, height: 800 },
    extraHTTPHeaders: { authorization: "Bearer " + admin },
  });
  page.setDefaultTimeout(3500);
  await page.route("**/*", (r) =>
    new URL(r.request().url()).origin === origin ? r.continue() : r.abort(),
  );
  await page.goto(origin + "/settings");
  await page.locator("#vendor").selectOption("openai");
  await page.getByLabel("Compare preference").selectOption("quality");
  await page.getByRole("button", { name: "Preview route" }).press("Enter");
  await page.getByText(/Comparison only · gpt-test/).waitFor();
  await page.getByLabel("Agent to preview").selectOption("security");
  assert.equal(await page.locator("#quote").innerText(), "");
  await page.getByRole("button", { name: "Preview route" }).click();
  await page.getByText(/Comparison blocked · role/).waitFor();
  assert(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= innerWidth,
    ),
  );
  assert(await page.locator("#save").isDisabled());
  console.log("PASS read-only route comparison and blocked role on mobile");
} finally {
  await browser.close();
}
