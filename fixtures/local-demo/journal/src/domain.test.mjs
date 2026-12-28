import assert from "node:assert/strict";
import test from "node:test";
import { week } from "./domain.mjs";
test("calendar days cross year boundaries in local time", () => {
  const days = week(new Date(2026, 0, 1));
  assert.equal(days[0], "2025-12-26");
  assert.equal(days[6], "2026-01-01");
});
