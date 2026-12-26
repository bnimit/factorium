// Serve only the in-memory bytes measured against the signed distribution.
import { createHash } from "node:crypto";
import { lstatSync, readFileSync, readdirSync } from "node:fs";
import { createServer } from "node:http";
import assert from "node:assert/strict";
import { pathToFileURL } from "node:url";
export const digest = (b) => createHash("sha256").update(b).digest("hex");
export const manifest = JSON.parse(readFileSync("manifest.json"));
const files = new Map();
const types = { html: "text/html", js: "text/javascript", css: "text/css" };
function collect(path) {
  assert(lstatSync("app/" + path).isDirectory());
  for (const item of readdirSync("app/" + path, { withFileTypes: true })) {
    const name = path + "/" + item.name;
    if (item.isDirectory() && name === "dist/assets") collect(name);
    else {
      assert(
        item.isFile() &&
          /^dist\/(index\.html|assets\/[\w.-]+\.(js|css))$/.test(name),
      );
      files.set(name, readFileSync("app/" + name));
    }
  }
}
collect("dist");
const list = [...files.keys()]
  .map((name) => digest(files.get(name)) + "  " + name + "\n")
  .sort()
  .join("");
assert(files.has("dist/index.html") && digest(list) === manifest.distribution);
export const origin = "http://127.0.0.1:4173";
export function start() {
  return createServer((req, res) => {
    const name = req.url === "/" ? "dist/index.html" : "dist" + req.url;
    if (
      req.headers.host !== "127.0.0.1:4173" ||
      req.method !== "GET" ||
      !files.has(name)
    ) {
      res.writeHead(404).end();
      return;
    }
    res
      .writeHead(200, {
        "Content-Type": types[name.split(".").at(-1)] + "; charset=utf-8",
        "Cache-Control": "no-store",
        "X-Content-Type-Options": "nosniff",
        "Content-Security-Policy":
          "default-src 'none'; script-src 'self'; style-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
      })
      .end(files.get(name));
  }).listen(4173, "127.0.0.1");
}
if (
  import.meta.url === pathToFileURL(process.argv[1]).href &&
  process.argv[2] !== "--check"
) {
  start().once("listening", () => console.log(origin));
}
