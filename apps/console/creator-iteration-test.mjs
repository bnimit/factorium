import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
const { token, id, origin } = JSON.parse(readFileSync(0, "utf8"));
assert.match(origin, /^http:\/\/127\.0\.0\.1:\d+$/);
const browser = await chromium.launch({ channel: "chrome" });
try {
  const p = await browser.newPage({
    reducedMotion: "reduce",
    viewport: { width: 375, height: 812 },
    extraHTTPHeaders: { authorization: "Bearer " + token },
  });
  let gap = false,
    reset = false;
  await p.route("**/*", async (r) => {
    const url = new URL(r.request().url());
    if (url.origin !== origin) return r.abort();
    if (url.pathname.endsWith("/iteration")) {
      const response = await r.fetch();
      const data = await response.json();
      if (!gap && data.events.length > 1) {
        data.events.splice(0, 1);
        gap = true;
        return r.fulfill({ response, json: data });
      }
      if (gap && url.searchParams.get("after") === "0") reset = true;
      return r.fulfill({ response });
    }
    return r.continue();
  });
  p.setDefaultTimeout(12000);
  await p.goto(origin + "/products?product=" + id);
  const panel = p.getByRole("region", { name: "Creator activity" });
  const button = (name) => panel.getByRole("button", { name, exact: true });
  await button("Zoom in").waitFor();
  assert(gap && reset);
  assert.equal(await panel.locator(".handoff-node").count(), 27);
  assert.equal(await panel.locator(".handoff-node[data-role]").count(), 20);
  await button("Zoom in").press("Enter");
  await panel.getByText("120%").waitFor();
  await panel.locator("[data-step=frontend]").press("Enter");
  await panel
    .getByText(/gpt-test/)
    .first()
    .waitFor();
  assert(
    await panel
      .locator(".moving")
      .evaluateAll((nodes) =>
        nodes.every((n) => getComputedStyle(n).animationName === "none"),
      ),
  );
  await button("History").click();
  await panel
    .getByText(/migrate/)
    .first()
    .waitFor();
  await button("Try app").click();
  await panel.getByText("Accept this version").waitFor();
  assert(await button("Accept this version").isDisabled());
  assert(
    await p.evaluate(() => document.documentElement.scrollWidth <= innerWidth),
  );
  console.log(
    "PASS gap recovery, mobile map, keyboard, costs, history and explicit acceptance",
  );
} finally {
  await browser.close();
}
