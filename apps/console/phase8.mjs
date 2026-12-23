import { chromium } from "playwright-core";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
const { origin, operator, reviewer, key } = JSON.parse(readFileSync(0, "utf8"));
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

  const op = await pageFor(operator, 1180);
  await op
    .getByLabel("Your idea")
    .fill("Always display distances as positive values");
  await op.getByLabel("product provider").selectOption("openai");
  await op.getByRole("button", { name: "Request a plan" }).click();
  await op.getByText("Should zero stay zero?", { exact: true }).waitFor();
  await op.getByLabel("Plan feedback").fill("Keep zero unchanged.");
  await op.getByLabel("backend provider").selectOption("anthropic");
  await op
    .getByRole("button", { name: "Request code review and generation" })
    .click();
  await op.getByText("Verification passed").waitFor();
  await op.getByLabel("Source").selectOption("test");
  const model = op.getByLabel("Model", { exact: true });
  await model.selectOption({ index: 1 });
  assert.notEqual(await model.inputValue(), "");
  await op.getByLabel("Agent", { exact: true }).selectOption("docs");
  assert.equal(await model.inputValue(), "");
  await op.getByLabel("Source").selectOption("code");
  assert.equal(
    await op.getByLabel("Agent", { exact: true }).inputValue(),
    "backend",
  );
  assert.equal(await op.getByLabel("Model", { exact: true }).inputValue(), "");
  await op
    .locator("#queue button")
    .filter({ hasText: key.slice(0, 7) })
    .click();
  await op.getByText("Verification passed").waitFor();
  await op.getByRole("button", { name: "Request branch review" }).click();
  await op.getByText("Branch · review").waitFor();
  assert.equal(await op.getByLabel("Decision reason").count(), 0);
  const rev = await pageFor(reviewer, 390);
  await rev
    .locator("#queue button")
    .filter({ hasText: key.slice(0, 7) })
    .click();
  await rev.getByLabel("Decision reason").fill("Examined candidate");
  await rev
    .getByRole("button", { name: "Approve and create branch" })
    .waitFor();
  assert.deepEqual(errors, []);
  console.log(
    "PASS browser automatic selection, code, verification and independent branch review",
  );
} finally {
  await browser.close();
}
