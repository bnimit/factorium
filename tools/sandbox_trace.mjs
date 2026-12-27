// Run in the pinned disposable worker. The host alone knows the expectations.
import { readFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { createContext, SourceTextModule, runInContext } from "node:vm";
const { labels, clock } = JSON.parse(readFileSync("steps.json", "utf8"));
const context = createContext(
  {},
  { codeGeneration: { strings: false, wasm: false } },
);
runInContext(
  "Date.now = () => " + (clock ? 1700000060000 : 1700000000000),
  context,
);
const module = new SourceTextModule(readFileSync("app.mjs", "utf8"), {
  context,
});
await module.link(() => {
  throw Error();
});
await module.evaluate();
const { view, update } = module.namespace;

function check(ok) {
  if (!ok) throw Error();
}
function canonical(value, depth = 0) {
  check(depth <= 32);
  if (value === null || typeof value === "boolean" || typeof value === "string")
    return value;
  if (typeof value === "number") {
    check(Number.isFinite(value));
    return value;
  }
  check(typeof value === "object");
  if (Array.isArray(value)) {
    check(Object.keys(value).length === value.length);
    return Array.from(value, (item) => canonical(item, depth + 1));
  }
  return Object.fromEntries(
    Object.keys(value)
      .sort()
      .map((k) => [k, canonical(value[k], depth + 1)]),
  );
}
function text(s, n) {
  return typeof s === "string" && s.trim() && Buffer.byteLength(s) <= n;
}
function copy(value) {
  context.payload = JSON.stringify(value);
  return runInContext("JSON.parse(payload)", context);
}
const result = { steps: [], frame: null, error: null };
let state = {};
let stage = "view";
try {
  for (let i = 0; i <= labels.length; i++) {
    stage = "view";
    const frame = canonical(view(copy(state)));
    check(Object.keys(frame).join(",") === "actions,body,title");
    const a = frame.actions;
    check(
      text(frame.title, 96) &&
        text(frame.body, 512) &&
        Array.isArray(a) &&
        a.length > 0 &&
        a.length <= 8 &&
        new Set(a).size === a.length &&
        a.every((x) => text(x, 64)),
    );
    result.steps.push(
      createHash("sha256")
        .update(JSON.stringify([state, frame]))
        .digest("hex"),
    );
    if (i === labels.length) {
      result.frame = frame;
      break;
    }
    stage = "action";
    check(a.includes(labels[i]));
    stage = "state";
    state = canonical(update(copy(state), labels[i]));
    check(
      state &&
        typeof state === "object" &&
        !Array.isArray(state) &&
        Buffer.byteLength(JSON.stringify(state)) <= 4096,
    );
  }
} catch {
  result.error = stage;
}
process.stdout.write(JSON.stringify(result));
