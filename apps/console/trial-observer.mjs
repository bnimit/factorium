// Only actions and the rebuilt distribution enter the browser sandbox.
import { chromium } from "playwright-core";
import { readFileSync } from "node:fs";
const {
  assets,
  inputs,
  prior,
  prefix = [],
} = JSON.parse(readFileSync("input.json", "utf8"));
const browser = await chromium.launch({
  executablePath: process.env.CHROME,
  args: ["--disable-dev-shm-usage"],
});
const observations = [];
try {
  for (const width of [320, 1280]) {
    const context = await browser.newContext({
      viewport: { width, height: 720 },
      offline: true,
      serviceWorkers: "block",
    });
    let files = prior ?? assets;
    const row = {
      accessible: true,
      fits: true,
      local: true,
      clean: true,
      values: [],
      restored: null,
      reopened: null,
      elapsed: 0,
    };
    const deny = () => {
      row.local = false;
    };
    await context.route("**/*", (route) => {
      const req = route.request(),
        url = new URL(req.url());
      const path = url.pathname === "/" ? "/index.html" : url.pathname;
      if (
        url.origin !== "http://localhost" ||
        url.search ||
        req.method() !== "GET" ||
        !Object.hasOwn(files, path)
      ) {
        deny();
        return route.abort();
      }
      return route.fulfill({
        body: Buffer.from(files[path], "base64"),
        contentType: path.endsWith(".js")
          ? "text/javascript"
          : path.endsWith(".css")
            ? "text/css"
            : "text/html",
      });
    });
    const open = async () => {
      const p = await context.newPage();
      p.on("websocket", deny);
      p.on("popup", deny);
      p.on("download", deny);
      p.on("pageerror", () => {
        row.clean = false;
      });
      p.setDefaultTimeout(1400);
      await p.goto("http://localhost");
      await p.waitForTimeout(100);
      return p;
    };
    const start = Date.now();
    try {
      const page = await open();
      const input = page.getByRole("textbox");
      const button = page.getByRole("button");
      const value = async (p) =>
        (await p.locator("output").innerText()).trim().slice(0, 512);
      row.accessible =
        (await page.getByRole("textbox", { name: /\S/ }).count()) === 1 &&
        (await page.getByRole("button", { name: /\S/ }).count()) === 1 &&
        (await input.isVisible()) &&
        (await button.isVisible());
      const play = async (text) => {
        await input.focus();
        await input.fill(text);
        await page.keyboard.press("Tab");
        row.accessible &&= await button.evaluate(
          (b) => b === document.activeElement,
        );
        await page.keyboard.press("Enter");
        await page.waitForTimeout(100);

        row.fits &&= await page.evaluate(
          () => document.documentElement.scrollWidth <= innerWidth,
        );
        return value(page);
      };
      const stored = async () =>
        Object.fromEntries(
          ((await context.storageState()).origins[0]?.localStorage ?? []).map(
            ({ name, value }) => [name, value],
          ),
        );
      if (prior) {
        for (const text of prefix) row.before = await play(text);
        row.original = await stored();
        files = assets;
        await page.reload();
        await page.waitForTimeout(120);
        row.migrated = await value(page);
      }
      for (const text of inputs) row.values.push(await play(text));
      await page.reload();
      await page.waitForTimeout(120);
      row.restored = await value(page);
      await page.close();
      row.reopened = await value(await open());
      if (prior) row.storage = await stored();
    } catch {
      row.clean = false;
      row.accessible = false;
    }
    row.elapsed = Date.now() - start;
    await context.close();
    observations.push(row);
  }
  console.log(JSON.stringify(observations));
} finally {
  await browser.close();
}
