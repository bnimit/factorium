import { readFileSync } from "node:fs";
import { once } from "node:events";
import { createInterface } from "node:readline";
import { createHash } from "node:crypto";
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
// Short tests send one JSON object and EOF. Longer builds receive fresh
// operator assertions from the same disposable fixture over stdin.
const input = createInterface({ input: process.stdin });
const [first] = await once(input, "line");
const fixture = JSON.parse(first);
const { origin, path, stage, engineer } = fixture;
input.on("line", (line) => {
  fixture.token = JSON.parse(line).token;
});
process.stdin.unref?.();
assert.match(origin, /^http:\/\/127\.0\.0\.1:\d+$/);
const browser = await chromium.launch({ channel: "chrome" });
try {
  const context = await browser.newContext({
    viewport: { width: 375, height: 820 },
  });
  let previewOrigin;
  await context.route("**/*", (route) => {
    const target = new URL(route.request().url()).origin;
    if (target === origin)
      return route.continue({
        headers: {
          ...route.request().headers(),
          authorization: "Bearer " + fixture.token,
        },
      });
    return target === previewOrigin ? route.continue() : route.abort();
  });
  const page = await context.newPage();
  page.setDefaultTimeout(7500);
  const url = origin + "/products?product=" + path.split("/").pop();
  const build = stage.startsWith("build-");
  if (build) {
    await page.goto(origin + "/products?create");
    await page
      .getByLabel("Your idea")
      .fill(stage.endsWith("-timeline") ? "Mood journal" : "Split a bill");
    await page.getByRole("button", { name: "Save my idea" }).click();
    await page.waitForURL(/product=/);
  } else await page.goto(url);
  const area = page.getByRole("region", { name: "Guided discovery" });
  const click = (name) =>
    area.getByRole("button", { name, exact: true }).click();
  const see = (text) => area.getByText(text, { exact: true }).first().waitFor();
  if (build || stage === "local-timeline" || stage === "local-receipt") {
    await area.getByLabel("Planning mode").selectOption("local_web");
    await click("Confirm note and start");
    await click("Review scope");
    await see("Approve scope");
    await page.reload();
    await area
      .getByLabel("I accept these examples, assumptions and exclusions.")
      .check();
    await click("Approve scope");
    await click("Allow offline design · $0");
    const journal = stage.endsWith("-timeline");
    const task = journal ? "Save mood" : "Add item";
    const approve = area.getByRole("button", {
      name: "Approve and share design",
    });
    await click("Phone");
    assert(await approve.isDisabled());
    if (journal) {
      await click(task);
      await see("Saved in this sketch.");
      await click(task);
      await area
        .getByRole("listitem")
        .filter({ hasText: "Day 2Good" })
        .waitFor();
      await area.getByLabel("I checked the task and recovery.").check();
      assert(await approve.isDisabled());
      await click("Reset sketch");
    }
    await click("Simulate save error");
    await area.getByRole("button", { name: task }).press("Enter");
    await click("Retry save");
    await see("Saved in this sketch.");
    if (!journal) {
      await area.getByLabel("Item name").fill("Tea");
      await area.getByLabel("Price").fill("2.01");
    }
    await click(task);
    if (journal)
      await area
        .getByRole("listitem")
        .filter({ hasText: "Day 2Good" })
        .waitFor();
    else await see("Total 12.01");
    await click("Simulate reload");
    await see("Saved entries restored in simulation.");
    if (journal) {
      const rows = await area.getByRole("listitem").allTextContents();
      assert(
        rows.indexOf("Day 2Good") >= 0 &&
          rows.indexOf("Day 2Good") < rows.indexOf("Day 1Okay"),
      );
      await click("Correct latest entry");
      await area.getByRole("combobox", { name: "Mood" }).selectOption("Low");
      await area.getByLabel("Optional fictional note").fill("Rainy morning");
      await click("Save correction");
      await see("Latest change · Okay → Low");
      await click("Simulate reload");
      await see("Rainy morning");
    } else {
      assert.equal(await area.getByText("4.00", { exact: true }).count(), 2);
      await see("4.01");
    }
    await area.getByLabel("I checked the task and recovery.").check();
    assert(await approve.isEnabled());
    assert(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= innerWidth,
      ),
    );
    await page.setViewportSize({ width: 1200, height: 900 });
    await click("Desktop");
    if (journal || build) {
      await approve.click();
      await area
        .getByText(/Waiting for a separate engineering reviewer/)
        .waitFor();
      const lead = await browser.newContext({
        viewport: { width: 375, height: 820 },
        extraHTTPHeaders: { authorization: "Bearer " + engineer },
      });
      await lead.route("**/*", (r) =>
        new URL(r.request().url()).origin === origin ? r.continue() : r.abort(),
      );
      const reviewer = await lead.newPage();
      reviewer.setDefaultTimeout(7500);
      await reviewer.goto(origin + "/products?engineering-review");
      await reviewer.getByRole("button", { name: task, exact: true }).waitFor();
      await reviewer
        .getByLabel("Feasibility reason")
        .fill("The storage and examples fit");
      await reviewer
        .getByRole("button", { name: "Accept feasibility" })
        .press("Enter");
      await reviewer.getByText("No pending designs").waitFor();
      await lead.close();
      await page.reload();
      await click("Approve engineering plan");
      await click("Authorize offline handoff · $0");
      await area.getByText(/Handoff ready/).waitFor();
      if (build) {
        const drill = stage === "build-repair-timeline";
        if (drill) {
          await area.getByText("Try a repair exercise").click();
          await click("Build with a clipped button · $0");
        } else await click("Build local app · $0");
        const zone = area.getByRole("region", { name: "Local app build" });
        await zone.getByText("Frontend", { exact: true }).waitFor();
        await page.reload();
        const link = zone.getByRole("link", { name: /Open app/ });
        if (drill) {
          await zone.getByRole("alert").waitFor({ timeout: 285000 });
          if (!(await zone.getByText("src/style.css").isVisible()))
            throw Error(await zone.innerText());
          await zone.getByText("The save button is clipped").waitFor();
          assert.equal(await link.count(), 0);
          await zone.screenshot({
            path: ".factorium/local-checks/correction-review.png",
          });
          await page.reload();
          await click("Approve correction · $0");
          await zone.getByRole("alert").waitFor({ state: "hidden" });
        }
        await link.or(zone.getByRole("alert")).waitFor({ timeout: 280000 });
        if (!(await link.isVisible())) throw Error(await zone.innerText());
        await zone.getByText(/21 of 21 screen comparisons/).waitFor();
        await zone
          .getByText(
            drill ? /1 of 2 corrections used/ : /0 of 2 corrections used/,
          )
          .waitFor();
        if (drill) {
          await zone.screenshot({
            path: ".factorium/local-checks/correction-verified.png",
          });
        }
        const href = await link.getAttribute("href");
        previewOrigin = new URL(href).origin;
        assert.match(previewOrigin, /^http:\/\/127\.0\.0\.1:\d+$/);
        assert.notEqual(previewOrigin, origin);
        const popup = context.waitForEvent("page");
        await link.click();
        const app = await popup;
        app.setDefaultTimeout(15000);
        await app.setViewportSize({ width: 375, height: 820 });
        const press = (name) =>
          app.getByRole("button", { name, exact: true }).click();
        await app
          .getByRole("heading", {
            name: journal ? "Daily reflections" : "Split the bill",
          })
          .waitFor();
        if (journal) {
          const previous = new Date(Date.now() - 86400000);
          const yesterday = new Date(
            +previous - previous.getTimezoneOffset() * 60000,
          )
            .toISOString()
            .slice(0, 10);
          const field = app.getByLabel("Day", { exact: true });
          await field.waitFor();
          await app.getByRole("button", { name: "Okay" }).click();
          const today = await field.inputValue();
          await field.fill(yesterday);
          await press("Save mood");
          await app.getByText("Saved on this device.").waitFor();
          await field.fill(today);
          await press("Good");
          await press("Save mood");
          await app.getByText("Latest change · Okay → Good").waitFor();
          await press("Low");
          await app.getByLabel("Note (optional)").fill("Rainy morning");
          await press("Save correction");
          await app.getByText("Latest change · Okay → Low").waitFor();
        } else {
          for (const [label, amount] of [
            ["Lunch", "10.00"],
            ["Tea", "2.01"],
          ]) {
            await app.getByLabel("Item name").fill(label);
            await app.getByLabel("Price").fill(amount);
            await press("Add item");
            await app.getByText(label, { exact: true }).waitFor();
          }
          await app.getByText("12.01", { exact: true }).waitFor();
          await app.getByText("4.01", { exact: true }).waitFor();
          assert.equal(await app.getByText("4.00", { exact: true }).count(), 2);
        }
        await app.reload();
        if (journal)
          await app
            .getByRole("button", { name: /Low Rainy morning/ })
            .waitFor();
        else await app.getByText("12.01", { exact: true }).waitFor();
        assert.equal(new URL(app.url()).hash, "");
        const api = journal ? "/entries" : "/items";
        assert.equal(
          await app.evaluate(async (path) => (await fetch(path)).status, api),
          403,
        );
        for (const width of [375, 1280]) {
          await app.setViewportSize({ width, height: 840 });
          assert(
            await app.evaluate(
              () => document.documentElement.scrollWidth <= innerWidth,
            ),
          );
          await app.screenshot({
            path: ".factorium/local-checks/" + stage + "-" + width + ".png",
            fullPage: true,
          });
        }
        // A correction advances the checkpoint even when the count stays at
        // two. Load the latest subject before submitting acceptance.
        await page.reload();
        await zone.getByText("2 saved records", { exact: true }).waitFor();
        await click("Accept this version");
        await zone.getByText(/Accepted version/).waitFor();
        await page.reload();
        await zone.getByText(/Accepted version/).waitFor();
        assert.equal(await zone.getByText("Accept this version").count(), 0);
        if (stage === "build-revision-timeline") {
          assert.equal(await app.getByLabel("Tag (optional)").count(), 0);
          await zone.getByText("Change this journal").click();
          await click("Build with tags and filters · $0");
          await link.waitFor({ state: "hidden" });
          const openVersion = async () => {
            await link.or(zone.getByRole("alert")).waitFor({ timeout: 280000 });
            if (!(await link.isVisible())) throw Error(await zone.innerText());
            previewOrigin = new URL(await link.getAttribute("href")).origin;
            const tab = context.waitForEvent("page");
            await link.click();
            const v = await tab;
            v.setDefaultTimeout(12000);
            await v
              .locator(".day")
              .getByText("Rainy morning", { exact: true })
              .waitFor();
            return v;
          };
          const child = await openVersion();
          await child.getByText("Showing 2 of 2 days").waitFor();
          await child.getByLabel("Tag (optional)").fill("Walk");
          await child.getByRole("button", { name: "Save correction" }).click();
          await child.getByRole("button", { name: "#Walk (1)" }).click();
          await child.getByText("Showing 1 of 2 days").waitFor();
          assert.equal(await child.locator(".day").count(), 1);
          await child.getByRole("button", { name: "All days (2)" }).click();
          await child.getByText("Showing 2 of 2 days").waitFor();
          await child.reload();
          await child.getByText("#Walk", { exact: true }).waitFor();
          await child.screenshot({
            path: ".factorium/local-checks/tag-filter.png",
            fullPage: true,
          });
          await page.reload();
          await click("Accept tagged version");
          await zone.getByText("Review recovery").waitFor();
          await child.getByLabel("Note (optional)").fill("After acceptance");
          await child.getByRole("button", { name: "Save correction" }).click();
          await child
            .locator(".day")
            .getByText("After acceptance", { exact: true })
            .waitFor();
          await page.reload();
          await zone.getByText("Take your project").click();
          await click("Authorize source download");
          await zone.getByText("Download project").waitFor();
          const download = page.waitForEvent("download");
          await click("Download project");
          const file = await download;
          const raw = readFileSync(await file.path());
          assert(
            !raw.includes("After acceptance") &&
              !raw.includes("Rainy morning") &&
              raw.includes("local_runtime.py"),
          );
          const receiptDownload = page.waitForEvent("download");
          await click("Download receipt");
          const proof = readFileSync(await (await receiptDownload).path());
          const digest = (bytes) =>
            createHash("sha256").update(bytes).digest("hex");
          assert.equal(JSON.parse(proof).archive, digest(raw));
          assert.equal(JSON.parse(proof).profile, "offline");
          await zone.getByText(digest(proof), { exact: true }).waitFor();
          await zone.getByText("Review recovery").click();
          await click("Restore original and keep tagged copy");
          await link.waitFor({ state: "hidden" });
          await page.reload();
          assert.equal(await zone.getByText("Download receipt").count(), 0);
          await click("Reopen accepted app");
          const restored = await openVersion();
          assert.equal(await restored.getByLabel("Tag (optional)").count(), 0);
          assert.equal(await restored.locator(".day").count(), 2);
          await restored.close();
          await child.close();
        }
        await click("Close preview");
        await see("Reopen accepted app");
        const canRead = await app.evaluate(async (path) => {
          try {
            const res = await fetch(path, {
              headers: {
                Authorization: "Bearer " + sessionStorage.getItem("preview"),
              },
            });
            return res.ok;
          } catch {
            return false;
          }
        }, api);
        assert.equal(canRead, false);
        await app.close();
      }
    } else {
      await click("Reset sketch");
      assert(await approve.isDisabled());
    }
  } else if (stage === "intent") {
    await click("Confirm note and start");
    await see("Must recording work offline?");
    const other = await context.newPage();
    await other.goto(url);
    await other
      .getByText("Must recording work offline?", { exact: true })
      .waitFor();
    await click("Skip for now");
    await see("Should transcription be excluded, optional or required?");
    await other
      .getByRole("button", { name: "Skip for now", exact: true })
      .click();
    await other
      .getByRole("alert")
      .filter({ hasText: /changed/ })
      .waitFor();
    await other.close();
    await click("Skip for now");
    await see("Which recordings and labels must stay private on the device?");
    await click("Skip for now");
    await see("Provisional summary");
    await click("Correct summary");
    await area
      .getByLabel("Revised summary")
      .fill("Keep Android recordings offline.");
    await click("Save correction");
    await see("Keep Android recordings offline.");
    await click("Pause discovery");
    await see("Resume discovery");
    await page.reload();
    await click("Resume discovery");
    await see("Must recording work offline?");
    await area.getByLabel("Your answer").fill("Yes");
    await area.getByRole("button", { name: "Save answer" }).press("Enter");
    await see("Should transcription be excluded, optional or required?");
    assert(
      !/Lend & return|Book a time|Track progress/.test(await area.innerText()),
    );
    assert(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= innerWidth,
      ),
    );
    await click("Withdraw and erase");
    await click("Confirm erasure");
    await see("Confirm note and start");
  } else if (stage === "research") {
    const fill = (label, text) =>
      area.getByLabel(label, { exact: true }).fill(text);
    await see("No cited evidence yet");
    await click("Add hypothesis");
    await fill("Assumption", "Counting takes too long");
    await fill("What remains uncertain?", "Needs a timing study");
    await click("Save hypothesis");
    await see("Counting takes too long");
    await see("No cited evidence yet");
    await click("Add snapshot");
    await fill("Source name", "Garden trial");
    await fill("Permitted excerpt", "🌱 Two gardeners finished.");
    await area.getByLabel("Permitted purpose").selectOption("feasibility");
    const approve = area.getByRole("button", { name: "Approve snapshot" });
    assert(await approve.isDisabled());
    await area.getByLabel("I have permission").check();
    await fill("Source name", "Second garden trial");
    assert(await approve.isDisabled());
    await fill("Source name", "Garden trial");
    await area.getByLabel("I have permission").check();
    await approve.click();
    await see("Garden trial");
    await click("Cite this source");
    const quote = area.getByRole("textbox", { name: "Exact quote" });
    await quote.fill("A third gardener");
    const cite = area.getByRole("button", { name: "Save citation" });
    assert(await cite.isDisabled());
    await quote.fill("Two gardeners finished.");
    await fill("Finding", "The task was completed");
    await fill("What remains uncertain?", "Small sample");
    await cite.click();
    await see("The task was completed");
    await click("Check feasibility");
    await see("Browser candidate");
    await page.reload();
    await see("Browser candidate");
    // Page routes take precedence over the authenticated context route.
    const fetchTrial = async (route) => {
      assert.equal(new URL(route.request().url()).origin, origin);
      const response = await route.fetch({
        headers: {
          ...route.request().headers(),
          authorization: "Bearer " + fixture.token,
        },
        maxRedirects: 0,
      });
      assert(response.ok(), "Trial fetch failed with " + response.status());
      return response;
    };
    const disconnected = await context.newPage();
    await disconnected.route("**/trials", async (route) => {
      const response = await fetchTrial(route);
      const data = await response.json();
      data.current.research.sources[0].expires = Date.now() / 1000 + 2;
      await route.fulfill({ response, json: data });
    });
    await disconnected.goto(url);
    const plan = disconnected.getByRole("region", { name: "Guided discovery" });
    await plan.getByText("Browser candidate").waitFor();
    await disconnected.route("**/*", (route) => route.abort());
    await plan.getByText(/A permission expired/).waitFor({ timeout: 5000 });
    assert(!/Garden trial|Browser candidate/.test(await plan.innerText()));
    await disconnected.close();
    await area.getByLabel("Microphone").check();
    await click("Check feasibility");
    await see("Device or service review required");
    await click("Withdraw source");
    await click("Confirm withdrawal");
    await see("No cited evidence yet");
    assert(await area.getByLabel("Microphone").isChecked());
    assert(
      !/Garden trial|Browser candidate|task was completed|Device or service review required/.test(
        await area.innerText(),
      ),
    );
    await see("Counting takes too long");
    assert(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= innerWidth,
      ),
    );
    // An older intake server still serves confirmed summaries during rollback.
    await page.route("**/trials", async (route) => {
      const response = await fetchTrial(route);
      const data = await response.json();
      delete data.current.research;
      await route.fulfill({ response, json: data });
    });
    await page.reload();
    await see("Confirmed summary");
    assert.equal(await area.getByText("Check feasibility").count(), 0);
  } else if (stage === "scope") {
    await see("First release");
    await see("No chart.");
    await area.getByLabel("Example input").fill("1001:101");
    await area.getByLabel("Expected result").fill("501,0,500");
    await area.getByLabel("Smaller alternative").fill("One grocery bill");
    await area.getByLabel("Unresolved risk").fill("Loss of browser data");
    await click("Check examples and save");
    await see("Review revision 1");
    await see("501,0,500");
    const sign = area.getByRole("button", { name: "Confirm revision 1" });
    assert(await sign.isDisabled());
    await area.getByLabel("I accept the scope").check();
    await sign.press("Enter");
    await see("Confirmed revision 1");
    await page.reload();
    await see("Confirmed revision 1");
    await click("Edit scope");
    await area
      .getByLabel("Unresolved risk")
      .fill("Local data loss after clearing");
    await click("Check examples and save");
    await see("Review revision 2");
    await see("No chart.");
  } else if (stage === "design") {
    await click("Create sketch");
    await see("Interactive sketch");
    const sketch = area.getByRole("region", { name: "Interactive sketch" });
    await sketch.getByText("No example selected").waitFor();
    const chooser = sketch.getByLabel("Choose an example");
    await chooser.focus();
    await page.keyboard.press("Tab");
    assert.equal(
      await page.evaluate(() => document.activeElement.textContent),
      "Try example",
    );
    await page.keyboard.press("Enter");
    await sketch.getByRole("alert").waitFor();
    await chooser.selectOption({ index: 1 });
    await sketch.getByRole("button", { name: "Try example" }).press("Enter");
    await sketch.getByText("501,0,500", { exact: true }).waitFor();
    assert(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= innerWidth,
      ),
    );
    await area.getByLabel("Share this sketch").check();
    await click("Request feasibility review");
    await see("Waiting for engineering review");
    const lead = await browser.newContext({
      viewport: { width: 375, height: 820 },
      extraHTTPHeaders: { authorization: "Bearer " + engineer },
    });
    await lead.route("**/*", (r) =>
      new URL(r.request().url()).origin === origin ? r.continue() : r.abort(),
    );
    const reviewer = await lead.newPage();
    reviewer.setDefaultTimeout(7500);
    await reviewer.goto(origin + "/products?engineering-review");
    await reviewer.getByText("No chart.", { exact: true }).waitFor();
    await reviewer
      .getByLabel("Feasibility reason")
      .fill("The storage and examples fit");
    await reviewer
      .getByRole("button", { name: "Accept feasibility" })
      .press("Enter");
    await reviewer.getByText("No pending designs").waitFor();
    await lead.close();
    await page.reload();
    await see("Feasibility reviewed");
    await click("Withdraw sketch");
    await see("Create sketch");
  } else if (stage === "graph") {
    await see("Engineering work plan");
    await see("Live execution closed");
    await click("Review activity");
    await area.getByText("preflight", { exact: false }).first().waitFor();
    assert(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= innerWidth,
      ),
    );
  } else if (stage === "source") {
    await see("Source history");
    await see("Original");
    await see("Change");
    await area.getByText("6 generated", { exact: false }).first().waitFor();
    assert(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= innerWidth,
      ),
    );
  } else if (stage === "verdict") {
    await see("Independent verification");
    await see("All required checks passed");
    await area.getByText("storage · pass", { exact: true }).first().waitFor();
  } else if (stage === "repair") {
    await see("Repair review");
    await see("src/style.css");
    await click("Approve one-file repair");
    await see("Waiting for a separately signed patch.");
  } else if (stage === "records") {
    await see("Related records · Local");
  } else if (stage === "preview") {
    await page.emulateMedia({ reducedMotion: "reduce" });
    await see("Verified preview");
    await see("501,0,500");
    const agents = area.locator(".trial-teams button");
    assert.equal(await agents.count(), 20);
    await agents.nth(7).press("Enter");
    assert.equal(await agents.nth(7).getAttribute("aria-pressed"), "true");
    await click("Zoom in");
    await click("Zoom out");
    await page.route(
      "**/events?after=0",
      (r) => r.fulfill({ json: { events: [], cursor: 3 } }),
      { times: 1 },
    );
    await click("Review activity");
    await see("History incomplete. Reload before continuing.");
    await click("Review activity");
    await area.getByText("apply_frame", { exact: false }).first().waitFor();
    await page.reload();
    await see("Verified preview");
    assert(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= innerWidth,
      ),
    );
  } else if (stage === "accepted") {
    await see("Accepted revision");
    await see("4,5");
    await see("6,5");
    await area
      .getByRole("button", { name: "Back up current version" })
      .waitFor();
    assert(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= innerWidth,
      ),
    );
  } else if (stage === "package") {
    await see("Independent reproduction pending");
    const download = page.waitForEvent("download");
    await click("Download signed archive");
    assert.match((await download).suggestedFilename(), /\.tar$/);
  } else throw Error("unknown case");
  console.log("PASS mobile discovery", stage);
} finally {
  await browser.close();
}
