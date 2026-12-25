import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
const { origin, owner, lead, id } = JSON.parse(readFileSync(0, "utf8"));
assert.match(origin, /^http:\/\/127\.0\.0\.1:\d+$/);
const browser = await chromium.launch({ channel: "chrome" });
async function open(token, path) {
  const ctx = await browser.newContext({
    viewport: { width: 375, height: 824 },
    extraHTTPHeaders: { authorization: "Bearer " + token },
  });
  await ctx.route("**/*", (r) =>
    new URL(r.request().url()).origin === origin ? r.continue() : r.abort(),
  );
  const p = await ctx.newPage();
  p.setDefaultTimeout(10000);
  await p.goto(origin + "/products?" + path);
  return p;
}
const button = (p, name) => p.getByRole("button", { name, exact: true });
const fits = (p) =>
  p.evaluate(() => document.documentElement.scrollWidth <= innerWidth);
try {
  const p = await open(owner, "product=" + id);
  await button(p, "Draft design").click();
  for (const [label, value] of [
    ["App title", "Garden tally"],
    ["Field label", "Plant count"],
    ["Invalid entry message", "Give a whole number"],
  ])
    await p.getByLabel(label, { exact: true }).fill(value);
  await p.getByRole("combobox", { name: "Navigation" }).selectOption("steps");
  await p.getByLabel("Entry type").selectOption("count");
  await p.getByLabel(/Fictional example/).fill("12");
  await button(p, "Save design").click();
  const sketch = p.getByRole("region", { name: "Design walkthrough" });
  await sketch.getByLabel("Plant count").fill("-1");
  await button(sketch, "Save").click();
  await sketch.getByRole("alert").waitFor();
  await sketch.getByLabel("Plant count").fill("0");
  await button(sketch, "Save").press("Enter");
  await sketch.getByText("0", { exact: true }).waitFor();
  assert(await fits(p));
  const choose = button(p, "Request design review");
  assert(await choose.isDisabled());
  await p.getByLabel(/This check covers/).check();
  await choose.click();
  await p.getByText("Design review · checking").waitFor();
  const q = await open(lead, "engineering-review");
  const approve = button(q, "Approve design");
  await approve.waitFor({ timeout: 40000 });
  assert(await approve.isDisabled());
  await q
    .getByLabel("Design review reason")
    .fill("One local count covers the complete requirement");
  assert(await approve.isDisabled());
  await q.getByLabel(/I verified that/).check();
  assert(await fits(q));
  await approve.click();
  await q.getByText("No pending designs").waitFor();
  await p.reload();
  await p.getByText("Design review · approved").waitFor();
  assert.equal(await p.getByLabel("Plant count").inputValue(), "");
  console.log(
    "PASS mobile design, keyboard walkthrough, local observer, independent review and reload",
  );
} finally {
  await browser.close();
}
