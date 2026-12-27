import { chromium } from "playwright-core";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
const src = readFileSync(
  "fixtures/product-starters/browser-records-v2/src/records.mjs",
);
const browser = await chromium.launch({ channel: "chrome" });
try {
  const page = await browser.newPage();
  await page.route("**/*", (route) =>
    route.fulfill(
      route.request().url().endsWith("/records.mjs")
        ? { contentType: "application/javascript", body: src }
        : { contentType: "text/html", body: "<!doctype html>" },
    ),
  );
  await page.goto("https://records.invalid/");
  const result = await page.evaluate(async () => {
    const { records, calendarDay } = await import("/records.mjs");
    async function reject(fn) {
      try {
        await fn();
      } catch {
        return;
      }
      throw Error("Invalid operation succeeded");
    }
    const valid = (rows) =>
      rows.every(
        (row) =>
          row.kind === "person" ||
          (row.kind === "bill" &&
            row.links.length &&
            row.fields.cents > 0 &&
            row.links.every((id) =>
              rows.some((p) => p.id === id && p.kind === "person"),
            )),
      );
    const split = (row, people) =>
      people.map((id) => {
        const i = row.links.indexOf(id);
        return i < 0
          ? 0
          : Math.floor(row.fields.cents / row.links.length) +
              Number(i < row.fields.cents % row.links.length);
      });
    const db = records("club", 1, valid);
    const people = ["Ann", "Ben", "Cam"];
    for (let i = 0; i < 3; i++)
      await db.put(i, {
        kind: "person",
        id: people[i],
        links: [],
        day: null,
        fields: { name: people[i] },
      });
    const bill = {
      kind: "bill",
      id: "dinner",
      links: people,
      day: "2024-02-29",
      fields: { title: "Dinner", cents: 1001 },
    };
    await reject(() => calendarDay("2025-02-29"));
    await reject(() => db.put(3, { ...bill, links: [] }));
    await reject(() => db.put(3, { ...bill, fields: { cents: 1.1 } }));
    await db.put(3, bill);
    const before = split(db.find("DIN", "2024-02")[0], people);
    const edited = { ...bill, links: ["Ann", "Cam"] };
    const writes = await Promise.allSettled([
      db.put(4, edited),
      db.put(4, bill),
    ]);
    await reject(() => db.remove(5, "Ann", true));
    await reject(() => db.remove(5, "dinner", false));
    const after = split(db.find("dinner")[0], people);
    const days = ["2024-03-01", "2024-03-02", "2024-03-03"].filter(
      (d) => !["2024-03-02"].includes(d),
    );
    for (const day of days)
      await db.put(db.read().revision, { ...edited, id: day, day });
    const next = db.find("Dinner", "2024-03").map((row) => row.day);
    const snapshot = db.backup();
    await db.remove(7, "dinner", true);
    await reject(() => db.restore(8, snapshot.replace("club", "other"), true));
    await db.restore(8, snapshot, true);
    const backup = db.backup();
    const full = records("club", 1, valid, {
      getItem: () => backup,
      setItem: () => {
        throw new DOMException("full", "QuotaExceededError");
      },
    });
    await reject(() => full.remove(9, "dinner", true));
    localStorage.setItem("records-v2-club", "broken");
    await reject(db.read);
    await reject(() => db.recover("other", backup, true));
    await db.recover("broken", backup, true);
    const update = records(
      "club",
      2,
      (rows) => valid(rows) && rows.every((r) => r.fields.checked === false),
    );
    const unchanged = db.backup();
    await reject(() => update.migrate(10, valid, () => [], true));
    await reject(() =>
      update.migrate(
        10,
        valid,
        () => {
          throw Error("interrupted");
        },
        true,
      ),
    );
    const migrated = await update.migrate(
      10,
      valid,
      (rows) =>
        rows.map((r) => ({ ...r, fields: { ...r.fields, checked: false } })),
      true,
    );
    await reject(db.read);
    return {
      before,
      after,
      next,
      writes: writes.map((w) => w.status),
      preserved: migrated.backup === unchanged,
    };
  });
  assert.deepEqual(result, {
    before: [334, 334, 333],
    after: [501, 0, 500],
    next: ["2024-03-01", "2024-03-03"],
    writes: ["fulfilled", "rejected"],
    preserved: true,
  });
  await page.reload();
  assert.deepEqual(
    await page.evaluate(async () =>
      (await import("/records.mjs"))
        .records("club", 2, () => true)
        .find("dinner")
        .map((r) => r.fields.checked),
    ),
    [false, false, false],
  );
  console.log(
    "PASS related records, exact cents, calendar, conflicts, recovery and reload",
  );
} finally {
  await browser.close();
}
