import { chromium } from "playwright-core";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
const { origin, operator, reviewer, admin } = JSON.parse(
  readFileSync(0, "utf8"),
);
assert.match(origin, /^http:\/\/127\.0\.0\.1:\d+$/);
const browser = await chromium.launch({ channel: "chrome", headless: true });
try {
  const errors = [];
  async function pageFor(bearer, width) {
    const page = await browser.newPage({
      viewport: { width, height: 900 },
      colorScheme: "dark",
      extraHTTPHeaders: { authorization: "Bearer " + bearer },
    });
    await page.route("**/*", (route) =>
      new URL(route.request().url()).origin === origin
        ? route.continue()
        : route.abort(),
    );
    page.setDefaultTimeout(4000);
    page.on("pageerror", (e) => errors.push(e.message));
    const response = await page.goto(origin);
    assert.equal(response.status(), 200);
    assert.match(
      response.headers()["content-security-policy"],
      /frame-ancestors 'none'/,
    );
    await page.getByText("team/widgets", { exact: false }).first().waitFor();
    return page;
  }
  const click = (page, name) =>
    page.getByRole("button", { name, exact: true }).first().click();
  const ctrl = await pageFor(admin, 1024);
  await click(ctrl, "Resume");
  await ctrl.getByRole("button", { name: "Stop" }).waitFor();
  const op = await pageFor(operator, 1280);
  await op.getByLabel("Provider").selectOption("openai");
  await click(op, "Request review");
  await op.getByText("Inspect <img src=x>", { exact: true }).first().waitFor();
  assert.equal(await op.getByLabel("Provider").inputValue(), "openai");
  assert.equal(await op.locator("img").count(), 0);
  assert.equal(
    await op.getByRole("button", { name: "Approve and send" }).count(),
    0,
  );
  const review = await pageFor(reviewer, 360);
  assert(
    await review.evaluate(
      () => document.documentElement.scrollWidth <= innerWidth,
    ),
  );
  await click(review, "Reject");
  await review.getByText("Rejected", { exact: true }).first().waitFor();
  if (process.env.PILOT_PREVIEW)
    await op.screenshot({ path: process.env.PILOT_PREVIEW });
  assert.deepEqual(errors, []);
  console.log(
    "PASS pilot Chrome role controls, rejection, untrusted text and mobile fit",
  );
} finally {
  await browser.close();
}
