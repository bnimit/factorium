import "fake-indexeddb/auto";
import assert from "node:assert/strict";
import test from "node:test";
import { openStore } from "../migrations/001.mjs";
import { readFileSync } from "node:fs";

const project = JSON.parse(readFileSync("src/project.json"));
function query(db, mode, operation) {
  return new Promise((resolve, reject) => {
    const tx = db.transaction("records", mode);
    const request = operation(tx.objectStore("records"));
    tx.oncomplete = () => resolve(request.result);
    tx.onabort = () => reject(tx.error);
  });
}
test("store migration, readback and separation", async () => {
  const sample = { id: 1, value: project.screens[0].requirement };
  const a = await openStore(project.store);
  await query(a, "readwrite", (store) => store.add(sample));
  a.close();
  for (const name of [project.store, project.store + "-other"]) {
    const b = await openStore(name);
    assert.deepEqual(
      await query(b, "readonly", (store) => store.get(1)),
      name === project.store ? sample : undefined,
    );
    b.close();
  }
});
