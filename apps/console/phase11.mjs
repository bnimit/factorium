import { createHash } from "node:crypto";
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
    await page
      .getByLabel("Verify a planning file locally")
      .setInputFiles({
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
    await page.getByRole("textbox", {name:/Idea note/}).inputValue(),
    "Lend tools to neighbors",
  );
  assert.deepEqual(external, []);
  console.log("PASS manual discovery on mobile with no external requests");
} finally {
  await browser.close();
}
