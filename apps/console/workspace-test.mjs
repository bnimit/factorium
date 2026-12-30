import { createRequire } from "node:module";
const { chromium } = createRequire(import.meta.url)("playwright-core");
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
const { url, checks } = JSON.parse(readFileSync(0, "utf8"));
const browser = await chromium.launch({ channel: "chrome" });
const origin = new URL(url).origin;
const context = await browser.newContext({
  viewport: { width: 375, height: 840 },
  serviceWorkers: "block",
  acceptDownloads: false,
  reducedMotion: "reduce",
});
await context.route("**/*", (route) =>
  new URL(route.request().url()).origin === origin
    ? route.continue()
    : route.abort(),
);
let step = 0,
  criterion = "",
  operation = "startup";
try {
  const page = await context.newPage();
  page.setDefaultTimeout(6000);
  await page.goto(url);
  const post = async (data) =>
    (
      await context.request.post(origin + "/entries", {
        data: JSON.parse(data),
        headers: { Authorization: "Bearer " + new URL(url).hash.slice(1) },
      })
    ).status();
  let completed = 0;
  for (const check of checks) {
    criterion = check.id;
    step = 0;
    for (const [op, a, b] of check.steps) {
      step++;
      operation = op;
      if (op === "click")
        await page
          .getByRole("button", { name: a, exact: true })
          .first()
          .click();
      else if (op === "fill")
        await page.getByLabel(a, { exact: true }).first().fill(b);
      else if (op === "see") await page.getByText(a).first().waitFor();
      else if (op === "reload") await page.reload();
      else if (op === "conflict") assert.equal(await post(a), 409);
      else if (op === "race")
        assert.deepEqual(
          (await Promise.all([post(a), post(b)])).sort(),
          [200, 409],
        );
      else throw Error("unknown check");
    }
    completed++;
  }
  for (const width of [1280, 768, 375]) {
    operation = "layout";
    await page.setViewportSize({ width, height: 840 });
    await page.reload();
    await page
      .locator("button:enabled,input:enabled,select:enabled")
      .first()
      .waitFor();
    await page.keyboard.press("Tab");
    operation = "keyboard";
    assert(await page.evaluate(() => document.activeElement !== document.body));
    operation = "layout";
    assert(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= innerWidth,
      ),
    );
  }
  console.log(JSON.stringify({ completed, widths: [1280, 768, 375] }));
} catch (error) {
  console.log(
    JSON.stringify({
      failure: {
        criterion,
        step,
        operation,
        kind:
          error.name === "TimeoutError"
            ? "missing or inaccessible action"
            : error.name === "AssertionError"
              ? "unexpected result"
              : "browser unavailable",
      },
    }),
  );
} finally {
  await browser.close();
}
