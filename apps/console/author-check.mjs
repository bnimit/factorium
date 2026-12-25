import { chromium } from "playwright-core";
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
const { assets, sample, label } = JSON.parse(
  readFileSync("input.json", "utf8"),
);
const browser = await chromium.launch({
  executablePath: process.env.CHROME,
  args: ["--disable-dev-shm-usage"],
});
try {
  const p = await browser.newPage({ serviceWorkers: "block" });
  p.setDefaultTimeout(5000);
  const errors = [];
  p.on("pageerror", () => errors.push(true));
  await p.route("**/*", (r) => {
    const url = new URL(r.request().url());
    const name = url.pathname === "/" ? "/index.html" : url.pathname;
    if (url.origin !== "http://localhost" || !Object.hasOwn(assets, name))
      return r.abort();
    return r.fulfill({
      body: Buffer.from(assets[name], "base64"),
      contentType: name.endsWith(".js")
        ? "text/javascript"
        : name.endsWith(".css")
          ? "text/css"
          : "text/html",
    });
  });
  await p.goto("http://localhost");
  await p.locator("#app").waitFor({ state: "attached" });
  if (!label) {
    await p.waitForSelector("body[data-ready]", { state: "attached" });
    assert.equal(await p.locator("input,button,form").count(), 0);
    assert.equal(await p.locator("#app").innerHTML(), "");
    assert(!errors.length);
    console.log(JSON.stringify("missing_form"));
  } else {
    const input = p.getByLabel(label, { exact: true });
    const save = p.getByRole("button", { name: "Save" });
    await input.fill(label === "Steps" ? "-1" : "");
    await save.click();
    await p.getByText("Invalid", { exact: true }).waitFor();
    await input.fill(sample);
    await save.press("Enter");
    await p.locator("output").filter({ hasText: sample }).waitFor();
    await p.reload();
    await p.locator("output").filter({ hasText: sample }).waitFor();
    assert.equal(await p.locator("output").textContent(), sample);
    assert(!errors.length);
    console.log(JSON.stringify("retained"));
  }
} finally {
  await browser.close();
}
