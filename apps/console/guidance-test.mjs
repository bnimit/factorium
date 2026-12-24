import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
const { origin, token, stage, product } = JSON.parse(readFileSync(0, "utf8"));
assert.match(origin, /^http:\/\/127\.0\.0\.1:\d+$/);
const browser = await chromium.launch({ channel: "chrome" });
try {
  const ctx = await browser.newContext({
    viewport: { width: 360, height: 780 },
    extraHTTPHeaders: { authorization: "Bearer " + token },
  });
  const external = [];
  await ctx.route("**/*", (r) => {
    if (new URL(r.request().url()).origin !== origin) {
      external.push(true);
      return r.abort();
    }
    return r.continue();
  });
  const p = await ctx.newPage();
  p.setDefaultTimeout(5500);
  await p.goto(origin + "/products" + (product ? "?product=" + product : ""));
  const button = (name) => p.getByRole("button", { name, exact: true });
  const idea = p.getByLabel("Idea", { exact: true });
  if (stage === "suggestion") {
    await p.getByText(/Simulated interpretation · medium/).waitFor();
    await p.getByLabel("What must remain private?").waitFor();
    assert.equal(await p.getByLabel("Who needs this?").count(), 0);
    await button("Review brief").press("Enter");
    assert.equal(await p.getByLabel("Leave out").inputValue(), "Sharing");
    assert.equal(
      await p.getByLabel("Audience", { exact: true }).inputValue(),
      "Journal owner",
    );
    assert.equal(
      await p.getByLabel("Constraints", { exact: true }).inputValue(),
      "Offline",
    );
    await button("Confirm brief").click();
    assert(await p.getByRole("checkbox").evaluate((e) => !e.validity.valid));
  } else if (stage === "preview") {
    await p.getByText("Ask AI about this note").click();
    await button("Preview request").click();
    await p.getByText("Exact request and model selection").click();
    assert(
      (await p.locator(".guidance pre").innerText()).includes("No sharing"),
    );
    await button("Cancel preview").click();
    assert.equal(await button("Request independent review").count(), 0);
  } else if (stage === "manual") {
    await idea.fill("Make a voice journal without sharing.");
    await p.getByText("Saved · v1").waitFor();
    for (let i = 0; i < 3; i++) {
      await button(i === 1 ? "Skip" : "I’m unsure").press("Enter");
      await p.getByText("Saved · v" + (i + 2)).waitFor();
    }
    await p.reload();
    await p.getByText(/You can stop here/).waitFor();
    await button("Pause").click();
    await button("Continue").press("Enter");
    await button("Review brief").click();
    await p.getByLabel("First outcome").fill("Keep a local diary");
    await button("Save provisional brief").click();
    await p.getByText(/Provisional · Keep/).waitFor();
    await p.reload();
    await button("Edit provisional brief").click();
    const rival = await ctx.newPage();
    await rival.goto(p.url());
    await rival
      .getByLabel("Idea", { exact: true })
      .fill("Only typed notes. No voice.");
    await rival.getByText("Saved · v6").waitFor();
    await button("Save provisional brief").click();
    await p.getByText(/Compare saved version/).waitFor();
    assert.equal(
      await p.getByLabel("First outcome").inputValue(),
      "Keep a local diary",
    );
    await rival.reload();
    await rival.getByLabel("Who needs this most?").waitFor();
    assert.equal(await rival.getByText(/Provisional · Keep/).count(), 0);
  } else throw Error("Unknown case");
  assert(
    await p.evaluate(
      () =>
        document.documentElement.scrollWidth <= 360 &&
        !localStorage.length &&
        !sessionStorage.length,
    ),
  );
  assert.deepEqual(external, []);
  console.log("PASS mobile guidance", stage);
} finally {
  await browser.close();
}
