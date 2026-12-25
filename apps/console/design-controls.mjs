// Trusted local controls only. No submitted files, URLs, packages or code.
import { build } from "esbuild";
import { chromium } from "playwright-core";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import assert from "node:assert/strict";

const job = JSON.parse(readFileSync(0, "utf8"));
const sha = (data) => createHash("sha256").update(data).digest("hex");
const manifest = readFileSync("config/product-starters.json");
assert.equal(job.starter, sha(manifest));
const pins = JSON.parse(manifest);
assert(["compact", "workspace"].includes(job.profile));
assert(["text", "count"].includes(job.format));
const files = new Map();
const folder = "browser-local-v1";
for (const [file, pin] of Object.entries(pins[folder])) {
  const data = readFileSync("fixtures/product-starters/" + folder + "/" + file);
  assert.equal(sha(data), pin);
  files.set(file, data);
}
const bundle = await build({
  stdin: {
    contents: files.get("src/main.tsx").toString(),
    loader: "tsx",
    resolveDir: resolve("apps/console"),
  },
  write: false,
  bundle: true,
  logLevel: "silent",
});
const control = `<!doctype html><label>Entry<input></label><button>Save</button><output></output><p role="alert"></p>
<script>
const input=document.querySelector("input"),view=document.querySelector("output"),error=document.querySelector("p");
const db=indexedDB.open("control",1);
db.onupgradeneeded=()=>db.result.createObjectStore("records");
db.onsuccess=()=>{
 const table=()=>db.result.transaction("records","readwrite").objectStore("records");
 const previous=table().get(1);
 previous.onsuccess=()=>{
 view.textContent=previous.result||"";
 document.querySelector("button").onclick=()=>{
 const value=input.value;
 if(!value.trim() || (COUNT && !/^(0|[1-9][0-9]{0,5})$/.test(value))){error.textContent="Invalid";return}
 error.textContent="";
 if(DROP){view.textContent=value;return}
 const store=table();store.transaction.oncomplete=()=>view.textContent=value;store.put(value,1);
 };
 document.body.dataset.ready="yes";
 }
};
</script>`;
// Exercise every control with the same observer. A crash or timeout is
// inconclusive and must never count as detection of a broken implementation.
async function measure(page) {
  if ((await page.locator("input,button,textarea,form").count()) === 0) {
    await page.waitForSelector("body[data-ready]", { state: "attached" });
    assert.equal(await page.locator("#app").innerHTML(), "");
    assert.equal(await page.locator("input,button,textarea,form").count(), 0);
    return "missing_form";
  }
  const read = async () => {
    await page.waitForSelector("body[data-ready]");
    return page.locator("output").textContent();
  };
  const submit = async (sample) => {
    await page.getByLabel("Entry").fill(sample);
    await page.getByRole("button").click();
  };
  let lost = true;
  let persisted = true;
  for (const [input, boundary, negative] of job.sets) {
    for (const sample of [input, boundary]) {
      await read();
      await submit(sample);
      await page.waitForFunction(
        (v) => document.querySelector("output").textContent === v,
        sample,
      );
      await page.reload();
      const observed = await read();
      lost &&= observed === "";
      persisted &&= observed === sample;
    }
    await submit(negative);
    assert.equal(await page.getByRole("alert").textContent(), "Invalid");
    await page.reload();
    const observed = await read();
    lost &&= observed === "";
    persisted &&= observed === boundary;
  }
  assert(!lost || !persisted);
  if (persisted) return "passed";
  assert(lost);
  return "lost_on_reload";
}

const browser = await chromium.launch({ channel: "chrome" });
try {
  const outcomes = {};
  for (const kind of ["blank", "mutant", "reference"]) {
    const context = await browser.newContext({ serviceWorkers: "block" });
    const origin = "http://127.0.0.1:43101";
    await context.route("**/*", (r) => {
      if (r.request().url() === origin + "/")
        return r.fulfill({
          contentType: "text/html",
          body:
            kind === "blank"
              ? files.get("index.html")
              : control
                  .replace("COUNT", String(job.format === "count"))
                  .replace("DROP", String(kind === "mutant")),
        });
      if (kind === "blank" && r.request().url() === origin + "/src/main.tsx")
        return r.fulfill({
          contentType: "text/javascript",
          body: bundle.outputFiles[0].text,
        });
      return r.abort();
    });
    const p = await context.newPage();
    p.setDefaultTimeout(12000);
    await p.goto(origin, { waitUntil: "domcontentloaded" });
    outcomes[kind] = await measure(p);
    await context.close();
  }
  process.stdout.write(JSON.stringify(outcomes));
} finally {
  await browser.close();
}
