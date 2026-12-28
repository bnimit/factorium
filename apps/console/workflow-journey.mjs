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
      if (data.action === "revisions") {
        assert.deepEqual(data.query, { op: "list" });
        actions.push("list revisions");
      } else actions.push(data.control?.kind ?? data.action);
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
  assert.match(await page.getByRole("dialog").innerText(), /Seven agents/);
  assert.match(await page.getByRole("dialog").innerText(), /Encrypted history/);
  assert.match(
    await page.getByRole("dialog").innerText(),
    /second correction/i,
  );
  assert.match(
    await page.getByRole("dialog").innerText(),
    /different formatting/i,
  );
  assert.match(await page.getByRole("dialog").innerText(), /saved calls/i);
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
  assert.equal(await page.locator("[data-event]").count(), 15);
  assert.match(await page.locator(".wf-stats").innerText(), /12 \/ 13/);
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
  for (const edge of [
    "intake/market",
    "market/research",
    "research/feasibility",
    "feasibility/frontend",
  ]) {
    assert.equal(
      await page.locator('[data-handoff="' + edge + '"]').count(),
      1,
    );
  }
  assert.equal(
    await page.locator('[data-handoff="intake/frontend"]').count(),
    0,
  );
  await button("Browse runs").click();
  await button("Inspect run").click();
  await page.getByText("Execution timeline").waitFor();
  assert.equal(await page.locator(".archive-steps li").count(), 15);
  await button("Compare saved revisions").click();
  assert.equal(await page.locator(".wf-archive del").count(), 1);
  await page
    .getByLabel("Saved revision", { exact: false })
    .first()
    .selectOption("0");
  await button("Replay offline").click();
  await page.getByText("Replay · rejected").waitFor();
  await page
    .getByLabel("Saved revision", { exact: false })
    .first()
    .selectOption("2");
  await button("Replay offline").click();
  await page.getByText("Replay · passed").waitFor({ timeout: 60000 });
  await button("Close history").click();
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
    actions.filter((a) => !["status", "inspect", "run", "history"].includes(a)),
    ["list revisions", "preview", "start", "list revisions"],
  );
  assert.deepEqual(errors, []);
} finally {
  await browser.close();
}
