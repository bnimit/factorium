import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
const { url, restart } = JSON.parse(readFileSync(0, "utf8"));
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
} finally {
  await browser.close();
}
