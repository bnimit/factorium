import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
const { origin, token, stage, product } = JSON.parse(readFileSync(0, "utf8"));
assert.match(origin, /^http:\/\/127\.0\.0\.1:\d+$/);
const browser = await chromium.launch({ channel: "chrome" });
try {
  const page = await browser.newPage({
    viewport: { width: 375, height: 820 },
    extraHTTPHeaders: { authorization: "Bearer " + token },
  });
  page.setDefaultTimeout(5000);
  await page.route("**/*", (r) =>
    new URL(r.request().url()).origin === origin ? r.continue() : r.abort(),
  );
  if (stage === "module") {
    page.setDefaultTimeout(14000);
    await page.goto(origin + "/products?product=" + product);
    const preview = page.getByRole("region", {
      name: "Offline module preview",
    });
    await preview
      .getByRole("button", { name: "Turn", exact: true })
      .press("Enter");
    await preview.getByText("2", { exact: true }).waitFor();
  } else await page.goto(origin + "/settings");
  if (stage === "creation") {
    const status = await page.evaluate(async () => {
      const result = await fetch("/v1/products/creation-worker", {
        method: "POST",
        headers: { "X-Factorium": "pilot", "Content-Type": "application/json" },
        body: JSON.stringify({ action: "next" }),
      });
      return result.status;
    });
    assert.equal(status, 403);
  }
  if (stage === "routing") {
    const policy = page.getByLabel("Advisory model preference");
    await policy.selectOption("quality");
    await page.getByRole("button", { name: "Save changes" }).click();
    await page.getByText(/Settings saved/).waitFor();
    await page.reload();
    await policy.waitFor();
    assert.equal(await policy.inputValue(), "quality");
  }
  if (stage === "prompt") {
    await page.getByRole("link", { name: "Manage system prompts" }).click();
    await page.getByLabel("Agent role").selectOption("docs");
    const field = page.getByLabel("New instructions");
    await field.fill(
      "Explain the proposed user journey in the product guide. Give one example and keep the summary easy to read.",
    );
    await page.getByRole("button", { name: "Save draft" }).click();
    await page.getByRole("button", { name: "Test draft" }).click();
    await page.getByText("Passed 9 local checks").waitFor();
    assert.equal(
      await page.getByRole("button", { name: "Approve" }).count(),
      0,
    );
  }
  assert(
    await page.evaluate(
      () =>
        document.documentElement.scrollWidth <= innerWidth &&
        !localStorage.length &&
        !sessionStorage.length,
    ),
  );
  console.log("PASS agent settings", stage);
} finally {
  await browser.close();
}
