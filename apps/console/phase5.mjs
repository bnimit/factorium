import { chromium } from "playwright-core";
const browser = await chromium.launch({ channel: "chrome" });
try {
  const base = "http://127.0.0.1:" + process.env.FACTORIUM_PORT;
  const page = await browser.newPage();
  page.setDefaultTimeout(6500);
  await page
    .context()
    .addCookies([
      { name: "factorium", value: process.env.COOKIE.split("=")[1], url: base },
    ]);
  await page.goto(base + "/?run=" + process.env.RUN);
  await page.getByText("Experiment comparison", { exact: true }).click();
  await page.getByText(/Recommend indexed/).waitFor();
  await page
    .locator(".measure")
    .filter({ hasText: /shortcut.*AC3 failed/ })
    .waitFor();
  await page.getByText("Improvement review", { exact: true }).click();
  await page.getByText(/9 blind trials/).waitFor();
  await page.getByText("Product documentation", { exact: true }).click();
  await page.getByText(/Correction required/).waitFor();
  await page.getByText("Investigate", { exact: true }).click();
  await page.getByLabel("Evidence source").selectOption("r42");
  await page.getByLabel("Case ID").fill(process.env.TICKET);
  await page.getByText("Search case", { exact: true }).click();
  await page.getByText(/expired or missing proof_17/).waitFor();
  const download = page.waitForEvent("download");
  await page.getByText("Export redacted JSON", { exact: true }).click();
  await (await download).delete();
  await page.getByLabel("Evidence source").selectOption(process.env.RUN);
  await page.getByLabel("Case ID").fill(process.env.CURRENT_CASE);
  await page
    .getByLabel("Filter by time", { exact: false })
    .fill("context.pinned");
  await page.getByText("Search case", { exact: true }).click();
  await page
    .getByRole("button", { name: "Inspect automation", exact: true })
    .click();
  await page.locator('#automation[aria-pressed="true"]').waitFor();
} finally {
  await browser.close();
}
