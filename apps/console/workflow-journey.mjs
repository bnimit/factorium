// Only the Rust integration test creates this isolated session and loopback provider.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { chromium } from "playwright-core";
const { url, note } = JSON.parse(readFileSync(0, "utf8"));
const browser = await chromium.launch({ channel: "chrome", headless: true });
try {
  const page = await browser.newPage();
  page.setDefaultTimeout(15000);
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  const actions = [];
  await page.route("**/*", (route) => {
    const req = route.request();
    if (new URL(req.url()).origin !== new URL(url).origin) {
      errors.push("Unexpected origin");
      return route.abort();
    }
    if (req.method() === "POST") {
      const data = req.postDataJSON();
      actions.push(data.control?.kind ?? data.action);
    }
    return route.continue();
  });
  const button = (name) => page.getByRole("button", { name, exact: true });
  await page.goto(url);
  await button("Run with agents").click();
  await page.getByLabel("Your idea", { exact: true }).fill(note);
  await button("Review workflow").click();
  await page
    .getByRole("dialog")
    .getByText(/13 model calls/)
    .waitFor();
  await button("Approve and start").click();
  await button("Stop run").waitFor();
  // Wait for server confirmation, not the optimistic start indicator.
  await page.locator("[data-event]").first().waitFor({ timeout: 15000 });
  await page.reload();
  await page
    .getByText(/Verified locally|Workflow stopped/)
    .first()
    .waitFor({ timeout: 95000 });
  assert.equal(
    await page.locator(".wf-status h2").innerText(),
    "Verified locally",
    await page.locator(".wf-status").innerText(),
  );
  assert.match(await page.locator(".wf-status").innerText(), /Test fixture/);
  assert.equal(await page.locator("[data-event]").count(), 12);
  assert.match(await page.locator(".wf-stats").innerText(), /9 \/ 13/);
  assert.equal(await page.locator('[data-handoff="intake/intake"]').count(), 0);
  assert.match(
    await page.locator('[data-agent="intake"]').innerText(),
    /Recovered/,
  );
  assert.match(
    await page.locator(".wf-stats").innerText(),
    /Corrections\s*1 \/ 4/,
  );
  assert.match(await page.locator(".wf-stats").innerText(), /Repairs\s*2 \/ 3/);
  assert.match(
    await page.locator(".wf-log").innerText(),
    /brief_buttons_empty/,
  );
  assert.match(
    await page.locator(".wf-log").innerText(),
    /Correct reply · Intake/,
  );
  assert.equal(
    await page.locator('[data-handoff="worker/frontend"]').count(),
    1,
  );
  assert.match(
    await page.locator(".wf-log").innerText(),
    /JSON\.stringify is unsupported/,
  );
  const revisions = page.getByLabel("Select revision");
  await revisions.selectOption("1");
  await page
    .locator(".wf-source")
    .getByText(/Code rejected before Docker/)
    .waitFor();
  await page
    .locator(".wf-source")
    .getByText(/app.mjs line 1, column/)
    .first()
    .waitFor();
  await revisions.selectOption("3");
  await button("Try revision 3").click();
  const screen = page.locator(".screen");
  await page.getByText(/Fixture · revision 3 · local checks passed/).waitFor();
  await screen
    .getByText("Happy 0, Neutral 0, Sad 0", { exact: true })
    .waitFor();
  for (const mood of ["Happy", "Sad", "Neutral", "Happy", "Happy", "Sad"])
    await button(mood).click();
  await screen
    .getByText(
      "Happy 3, Neutral 1, Sad 2. Recent Sad, Happy, Happy, Neutral, Sad",
      { exact: true },
    )
    .waitFor();
  assert.deepEqual(
    actions.filter((a) => !["status", "inspect", "run"].includes(a)),
    ["preview", "start"],
  );
  assert.deepEqual(errors, []);
} finally {
  await browser.close();
}
