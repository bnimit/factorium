// Start the real service twice against a disposable, independently encoded local archive.
import assert from "node:assert/strict";
import { createCipheriv, createHash, randomBytes } from "node:crypto";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import {
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { createInterface } from "node:readline";

const binary = resolve("../../target/debug/examples/developer_sandbox");
const digest = (s) => createHash("sha256").update(s).digest("hex");
const original =
  "export function view(s){return {title:'Total',body:String(s.n||0),actions:['Add']}} export function update(s){return {n:(s.n||0)+1}}";
const changed =
  "export function view(s){return {title:'Total',body:s.n===0?'Total: 0':String(s.n||0),actions:['Add','Clear']}} export function update(s,a){return {n:a==='Clear'?0:(s.n||0)+1}}";
function seed(dir) {
  const history = join(dir, ".factorium/developer-sandbox/history");
  mkdirSync(history, { mode: 0o700, recursive: true });
  const key = randomBytes(32),
    iv = randomBytes(12);
  writeFileSync(join(history, "key"), key, { mode: 0o600 });
  const cipher = createCipheriv("aes-256-gcm", key, iv);
  cipher.setAAD(Buffer.from("manual.v1"));
  const created = Math.floor(Date.now() / 1000);
  const rows = [original, changed].map((source, i) => ({
    id: digest(String(i)),
    number: i + 1,
    source,
    digest: digest(source),
    role: "frontend",
    created,
    expires: created + 3600,
    model: "claude-sonnet-4-6",
    micros: 1100,
    parent: i ? digest("0") : null,
    parent_digest: i ? digest(original) : null,
    root: digest(original),
    cases: [
      { presses: ["Add"], field: "body", comparison: "equals", expected: "1" },
    ],
    outcome: { state: "untested" },
  }));
  const data = JSON.stringify({
    version: digest("fixture"),
    serial: 2,
    selected: rows[1].id,
    rows,
  });
  writeFileSync(
    join(history, "manual.v1"),
    Buffer.concat([
      iv,
      cipher.update(data),
      cipher.final(),
      cipher.getAuthTag(),
    ]),
    { mode: 0o600 },
  );
  writeFileSync(join(dir, "original.mjs"), original);
}
export async function revisionBrowser(browser) {
  const dir = mkdtempSync(join(tmpdir(), "factorium-revision-"));
  const opts = {
    cwd: dir,
    env: { PATH: process.env.PATH, HOME: process.env.HOME },
  };
  const cli = (...args) =>
    execFileSync(binary, ["--history", ...args], opts).toString();
  try {
    for (const folder of ["apps", "tools", "fixtures", "config"])
      symlinkSync(resolve("../..", folder), join(dir, folder));
    seed(dir);
    const listed = JSON.parse(cli("revisions"));
    assert.equal(listed.rows.length, 2);
    assert(!("source" in listed.rows[0]));
    assert.equal(cli("source", listed.selected), changed);
    assert.equal(
      JSON.parse(cli("revision", listed.selected)).digest,
      digest(changed),
    );
    for (const restart of [false, true]) {
      const proc = spawn(
        binary,
        restart ? [] : ["--review-file", "original.mjs"],
        { ...opts, stdio: ["ignore", "pipe", "inherit"] },
      );
      const page = await browser.newPage({
        viewport: { width: restart ? 375 : 1280, height: 900 },
      });
      const errors = [];
      page.on("pageerror", (e) => errors.push(e.message));
      page.setDefaultTimeout(12000);
      try {
        const [line] = await once(
          createInterface({ input: proc.stdout }),
          "line",
          { signal: AbortSignal.timeout(9000) },
        );
        const url = line.split(" ").at(-1);
        const btn = (name) => page.getByRole("button", { name, exact: true });
        const source = page.locator(".stage pre");
        const expectSource = async (text) => {
          const toggle = page
            .locator(".stage")
            .getByRole("button", { name: "Show original" });
          await toggle.waitFor({ timeout: 4000 });
          assert.match(await source.textContent(), /\n  return/);
          await toggle.press("Enter");
          assert.equal(await source.textContent(), text);
          const download = page.waitForEvent("download");
          await btn("Download source").click();
          const file = await download;
          assert(
            file
              .suggestedFilename()
              .endsWith(digest(text).slice(0, 10) + ".mjs"),
          );
          assert.equal(readFileSync(await file.path(), "utf8"), text);
        };
        await page.goto(url);
        if (restart) await btn("Developer Lab").click();
        if (!restart) {
          await expectSource(changed);
          await page.reload();
          await expectSource(changed);
          await page
            .getByText("Compare saved versions", { exact: true })
            .click();
          await page.locator(".manual-history ins").waitFor();
          await btn("Retest locally").click();
          await page.getByText(/Last behavior pass V2/).waitFor();
          await page.getByText(/Regression checks/).click();
          await page.getByLabel("Button presses in order").fill("Add, Clear");
          const mode = page.locator(".manual-checks select");
          assert.equal(await mode.inputValue(), "body");
          await mode.selectOption("labeled");
          await page.getByLabel("Expected result").fill("0");
          assert(await btn("Add check").isDisabled());
          await page.getByLabel("Allowed label").fill("Total");
          await btn("Add check").click();
          await btn("Save & test current revision").click();
          await page.getByText(/Behavior passed · 2 behavior checks/).click();
          await page
            .getByText(/Presentation difference 2 · Total: 0/)
            .waitFor();
          const saved = JSON.parse(cli("revision", listed.selected));
          assert.equal(saved.cases[1].label, "Total");
          assert.deepEqual(saved.outcome.presentation, [2]);
          await page.getByLabel("Inspect revision").selectOption(digest("0"));
          await btn("Restore V1").click();
          await page.getByText(/V1 · Untested · app.mjs/).waitFor();
          await expectSource(original);
        } else {
          await expectSource(original);
          await page.getByText(/Last behavior pass V2/).waitFor();
          await page
            .getByText("Compare saved versions", { exact: true })
            .click();
          await page.locator(".manual-history del").waitFor();
          assert(
            await page.evaluate(
              () => document.documentElement.scrollWidth <= innerWidth,
            ),
          );
          await btn("Delete revision").click();
          await btn("Confirm removal").click();
          await btn("Load example").waitFor();
          assert.equal(JSON.parse(cli("revisions")).rows.length, 1);
        }
        assert.deepEqual(errors, []);
      } finally {
        await page.close();
        proc.kill("SIGTERM");
        if (proc.exitCode === null && proc.signalCode === null)
          await once(proc, "exit");
      }
    }
    console.log(
      "PASS saved source, reload, exact download, CLI, diff, regression, rollback, restart and deletion",
    );
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}
