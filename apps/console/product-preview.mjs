// Only run in the credential-free, network-disabled browser image.
import { chromium } from "playwright-core";
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
const { assets, job, rows, origin, project } = JSON.parse(
  readFileSync("input.json", "utf8"),
);
const browser = await chromium.launch({
  executablePath: process.env.CHROME,
  args: ["--disable-dev-shm-usage"],
});
try {
  const page = await browser.newPage({
    viewport: { width: 460, height: 560 },
    serviceWorkers: "block",
    acceptDownloads: false,
    reducedMotion: "reduce",
    permissions: [],
  });
  page.setDefaultTimeout(3000);
  const headers = {
    "Cache-Control": "no-store",
    "Content-Security-Policy":
      "default-src 'none'; script-src 'self'; style-src 'unsafe-inline'; frame-ancestors 'none'; form-action 'none'; base-uri 'none'",
    "Permissions-Policy": "camera=(), microphone=(), geolocation=()",
  };
  await page.route("**/*", (route) => {
    const url = new URL(route.request().url());
    const key = url.pathname === "/" ? "/index.html" : url.pathname;
    if (
      url.origin !== origin ||
      !Object.hasOwn(assets, key) ||
      route.request().method() !== "GET"
    )
      return route.abort();
    return route.fulfill({
      headers,
      body: Buffer.from(assets[key], "base64"),
      contentType: key.endsWith(".js") ? "application/javascript" : "text/html",
    });
  });
  await page.goto(origin);
  const input = page.locator("input").first();
  await input.waitFor();
  assert.ok(
    await page.evaluate(async () => {
      const denied = await fetch("/v1/products").then(
        () => false,
        () => true,
      );
      return (
        denied &&
        !opener &&
        parent === self &&
        !document.cookie &&
        !localStorage.length &&
        !sessionStorage.length &&
        !(await navigator.serviceWorker.getRegistrations()).length
      );
    }),
  );
  const store = async (seed) =>
    page.evaluate(
      ({ name, seed }) =>
        new Promise((resolve, reject) => {
          const req = indexedDB.open(name, 1);
          req.onerror = reject;
          req.onsuccess = () => {
            const db = req.result;
            const tx = db.transaction(
              "records",
              seed ? "readwrite" : "readonly",
            );
            const table = tx.objectStore("records");
            if (seed) for (const row of seed) table.add(row);
            const all = table.getAll();
            tx.onabort = reject;
            tx.oncomplete = () => {
              db.close();
              resolve(all.result);
            };
          };
        }),
      { name: project.store, seed },
    );
  if (rows.length) {
    await store(rows);
    await page.reload();
    await input.waitFor();
  }
  await page.context().setOffline(true);
  const decimal = project.record.kind === "decimal";
  const withCategory = !!project.record.category;
  if (job.item) {
    const ordered = [...rows].sort((a, b) => a.id.localeCompare(b.id));
    const idx = ordered.findIndex((row) => row.id === job.item);
    assert.ok(idx >= 0);
    const reverse = !!job.reverse;
    const li = page
      .getByRole("listitem")
      .nth(reverse ? rows.length - idx - 1 : idx);
    await li
      .getByRole("button", {
        name: job.action === "remove" ? "Delete" : "Edit",
      })
      .click();
  }
  const status = page.locator("p[role=status]");
  if (job.action === "save") {
    await input.fill(job.raw);
    if (decimal) await page.locator("input[type=date]").fill(job.date);
    if (withCategory)
      await page
        .getByLabel("Category", { exact: true })
        .fill(job.category || "");
    await input.press("Enter");
    await status.filter({ hasText: /Saved|Could not save/ }).waitFor();
  }
  if (job.action === "remove")
    await status.filter({ hasText: "Deleted" }).waitFor();
  if (withCategory && job.action === "filter")
    await page.getByLabel("Filter by category").fill(job.category || "");
  if (decimal && job.month)
    await page.locator("input[type=month]").fill(job.month);
  const saved = await store(null);
  if (job.item && job.action === "remove")
    assert.ok(!saved.some((r) => r.id === job.item));
  const image = (await page.screenshot({ type: "jpeg", quality: 48 })).toString(
    "base64",
  );
  console.log(
    JSON.stringify({
      rows: saved,
      screen: {
        image,
        message: await status.innerText(),
        summary: await page.locator("output").innerText(),
        items: saved.map(({ id, raw, date, category }) => ({
          id,
          raw,
          date,
          category,
        })),
        visible: await page.getByRole("listitem").allTextContents(),
      },
    }),
  );
} finally {
  await browser.close();
}
