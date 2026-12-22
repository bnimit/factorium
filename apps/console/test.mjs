import { chromium } from "playwright-core";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
const replay = JSON.parse(readFileSync("../../design/replay.json"));
const base = "http://127.0.0.1:" + process.env.FACTORIUM_PORT;
const browser = await chromium.launch({ channel: "chrome", headless: true });
try {
  const page = await browser.newPage({
    viewport: { width: 1280, height: 1120 },
    colorScheme: "dark",
  });
  page.setDefaultTimeout(5000);
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await page.goto(base);
  await page.waitForSelector(".node");
  assert.deepEqual(
    await page.locator(".node").evaluateAll((nodes) => nodes.map((n) => n.id)),
    replay.nodes.map((n) => n.id),
  );
  for (const [i, c] of replay.checkpoints.entries()) {
    await page.locator(".timeline button").nth(i).click();
    for (const [id, state] of Object.entries({
      ...c.agents,
      ...c.checkpoints,
    })) {
      assert.equal(
        await page.locator("#" + id).getAttribute("data-state"),
        state,
      );
    }
    assert.equal(
      await page.locator("path.route.active").count(),
      c.transfers.length,
    );
    assert.equal(
      await page.locator(".metrics b").first().textContent(),
      c.completed_assignments + "/20",
    );
    const expected = JSON.parse(readFileSync("../../design/vivid.json"))
      .replayTeamDeliveries[c.label];
    assert.deepEqual(
      await page.locator(".team-tally").allTextContents(),
      expected.map((n) => n + "/4"),
    );
    if (process.env.CAPTURE)
      await page.screenshot({
        path: process.env.CAPTURE + "/" + i + ".png",
        fullPage: true,
      });
  }
  await page.locator("#backend").click();
  await page.keyboard.press("Escape");
  assert.equal(await page.evaluate(() => document.activeElement.id), "backend");
  await page.getByText("System prompt").click();
  await page.locator("textarea").fill("local draft");
  await page.getByText("Restore v1").click();
  assert.notEqual(await page.locator("textarea").inputValue(), "local draft");
  await page.locator("#fm3-plus").click();
  assert.notEqual(await page.locator("output").textContent(), "100%");
  await page.getByText("Fit all").click();
  assert.equal(await page.locator("output").textContent(), "100%");
  await page.setViewportSize({ width: 320, height: 760 });
  await page.emulateMedia({ reducedMotion: "reduce" });
  assert.equal(
    await page.evaluate(() => document.documentElement.scrollWidth),
    320,
  );
  await page.goto(
    base + "/?run=" + process.env.RUN + "#" + process.env.ASSERTION,
  );
  await page.locator('[data-connection="Live"]').waitFor();
  assert.equal(await page.locator(".timeline").count(), 0);
  await page.locator("#frontend").click();
  await page.context().setOffline(true);
  await page.locator('[data-connection="Frozen"]').waitFor({ timeout: 35000 });
  await page.context().setOffline(false);
  await page.locator('[data-connection="Live"]').waitFor({ timeout: 15000 });
  assert.equal(
    await page.locator("#frontend").getAttribute("aria-pressed"),
    "true",
  );
  assert.deepEqual(errors, []);
  console.log(
    "PASS browser",
    browser.version(),
    "5 checkpoints, 26 nodes, zoom, drafts, mobile and live reconnect",
  );
} finally {
  await browser.close();
}
