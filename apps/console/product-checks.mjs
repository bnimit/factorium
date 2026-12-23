// Runs in a read-only, network-disabled browser container with no pilot credentials.
import { chromium } from "playwright-core";
import { readFileSync } from "node:fs";
import { createHash } from "node:crypto";
import assert from "node:assert/strict";
const { previous, current, record } = JSON.parse(
  readFileSync("input.json", "utf8"),
);
const results = {};
const browser = await chromium.launch({
  executablePath: process.env.CHROME,
  args: ["--disable-dev-shm-usage"],
});
try {
  const page = await browser.newPage({
    viewport: { width: 320, height: 740 },
    reducedMotion: "reduce",
    timezoneId: "UTC",
    serviceWorkers: "block",
  });
  page.setDefaultTimeout(3000);
  let assets = previous;
  const origin = "http://localhost";
  await page.route("**/*", (route) => {
    const url = new URL(route.request().url());
    const file = url.pathname === "/" ? "/index.html" : url.pathname;
    if (url.origin !== origin || !Object.hasOwn(assets, file))
      return route.abort();
    return route.fulfill({
      body: Buffer.from(assets[file], "base64"),
      contentType: file.endsWith(".js")
        ? "application/javascript"
        : "text/html",
    });
  });
  const decimal = record.kind === "decimal";
  const input = page.locator("input").first();
  const status = page.locator("p[role=status]");
  const rows = page.getByRole("listitem");
  const now = () => performance.now();
  const start = now();
  function mark(name, value = true, ms = now() - start) {
    results[name] = [value, Math.ceil(ms)];
  }
  await page.goto(origin);
  await page.getByText(/Project scaffold/).waitFor();
  assets = current;
  await page.reload();
  await input.waitFor();
  const shot = async () =>
    createHash("sha256")
      .update(await page.screenshot({ animations: "disabled" }))
      .digest("hex");
  const snapshots = [];
  for (const width of [320, 1280]) {
    await page.setViewportSize({ width, height: 740 });
    await input.waitFor();
    assert.ok(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= innerWidth,
      ),
    );
    const before = await shot();
    await page.reload();
    await input.waitFor();
    assert.equal(await shot(), before);
    snapshots.push(before);
  }
  mark("visual");
  await page.keyboard.press("Tab");
  assert.ok(
    await input.evaluate(
      (el) => el.matches(":focus") && el.labels[0].innerText.trim().length > 0,
    ),
  );
  await input.fill(decimal ? "0.001" : "x".repeat(record.limit + 1));
  await input.press("Enter");
  await status.filter({ hasText: "Could not save" }).waitFor();
  assert.equal(await rows.count(), 0);
  await page.context().setOffline(true);
  if (decimal) {
    await page.locator("input[type=date]").fill("2024-02-29");
    await page.locator("input[type=month]").fill("2024-02");
  }
  await input.fill(decimal ? "0.11" : "a");
  const time = now();
  await input.press("Enter");
  await status.filter({ hasText: "Saved" }).waitFor();
  const elapsed = now() - time;
  mark("performance", elapsed <= 2000, elapsed);
  await rows.first().waitFor();
  mark("keyboard");
  mark("accessibility");
  mark("offline writes");
  if (record.category) {
    const filter = page.getByLabel("Filter by category");
    await filter.fill("Travel");
    assert.equal(await rows.count(), 0);
    await filter.fill("");
    assert.equal(await rows.count(), 1);
  }
  if (decimal) {
    assert.equal(
      await page.locator("output").innerText(),
      "0.11 " + record.unit,
    );
    await page.locator("input[type=month]").fill("2024-03");
    assert.equal(
      await page.locator("output").innerText(),
      "0.00 " + record.unit,
    );
  }
  await page.reload();
  await rows.first().waitFor();
  mark("restore");
  mark("reload");
  await page.evaluate(() => history.pushState({}, "", "#entry"));
  await page.goBack();
  await rows.first().waitFor();
  mark("back navigation");
  await page.getByRole("button", { name: "Edit" }).click();
  await input.fill(decimal ? "0.25" : "b");
  await page.getByRole("button", { name: "Update" }).click();
  await rows.filter({ hasText: decimal ? "0.25" : "b" }).waitFor();
  assert.equal(await rows.count(), 1);
  mark("journey");
  await page.evaluate(() => {
    const put = IDBObjectStore.prototype.put;
    IDBObjectStore.prototype.put = function () {
      IDBObjectStore.prototype.put = put;
      throw new DOMException("Full", "QuotaExceededError");
    };
  });
  await input.fill("1");
  await input.press("Enter");
  await status.filter({ hasText: "Could not save" }).waitFor();
  assert.equal(await rows.count(), 1);
  assert.equal(await input.inputValue(), "1");
  await input.press("Enter");
  await status.filter({ hasText: "Saved" }).waitFor();
  assert.equal(await rows.count(), 2);
  mark("quota recovery");
  for (let n = 2; n > 0; n--) {
    await page.getByRole("button", { name: "Delete" }).first().click();
    await page.waitForFunction(
      (length) => document.querySelectorAll("li").length === length,
      n - 1,
    );
  }
  await page.reload();
  await input.waitFor();
  mark("deletion", (await rows.count()) === 0);
  if (record.category && decimal && record.limit >= 13) {
    const custom = "Group " + crypto.randomUUID().slice(0, 8);
    for (const [index, amount] of ["12.50", "7.25"].entries()) {
      await input.fill(amount);
      await page
        .getByLabel("Category", { exact: true })
        .fill(index ? custom : "Another");
      await input.press("Enter");
      await rows.filter({ hasText: amount }).waitFor();
    }
    await rows
      .filter({ hasText: custom })
      .getByRole("button", { name: "Edit" })
      .click();
    await input.fill("5.25");
    await input.press("Enter");
    await rows.filter({ hasText: "5.25" }).waitFor();
    await page.reload();
    await rows.first().waitFor();
    const category = page.getByLabel("Filter by category");
    await category.fill(custom);
    assert.equal(await rows.count(), 1);
    assert.equal(
      await page.locator("output").innerText(),
      "17.75 " + record.unit,
    );
    await category.fill("");
    assert.equal(await rows.count(), 2);
  }
  console.log(JSON.stringify({ results, snapshots }));
} finally {
  await browser.close();
}
