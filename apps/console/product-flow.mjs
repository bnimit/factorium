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
  // Exercise a numeric UUID prefix when the confirmed goal seeds a requirement.
  await page.evaluate(() => {
    const uuid = crypto.randomUUID.bind(crypto);
    crypto.randomUUID = () => "12345678" + uuid().slice(8);
  });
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
  await page.getByText("Draft definition", { exact: true }).click();
  await page.getByLabel("Platform", { exact: true }).fill("Android");
  await page.getByLabel("Success example").fill("The tide chart appears");
  assert(await idea.isDisabled());
  const saving = page.waitForResponse(
    (res) =>
      res.url().endsWith("/commands") &&
      res.request().postDataJSON()?.action === "define",
  );
  await page.getByRole("button", { name: "Save definition" }).click();
  assert.equal((await saving).status(), 200);
  await page.getByText("Unsupported platform", { exact: true }).waitFor();
  await page.reload();
  await page.getByText("Backlog and proposed checks").click();
  await page.getByText(/success · The tide chart appears/).waitFor();
  assert(
    await page.evaluate(() => document.documentElement.scrollWidth <= 375),
  );
  await page.setViewportSize({ width: 320, height: 720 });
  assert(
    await page.evaluate(() => document.documentElement.scrollWidth <= 320),
  );
  const rival = await ctx.newPage();
  await rival.goto(page.url());
  await rival.getByText("Edit definition", { exact: true }).click();
  await rival.getByLabel("Target number").fill("42");
  await page.getByText("Edit definition", { exact: true }).click();
  await page.getByLabel("Target number").fill("9");
  await page.getByRole("button", { name: "Save definition" }).click();
  await page.getByText("Saved · v6", { exact: true }).waitFor();
  await rival.getByRole("button", { name: "Save definition" }).click();
  await rival.getByText(/Compare saved version/).waitFor();
  assert.equal(await rival.getByLabel("Target number").inputValue(), "42");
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
