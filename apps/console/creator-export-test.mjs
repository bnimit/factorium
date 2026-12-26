import { readFileSync } from "node:fs";
import { createHash } from "node:crypto";
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
const { token, id, origin, digest } = JSON.parse(readFileSync(0, "utf8"));
assert.match(origin, /^http:\/\/127\.0\.0\.1:\d+$/);
const browser = await chromium.launch({ channel: "chrome" });
try {
  const p = await browser.newPage({
    viewport: { width: 375, height: 812 },
    extraHTTPHeaders: { authorization: "Bearer " + token },
  });
  p.setDefaultTimeout(12000);
  await p.route("**/*", (r) =>
    new URL(r.request().url()).origin === origin ? r.continue() : r.abort(),
  );
  await p.goto(origin + "/products?product=" + id);
  const panel = p.getByRole("region", { name: "Creator activity" });
  const button = (name) => panel.getByRole("button", { name, exact: true });
  await button("Try app").click();
  await button("Review signed package").click();
  await panel.getByText(digest, { exact: true }).waitFor();
  const source = button("Download signed app"),
    backup = button("Download count");
  assert((await source.isDisabled()) && (await backup.isDisabled()));
  assert(
    await p.evaluate(() => document.documentElement.scrollWidth <= innerWidth),
  );
  await panel.getByLabel(/Download the accepted code/).check();
  assert(await backup.isDisabled());
  async function download(b) {
    const [file] = await Promise.all([p.waitForEvent("download"), b.click()]);
    return readFileSync(await file.path());
  }
  assert.equal(
    createHash("sha256")
      .update(await download(source))
      .digest("hex"),
    digest,
  );
  await panel.getByLabel(/Save a separate copy/).check();
  assert(await source.isDisabled());
  assert.equal(JSON.parse(await download(backup)).value, "54");
  console.log("PASS mobile signed download and independent data consent");
} finally {
  await browser.close();
}
