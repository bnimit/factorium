import { chromium } from "playwright-core";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const { origin, bearer } = JSON.parse(readFileSync(0, "utf8"));
assert.match(origin, /^http:\/\/127\.0\.0\.1:\d+$/);
const browser = await chromium.launch({ channel: "chrome", headless: true });
try {
  const page = await browser.newPage();
  const logs = [];
  page.on("console", (event) => logs.push(event.text()));
  await page.route("**/*", (route) =>
    new URL(route.request().url()).origin === origin
      ? route.continue()
      : route.abort(),
  );
  await page.goto(origin + "/settings");
  const run = (action) =>
    page.evaluate(
      async ({ action, bearer }) => {
        const response = await fetch("/v1/connections", {
          method: "POST",
          headers: {
            authorization: "Bearer " + bearer,
            "X-Factorium": "pilot",
            "Content-Type": "application/json",
          },
          body: JSON.stringify({ action }),
        });
        return response.status;
      },
      { action, bearer },
    );
  assert.equal(await run("begin"), 200);
  const callback =
    origin + "/v1/connections/callback?code=fixture-private-code";
  await page.goto(callback);
  assert.equal(page.url(), origin + "/settings");
  await page.goto(callback);
  assert.equal(page.url(), origin + "/settings");
  assert.equal(await run("cancel"), 200);
  const state = await page.evaluate(() => [
    document.cookie,
    document.documentElement.outerHTML,
    localStorage,
    sessionStorage,
    performance.getEntriesByType("navigation").map((entry) => entry.name),
  ]);
  const recorded = JSON.stringify([state, logs]);
  assert.doesNotMatch(recorded, /fixture-private|factorium_enrollment/);
  assert.equal(recorded.includes(bearer), false);
  console.log(
    "PASS clean callback navigation, private cookie and browser storage",
  );
} finally {
  await browser.close();
}
