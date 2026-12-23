import { chromium } from "playwright-core";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
const {
  origin: service,
  operator,
  reviewer,
  gateways,
} = JSON.parse(readFileSync(0, "utf8"));

const browser = await chromium.launch({ channel: "chrome" });
try {
  async function open(token, width) {
    const origin = service ?? gateways[width === 375 ? "operator" : "reviewer"];
    assert.match(origin, /^http:\/\/127\.0\.0\.1:\d+$/);
    const page = await browser.newPage({
      viewport: { width, height: 800 },
      extraHTTPHeaders: !token ? {} : { authorization: "Bearer " + token },
    });
    await page.route("**/*", (r) =>
      new URL(r.request().url()).origin === origin ? r.continue() : r.abort(),
    );
    page.setDefaultTimeout(6000);
    await page.goto(origin);
    await page.getByRole("link", { name: "Discovery", exact: true }).click();
    await page.getByRole("heading", { name: "Product discovery" }).waitFor();
    return page;
  }
  const op = await open(operator, 375);
  const click = (p, name) =>
    p.getByRole("button", { name, exact: true }).first().click();
  await op.getByLabel("Selected text").fill("A birdsong journal canary");
  await click(op, "Preview request");
  await op
    .getByText(/claude-test/)
    .first()
    .waitFor();
  await click(op, "Consent and request review");
  const rev = await open(reviewer, 1024);
  await rev
    .getByText(/birdsong journal canary/)
    .first()
    .waitFor();
  await click(rev, "Approve one request");
  await rev.getByText("No pending reviews").waitFor();
  await click(op, "Refresh");
  await op
    .getByText(
      gateways
        ? "What would a successful first attempt look like?"
        : "Must it work offline?",
    )
    .first()
    .waitFor();
  assert(await op.evaluate(() => document.documentElement.scrollWidth <= 375));
  assert(
    await op.evaluate(() => !localStorage.length && !sessionStorage.length),
  );
  await op
    .getByLabel("What do you want to make?")
    .fill("Voice diary without sharing");
  await click(op, "Save private idea");
  await op.getByText("Voice diary without sharing", { exact: true }).waitFor();
  await click(op, "Use original wording");
  await click(op, "Ask AI to understand this idea");
  await click(op, "Consent and request approval");
  await click(rev, "Refresh");
  await rev
    .getByText("Voice diary without sharing", { exact: true })
    .first()
    .waitFor();
  await click(rev, "Approve one request");
  await rev.getByText("No pending reviews").waitFor();
  await click(op, "Refresh");
  await op
    .getByText(/What must remain private/)
    .first()
    .waitFor();
  await click(op, "Unsure");
  await click(op, "Save answers privately");
  await op.getByText("privacy · Unsure").waitFor();
  await op.setViewportSize({ width: 320, height: 820 });
  await op.emulateMedia({ reducedMotion: "reduce" });
  await op.getByLabel(/Your understanding/).fill("Journal privately");
  await op.evaluate(() => load(true));
  assert.equal(
    await op.getByLabel(/Your understanding/).inputValue(),
    "Journal privately",
  );
  await op
    .locator("#journal summary")
    .filter({ hasText: "Workflow" })
    .press("Enter");
  assert.equal(await op.locator("#journal details[open] details").count(), 27);
  assert(await op.evaluate(() => document.documentElement.scrollWidth <= 320));
  await click(op, "Confirm understanding");
  await op.getByText("Compare the evidence", { exact: true }).waitFor();
  for (const name of ["Market ·", "Research ·", "Feasibility ·"]) {
    const section = op
      .locator("#journal details")
      .filter({ hasText: name })
      .first();
    await section.locator("summary").first().click();
    for (const key of ["claim", "opposition", "limitation", "method"])
      await section
        .getByLabel(key, { exact: true })
        .fill(name + " " + key + " unknown");
  }
  await click(op, "Confirm three assessments");
  await op.getByText("Define your smallest release").waitFor();
  const release = op.locator("#journal > label > textarea");
  assert.equal(await release.count(), 19);
  for (let i = 2; i < 19; i++)
    await release.nth(i).fill("Unknown pending investigation");
  const step = op.locator("#journal fieldset");
  for (const key of [
    "id",
    "action",
    "benefit",
    "success",
    "failure",
    "recovery",
  ])
    await step.getByLabel(key, { exact: true }).fill(key + "Example");
  await click(op, "Save proposed release");
  await op.getByLabel(/Share the saved brief/).check();
  await click(op, "Submit for product review");
  await op.getByText(/Recorded state · pending/).waitFor();
  await click(rev, "Refresh");
  await rev.getByRole("combobox", { name: "Decision" }).selectOption("stop");
  for (const k of ["reason", "challenge", "owner"])
    await rev.getByLabel(k, { exact: true }).fill("Review " + k);
  await click(rev, "Record decision");
  await rev
    .getByRole("button", { name: "Record decision" })
    .waitFor({ state: "detached" });
  await click(op, "Refresh");
  await op.getByText(/Recorded state · stop/).waitFor();
  const download = op.waitForEvent("download");
  await click(op, "Download planning package");
  const { manifest, markdown, checksum } = JSON.parse(
    readFileSync(await (await download).path()),
  );
  assert.equal(JSON.parse(manifest).review.decision, "stop");
  assert(!markdown.includes("Unsure"));
  await op.getByLabel(/Check a previously/).fill(checksum);
  await click(op, "Check current status");
  await op.getByText(/Current match/).waitFor();
  assert(await op.evaluate(() => document.documentElement.scrollWidth <= 320));
  console.log(
    "PASS assisted intake through manual scope, independent stop and verified export",
  );
  console.log(
    "PASS private pilot entry, separate reviewer, mobile and browser storage",
  );
} finally {
  await browser.close();
}
