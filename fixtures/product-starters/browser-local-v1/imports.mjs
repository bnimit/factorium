// Closed import surface for the offline starter. Isolation is still mandatory.
import ts from "typescript";
import { readFileSync, readdirSync } from "node:fs";
import assert from "node:assert/strict";
for (const name of readdirSync("src")) {
  const text = readFileSync("src/" + name, "utf8");
  if (name.endsWith(".css")) {
    assert(!/@import|url\s*\(|\\/i.test(text));
    continue;
  }
  const allowed = new Set([
    "react",
    "react-dom/client",
    "./domain.mjs",
    "./storage.mjs",
    "./View",
    "./style.css",
  ]);
  if (name === "domain.test.mjs") {
    for (const mod of [
      "node:test",
      "node:assert/strict",
      "fake-indexeddb/auto",
    ])
      allowed.add(mod);
    assert(/\btest\s*\(/.test(text));
  }
  const source = ts.createSourceFile(name, text, ts.ScriptTarget.Latest, true);
  assert.equal(source.parseDiagnostics.length, 0);
  assert.equal(
    source.referencedFiles.length + source.typeReferenceDirectives.length,
    0,
  );
  function visit(n) {
    if (ts.isImportDeclaration(n) || ts.isExportDeclaration(n)) {
      if (n.moduleSpecifier) assert(allowed.has(n.moduleSpecifier.text));
    }
    assert(
      !ts.isImportEqualsDeclaration(n) &&
        !ts.isImportTypeNode(n) &&
        n.kind !== ts.SyntaxKind.ImportKeyword,
    );
    if (ts.isIdentifier(n))
      assert(
        ![
          "require",
          "process",
          "eval",
          "Function",
          "fetch",
          "WebSocket",
          "XMLHttpRequest",
          "Worker",
        ].includes(n.text),
      );
    ts.forEachChild(n, visit);
  }
  visit(source);
}
