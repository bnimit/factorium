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
} finally {
  await browser.close();
}
