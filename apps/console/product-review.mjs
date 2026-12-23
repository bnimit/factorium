import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
const { origin, token, path, stage } = JSON.parse(readFileSync(0, "utf8"));
assert.match(origin, /^http:\/\/127\.0\.0\.1:\d+$/);
const browser = await chromium.launch({ channel: "chrome" });
try {
  const ctx = await browser.newContext({
    viewport: { width: 320, height: 780 },
    reducedMotion: "reduce",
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
  const page = await ctx.newPage();
  page.setDefaultTimeout(8000);
  await page.goto(
    origin +
      (stage === "engineer"
        ? "/products?engineering-review"
        : stage === "maintainer"
          ? "/products?release-review=" + path.slice(1)
          : "/products?product=" + path.slice(1)),
  );
  if (stage === "design") {
    const view = page
      .getByRole("region", { name: "Interactive design" })
      .first();
    await view.getByRole("button", { name: "Save example" }).waitFor();
    const effects = [];
    page.on("request", (r) => {
      if (r.method() !== "GET") effects.push(r.url());
    });
    await view.getByLabel("Example value").fill("Fictional sample");
    await view.getByRole("button", { name: "Save example" }).press("Enter");
    await view.getByText(/Examples saved · 1/).waitFor();
    await view.getByLabel("Preview state").selectOption("permission");
    await view.getByRole("button", { name: "Try again" }).press("Space");
    await view.getByText(/Example recovered/).waitFor();
    assert.match(await view.ariaSnapshot(), /textbox "Example value"/);
    assert(
      await page.evaluate(
        () =>
          document.documentElement.scrollWidth <= innerWidth &&
          matchMedia("(prefers-reduced-motion: reduce)").matches,
      ),
    );
    await page.setViewportSize({ width: 1440, height: 960 });
    await page.getByRole("button", { name: "Overview", exact: true }).click();
    await view.getByRole("navigation", { name: "Preview screens" }).waitFor();
    assert.deepEqual(effects, []);
  }
  if (stage === "accept") {
    await page.getByLabel(/I accept this saved design/).check();
    await page.getByRole("button", { name: "Request build review" }).click();
    await page.getByText("Build review · pending").waitFor();
  }
  if (stage === "handoff") {
    await page
      .getByRole("navigation", { name: "Product views" })
      .getByRole("button", { name: "Export", exact: true })
      .click();
    const download = page.getByRole("button", { name: "Download product" });
    assert.ok(await download.isDisabled());
    await page.getByLabel(/I checked the contents/).check();
    const event = page.waitForEvent("download");
    await download.click();
    const file = await event;
    assert.match(file.suggestedFilename(), /\.tar$/);
    assert.equal(await file.failure(), null);
    await page.getByText(/Optional GitHub delivery/).click();
    await page.getByLabel("Destination account").selectOption("example");
    await page.getByLabel("Repository name").fill("example-app");
    await page.getByLabel("One action").selectOption("create");
    await page.getByRole("button", { name: "Request this action" }).click();
    await page.getByText("Sent for independent review.").waitFor();
  }
  if (stage === "maintainer") {
    const grant = page.getByRole("button", {
      name: "Approve this exact action",
    });
    assert.ok(await grant.isDisabled());
    const event = page.waitForEvent("download");
    await page.getByRole("button", { name: "Inspect package" }).click();
    assert.equal(await (await event).failure(), null);
    assert.ok(await grant.isEnabled());
    await page.getByRole("button", { name: "Decline" }).click();
    await page.getByText("Decision recorded.").waitFor();
  }
  if (stage === "preview") {
    const views = page.getByRole("navigation", { name: "Product views" });
    const open = (name) =>
      views.getByRole("button", { name, exact: true }).click();
    await open("Orchestration");
    assert.equal(await page.locator(".role-flow [data-team]").count(), 20);
    await open("Health");
    await page.getByText("Measured execution").waitFor();
    await open("Preview");
    await page
      .getByAltText("Current app screen in the isolated browser")
      .waitFor();
    await page.getByRole("button", { name: "Pause preview" }).click();
    await page.getByRole("button", { name: "Resume preview" }).waitFor();
  }
  if (stage === "verified") {
    await page
      .getByText("Independent checks · pass", { exact: true })
      .waitFor();
    await page.getByText("Evaluation record", { exact: true }).click();
    await page
      .getByText(/"artifact":/)
      .first()
      .waitFor();
  }
  if (stage === "changes") {
    const integrate = page.getByRole("button", {
      name: "Integrate approved changes",
    });
    for (const role of ["backend", "integration", "frontend"]) {
      if (await integrate.isEnabled()) throw Error("incomplete consent");
      await page
        .getByRole("radio", { name: new RegExp("Approve " + role) })
        .first()
        .check();
    }
    await integrate.click();
    await page.getByText(/Candidate queued/).waitFor();
  }
  if (stage === "created") {
    await page.getByText("Project scaffold created").waitFor();
    await page.getByText("Build manifest", { exact: true }).click();
    await page
      .getByText(/src\/project\.json/)
      .first()
      .waitFor();
  }
  if (stage === "queue") {
    await page
      .getByRole("button", { name: "Create local project" })
      .press("Enter");
    await page.getByText("Waiting for the local builder").waitFor();
  }
  if (stage === "approved") {
    const badge = page.getByText("Build review · granted");
    await badge.waitFor();
    await page.getByRole("button", { name: "Guided steps" }).press("Enter");
    await badge.waitFor({ state: "hidden" });
  }
  if (stage === "engineer") {
    await page.getByLabel("Review reason").fill("Tested example states");
    await page.getByLabel(/I reviewed/).check();
    await page.getByRole("button", { name: "Grant trial approval" }).click();
    await page.getByText("No pending designs").waitFor();
  }
  if (stage === "profile") {
    await page.getByText("Where should it run?", { exact: false }).waitFor();
    await page.getByText(/Ask the technical lead/).click();
    await page.getByText("Refresh advice").click();
    await page.getByText("Unconfirmed suggestion").waitFor();
    await page
      .getByLabel("Why is this the right choice?")
      .fill("Keep views separate");
    await page.getByRole("button", { name: "Choose Separate views" }).click();
    await page.getByText(/Selected · Separate views/).waitFor();
  }
  assert(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= innerWidth,
    ),
  );
  assert.deepEqual(external, []);
  console.log("PASS product browser", stage);
} finally {
  await browser.close();
}
