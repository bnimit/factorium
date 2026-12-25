import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
const { origin, token, id, evaluation } = JSON.parse(readFileSync(0, "utf8"));
assert.match(origin, /^http:\/\/127\.0\.0\.1:\d+$/);
const browser = await chromium.launch({ channel: "chrome" });
try {
  const p = await browser.newPage({
    viewport: { width: 375, height: 820 },
    extraHTTPHeaders: { authorization: "Bearer " + token },
  });
  await p.route("**/*", (r) =>
    new URL(r.request().url()).origin === origin ? r.continue() : r.abort(),
  );
  p.setDefaultTimeout(8000);
  await p.goto(origin + "/products?product=" + id);
  await p.getByText("3 of 3 tasks integrated").waitFor();
  await p.getByText(/Source inventory ·/).click();
  await p
    .locator("details[open] strong")
    .filter({ hasText: "src/main.tsx" })
    .waitFor();
  assert(
    await p.evaluate(() => document.documentElement.scrollWidth <= innerWidth),
  );
  if (evaluation) {
    await p.getByText("Independent checks · " + evaluation).waitFor();
    await p.getByText("Check results · AC1").click();
    await p
      .getByText(
        "persistence · " + (evaluation === "repair" ? "failed" : "pass"),
      )
      .waitFor();
    assert.equal(
      await p
        .getByRole("button", { name: /preview app|export source/i })
        .count(),
      0,
    );
    if (evaluation === "repair") {
      await p.getByText("Simulate a reviewed frontend request").click();
      await p
        .getByRole("button", { name: "Preview disclosure" })
        .last()
        .click();
      await p.getByText(/source-repair.v1/).waitFor();
    }
    assert(
      await p.evaluate(
        () => document.documentElement.scrollWidth <= innerWidth,
      ),
    );
    console.log("PASS mobile independent checks", evaluation);
  } else {
    const b = p.getByRole("button", { name: "Request local build" });
    assert(await b.isDisabled());
    await p.getByLabel(/Run the locked type check/).check();
    await b.press("Enter");
    await p.getByText("Local build · queued").waitFor();
    console.log(
      "PASS source inventory, mobile approval and explicit local build",
    );
  }
} finally {
  await browser.close();
}
