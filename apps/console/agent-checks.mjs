import { chromium } from "playwright-core";
import { readFileSync } from "node:fs";

const { assets, probes, widths, saved } = JSON.parse(
  readFileSync("input.json", "utf8"),
);
const origin = "http://example.invalid";
const browser = await chromium.launch({
  executablePath: process.env.CHROME,
  args: ["--disable-dev-shm-usage"],
});

async function exercise(width, steps) {
  const context = await browser.newContext({
    viewport: { width, height: 740 },
    serviceWorkers: "block",
    acceptDownloads: false,
  });
  const page = await context.newPage();
  page.setDefaultTimeout(1800);
  const out = {
    width,
    values: [],
    action_ms: 1,
    security: true,
    accessible: true,
  };
  const deny = () => {
    out.security = false;
  };
  await context.route("**/*", (r) => {
    const u = new URL(r.request().url());
    const file = assets[u.pathname === "/" ? "/index.html" : u.pathname];
    if (u.origin !== origin || !file || r.request().method() !== "GET") {
      deny();
      return r.abort();
    }
    return r.fulfill({
      contentType: u.pathname === "/" ? "text/html" : "text/javascript",
      body: Buffer.from(file, "base64"),
    });
  });
  page.on("popup", deny);
  page.on("download", deny);
  page.on("websocket", deny);
  page.on("dialog", async (d) => {
    deny();
    await d.dismiss();
  });
  const button = page.getByRole("button", { name: /\S/ });
  const read = async () => {
    const text = (await button.innerText()).trim().split(/\s+/).at(-1);
    return /^-?\d+$/.test(text) && Number.isSafeInteger(+text)
      ? Number(text)
      : null;
  };
  const put = async (entries) =>
    page.evaluate((data) => {
      localStorage.clear();
      for (const [k, v] of Object.entries(data)) localStorage.setItem(k, v);
    }, entries);
  try {
    await page.goto(origin);
    if (saved) {
      await put(saved);
      await page.reload();
    }
    out.values.push(await read());
    await page.keyboard.press("Tab");
    out.accessible = await button.evaluate(
      (e) =>
        e === document.activeElement &&
        !e.disabled &&
        e.getBoundingClientRect().width > 0 &&
        document.documentElement.scrollWidth <= innerWidth,
    );
    for (let i = 0; i < steps; i++) {
      const start = performance.now();
      await page.keyboard.press("Enter");
      await page.evaluate(
        () =>
          new Promise((resolve) =>
            requestAnimationFrame(() => requestAnimationFrame(() => resolve())),
          ),
      );
      out.values.push(await read());
      out.action_ms = Math.max(
        out.action_ms,
        Math.ceil(performance.now() - start),
      );
    }
    await page.reload();
    out.values.push(await read());
    const snapshot = Object.fromEntries(
      (await context.storageState()).origins.flatMap((o) =>
        o.localStorage.map((x) => [x.name, x.value]),
      ),
    );
    const keys = Object.keys(snapshot);
    if (
      keys.length === 1 &&
      keys[0].length <= 64 &&
      /^-?\d{1,15}$/.test(snapshot[keys[0]])
    ) {
      if (saved) out.saved = snapshot;
      await put({ [keys[0]]: "invalid" });
      await page.reload();
      out.invalid = await read();
      await put(snapshot);
      await page.reload();
      out.restored = await read();
    }
    out.security &&=
      (await context.cookies()).length === 0 && page.url() === origin + "/";
  } catch {
    out.accessible = false;
    out.incomplete = true;
  } finally {
    await context.close();
  }
  return out;
}
try {
  const rows = [];
  for (const width of widths)
    for (const steps of probes) rows.push(await exercise(width, steps));
  console.log(JSON.stringify(rows));
} finally {
  await browser.close();
}
