// Parse only. Generated source runs exclusively in the offline container.
import ts from "../apps/console/node_modules/typescript/lib/typescript.js";
import { readFileSync } from "node:fs";

const source = readFileSync(0, "utf8");
const file = ts.createSourceFile(
  "app.mjs",
  source,
  ts.ScriptTarget.ESNext,
  true,
  ts.ScriptKind.JS,
);
const K = ts.SyntaxKind;
function requireProfile(ok) {
  if (!ok) process.exit(2);
}
const methods = new Set([
  "slice",
  "reverse",
  "map",
  "filter",
  "join",
  "concat",
  "includes",
  "indexOf",
  "toLowerCase",
  "toUpperCase",
  "trim",
  "reduce",
  "at",
  "startsWith",
  "endsWith",
  "split",
  "replace",
  "toString",
  "toFixed",
]);
const operators = new Set([
  "+",
  "-",
  "*",
  "/",
  "%",
  "**",
  "===",
  "!==",
  "==",
  "!=",
  "<",
  "<=",
  ">",
  ">=",
  "||",
  "&&",
  "??",
]);
function name(n) {
  requireProfile(
    ts.isIdentifier(n) &&
      !["constructor", "__proto__", "prototype"].includes(n.text),
  );
  return n.text;
}
function parameters(fn, scope) {
  const local = new Set(scope);
  for (const p of fn.parameters) {
    requireProfile(!p.initializer && !p.dotDotDotToken);
    local.add(name(p.name));
  }
  return local;
}
function inspect(n, scope) {
  const visit = (x) => inspect(x, scope);
  if (ts.isIdentifier(n)) return requireProfile(scope.has(name(n)));
  if (ts.isPropertyAccessExpression(n)) {
    name(n.name);
    return visit(n.expression);
  }
  if (ts.isElementAccessExpression(n)) {
    requireProfile(ts.isNumericLiteral(n.argumentExpression));
    return visit(n.expression);
  }
  if (ts.isCallExpression(n)) {
    const callee = n.expression;
    const builtin = [
      "String",
      "Number",
      "Boolean",
      "Date.now",
      "Math.min",
      "Math.max",
      "Math.floor",
      "Math.ceil",
      "Math.round",
      "Math.abs",
    ].includes(callee.getText(file));
    if (!builtin) {
      requireProfile(
        ts.isPropertyAccessExpression(callee) && methods.has(name(callee.name)),
      );
      visit(callee.expression);
    }
    return n.arguments.forEach(visit);
  }
  if (ts.isPropertyAssignment(n)) {
    if (!ts.isStringLiteral(n.name)) name(n.name);
    requireProfile(n.name.text !== "__proto__");
    return visit(n.initializer);
  }
  if (ts.isArrowFunction(n)) {
    requireProfile(!n.modifiers);
    return inspect(n.body, parameters(n, scope));
  }
  if (ts.isBlock(n)) {
    const local = new Set(scope);
    for (const stmt of n.statements) {
      if (!ts.isVariableStatement(stmt)) {
        inspect(stmt, local);
        continue;
      }
      requireProfile(stmt.declarationList.flags & ts.NodeFlags.Const);
      for (const d of stmt.declarationList.declarations) {
        requireProfile(d.initializer);
        inspect(d.initializer, local);
        local.add(name(d.name));
      }
    }
    return;
  }
  if (ts.isBinaryExpression(n)) {
    requireProfile(operators.has(n.operatorToken.getText(file)));
    visit(n.left);
    return visit(n.right);
  }
  if (ts.isPrefixUnaryExpression(n)) {
    requireProfile(
      [K.PlusToken, K.MinusToken, K.ExclamationToken].includes(n.operator),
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
  );
  ts.forEachChild(n, (child) => {
    visit(child);
  });
}
requireProfile(!file.parseDiagnostics.length);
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
  );
  inspect(fn.body, parameters(fn, []));
}
requireProfile(!missing.size);
