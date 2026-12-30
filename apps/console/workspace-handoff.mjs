import { chromium } from "playwright-core";
import { spawn } from "node:child_process";
import { mkdtempSync, symlinkSync, statSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { once } from "node:events";
import assert from "node:assert/strict";
const dir = mkdtempSync(join(tmpdir(), "factorium-workspace-"));
for (const d of ["apps", "config", "tools", "fixtures"])
  symlinkSync(resolve(d), join(dir, d));
const proc = spawn(
  resolve("target/debug/examples/developer_sandbox"),
  ["--workspace-fixture"],
  { cwd: dir, env: { HOME: process.env.HOME, PATH: process.env.PATH } },
);
const browser = await chromium.launch({ channel: "chrome" });
const page = await browser.newPage();
let step = "opening";
page.on("pageerror", (e) =>
  console.error("Page error", e.name, e.message.slice(0, 110)),
);
try {
  const url = (await once(proc.stdout, "data"))[0]
    .toString()
    .trim()
    .split(" ")
    .at(-1);
  await page.goto(url);
  page.setDefaultTimeout(12000);
  async function click(name, timeout = 10000) {
    step = name;
    await page.getByRole("button", { name, exact: true }).click({ timeout });
    console.log("Passed", name);
  }
  async function build() {
    await click("Approve rehearsal");
    await click("Review cost to write source");
    await click("Approve rehearsal");
    await click("Review verification cost");
    await click("Approve rehearsal");
    await click("Start preview", 150000);
    step = "open";
    const link = page.getByRole("link", { name: /Open app/ });
    await link.waitFor({ timeout: 150000 });
    const result = page.waitForEvent("popup");
    await link.click();
    return await result;
  }
  await page.getByRole("checkbox").first().check();
  await click("Review planning cost");
  let app = await build();
  step = "add record";
  await app.getByLabel("Tool name").fill("Ladder");
  await app.getByText("List tool", { exact: true }).click();
  await app.getByText("Ladder", { exact: true }).waitFor();
  await app.close();
  await page.reload();
  await click("Close preview");
  await click("Accept this version");
  const zip = page.waitForEvent("download");
  await click("Download project ZIP");
  const archive = await (await zip).path();
  assert(statSync(archive).size > 10000);
  if (process.env.WORKSPACE_REBUILD === "1") {
    const extracted = join(dir, "download");
    const unzip = spawn("python3", [
      "-I",
      "-m",
      "zipfile",
      "-e",
      archive,
      extracted,
    ]);
    assert.equal((await once(unzip, "exit"))[0], 0);
    const rebuild = spawn(
      "python3",
      ["-I", "start.py", "journeys", resolve(".factorium")],
      {
        cwd: extracted,
        env: {
          PATH: process.env.PATH,
          HOME: process.env.HOME,
          NODE_PATH: resolve("apps/console/node_modules"),
        },
        stdio: "inherit",
      },
    );
    assert.equal((await once(rebuild, "exit"))[0], 0);
    console.log("Passed download journeys");
  }
  await click("Review change cost");
  app = await build();
  step = "preserve record";
  await app.getByText("Ladder", { exact: true }).waitFor();
  await app.close();
  await click("Close preview");
  await click("Restore prior version");
  await page.getByText("Accepted version", { exact: true }).waitFor();
  console.log(
    "PASS verified preview, reload, export, changed version, data preservation and rollback",
  );
} catch (e) {
  console.error(
    "Failed at",
    step,
    e.name,
    await page
      .locator("main")
      .innerText({ timeout: 1000 })
      .then((v) => v.slice(0, 500))
      .catch(() => ""),
  );
  process.exitCode = 1;
} finally {
  await browser.close();
  proc.kill("SIGINT");
  await once(proc, "exit");
  rmSync(dir, { recursive: true, force: true });
}
