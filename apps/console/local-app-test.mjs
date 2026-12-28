import assert from "node:assert/strict";
import { readFileSync, mkdirSync } from "node:fs";
import { chromium } from "playwright-core";

const [control, url] = JSON.parse(readFileSync(0, "utf8"));
const stage = process.argv[2];
const browser = await chromium.launch({ channel: "chrome", headless: true });
async function check() {
  const page = await browser.newPage({
    reducedMotion: "reduce",
    viewport: { width: 1440, height: 900 },
  });
  page.setDefaultTimeout(9000);
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  const button = (name) => page.getByRole("button", { name, exact: true });
  const note = page.locator("#note");
  const dir = ".factorium/local-checks";
  mkdirSync(dir, { recursive: true });
  const image = async (name) =>
    page.screenshot({ path: dir + "/" + name + ".png", fullPage: true });
  await page.goto(control);
  const link = page.getByRole("link", { name: "Open app" });
  if (stage === "launch") {
    await button("Start offline demo").click();
    await link.waitFor({ timeout: 40000 });
    assert.ok(
      await page
        .locator(".local-demo section")
        .evaluate((el) => el.clientWidth >= 600),
    );
    await image("workspace");
    await page.setViewportSize({ width: 360, height: 800 });
    assert.ok(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= innerWidth,
      ),
    );
    await image("workspace-phone");
    await button("Stop and save").click();
    await button("Reopen demo").waitFor({ timeout: 30000 });
    await button("Reopen demo").click();
    await link.waitFor({ timeout: 40000 });
    return;
  }
  await link.waitFor();
  assert.ok((await link.getAttribute("href")) === url);
  assert.notEqual(new URL(url).origin, new URL(control).origin);
  const loaded = page.waitForResponse((r) => r.url().endsWith("/entries"));
  await page.goto(url);
  assert.equal((await loaded).status(), 200);
  await loaded.then((r) => r.json());
  await button("Great").waitFor();
  await page.waitForFunction(
    () => !document.querySelector("fieldset").disabled,
  );
  if (stage === "save") {
    await page.getByText("0 of 7 days recorded").waitFor();
    await image("empty");
    await button("Great").focus();
    await page.keyboard.press("Space");
    await note.fill("First light on the hillside.");
    const response = page.waitForResponse(
      (r) => r.url().endsWith("/entries") && r.request().method() === "POST",
    );
    await page.keyboard.press("Tab");
    await page.keyboard.press("Enter");
    const result = await response;
    assert.equal(result.status(), 200);
    await page.getByText("Check-in saved.").waitFor();
    assert.equal((await result.json()).revision, 1);
    await page.getByText("1 of 7 days recorded").waitFor();
  } else if (stage === "failed") {
    await note.fill("Keep this unsaved draft");
    await button("Save changes").click();
    await page.getByText(/Save unconfirmed/).waitFor();
    assert.equal(await note.inputValue(), "Keep this unsaved draft");
    await image("failure");
  } else {
    assert.equal(await note.inputValue(), "First light on the hillside.");
    await page.getByText("1 of 7 days recorded").waitFor();
    const earlier = page.locator(".week button").nth(5);
    await earlier.click();
    await button("Okay").click();
    await note.fill("A quiet walk by the river.");
    // A dropped response must leave the draft available for an idempotent retry.
    await page.route(
      "**/entries",
      async (route) => {
        const reply = await route.fetch();
        assert.equal(reply.status(), 200);
        await route.abort();
      },
      { times: 1 },
    );
    await button("Save check-in").click();
    await page.getByText(/Save unconfirmed/).waitFor();
    assert.equal(await note.inputValue(), "A quiet walk by the river.");
    await button("Save check-in").click();
    await page.getByText("2 of 7 days recorded").waitFor();
    await button("Back to today").click();
    assert.match(await earlier.getAttribute("aria-label"), /Okay/);
    for (const [width, height] of [
      [1440, 900],
      [768, 1024],
      [360, 800],
      [320, 700],
    ]) {
      await page.setViewportSize({ width, height });
      assert.ok(
        await page.evaluate(
          () => document.documentElement.scrollWidth <= innerWidth,
        ),
      );
      await image("saved-" + width);
    }
    await note.fill("W".repeat(280));
    await page.evaluate(
      () => (document.documentElement.style.fontSize = "200%"),
    );
    assert.ok(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= innerWidth,
      ),
    );
    await page.evaluate(() => (document.documentElement.style.fontSize = ""));
    await note.fill("First light on the hillside.");
    await button("Good").click();
    await button("Save changes").click();
    await page.getByText("Check-in saved.").waitFor();
    await page.reload();
    await page
      .locator('button[aria-pressed="true"]')
      .filter({ hasText: "Good" })
      .waitFor();
  }
  if (stage === "restored") {
    await page.getByText("2 of 7 days recorded").waitFor();
    assert.match(
      await page.locator(".week button").last().getAttribute("aria-label"),
      /Good/,
    );
    await page.route("**/entries", (route) => route.fulfill({ status: 409 }), {
      times: 1,
    });
    await note.fill("Concurrent edit");
    await button("Save changes").click();
    await page.getByText(/changed elsewhere/).waitFor();
    page.once("dialog", (d) => d.accept());
    await page.locator(".week button").first().click();
    await button("Low").click();
    assert.ok(await button("Save check-in").isEnabled());
  }
  assert.deepEqual(errors, []);
}
try {
  await check();
} finally {
  await browser.close();
}
