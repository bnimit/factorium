// Exercise the independently launched project without studio credentials.
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
const { url, restart } = JSON.parse(readFileSync(0, "utf8"));
const origin = new URL(url).origin;
assert.match(origin, /^http:\/\/127\.0\.0\.1:\d+$/);
const browser = await chromium.launch({ channel: "chrome" });
try {
  const page = await browser.newPage({ viewport: { width: 375, height: 820 } });
  await page.route("**/*", (r) =>
    new URL(r.request().url()).origin === origin ? r.continue() : r.abort(),
  );
  page.setDefaultTimeout(10000);
  await page.goto(url);
  const note = page.getByLabel("Note (optional)");
  const click = (name) =>
    page.getByRole("button", { name, exact: true }).click();
  await page.getByText("Daily reflections", { exact: true }).waitFor();
  assert.equal(
    await page
      .locator(".primary")
      .evaluate((el) => getComputedStyle(el).backgroundColor),
    "rgb(67, 56, 202)",
  );
  if (!restart) {
    const y = new Date(Date.now() - 86400000);
    const yesterday = new Date(+y - y.getTimezoneOffset() * 60000)
      .toISOString()
      .slice(0, 10);
    const day = page.getByLabel("Day", { exact: true });
    await click("Okay");
    const today = await day.inputValue();
    await day.fill(yesterday);
    await note.fill("Garden");
    await click("Save mood");
    await page.locator(".day").getByText("Garden").waitFor();
    await day.fill(today);
    await click("Good");
    await note.fill("River");
    await page.getByLabel("Tag (optional)").fill("Walk");
    await click("Save mood");
    await page.getByText("Latest change · Okay → Good").waitFor();
    await page.reload();
  }
  await click("#Walk (1)");
  await page.getByText("Showing 1 of 2 days").waitFor();
  assert.equal(await page.locator(".day").count(), 1);
  await page.locator(".day").getByText("River").waitFor();
  await click("All days (2)");
  await page.locator(".day").getByText("Garden").waitFor();
  assert.equal(await page.locator(".day").count(), 2);
  const result = await page.evaluate(async () => {
    const r = await fetch("/entries", {
      headers: { Authorization: "Bearer " + sessionStorage.getItem("preview") },
    });
    return r.json();
  });
  assert.deepEqual(
    result.map((r) => [r.note, r.tag]),
    [
      ["River", "Walk"],
      ["Garden", null],
    ],
  );
  console.log(JSON.stringify(result));
} finally {
  await browser.close();
}
