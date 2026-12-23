import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
const { origin, token } = JSON.parse(readFileSync(0, "utf8"));
assert.match(origin, /^http:\/\/127\.0\.0\.1:\d+$/);
const browser = await chromium.launch({ channel: "chrome" });
try {
  const ctx = await browser.newContext({
    viewport: { width: 375, height: 830 },
    extraHTTPHeaders: { authorization: "Bearer " + token },
  });
  const external = [];
  await ctx.route("**/*", (r) => {
    if (new URL(r.request().url()).origin !== origin) {
      external.push(true);
      return r.abort();
    }
    return r.continue();
  });
  const page = await ctx.newPage();
  page.setDefaultTimeout(6500);
  await page.goto(origin + "/products");
  const idea = page.getByRole("textbox", { name: "Idea", exact: true });
  await idea.fill("Map tide pools by moon phase");
  await page.getByLabel("What should stay out?").fill("No location sharing");
  await page.getByText("Saved · v1").waitFor();
  await page.reload();
  assert.equal(await idea.inputValue(), "Map tide pools by moon phase");
  const other = await ctx.newPage();
  await other.goto(page.url());
  await other.getByText("Saved · v1").waitFor();
  const goal = page.getByLabel(/What should someone/);
  await goal.fill("Compare low tides");
  await page.getByText("Saved · v2").waitFor();
  const losing = other.getByLabel(/What should someone/);
  await losing.fill("An unsaved edit");
  await other.getByText(/Compare saved version/).waitFor({ timeout: 6000 });
  assert.equal(await losing.inputValue(), "An unsaved edit");
  await page.getByRole("button", { name: "Confirm goal" }).click();
  await page.getByText("Goal confirmed", { exact: true }).waitFor();
  await page.getByText("Inspect history").click();
  await page.getByText("Revision 1", { exact: true }).waitFor();
  assert(
    await page.evaluate(
      () =>
        !localStorage.length &&
        !sessionStorage.length &&
        document.documentElement.scrollWidth <= 375,
    ),
  );
  await page.getByText("Add evidence", { exact: true }).click();
  await page.getByLabel("Source name").fill("Trial");
  await page.getByLabel("Exact excerpt").fill("Local chart saved");
  for (const k of ["claim", "opposition", "uncertainty"])
    await page.getByLabel(k, { exact: true }).fill("Check " + k);
  await page.getByLabel(/I authorize/).check();
  await page.getByText("Save manual evidence").click();
  await page.getByText("market · reported · Trial").waitFor();
  await page.getByRole("link", { name: "Open discovery" }).click();
  await page
    .getByText("Map tide pools by moon phase", { exact: true })
    .waitFor();
  assert.deepEqual(external, []);
  console.log(
    "PASS mobile autosave, reload, two tabs, private history and discovery continuity",
  );
} finally {
  await browser.close();
}
