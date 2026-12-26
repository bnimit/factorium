// Drive only the verified record controls. A blank, same-origin page performs
// IndexedDB import and readback without executing any application script.
import { chromium } from "playwright-core";
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
const { assets, origin, field, button, saved, value, action } = JSON.parse(
  readFileSync("input.json", "utf8"),
);
assert.match(origin, /^http:\/\/[a-f0-9]{36}\.localhost$/);
const browser = await chromium.launch({
  executablePath: process.env.CHROME,
  args: ["--disable-dev-shm-usage"],
});
try {
  const ctx = await browser.newContext({
    offline: true,
    serviceWorkers: "block",
    permissions: [],
  });
  ctx.setDefaultTimeout(2500);
  let safe = true;
  const vault = await ctx.newPage();
  await vault.route("**/*", (r) =>
    r.request().url() === origin + "/"
      ? r.fulfill({
          contentType: "text/html",
          body: "<!doctype html><title>Store</title>",
        })
      : r.abort(),
  );
  await vault.goto(origin);
  const storage = async (input) =>
    vault.evaluate(
      (v) =>
        new Promise((resolve, reject) => {
          const open = indexedDB.open("local", 1);
          open.onupgradeneeded = () => open.result.createObjectStore("data");
          open.onerror = reject;
          open.onsuccess = () => {
            const db = open.result;
            const tx = db.transaction("data", "readwrite");
            tx.onabort = reject;
            const store = tx.objectStore("data");
            if (v) store.put(v, 1);
            const row = store.get(1),
              count = store.count();
            tx.oncomplete = () => {
              db.close();
              if (count.result > 1) reject();
              else resolve(row.result ?? "");
            };
          };
        }),
      input,
    );
  assert.equal(await storage(saved), saved);
  const p = await ctx.newPage();
  ctx.on("page", () => {
    safe = false;
  });
  await ctx.route("**/*", (r) => {
    const req = r.request(),
      u = new URL(req.url());
    const name = u.pathname === "/" ? "/index.html" : u.pathname;
    if (
      u.origin !== origin ||
      u.search ||
      req.method() !== "GET" ||
      !Object.hasOwn(assets, name) ||
      (req.isNavigationRequest() &&
        (req.frame() !== p.mainFrame() || u.pathname !== "/"))
    ) {
      safe = false;
      return r.abort();
    }
    return r.fulfill({
      body: Buffer.from(assets[name], "base64"),
      headers: {
        "Content-Security-Policy":
          "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'none'; form-action 'none'; base-uri 'none'; frame-ancestors 'none'",
      },
      contentType: name.endsWith(".js")
        ? "text/javascript"
        : name.endsWith(".css")
          ? "text/css"
          : "text/html",
    });
  });
  p.on("pageerror", () => {
    safe = false;
  });
  p.on("console", (m) => {
    if (m.type() === "error") safe = false;
  });
  p.on("download", () => {
    safe = false;
  });
  p.on("websocket", () => {
    safe = false;
  });
  p.on("framenavigated", (f) => {
    if (f !== p.mainFrame() || f.url() !== origin + "/") safe = false;
  });
  const entry = p.getByLabel(field, { exact: true }),
    output = p.locator("output");
  const check = async (expected) => {
    await entry.waitFor();
    await p.waitForFunction(
      (v) => document.querySelector("output")?.textContent === v,
      expected,
    );
    assert.equal(await output.textContent(), expected);
    assert.equal(await storage(null), expected);
  };
  await p.goto(origin);
  await check(saved);
  const expected =
    action === "save"
      ? value
      : action === "increment"
        ? String(Number(saved) + 1)
        : saved;
  if (action === "save") {
    await entry.fill(value);
    await p.getByRole("button", { name: button, exact: true }).press("Enter");
  }
  if (action === "increment")
    await p
      .getByRole("button", { name: "Add one", exact: true })
      .press("Enter");
  if (action === "migrate" || action === "promote") {
    // Exercise the new control on a throwaway copy and restore the preimage.
    await p
      .getByRole("button", { name: "Add one", exact: true })
      .press("Enter");
    await check(String(Math.min(Number(saved) + 1, 999999)));
    await entry.fill(saved);
    await p.getByRole("button", { name: button, exact: true }).press("Enter");
  }
  await check(expected);
  await p.reload();
  await check(expected);
  await p.close();
  assert(safe);
  console.log(JSON.stringify({ ok: true, value: await storage(null) }));
} finally {
  await browser.close();
}
