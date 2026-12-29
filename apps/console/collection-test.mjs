// Independent read-only checks on a populated fictional collection.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { chromium } from "playwright-core";

const { url, example } = JSON.parse(readFileSync(0, "utf8"));
const origin = new URL(url).origin;
assert.match(origin, /^http:\/\/127\.0\.0\.1:\d+$/);
const stock = example === "stock";
const browser = await chromium.launch({ channel: "chrome" });
try {
  const page = await browser.newPage({ reducedMotion: "reduce" });
  page.setDefaultTimeout(6000);
  await page.route("**/*", (r) =>
    new URL(r.request().url()).origin === origin ? r.continue() : r.abort(),
  );
  await page.goto(url);
  const rows = page.locator(".record");
  await rows.nth(1).waitFor();
  const search = page.getByRole("searchbox");
  for (const width of [1220, 375, 320]) {
    await page.setViewportSize({ width, height: 860 });
    assert(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= innerWidth,
      ),
    );
    if (width !== 320 && process.env.SANDBOX_SCREENSHOTS) {
      await page.screenshot({
        path: join(
          process.env.SANDBOX_SCREENSHOTS,
          (stock ? "inventory" : "journal") +
            (width === 375 ? "-phone" : "") +
            ".png",
        ),
        fullPage: true,
      });
    }
    await search.fill(stock ? "LINEN" : "violet");
    assert.equal(await rows.count(), 1);
    await search.fill("");
    assert.equal(await rows.count(), 2);
  }
  await rows.first().press("Enter");
  assert(
    await page
      .locator("form input")
      .first()
      .evaluate((el) => el === document.activeElement),
  );
} finally {
  await browser.close();
}
