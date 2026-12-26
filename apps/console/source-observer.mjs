// Only actions and resources enter the browser worker. Expected values,
// policy decisions and evaluator credentials stay in the host process.
import { chromium } from "playwright-core";
import { readFileSync } from "node:fs";
const { assets, field, action, sets, increment, saved } = JSON.parse(
  readFileSync("input.json", "utf8"),
);
const rows = [];
for (const [index, width] of [320, 1280].entries()) {
  const row = {
    privacy: true,
    exclusions: true,
    console: true,
    accessible: true,
    values: [],
    restored: [],
    negative: [],
    ms: 0,
  };
  const launch = async () => {
    const context = await chromium.launchPersistentContext(
      "/tmp/profile" + index,
      {
        executablePath: process.env.CHROME,
        args: ["--disable-dev-shm-usage"],
        viewport: { width, height: 720 },
        serviceWorkers: "block",
        offline: true,
      },
    );
    await context.route("**/*", (r) => {
      const url = new URL(r.request().url());
      const path = url.pathname === "/" ? "/index.html" : url.pathname;
      if (
        url.origin !== "http://localhost" ||
        !Object.hasOwn(assets, path) ||
        url.search ||
        r.request().method() !== "GET"
      ) {
        row.privacy = false;
        return r.abort();
      }
      return r.fulfill({
        body: Buffer.from(assets[path], "base64"),
        contentType: path.endsWith(".js")
          ? "text/javascript"
          : path.endsWith(".css")
            ? "text/css"
            : "text/html",
      });
    });
    const page = context.pages()[0];
    context.on("page", () => {
      row.privacy = false;
    });
    page.on("pageerror", () => {
      row.console = false;
    });
    page.on("console", (msg) => {
      if (msg.type() === "error") row.console = false;
    });
    page.on("websocket", () => {
      row.privacy = false;
    });
    page.on("download", () => {
      row.privacy = false;
    });
    page.setDefaultTimeout(1600);
    return { context, page };
  };
  let session = await launch();
  const entry = (p) => p.getByLabel(field, { exact: true });
  const button = (p) => p.getByRole("button", { name: action, exact: true });
  const output = (p) => p.locator("output");
  async function open(p) {
    await p.goto("http://localhost");
    await entry(p).waitFor();
    await button(p).waitFor();
    await p.waitForTimeout(120);
    row.accessible &&= await p.evaluate(
      () => document.documentElement.scrollWidth <= innerWidth,
    );
    row.exclusions &&=
      (await p.locator("input").count()) === 1 &&
      (await p
        .locator(
          "a,iframe,canvas,video,audio,input[type=file],form[action],svg,[role=img]",
        )
        .count()) === 0 &&
      (await p.getByRole("button").count()) === (increment ? 2 : 1);
  }
  try {
    const p = session.page;
    if (saved) {
      await p.route(
        "http://localhost/",
        (r) => r.fulfill({ contentType: "text/html", body: "<!doctype html>" }),
        { times: 1 },
      );
      await p.goto("http://localhost/");
      await p.evaluate(
        (value) =>
          new Promise((resolve, reject) => {
            const request = indexedDB.open("local", 1);
            request.onupgradeneeded = () =>
              request.result.createObjectStore("data");
            request.onerror = reject;
            request.onsuccess = () => {
              const db = request.result,
                txn = db.transaction("data", "readwrite");
              txn.objectStore("data").put(value, 1);
              txn.onabort = reject;
              txn.oncomplete = () => {
                db.close();
                resolve();
              };
            };
          }),
        saved,
      );
    }
    await open(p);
    row.initial = await output(p).textContent();
    for (const [sample, boundary, ...invalid] of sets) {
      for (const bad of invalid) {
        const before = await output(p).textContent();
        await entry(p).fill(bad);
        await button(p).click();
        await p.waitForTimeout(50);
        row.negative.push({
          message: await p.getByRole("alert").textContent(),
          unchanged: before === (await output(p).textContent()),
        });
      }
      for (const input of [boundary, sample]) {
        await entry(p).fill(input);
        await p.keyboard.press("Tab");
        const focus = await button(p).evaluate(
          (b) => b === document.activeElement,
        );
        row.accessible &&= focus;
        const start = Date.now();
        if (focus) await p.keyboard.press("Enter");
        else await button(p).click();
        await p.waitForTimeout(120);
        row.values.push(await output(p).textContent());
        row.ms = Math.max(row.ms, Date.now() - start);
        await p.reload();
        await entry(p).waitFor();
        await p.waitForTimeout(120);
        row.restored.push(await output(p).textContent());
      }
    }
    row.database = await p.evaluate(
      async () => (await indexedDB.databases()).length > 0,
    );
    await session.context.close();
    session = await launch();
    await open(session.page);
    row.restart = await output(session.page).textContent();
    if (increment) {
      const page = session.page;
      row.increments = [];
      for (const limit of [false, true]) {
        if (limit) {
          await entry(page).fill("999999");
          await button(page).click();
          await page.waitForTimeout(120);
        }
        await page
          .getByRole("button", { name: "Add one", exact: true })
          .press("Enter");
        await page.waitForTimeout(120);
        await page.reload();
        await entry(page).waitFor();
        await page.waitForTimeout(120);
        row.increments.push(await output(page).textContent());
      }
    }
    const current = session.page,
      prior = await output(current).textContent();
    await current.evaluate(() => {
      IDBObjectStore.prototype.put = function () {
        throw new DOMException("Full", "QuotaExceededError");
      };
    });
    await entry(current).fill(sets[0][1]);
    await button(current).click();
    await current.waitForTimeout(120);
    const message = await current.getByRole("alert").textContent();
    await current.reload();
    await entry(current).waitFor();
    await current.waitForTimeout(120);
    row.quota = {
      message,
      unchanged: prior === (await output(current).textContent()),
    };
    await session.page.addInitScript(() => {
      Object.defineProperty(window, "indexedDB", {
        get() {
          throw new DOMException("Unavailable", "SecurityError");
        },
      });
    });
    await open(session.page);
    await entry(session.page).fill(sets[0][0]);
    await button(session.page).click();
    await session.page.waitForTimeout(120);
    row.storage = {
      message: await session.page.getByRole("alert").textContent(),
      output: await output(session.page).textContent(),
    };
  } catch {
    row.incomplete = true;
  } finally {
    await session.context.close();
  }
  rows.push(row);
}
console.log(JSON.stringify(rows));
