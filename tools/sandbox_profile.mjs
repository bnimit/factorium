// Parse only. Generated source runs exclusively in the offline container.
import ts from "../apps/console/node_modules/typescript/lib/typescript.js";
import { readFileSync, writeFileSync } from "node:fs";

const source = readFileSync(0, "utf8");
const file = ts.createSourceFile(
  "app.mjs",
  source,
  ts.ScriptTarget.ESNext,
  true,
  ts.ScriptKind.JS,
);
const K = ts.SyntaxKind;
const profile = JSON.parse(
  readFileSync(
    new URL("../config/sandbox-workflow.json", import.meta.url),
    "utf8",
  ),
).javascript;
const methods = new Set(profile.methods);
const operators = new Set(profile.operators);
const builtins = new Set(profile.builtins);
// Admit the clock probe solely to let the two-clock replay expose nondeterminism.
// Never include the probe in generation instructions.
builtins.add("Date.now");

function requireProfile(ok, rule, node) {
  if (ok) return;
  const offset = typeof node === "number" ? node : node.getStart(file);
  const pos = file.getLineAndCharacterOfPosition(offset);
  writeFileSync(
    1,
    JSON.stringify({ rule, line: pos.line + 1, column: pos.character + 1 }),
  );
  process.exit(2);
}
function name(n) {
  requireProfile(
    ts.isIdentifier(n) &&
      !["constructor", "__proto__", "prototype"].includes(n.text),
    "identifier",
    n,
  );
  return n.text;
}
function parameters(fn, scope) {
  const local = new Set(scope);
  for (const p of fn.parameters) {
    requireProfile(!p.initializer && !p.dotDotDotToken, "parameters", p);
    local.add(name(p.name));
  }
  return local;
}
function inspect(n, scope) {
  const visit = (x) => inspect(x, scope);
  if (ts.isIdentifier(n)) return requireProfile(scope.has(name(n)), "scope", n);
  if (ts.isPropertyAccessExpression(n)) {
    name(n.name);
    return visit(n.expression);
  }
  if (ts.isElementAccessExpression(n)) {
    requireProfile(ts.isNumericLiteral(n.argumentExpression), "index", n);
    return visit(n.expression);
  }
  if (ts.isCallExpression(n)) {
    const callee = n.expression;
    const builtin = builtins.has(callee.getText(file));
    if (!builtin) {
      requireProfile(
        ts.isPropertyAccessExpression(callee) && methods.has(name(callee.name)),
        callee.getText(file) === "JSON.stringify" ? "json_stringify" : "call",
        callee,
      );
      visit(callee.expression);
    }
    return n.arguments.forEach(visit);
  }
  if (ts.isPropertyAssignment(n)) {
    if (!ts.isStringLiteral(n.name)) name(n.name);
    requireProfile(n.name.text !== "__proto__", "identifier", n.name);
    return visit(n.initializer);
  }
  if (ts.isArrowFunction(n)) {
    requireProfile(!n.modifiers, "parameters", n);
    return inspect(n.body, parameters(n, scope));
  }
  if (ts.isBlock(n)) {
    const local = new Set(scope);
    for (const stmt of n.statements) {
      if (!ts.isVariableStatement(stmt)) {
        inspect(stmt, local);
        continue;
      }
      requireProfile(
        stmt.declarationList.flags & ts.NodeFlags.Const,
        "locals",
        stmt,
      );
      for (const d of stmt.declarationList.declarations) {
        requireProfile(d.initializer, "locals", d);
        inspect(d.initializer, local);
        local.add(name(d.name));
      }
    }
    return;
  }
  if (ts.isBinaryExpression(n)) {
    requireProfile(
      operators.has(n.operatorToken.getText(file)),
      "operator",
      n.operatorToken,
    );
    visit(n.left);
    return visit(n.right);
  }
  if (ts.isPrefixUnaryExpression(n)) {
    requireProfile(
      [K.PlusToken, K.MinusToken, K.ExclamationToken].includes(n.operator),
      "operator",
      n,
    );
    return visit(n.operand);
  }
  requireProfile(
    [
      K.ReturnStatement,
      K.IfStatement,
      K.EmptyStatement,
      K.ConditionalExpression,
      K.QuestionToken,
      K.ColonToken,
      K.StringLiteral,
      K.NumericLiteral,
      K.TrueKeyword,
      K.FalseKeyword,
      K.NullKeyword,
      K.ObjectLiteralExpression,
      K.ArrayLiteralExpression,
      K.ShorthandPropertyAssignment,
      K.SpreadAssignment,
      K.SpreadElement,
      K.ParenthesizedExpression,
      K.TemplateExpression,
      K.TemplateHead,
      K.TemplateMiddle,
      K.TemplateTail,
      K.TemplateSpan,
      K.NoSubstitutionTemplateLiteral,
    ].includes(n.kind),
    "construct",
    n,
  );
  ts.forEachChild(n, (child) => {
    visit(child);
  });
}
// Keep parser messages (which can include generated text) out of the wire
// protocol. Unknown diagnostics still reject the source.
function syntaxRule({ code, start, messageText }) {
  const token = source[start];
  switch (code) {
    case 1002:
      return token === "\n" || token === "\r"
        ? "string_line_break"
        : "unterminated_string";
    case 1160:
      return "unterminated_template";
    case 1125:
    case 1487:
    case 1488:
    case 1198:
      return "invalid_escape";
    case 1109:
      return "missing_expression";
    case 1005:
      switch (messageText) {
        case "',' expected.":
          return token === ";" ? "unexpected_semicolon" : "missing_comma";
        case "'}' expected.":
          return "missing_brace";
        case "')' expected.":
          return "missing_parenthesis";
        case "']' expected.":
          return "missing_bracket";
        case "':' expected.":
          return "missing_colon";
      }
  }
  return "syntax";
}
if (file.parseDiagnostics.length) {
  const first = file.parseDiagnostics[0];
  requireProfile(false, syntaxRule(first), first.start ?? 0);
}
const missing = new Set(["view", "update"]);
for (const fn of file.statements) {
  if (ts.isEmptyStatement(fn)) continue;
  requireProfile(
    ts.isFunctionDeclaration(fn) &&
      fn.name &&
      missing.delete(fn.name.text) &&
      fn.modifiers?.length === 1 &&
      fn.modifiers[0].kind === K.ExportKeyword &&
      !fn.asteriskToken &&
      fn.body &&
      fn.parameters.length <= 2,
    "exports",
    fn,
  );
  inspect(fn.body, parameters(fn, []));
}
requireProfile(!missing.size, "exports", 0);
