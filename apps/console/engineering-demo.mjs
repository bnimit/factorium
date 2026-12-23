// Exercise only the temporary loopback gateways started by the Phase 8 test.
import { chromium } from "playwright-core";
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
const links = JSON.parse(readFileSync(0, "utf8"));
const browser = await chromium.launch({ channel: "chrome", headless: true });
try {
  const errors = [];
  async function open(url) {
    assert.match(url, /^http:\/\/127\.0\.0\.1:\d+$/);
    const p = await browser.newPage({ viewport: { width: 1180, height: 900 } });
    p.setDefaultTimeout(12000);
    p.on("pageerror", (e) => errors.push(e.message));
    await p.route("**/*", (r) =>
      new URL(r.request().url()).origin === url ? r.continue() : r.abort(),
    );
    await p.goto(url);
    await p.getByText("Simulation · Active").waitFor();
    return p;
  }
  const op = await open(links.operator);
  const reviewer = await open(links.reviewer);
  const click = (p, name) =>
    p.getByRole("button", { name, exact: true }).click();
  async function approve() {
    await reviewer.reload();
    await click(reviewer, "Approve and send");
    await reviewer.getByText("Complete", { exact: true }).waitFor();
    await op.reload();
  }
  await click(op, "Request a plan");
  await op.getByText("In review", { exact: true }).waitFor();
  await approve();
  await op.getByLabel("Plan feedback").fill("Keep zero unchanged.");
  await click(op, "Request code review and generation");
  await op.getByText("In review", { exact: true }).waitFor();
  await approve();
  for (let n = 0; n < 15; n++) {
    await op.getByText("Complete", { exact: true }).waitFor();
    if (await op.getByText("Verification passed").isVisible()) break;
    await op.waitForTimeout(1000);
    await op.reload();
  }
  for (const kind of ["branch", "draft PR"]) {
    await click(op, "Request " + kind + " review");
    await op.getByText(/· review$/).waitFor();
    await reviewer.reload();
    await reviewer
      .getByLabel("Decision reason")
      .fill("Checked source and test evidence.");
    await click(reviewer, "Approve and create " + kind);
    await reviewer
      .getByText(
        kind === "branch" ? "Branch · confirmed" : "Draft PR · confirmed",
      )
      .waitFor();
    await op.reload();
  }
  await op.getByText("Simulated draft PR #9").waitFor();
  assert.deepEqual(errors, []);
  console.log(
    "PASS disposable idea, product plan, generated code, isolated tests, branch and draft PR in Chrome",
  );
} finally {
  await browser.close();
}
