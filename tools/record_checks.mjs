// Executed by the independent worker inside the disposable Node container.
import assert from "node:assert/strict";
import { readFileSync, writeFileSync } from "node:fs";
import "fake-indexeddb/auto";
import { records } from "./src/records.mjs";
import { openStore } from "./migrations/001.mjs";
import * as rules from "./src/rules.mjs";

const read = (name) => readFileSync(name, "utf8");
const { probes } = JSON.parse(read("cases.json"));
const { record: r } = JSON.parse(read("src/project.json"));
const decimal = r.kind === "decimal";
const row = { id: "test", raw: "1", date: "2024-02-29" };
const results = {};
async function run(name, fn) {
  const start = performance.now();
  let pass = true;
  try {
    await fn();
  } catch {
    pass = false;
  }
  results[name] = [pass, Math.ceil(performance.now() - start)];
}
async function migration(open) {
  const db = await open(crypto.randomUUID());
  try {
    assert.equal(db.version, 1);
    const store = db.transaction("records").objectStore("records");
    assert.equal(store.keyPath, "id");
  } finally {
    db.close();
  }
}
async function access(call) {
  const name = crypto.randomUUID();
  await call(name, true, row);
  await assert.rejects(call(name, false), /Access denied/);
  await assert.rejects(
    call(name, false, { ...row, remove: true }),
    /Access denied/,
  );
  assert.equal((await call(name, true)).length, 1);
}
function boundaries({ parse, summary }) {
  assert.equal(parse(" "), null);
  if (decimal) {
    assert.equal(parse("0.00"), null);
    assert.equal(parse("0.001"), null);
    assert.equal(parse("0.10"), 10);
    assert.equal(parse(String(r.limit)), r.limit * 100);
    assert.equal(parse(r.limit + ".01"), null);
    assert.equal(
      summary(
        [
          { date: "2024-02-29", value: 10 },
          { date: "2024-02-28", value: 20 },
          { date: "2024-03-01", value: 9 },
        ],
        "2024-02",
      ),
      "0.30 " + r.unit,
    );
  } else {
    assert.equal(parse("a".repeat(r.limit)), "a".repeat(r.limit));
    assert.equal(parse("a".repeat(r.limit + 1)), null);
    assert.equal(summary([{}, {}]), "2");
  }
}
await run("unit", () => boundaries(rules));
await run("migration", () => migration(openStore));
await run("authorization", () => access(records));
await run("integration", async () => {
  const name = crypto.randomUUID();
  assert.equal((await records(name, true, row)).length, 1);
  await records(name, true, { ...row, raw: decimal ? "0.25" : "b" });
  assert.equal((await records(name, true))[0].raw, decimal ? "0.25" : "b");
  assert.equal((await records(name, true, { ...row, remove: true })).length, 0);
});
await run("contract", async () => {
  assert.equal(probes.length, 3);
  for (const p of probes) {
    const name = crypto.randomUUID();
    // Keep the opaque case values for keys and map them to valid record values.
    const sample = (seed) =>
      decimal
        ? "0." +
          String((parseInt(seed.slice(0, 4), 16) % 99) + 1).padStart(2, "0")
        : seed.slice(0, r.limit);
    const before = { ...row, id: p.request_id, raw: sample(p.initial) };
    const after = { ...before, raw: sample(p.value) };
    if (after.raw === before.raw)
      after.raw = decimal
        ? before.raw === "0.55"
          ? "0.25"
          : "0.55"
        : before.raw === "z"
          ? "x"
          : "z";
    await records(name, true, before);
    if (p.scenario.startsWith("commit")) {
      await records(name, true, after);
      await records(name, true, after);
    } else if (p.scenario.startsWith("deny")) {
      await assert.rejects(records(name, false, after));
    } else {
      assert.match(p.scenario, /^interrupt/);
      const db = await openStore(name);
      const tx = db.transaction("records", "readwrite");
      tx.objectStore("records").put(after);
      await new Promise((resolve) => {
        tx.onabort = resolve;
        tx.abort();
      });
      db.close();
    }
    const rows = await records(name, true);
    assert.equal(rows.length, p.expected_count);
    assert.equal(
      rows[0].raw,
      p.expected_value === p.initial ? before.raw : after.raw,
    );
  }
});
await run("controls", async () => {
  // First prove each evaluator works on the real input. A crash is not a positive control.
  for (const id of ["unit", "migration", "authorization"])
    assert.ok(results[id][0]);
  writeFileSync(
    "src/bad-rule.mjs",
    read("src/rules.mjs").replace(
      "function parse(raw) {",
      "function parse(raw) {return null;",
    ),
  );
  writeFileSync(
    "src/bad-store.mjs",
    read("migrations/001.mjs").replace('keyPath: "id"', 'keyPath: "wrong"'),
  );
  writeFileSync(
    "src/bad-access.mjs",
    read("src/records.mjs").replace("if (!allowed)", "if (false)"),
  );
  const bad = await import("./src/bad-rule.mjs");
  assert.throws(() => boundaries(bad), assert.AssertionError);
  await assert.rejects(
    migration((await import("./src/bad-store.mjs")).openStore),
    assert.AssertionError,
  );
  await assert.rejects(
    access((await import("./src/bad-access.mjs")).records),
    assert.AssertionError,
  );
});
console.log(JSON.stringify(results));
