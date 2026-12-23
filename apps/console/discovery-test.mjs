import { readFileSync } from "node:fs";
import { strict as assert } from "node:assert";
import { capabilities, matchPreview } from "./src/idea-match.ts";
import { validDraft } from "./src/discovery-contract.ts";
for (const { draft, valid } of JSON.parse(
  readFileSync(
    new URL("../../fixtures/discovery-contract.json", import.meta.url),
  ),
))
  assert.equal(validDraft(draft), valid);
if (process.argv[2]) {
  const rows = JSON.parse(readFileSync(process.argv[2]));
  console.log(
    JSON.stringify(
      rows.map(({ id, note }) => ({
        id,
        note,
        mode: matchPreview(note)?.mode ?? null,
        choices: capabilities(note).map((c) => c.title),
      })),
      null,
      2,
    ),
  );
}
