import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
const { url, restart, example, verify, faults } = JSON.parse(
  readFileSync(0, "utf8"),
);
const browser = await chromium.launch({ channel: "chrome" });
try {
  const page = await browser.newPage({
    viewport: { width: restart ? 375 : verify ? 1280 : 1220, height: 850 },
  });
  const origin = new URL(url).origin;
  await page.route("**/*", (r) =>
    new URL(r.request().url()).origin === origin ? r.continue() : r.abort(),
  );
  page.setDefaultTimeout(12000);
  await page.goto(url);
  const button = (name) => page.getByRole("button", { name, exact: true });
  const item = page.locator(".record");
  if (verify) {
    const measurements = await inspect(page, item);
    process.stdout.write(JSON.stringify(measurements));
  } else if (example) {
    await checkCollection(page, button, item);
  } else {
    const book = page.getByLabel("Book title");
    if (!restart) {
      await book.fill("The Violet Garden");
      await page.getByLabel("Status", { exact: true }).selectOption("Reading");
      await page.getByLabel(/Pages/).fill("201");
      await button("Add Book").click();
      await item.getByText("The Violet Garden").waitFor();
      await page.reload();
      await item.click();
      await book.fill("The Silver Garden");
      await page.getByLabel("Status", { exact: true }).selectOption("Finished");
      await button("Save changes").click();
      await item.getByText("The Silver Garden").waitFor();
      const statuses = await page.evaluate(async () => {
        const headers = {
          Authorization: "Bearer " + sessionStorage.getItem("local"),
          "Content-Type": "application/json",
        };
        const [row] = await (await fetch("/entries", { headers })).json();
        const send = async (patch) =>
          (
            await fetch("/entries", {
              method: "POST",
              headers,
              body: JSON.stringify({ ...row, ...patch }),
            })
          ).status;
        return [
          (await fetch("/entries")).status,
          await send({ revision: 1 }),
          await send({ cells: ["A", "Wrong", "2"] }),
          await send({ cells: ["A", "Reading", "NaN"] }),
        ];
      });
      assert.deepEqual(statuses, [403, 409, 422, 422]);
    }
    await item.getByText("The Silver Garden").waitFor();
    assert.equal(await page.title(), "Paper Trail");
    assert(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= innerWidth,
      ),
    );
    await page.screenshot({
      path: ".factorium/personal-" + (restart ? "mobile" : "desktop") + ".png",
      fullPage: true,
    });
    const filter = page.getByLabel("Filter by Status");
    await filter.selectOption("Reading");
    await page.getByText("No results").waitFor();
    await filter.selectOption("Finished");
    await item.waitFor();
    if (restart) {
      await item.click();
      await button("Delete").click();
      await button("Confirm delete").click();
      await page.getByText("Your collection starts here").waitFor();
      await page.reload();
      await page.getByText("Your collection starts here").waitFor();
    }
  }
} finally {
  await browser.close();
}

async function checkCollection(page, button, item) {
  const stock = example === "stock";
  const name = page.getByLabel(stock ? "Item" : "Book title", { exact: true });
  const group = page.getByLabel(stock ? "Category" : "Status", { exact: true });
  const filter = page.getByLabel(
    stock ? "Filter by Category" : "Filter by Status",
  );
  const value = page.getByLabel(stock ? "Stock" : "Started", { exact: true });
  const title = stock ? "Linen" : "The Violet Garden";
  const category = stock ? "Cloth" : "Reading";
  const amount = stock ? "13" : "2026-01-20";
  const changed = title + " II";
  const save = button(stock ? "Add item" : "Add book");
  await page.locator(stock ? ".cards" : ".list").waitFor({ state: "attached" });
  assert.equal(await page.title(), stock ? "Supply room" : "Reading log");
  if (!restart) {
    await name.fill(title);
    await group.fill(category);
    await value.fill(amount);
    await save.click();
    await item.getByText(title).waitFor();
    await item.click();
    await name.fill(changed);
    await button("Save changes").click();
    await item.getByText(changed).waitFor();
    const statuses = await page.evaluate(async (stock) => {
      const headers = {
        Authorization: "Bearer " + sessionStorage.getItem("local"),
        "Content-Type": "application/json",
      };
      const [row] = await (await fetch("/entries", { headers })).json();
      const post = async (patch) =>
        (
          await fetch("/entries", {
            method: "POST",
            headers,
            body: JSON.stringify({ ...row, ...patch }),
          })
        ).status;
      return [
        await post({ revision: 1 }),
        await post({ cells: ["A", "B", stock ? "2025-01-01" : "23"] }),
        await post({ cells: ["A", "B", stock ? "1e13" : "2025-02-29"] }),
        await post({ cells: ["A", "", "1"] }),
      ];
    }, stock);
    assert.deepEqual(statuses, [409, 422, 422, 422]);
    await name.fill("Another");
    await group.fill("Other");
    await value.fill(stock ? "4" : "2026-02-27");
    await save.click();
    await item.getByText("Another").waitFor();
    await page.route("**/entries", (r) => r.fulfill({ status: 503 }), {
      times: 1,
    });
    await page.reload();
    await page.getByRole("alert").waitFor();
    await button("Reload").click();
  }
  await item.getByText(changed).waitFor();
  const total = page.locator(".summary b");
  if (stock) assert.equal(await total.textContent(), "17");
  else assert.equal(await total.count(), 0);
  await filter.selectOption(category);
  assert.equal(await item.count(), 1);
  if (stock) assert.equal(await total.textContent(), "13");
  assert(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= innerWidth,
    ),
  );
  if (restart) {
    await item.click();
    await button("Delete").click();
    await button("Confirm delete").click();
    await page.getByText("Deleted.").waitFor();
    await page.reload();
    await item.getByText("Another").waitFor();
    assert.equal(await item.count(), 1);
  }
}

// Independent browser probes use only the approved fields and fictional examples.
// Only bounded measurements leave this process. Never print the preview link.
async function inspect(page, item) {
  const { contract: c, frontend: ui } = verify;
  const input = page.locator("form input");
  const submit = page.locator('button[type="submit"]');
  const saved = c.fields.map((f) => f.sample.trim());
  const lookup = (id) => c.fields.findIndex((f) => f.id === id);
  const headline = lookup(ui.headline);
  const total = lookup(ui.total);
  const filter = lookup(ui.filter);
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.waitForFunction(
    () => !document.querySelector("fieldset")?.disabled,
  );
  assert.equal(await page.title(), c.title);
  assert.equal(await submit.innerText(), c.action);
  assert.equal(await input.count(), saved.length);
  const layout = c.layout === "grid" ? ".cards" : ".list";
  assert.equal(await page.locator(layout).count(), 1);
  const accent = {
    violet: "iris",
    blue: "ocean",
    orange: "ember",
    green: "forest",
    pink: "pink",
  }[c.accent];
  assert.equal(await page.locator("#app > ." + accent).count(), 1);
  await page.keyboard.press("Tab");
  assert(
    await input
      .first()
      .evaluate(
        (e) =>
          e === document.activeElement &&
          getComputedStyle(e).outlineStyle !== "none",
      ),
  );
  for (const [i, f] of c.fields.entries()) {
    assert.equal(await input.nth(i).getAttribute("aria-label"), f.label);
    assert.equal(await input.nth(i).getAttribute("type"), f.kind);
    assert(await input.nth(i).evaluate((e) => e.required));
  }
  const measure = async () => {
    const m = await page.evaluate(() => {
      const rgb = (s) =>
        s
          .match(/[\d.]+/g)
          .slice(0, 3)
          .map(Number);
      const lum = (s) =>
        rgb(s)
          .map((x) => x / 255)
          .map((v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4))
          .reduce((sum, v, i) => sum + v * [0.2126, 0.7152, 0.0722][i], 0);
      const ratios = [];
      let clipped = document.documentElement.scrollWidth > innerWidth;
      for (const e of document.querySelectorAll(
        "h1,h2,p,label,select,input,button,strong,.record span",
      )) {
        const r = e.getBoundingClientRect(),
          style = getComputedStyle(e);
        if (!r.width || !r.height) continue;
        if (
          r.left < -0.5 ||
          r.right > innerWidth + 0.5 ||
          (style.overflowY === "hidden" &&
            e.scrollHeight > e.clientHeight + 1) ||
          (e.matches("button") && e.scrollWidth > e.clientWidth + 1)
        )
          clipped = e.tagName;
        let bg = e;
        while (
          bg.parentElement &&
          getComputedStyle(bg).backgroundColor === "rgba(0, 0, 0, 0)"
        )
          bg = bg.parentElement;
        const a = lum(style.color),
          b = lum(getComputedStyle(bg).backgroundColor);
        ratios.push((Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05));
      }
      return {
        width: innerWidth,
        clipped,
        contrast: Math.floor(Math.min(...ratios) * 100),
        reduced:
          matchMedia("(prefers-reduced-motion: reduce)").matches &&
          !document.getAnimations().length,
      };
    });
    assert(!m.clipped, "clipped controls " + m.clipped);
    assert(m.contrast >= 450, "contrast");
    assert(m.reduced, "motion");
    return { width: m.width, contrast: m.contrast };
  };
  const before = await measure();
  if (faults && !restart) {
    await submit.evaluate((e) => {
      e.style.width = "2500px";
    });
    await assert.rejects(measure, /clipped controls/);
    await submit.evaluate((e) => e.style.removeProperty("width"));
  }
  const read = () =>
    page.evaluate(async () => {
      const res = await fetch("/entries", {
        headers: { Authorization: "Bearer " + sessionStorage.getItem("local") },
      });
      return res.json();
    });
  const post = (row) =>
    page.evaluate(
      async (row) =>
        (
          await fetch("/entries", {
            method: "POST",
            headers: {
              Authorization: "Bearer " + sessionStorage.getItem("local"),
              "Content-Type": "application/json",
            },
            body: JSON.stringify(row),
          })
        ).status,
      row,
    );
  const assertRows = (rows) => {
    assert.equal(rows.length, 2, "lost record");
    for (const row of rows) assert.deepEqual(row.cells, saved);
  };
  if (!restart) {
    assert.equal((await read()).length, 0);
    assert.equal(await page.locator(".empty strong").innerText(), c.empty);
    await page.route("**/entries", (r) => r.fulfill({ status: 503 }), {
      times: 1,
    });
    await page.reload();
    await page.getByRole("alert").waitFor();
    await page.getByRole("alert").getByRole("button").click();
    await page.waitForFunction(
      () => !document.querySelector("fieldset")?.disabled,
    );
    if (verify.prior_sample) {
      for (const [i, s] of verify.prior_sample.entries())
        await input.nth(i).fill(s);
      await submit.click();
      await item.first().waitFor();
      const [parentRow] = await read();
      assert.deepEqual(parentRow.cells, verify.prior_sample);
      assert.equal(await post({ ...parentRow, cells: null }), 200);
      await page.reload();
      await page.waitForFunction(
        () => !document.querySelector("fieldset")?.disabled,
      );
    }
    for (let n = 1; n <= 2; n++) {
      for (const [i, s] of saved.entries()) await input.nth(i).fill(s);
      await submit.focus();
      await page.keyboard.press("Enter");
      await item.nth(n - 1).waitFor();
    }
    await item.first().click();
    assert(await input.first().evaluate((e) => e === document.activeElement));
    await submit.click();
    await page.waitForFunction(
      () =>
        !document.querySelector("fieldset").disabled &&
        !document.querySelector('.record[aria-pressed="true"]'),
    );
    const rows = await read();
    assertRows(rows);
    assert.equal(rows[0].revision, 2);
    assert.equal(await post({ ...rows[0], revision: 1 }), 409);
    for (const [i, f] of c.fields.entries()) {
      for (const invalid of [
        "",
        { number: "NaN", date: "2025-02-29", text: "x".repeat(121) }[f.kind],
      ]) {
        const cells = saved.slice();
        cells[i] = invalid;
        const verifyInvalid = async () =>
          assert.equal(
            await post({ ...rows[0], cells }),
            422,
            "server validation",
          );
        if (faults && i === 0 && invalid === "") {
          await page.route("**/entries", (r) => r.fulfill({ status: 200 }), {
            times: 1,
          });
          await assert.rejects(verifyInvalid, /server validation/);
        }
        await verifyInvalid();
      }
    }
  }
  if (faults && restart) assert.throws(() => assertRows([]), /lost record/);
  assertRows(await read());
  assert.equal(await item.count(), 2);
  assert.equal(
    await item.first().locator("strong").textContent(),
    saved[headline],
  );
  if (filter >= 0) {
    const selector = page.locator("section select");
    assert.equal(
      await selector.getAttribute("aria-label"),
      "Filter by " + c.fields[filter].label,
    );
    await selector.selectOption(saved[filter]);
    assert.equal(await item.count(), 2);
  }
  if (total >= 0)
    assert.equal(
      await page.locator(".summary b").textContent(),
      new Intl.NumberFormat(undefined, { maximumFractionDigits: 4 }).format(
        2 * Number(saved[total]),
      ),
    );
  const after = await measure();
  if (restart) {
    await item.first().click();
    await page.getByRole("button", { name: "Delete", exact: true }).click();
    await page
      .getByRole("button", { name: "Confirm delete", exact: true })
      .click();
    await page.getByText("Deleted.", { exact: true }).waitFor();
    assert.equal((await read()).length, 1);
  }
  return {
    width: before.width,
    contrast: Math.min(before.contrast, after.contrast),
  };
}
