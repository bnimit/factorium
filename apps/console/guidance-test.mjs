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
  } else if (stage === "research") {
    await p.getByText("Plan a research question with AI").click();
    await p
      .getByRole("heading", { name: "market public comparison" })
      .waitFor();
    await p.getByText(/Pricing unverified/).waitFor();
    const sel = p.getByLabel("Specialist");
    await sel.selectOption("feasibility");
    await p
      .getByRole("heading", { name: "feasibility public comparison" })
      .waitFor();
    await p.getByText(/Review storage/).waitFor();
    await sel.selectOption("research");
    await p
      .getByRole("heading", { name: "research public comparison" })
      .waitFor();
    await p.getByText(/Test one task/).waitFor();
    await button("Use question in my plan").press("Enter");
    assert.equal(
      await p.getByLabel(/Which alternative/).inputValue(),
      "research public comparison",
    );
    assert(await p.getByLabel("Idea", { exact: true }).isDisabled());
    await button("Discard section edits").click();
    await p.getByText("Add evidence", { exact: true }).click();
    await p.getByLabel("Destination").selectOption({ index: 1 });
    await p.getByText(/12 reads per UTC hour/).waitFor();
    await button("Retrieve and save").click();
    assert(
      await p
        .getByRole("checkbox", { name: /I authorize/ })
        .evaluate((e) => !e.validity.valid),
    );
  } else if (stage === "scope") {
    await button("Confirm stories and save draft").press("Enter");
    await p
      .getByRole("checkbox", { name: "Personal use only", exact: true })
      .press("Space");
    await button("Prepare scope for review").press("Enter");
    await p.getByText(/Product definition for review/).waitFor();
    await button("Share with independent reviewer").press("Enter");
    await p.getByText("Waiting for the reviewer.").waitFor();
  } else if (stage === "funded") {
    await button("Reconfirm reviewed requirements").press("Enter");
    await button("Approve this saved definition").press("Enter");
    await p.getByText(/Ask the technical lead/).waitFor();
  } else if (stage === "source-start") {
    await button("Preview backend request").press("Enter");
    await button("Submit for independent review").waitFor();
    assert.equal(await button("Preview integration request").count(), 0);
  } else if (stage === "source-build") {
    await button("Build staged source offline").press("Enter");
    await p.getByText(/3 of 3 tasks staged · queued/).waitFor();
  } else if (stage === "portable") {
    await button("Preview").click();
    await p.getByText(/Save the acceptance pin/).waitFor();
    const download = button("Download product");
    assert(await download.isDisabled());
    await p.getByLabel(/permission to export/).check();
    const event = p.waitForEvent("download");
    await download.press("Enter");
    assert.match(
      (await event).suggestedFilename(),
      /^product-[a-f0-9]{10}\.tar$/,
    );
  } else if (stage === "iteration") {
    const panel = p.getByRole("region", { name: "Project activity" });
    const tab = (name) => panel.getByRole("button", { name, exact: true });
    await panel.getByText(/Synced/).waitFor();
    assert.equal(await panel.locator("[data-step]").count(), 27);
    await tab("Zoom in").press("Enter");
    await panel.locator('[data-step="frontend"]').press("Enter");
    for (const name of ["Changes", "Conversation", "Health", "Preview"]) {
      await tab(name).press("Enter");
      assert.match(await panel.locator(".focus-role").innerText(), /frontend/i);
    }
    assert.equal(await panel.locator("output").innerText(), "9");
    const rival = await ctx.newPage();
    await rival.goto(p.url());
    const other = rival.getByRole("region", { name: "Project activity" });
    await other.getByRole("button", { name: "Preview", exact: true }).click();
    const paused = rival.waitForResponse(
      (r) => r.url().endsWith("/changes") && r.request().method() === "POST",
    );
    await other
      .getByRole("button", { name: "Pause preview", exact: true })
      .click();
    assert.equal((await paused).status(), 200);
    await other.getByText("Private preview · paused").waitFor();
    await p.bringToFront();
    await panel.getByText("Private preview · paused").waitFor();
    assert.equal(await panel.locator("output").count(), 0);
    const cursors = [];
    let mode = "loss";
    await p.route("**/iteration?after=*", async (route) => {
      const cursor = Number(
        new URL(route.request().url()).searchParams.get("after"),
      );
      cursors.push(cursor);
      if (mode === "loss") {
        mode = "duplicate";
        return route.abort();
      }
      const response = await route.fetch(
        mode === "duplicate"
          ? { url: origin + "/v1/products/" + product + "/iteration?after=0" }
          : {},
      );
      const json = await response.json();
      if (mode === "duplicate" && json.reset) {
        json.events.push(json.events.at(-1));
        mode = "gap";
      } else if (mode === "gap" && cursor) {
        json.cursor += 2;
        json.events = [{ ...json.events[0], seq: json.cursor }];
        mode = "restore";
      }
      await route.fulfill({ response, json });
    });
    for (let i = 0; i < 2; i++) {
      await p.getByText(/Activity unavailable or stale/).waitFor();
      await panel.getByText(/Synced/).waitFor();
    }
    assert(
      cursors[0] > 0 &&
        cursors[1] === cursors[0] &&
        cursors[2] > 0 &&
        cursors[3] === 0,
    );
    assert.match(await panel.locator(".focus-role").innerText(), /frontend/i);
    await rival.close();
  } else if (stage === "protected") {
    await p.getByText("Independent checks passed").waitFor();
    await p.getByText("Check requirements and evidence").press("Enter");
    await p.getByText("mutation · pass", { exact: true }).waitFor();
    await p.getByText(/Slowest action/).waitFor();
  } else if (stage === "diagnosis") {
    await p.getByText("Reproduced failure").waitFor();
    const start = button("Start scoped repair");
    assert(await start.isDisabled());
    const options = p.getByLabel("File to repair");
    assert(!(await options.innerText()).includes(".test."));
    await options.selectOption("src/features/0/domain.mjs");
    await p
      .getByLabel("Repair hypothesis")
      .fill("The step function wraps too early");
    assert(await start.isEnabled());
  } else if (stage === "source") {
    await p.getByText(/3 of 3 tasks staged/).waitFor();
    await p.getByText("Review backend files").press("Enter");
    await p.getByText("src/features/0/domain.mjs", { exact: true }).waitFor();
    await p.getByText("Candidate inventory").press("Enter");
    await p.locator("pre").filter({ hasText: "CandidateV2" }).waitFor();
  } else if (stage === "graph") {
    await p.getByText("Engineering plan · 5 tasks").waitFor();
    await p.getByText("Task responsibilities").press("Enter");
    await p.getByText(/src\/features\/1\/View.tsx/).waitFor();
    await p.getByText(/Longest sequence/).waitFor();
  } else if (stage === "consent") {
    await p.getByText("What will be tested?").press("Enter");
    await p
      .getByText(/main-story\/recovery · Retry/)
      .last()
      .waitFor();
    assert(await button("Request build review").isDisabled());
    await p.getByLabel(/I accept this saved design/).press("Space");
    await button("Request build review").press("Enter");
    await p.getByText("Build review · pending").waitFor();
  } else if (stage === "lead") {
    await p.getByText(/Ask the technical lead/).press("Enter");
    await button("Refresh advice").press("Enter");
    await p.getByText(/Abort a failed version change/).waitFor();
    await button("Use suggested reason").press("Enter");
    await button("Choose Single screen").press("Enter");
    await p.getByText("Advice saved with this choice").waitFor();
  } else if (stage === "layout") {
    await p.getByText(/Ask the designer/).press("Enter");
    await button("Refresh advice").press("Enter");
    await button("Try suggestion").press("Enter");
    const screen = p
      .getByRole("region", { name: "Interactive design" })
      .first();
    const input = screen.getByLabel("Example value");
    await input.focus();
    await p.keyboard.type("Fictional entry");
    await p.keyboard.press("Tab");
    await p.keyboard.press("Enter");
    await screen.getByText(/Examples saved · 1/).waitFor();
    await screen.getByLabel("Preview state").focus();
    await p.keyboard.press("e");
    await screen.getByLabel("Preview state").selectOption("permission");
    await screen.getByRole("button", { name: "Try again" }).press("Enter");
    assert.equal(await input.inputValue(), "Fictional entry");
    await button("Save design").press("Enter");
    await p.getByText(/Compare · My workspace · guided/).waitFor();
    await p
      .getByText(/Retain the example/)
      .first()
      .waitFor();
  } else if (stage === "brief") {
    await p.getByRole("heading", { name: "Simulated first release" }).waitFor();
    await button("Edit proposed definition").press("Enter");
    assert.equal(
      await p.getByLabel("Main risk").inputValue(),
      "Local data loss",
    );
    await p.getByLabel("Main risk").fill("Test offline recovery");
    await button("Save definition").press("Enter");
    await p.getByRole("heading", { name: "Saved definition" }).waitFor();
    const download = p.waitForEvent("download");
    await button("Download planning copy").press("Enter");
    assert.match((await download).suggestedFilename(), /^plan-v\d+\.json$/);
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
