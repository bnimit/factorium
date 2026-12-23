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
  await ctrl.getByRole("link", { name: "Settings" }).click();
  await ctrl.locator('[data-agent="backend"] select').waitFor();
  assert.equal(await ctrl.locator("[data-agent]").count(), 20);
  await click(ctrl, "Auto for all · OpenAI");
  assert.equal(
    await ctrl.locator('[data-agent="intake"] select').inputValue(),
    "auto:openai",
  );
  await ctrl.locator('[data-agent="backend"] select').selectOption("gpt-small");
  await ctrl.locator('[data-agent="backend"] input').fill("0.065");
  await ctrl.getByLabel("Project limit in USD").fill("0.069");
  await click(ctrl, "Save changes");
  await ctrl.getByText("Settings saved.", { exact: false }).waitFor();
  await ctrl.reload();
  assert.equal(
    await ctrl.locator('[data-agent="backend"] select').inputValue(),
    "gpt-small",
  );
  assert.equal(
    await ctrl.getByLabel("Project limit in USD").inputValue(),
    "0.069",
  );
  assert.equal(await ctrl.locator("input[type=password]").count(), 0);
  await ctrl.evaluate(() => window.scrollTo(0, 0));
  if (process.env.PILOT_PREVIEW)
    await ctrl.screenshot({
      path: process.env.PILOT_PREVIEW.replace("pilot.png", "settings.png"),
    });
  await ctrl.setViewportSize({ width: 360, height: 900 });
  assert(
    await ctrl.evaluate(
      () => document.documentElement.scrollWidth <= innerWidth,
    ),
  );
  // Exercise the release input controls with a dummy secret against the loopback service.
  await ctrl.route(origin + "/pilot", async (route) => {
    const res = await route.fetch();
    const data = await res.json();
    assert(!JSON.stringify(data).includes("fixture-private-value"));
    await route.fulfill({
      response: res,
      json: { ...data, simulation: false },
    });
  });
  await ctrl.reload();
  await ctrl
    .locator('[data-provider="openai"]')
    .getByRole("button", { name: "Replace key" })
    .click();
  const secret = ctrl.getByLabel("OpenAI API key");
  assert.equal(await secret.getAttribute("type"), "password");
  await secret.fill("fixture-private-value");
  await click(ctrl, "Save changes");
  await ctrl.getByText("Settings saved.", { exact: false }).waitFor();
  assert.equal(await secret.count(), 0);
  assert(
    await ctrl.evaluate(() => !localStorage.length && !sessionStorage.length),
  );
  await ctrl.close();
  const op = await pageFor(operator, 1280);
  await op.getByLabel("Source").selectOption("test");
  await op.getByLabel("Agent", { exact: true }).selectOption("backend");
  assert.equal(
    await op.getByLabel("Model", { exact: true }).inputValue(),
    "gpt-small",
  );
  assert.equal(await op.getByLabel("Provider").inputValue(), "openai");
  await op.getByLabel("Source").selectOption("issue");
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
