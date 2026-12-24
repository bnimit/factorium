// Parse candidate modules without importing them. No author tests or evaluator inputs.
import { readFileSync } from "node:fs";
import { transform } from "esbuild";
import { parseAst } from "rollup/parseAst";
const paths = JSON.parse(readFileSync("paths.json", "utf8"));
for (const path of paths) {
  const raw = readFileSync(path, "utf8");
  let body;
  try {
    const code = path.endsWith(".tsx")
      ? (await transform(raw, { loader: "tsx" })).code
      : raw;
    body = parseAst(code).body;
  } catch (error) {
    if (error.code === "PARSE_ERROR" || error.errors?.length) process.exit(22);
    throw error;
  }
  const imports = body.filter((n) => n.type === "ImportDeclaration");
  const has = (file, name) =>
    imports.some(
      (n) =>
        n.source.value === file &&
        n.specifiers.some((s) => s.imported?.name === name),
    );
  const exposes = (name, arity) =>
    body.some(
      (n) =>
        n.type === "ExportNamedDeclaration" &&
        n.declaration?.type === "FunctionDeclaration" &&
        n.declaration.id.name === name &&
        !n.declaration.async &&
        !n.declaration.generator &&
        n.declaration.params.length === arity,
    );
  if (path.endsWith("/domain.mjs") && !exposes("step", 1)) process.exit(20);
  if (
    path.endsWith("/storage.mjs") &&
    !(exposes("load", 0) && exposes("save", 1))
  )
    process.exit(20);
  if (path.endsWith("/View.tsx")) {
    if (!body.some((n) => n.type === "ExportDefaultDeclaration"))
      process.exit(20);
    if (!(
      has("./domain.mjs", "step") &&
      has("./storage.mjs", "load") &&
      has("./storage.mjs", "save")
    ))
      process.exit(21);
  }
  if (path === "src/main.tsx") {
    for (const view of paths.filter((p) => p.endsWith("/View.tsx"))) {
      if (
        !imports.some(
          (n) =>
            ["." + view.slice(3), "." + view.slice(3, -4)].includes(
              n.source.value,
            ) && n.specifiers.some((s) => s.type === "ImportDefaultSpecifier"),
        )
      )
        process.exit(21);
    }
  }
}
