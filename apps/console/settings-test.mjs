import { chromium } from "playwright-core";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
const { origin, admin, operator } = JSON.parse(readFileSync(0, "utf8"));
assert.match(origin, /^http:\/\/127\.0\.0\.1:\d+$/);
const browser = await chromium.launch({ channel: "chrome" });
try {
  const errors = [],
    posts = [];
  async function open(token) {
    const page = await browser.newPage({
      viewport: { width: 360, height: 800 },
      reducedMotion: "reduce",
      extraHTTPHeaders: { authorization: "Bearer " + token },
    });
    page.setDefaultTimeout(4000);
    page.on("pageerror", (e) => errors.push(e.message));
    await page.route("**/*", (r) => {
      const req = r.request();
      if (new URL(req.url()).origin !== origin) return r.abort();
      if (req.method() === "POST") posts.push(req.postDataJSON().action);
      return r.continue();
    });
    await page.goto(origin + "/settings");
    return page;
  }
  const denied = await open(operator);
  await denied.getByText(/Sign in as a project administrator/).waitFor();
  assert.equal(await denied.locator("input[type=password]").count(), 0);
  const page = await open(admin);
  const button = (name) =>
    page.getByRole("button", { name, exact: true }).first();
  const link = (name) => page.getByRole("link", { name, exact: true });
  const status = (pattern) => page.getByText(pattern).first().waitFor();
  for (const name of [
    "AI Connections",
    "Model Library",
    "Intelligent Routing",
    "Agent Configuration",
    "Usage & Billing",
  ])
    await link(name).waitFor();
  await status(/OpenAI \/ gpt-small/);
  await status(/ollama \/ local \/ gpt-small/);
  assert.equal(
    await page
      .locator("#agents select")
      .first()
      .locator('option[value="gpt-small"]')
      .count(),
    1,
  );
  await button("Check text on loopback").click();
  await status(/text · verified/);
  await link("Intelligent Routing").press("Enter");
  await button("Preview route").press("Enter");
  await status(/Add a direct key/);
  await button("Use test key").click();
  await button("Save changes").click();
  await status(/Settings saved/);
  await button("Preview route").click();
  await status(/Reviewer → Local simulation/);
  await button("Set up OpenRouter").click();
  const key = page.getByLabel("OpenRouter API key");
  assert.equal(await key.getAttribute("type"), "password");
  await key.fill("bad");
  await button("Save connection").click();
  await status(/Check the key/);
  await key.fill("fixture-private-test");
  await button("Save connection").click();
  await button("Check local key").click();
  await status(/Local key verified/);
  await button("Disconnect").click();
  await status(/disconnected/);
  await button("Set up OpenRouter").click();
  await button("Start guided simulation").click();
  await button("Cancel setup").click();
  await button("Set up OpenRouter").waitFor();
  assert(
    await button("Set up OpenRouter").evaluate(
      (e) => document.activeElement === e,
    ),
  );
  assert(
    await page.evaluate(
      () =>
        document.documentElement.scrollWidth <= innerWidth &&
        !localStorage.length &&
        !sessionStorage.length,
    ),
  );
  assert(!JSON.stringify(await page.content()).includes("fixture-private"));
  const other = await open(admin);
  await other.locator("#cap").fill("0");
  await page.locator("#cap").fill("0");
  await button("Save changes").click();
  await status(/Settings saved/);
  await other.locator("#save").click();
  await other.getByText(/changed elsewhere/).waitFor();
  await other.getByRole("button", { name: "Reconnect" }).click();
  await other.locator("#cap").waitFor();
  assert.equal(await other.locator("#cap").inputValue(), "0");
  assert.deepEqual(errors, []);
  assert(
    posts.every((a) =>
      [
        "settings",
        "preview",
        "configure",
        "list",
        "endpoints",
        "create",
        "verify",
        "disconnect",
        "begin",
        "cancel",
        "catalog",
        "check_endpoint",
      ].includes(a),
    ),
  );
  console.log(
    "PASS settings navigation, access, setup, preview, cancellation and stale tab",
  );
} finally {
  await browser.close();
}
