import { createHash } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
const browser = await chromium.launch({ channel: "chrome" });
try {
  const origin = "http://127.0.0.1:" + process.argv[2];
  const page = await browser.newPage({ viewport: { width: 375, height: 860 } });
  const external = [];
  page.on("request", (r) => {
    if (new URL(r.url()).origin !== origin) external.push(r.url());
  });
  page.setDefaultTimeout(6000);
  const click = (name) =>
    page.getByRole("button", { name, exact: true }).click();
  await page.goto(origin);
  await click("Start local session");
  await page.getByLabel("Your idea").fill("Voice diary for birdwatchers");
  await click("Save idea");
  if (process.env.FACTORIUM_CAPTURE) {
    const rows = JSON.parse(
      readFileSync(process.env.FACTORIUM_CAPTURE, "utf8"),
    );
    await page
      .getByRole("button", { name: "Open private discovery" })
      .waitFor();
    const view = page.url();
    const selector = "**/v1/factory/ideas";
    let text;
    await page.route(selector, async (route) => {
      const res = await route.fetch();
      const ws = await res.json();
      const item = ws.ideas.find(
        (x) => x.id === new URL(view).searchParams.get("idea"),
      );
      item.state.input.note = text;
      await route.fulfill({ response: res, json: ws });
    });
    const actions = [];
    for (const row of rows) {
      text = row.note;
      await page.goto(view);
      await page
        .getByRole("textbox", { name: /Idea note/ })
        .first()
        .waitFor();
      const first = await page
        .locator(".studio:visible,details:has(> .studio) > summary:visible")
        .first()
        .innerText({ timeout: 4000 });
      assert(first.trim(), "Missing first action for " + row.id);
      actions.push({ id: row.id, first });
    }
    writeFileSync(
      process.env.FACTORIUM_CAPTURE_OUT,
      JSON.stringify(actions, null, 2) + "\n",
      { flag: "wx", mode: 0o600 },
    );
    await page.unroute(selector);
    await page.goto(view);
  }
  await click("Open private discovery");
  await click("Exclude Keep a daily journal");
  await page.getByLabel("Custom capability").fill("Recognize birdsong");
  await click("Add capability");
  await click("Save discovery");
  await page.getByText("Saved revision 1").waitFor();
  await page.reload();
  await click("Open private discovery");
  await page.getByText("Recognize birdsong", { exact: true }).waitFor();
  assert.equal(
    await page
      .getByRole("button", { name: "Include Keep a daily journal" })
      .count(),
    0,
  );
  assert(
    await page.evaluate(() => document.documentElement.scrollWidth <= 375),
  );
  await click("Delete discovery");
  await click("Confirm deletion");
  await page.getByText("Discovery deleted").waitFor();
  await page.goto(origin + "/?page=ideas");
  await page.getByText("Open a discovery package").click();
  for (const [goal, schema, tamper] of [
    ["Novel journal", "other", false],
    ["Novel journal", "factorium.discovery.v1", true],
    ["Lend tools to neighbors", "factorium.discovery.v1", false],
  ]) {
    const manifest = JSON.stringify({ schema, goal, revision: 1 }),
      markdown = "Proposed scope";
    const checksum = createHash("sha256")
      .update(manifest + "\n" + markdown)
      .digest("hex");
    await page.getByLabel("Verify a planning file locally").setInputFiles({
      name: "handoff.json",
      mimeType: "application/json",
      buffer: Buffer.from(
        JSON.stringify({
          manifest,
          markdown: markdown + (tamper ? "x" : ""),
          checksum,
        }),
      ),
    });
    if (schema === "other" || tamper)
      await page.getByText(/Invalid discovery package/).waitFor();
  }
  await page.getByText(/Possible Studio example/).waitFor();
  await click("Copy goal to new unreviewed idea");
  assert.equal(
    await page.getByRole("textbox", { name: /Idea note/ }).inputValue(),
    "Lend tools to neighbors",
  );
  assert.deepEqual(external, []);
  console.log("PASS manual discovery on mobile with no external requests");
} finally {
  await browser.close();
}
