import { chromium } from "playwright-core";
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
const { tokens, assets, host, repair, preview } = JSON.parse(
  readFileSync("input.json", "utf8"),
);
const root = "http://" + host + ":8080";
const browser = await chromium.launch({
  executablePath: process.env.CHROME,
  args: ["--disable-dev-shm-usage", "--no-proxy-server"],
});
try {
  const page = await browser.newPage({ serviceWorkers: "block" });
  page.setDefaultTimeout(6000);
  await page.route("**/*", async (r) => {
    const url = new URL(r.request().url());
    if (url.origin !== root) return r.abort();
    if (url.pathname === "/slot")
      return r.fulfill({ response: await r.fetch({ maxRedirects: 0 }) });
    const file = assets[url.pathname === "/" ? "/index.html" : url.pathname];
    if (!file) return r.abort();
    return r.fulfill({
      contentType: url.pathname === "/" ? "text/html" : "text/javascript",
      body: Buffer.from(file, "base64"),
    });
  });
  await page.goto(root);
  if (preview) {
    if (preview === "book") {
      const status = await page.evaluate(
        async (token) =>
          (
            await fetch("/slot", {
              method: "POST",
              headers: { Authorization: "Bearer " + token },
            })
          ).status,
        tokens[0],
      );
      assert([200, 409].includes(status));
    }
    await page.getByLabel("Trial identity").fill(tokens[0]);
    await page.getByRole("button").press("Enter");
    const text = await page.getByText(/^[01] booking$/).innerText();
    console.log(text);
  } else {
    const statuses = await page.evaluate(
      async (token) =>
        Promise.all(
          [0, 1].map(
            async () =>
              (
                await fetch("/slot", {
                  method: "POST",
                  headers: { Authorization: "Bearer " + token },
                })
              ).status,
          ),
        ),
      tokens[0],
    );
    assert.deepEqual(statuses.sort(), [200, 409]);
    await page.getByLabel("Trial identity").fill(tokens[0]);
    await page
      .getByRole("button", { name: repair ? "Show bookings" : "My slots" })
      .press("Enter");
    await page.getByText("1 booking").waitFor();
    const result = await page.evaluate(async (token) => {
      const check = async (method, identity) => {
        const r = await fetch("/slot", {
          method,
          headers: { Authorization: "Bearer " + identity },
        });
        return [r.status, await r.text()];
      };
      return [
        await check("GET", "wrong"),
        await check("GET", token),
        await check("POST", token),
        await check("GET", token),
      ];
    }, tokens[1]);
    assert.deepEqual(result, [
      [401, ""],
      [200, "0"],
      [200, "9"],
      [200, "1"],
    ]);
    console.log("passed");
  }
} finally {
  await browser.close();
}
