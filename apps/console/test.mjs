import { chromium } from "playwright-core";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
const replay = JSON.parse(readFileSync("../../design/replay.json"));
const read = (name) => JSON.parse(readFileSync("../../" + name));
const reference = readFileSync("../../design/orchestration.html", "utf8");
const approved = JSON.parse(reference.match(/^const roles=(.+)$/m)[1]).map(
  (r) => r[0],
);
const agents = read("config/agents.json").agents;
const teams = read("design/vivid.json").teams;
function verifyRoles(rows) {
  assert.deepEqual(
    rows.map((a) => a.id),
    approved,
  );
  assert.equal(new Set(approved).size, 20);
  assert.deepEqual(
    rows.map((a) => [a.id, a.team]),
    teams.flatMap((t) => t.roles.map((id) => [id, t.key])),
  );
  assert.deepEqual(
    replay.nodes.map((n) => n.id).sort(),
    [...approved, "G1", "G2", "G3", "G4", "G5", "draft_pr_receipt"].sort(),
  );
}
verifyRoles(agents);
assert.throws(() => verifyRoles(agents.slice(1)));
assert.throws(() =>
  verifyRoles([{ ...agents[0], team: "Build" }, ...agents.slice(1)]),
);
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
  const file = new URL("./index.html", import.meta.url).href;
  const failures = [];
  page.on("requestfailed", (r) => {
    if (r.url().startsWith("file:")) failures.push(r.url());
  });
  await page.goto(file);
  assert.deepEqual(
    failures,
    [],
    "Direct opening must load the local console assets",
  );
  await page.waitForSelector("#backend");
  assert.equal(
    (await page.locator(".bar .brand").innerText()).trim(),
    "Factorium",
  );
  assert.equal(await page.locator(".bar .sub").count(), 0);
  assert.equal(await page.locator(".node").count(), replay.nodes.length);
  assert.equal(
    await page
      .locator("#backend")
      .evaluate((el) => getComputedStyle(el).position),
    "absolute",
  );
  await page.locator("#backend").click();
  await page.locator(".peek").waitFor();
  assert.deepEqual(errors, []);
  console.log("PASS direct file replay, styles and agent inspection");
  if (process.env.FACTORIUM_PORT) await testServer(page, errors);
} finally {
  await browser.close();
}

async function testServer(page, errors) {
  await page.goto(base + "/?demo=1");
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
  await page.goto("about:blank");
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
  assert.equal(await page.locator(".control button").count(), 0);
  await page.goto("about:blank");
  await page.goto(
    base + "/?run=" + process.env.RUN + "#" + process.env.APPROVER,
  );
  await page
    .getByRole("button", { name: "Approve simulated receipt" })
    .waitFor();
  await page.locator('[data-connection="Live"]').waitFor();
  await page.getByLabel("Reason for action").fill("Verify");
  assert.equal(
    await page
      .getByRole("button", { name: "Approve simulated receipt" })
      .isEnabled(),
    true,
  );
  await page.context().setOffline(true);
  await page.locator('[data-connection="Frozen"]').waitFor();
  assert.equal(
    await page
      .getByRole("button", { name: "Approve simulated receipt" })
      .isDisabled(),
    true,
  );
  await page.context().setOffline(false);
  await page.goto("about:blank");
  await page.goto(
    base + "/?run=" + process.env.RUN + "#" + process.env.OPERATOR,
  );
  await page.locator('[data-connection="Live"]').waitFor();
  await page.getByLabel("Reason for action").fill("Pause to review");
  await page.getByRole("button", { name: "Pause run" }).click();
  await page.getByRole("button", { name: "Resume run" }).waitFor();
  await page.getByLabel("Reason for action").fill("Review complete");
  await page.getByRole("button", { name: "Resume run" }).click();
  await page.getByRole("button", { name: "Pause run" }).waitFor();
  assert.deepEqual(errors, []);
  console.log(
    "PASS browser",
    browser.version(),
    "5 checkpoints, 26 nodes, zoom, drafts, mobile and live reconnect",
  );
}
