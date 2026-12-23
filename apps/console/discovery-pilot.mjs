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
  console.log(
    "PASS private pilot entry, separate reviewer, mobile and browser storage",
  );
} finally {
  await browser.close();
}
