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
  console.log(
    "PASS private pilot entry, separate reviewer, mobile and browser storage",
  );
} finally {
  await browser.close();
}
