import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
const { origin, token, path, stage } = JSON.parse(readFileSync(0, "utf8"));
assert.match(origin, /^http:\/\/127\.0\.0\.1:\d+$/);
const browser = await chromium.launch({ channel: "chrome" });
try {
  const context = await browser.newContext({
    viewport: { width: 375, height: 820 },
    extraHTTPHeaders: { authorization: "Bearer " + token },
  });
  await context.route("**/*", (route) =>
    new URL(route.request().url()).origin === origin
      ? route.continue()
      : route.abort(),
  );
  const page = await context.newPage();
  page.setDefaultTimeout(7500);
  const url = origin + "/products?product=" + path.split("/").pop();
  await page.goto(url);
  const area = page.getByRole("region", { name: "Guided discovery" });
  const click = (name) =>
    area.getByRole("button", { name, exact: true }).click();
  const see = (text) => area.getByText(text, { exact: true }).first().waitFor();
  if (stage === "intent") {
    await click("Confirm note and start");
    await see("Must recording work offline?");
    const other = await context.newPage();
    await other.goto(url);
    await other
      .getByText("Must recording work offline?", { exact: true })
      .waitFor();
    await click("Skip for now");
    await see("Should transcription be excluded, optional or required?");
    await other
      .getByRole("button", { name: "Skip for now", exact: true })
      .click();
    await other
      .getByRole("alert")
      .filter({ hasText: /changed/ })
      .waitFor();
    await other.close();
    await click("Skip for now");
    await see("Which recordings and labels must stay private on the device?");
    await click("Skip for now");
    await see("Provisional summary");
    await click("Correct summary");
    await area
      .getByLabel("Revised summary")
      .fill("Keep Android recordings offline.");
    await click("Save correction");
    await see("Keep Android recordings offline.");
    await click("Pause discovery");
    await see("Resume discovery");
    await page.reload();
    await click("Resume discovery");
    await see("Must recording work offline?");
    await area.getByLabel("Your answer").fill("Yes");
    await area.getByRole("button", { name: "Save answer" }).press("Enter");
    await see("Should transcription be excluded, optional or required?");
    assert(
      !/Lend & return|Book a time|Track progress/.test(await area.innerText()),
    );
    assert(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= innerWidth,
      ),
    );
    await click("Withdraw and erase");
    await click("Confirm erasure");
    await see("Confirm note and start");
  } else throw Error("unknown case");
  console.log("PASS mobile discovery", stage);
} finally {
  await browser.close();
}
