import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
const { url, restart, example } = JSON.parse(readFileSync(0, "utf8"));
const browser = await chromium.launch({ channel: "chrome" });
try {
  const page = await browser.newPage({
    viewport: { width: restart ? 375 : 1220, height: 850 },
  });
  const origin = new URL(url).origin;
  await page.route("**/*", (r) =>
    new URL(r.request().url()).origin === origin ? r.continue() : r.abort(),
  );
  page.setDefaultTimeout(12000);
  await page.goto(url);
  const button = (name) => page.getByRole("button", { name, exact: true });
  const item = page.locator(".record");
  if (example) {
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
