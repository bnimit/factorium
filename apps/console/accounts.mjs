import { chromium } from "playwright-core";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
const base = "http://127.0.0.1:" + process.env.FACTORIUM_PORT;
const browser = await chromium.launch({ channel: "chrome" });
const page = await browser.newPage({ viewport: { width: 1180, height: 800 } });
const errors = [];
page.on("pageerror", (e) => errors.push(e.message));
page.setDefaultTimeout(12000);
const fill = (name, text) => page.getByLabel(name, { exact: true }).fill(text);
const click = (name) => page.getByRole("button", { name, exact: true }).click();
const link = (name) => page.getByRole("link", { name, exact: true }).click();
const address = "browser@example.test";
const first = "Synthetic browser test password";
const second = first + " changed";
async function enter(password) {
  await page.locator('input[name="password"]').fill(password);
  await fill("Confirm password", password);
}
try {
  await page.goto(base);
  await link("Account / Sign in");
  await link("Create account");
  await fill("Email", address);
  await enter(first);
  if (process.env.CAPTURE)
    await page.screenshot({ path: process.env.CAPTURE + "/signup.png" });
  await click("Create account");
  await page.getByText("Project role · viewer").waitFor();
  await click("Sign out");
  await link("Forgot password?");
  await fill("Email", address);
  await click("Request reset link");
  await page.getByText("If this account exists", { exact: false }).waitFor();
  const mail = process.env.FACTORIUM_SOCKET + "/mail/";
  const entry = readdirSync(mail)
    .map((f) => readFileSync(mail + f, "utf8"))
    .find((text) => text.includes(address));
  assert.ok(entry);
  await page.goto(entry.trim().split("\n")[1]);
  await enter(second);
  assert.equal(new URL(page.url()).hash, "");
  await click("Reset password");
  await page.getByText("Password updated.", { exact: false }).waitFor();
  await page.setViewportSize({ width: 375, height: 800 });
  await fill("Email", address);
  await fill("Password", second);
  await click("Sign in");
  await page.getByText("Project role · viewer").waitFor();
  if (process.env.CAPTURE)
    await page.screenshot({
      path: process.env.CAPTURE + "/account.png",
      fullPage: true,
    });
  assert.ok(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= innerWidth,
    ),
  );
  await click("Sign out");
  await page.waitForURL("**/?account=login");
  const cookie = process.env.ADMIN.split("=")[1];
  await page
    .context()
    .addCookies([{ name: "factorium", value: cookie, url: base }]);
  await page.goto(base + "/?account=home");
  await page.getByLabel("Role for " + address).selectOption("editor");
  await page
    .locator("form.member")
    .filter({ hasText: address })
    .getByText("Save")
    .click();
  await page.getByText("Saved. Existing sessions", { exact: false }).waitFor();
  assert.deepEqual(errors, []);
  console.log(
    "PASS Chrome signup, reset, sign-in, mobile profile and admin edit",
  );
} finally {
  await browser.close();
}
