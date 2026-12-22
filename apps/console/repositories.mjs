import { chromium } from "playwright-core";
const base = "http://127.0.0.1:" + process.env.FACTORIUM_PORT;
const browser = await chromium.launch({ channel: "chrome" });
try {
  const page = await browser.newPage();
  page.setDefaultTimeout(6000);
  await page
    .context()
    .addCookies([
      { name: "factorium", value: process.env.ADMIN.split("=")[1], url: base },
    ]);
  await page.goto(base + "/?account=home");
  await page.getByRole("link", { name: "GitHub workspace" }).click();
  await page.getByRole("button", { name: "Connect repository" }).click();
  await page.getByText("example/widgets", { exact: true }).waitFor();
  await page.getByRole("button", { name: "Disconnect" }).waitFor();
  await page.getByRole("button", { name: "Sync issues" }).click();
  await page.getByRole("link", { name: "#7 Fix retry" }).waitFor();
} finally {
  await browser.close();
}
