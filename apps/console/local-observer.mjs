// Isolated fictional capture. Only measurements and digests leave the browser.
import { readFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { chromium } from "playwright-core";
import { build } from "esbuild";
import { dirname } from "node:path";
import { fileURLToPath } from "node:url";
const { url, spec, viewport, amount, assets, probes, tags } = JSON.parse(
  readFileSync(0, "utf8"),
);
const hash = (x) => createHash("sha256").update(x).digest("hex");
const [width, height] = viewport;
const journal = spec.widget === "timeline";
const origin = new URL(url).origin;
const browser = await chromium.launch({ channel: "chrome" });
const frames = [],
  faults = {};
let state = "empty",
  failure = "pass",
  startup = 1,
  response = 1,
  heap = 1;
const ensure = (ok, code = "render") => {
  if (!ok) throw Error(code);
};
const reference = await build({
  stdin: {
    contents: `import {createRoot} from "react-dom/client";
import {LocalSketch} from "./src/products/LocalSketch";
createRoot(document.body).render(<LocalSketch design={{subject:window.subject}}/>);`,
    resolveDir: dirname(fileURLToPath(import.meta.url)),
    loader: "tsx",
  },
  write: false,
  bundle: true,
  jsx: "automatic",
});
const context = await browser.newContext({
  viewport: { width, height },
  locale: "en-US",
  timezoneId: "UTC",
  reducedMotion: "reduce",
  deviceScaleFactor: 1,
  serviceWorkers: "block",
});
context.setDefaultTimeout(4500);
const page = await context.newPage(),
  sketch = await context.newPage();
const chrome = await context.newCDPSession(page);
const endpoint = journal ? "/entries" : "/items";
const loaded = new Set();
let reject = true,
  pending;
let release;
const gate = new Promise((r) => (release = r));
await context.route("**/*", async (route) => {
  const req = route.request(),
    dest = new URL(req.url());
  if (dest.origin !== origin) return route.abort();
  if (dest.pathname !== endpoint) {
    const path = dest.pathname === "/" ? "/index.html" : dest.pathname;
    if (!assets[path]) return route.abort();
    const res = await route.fetch({ maxRedirects: 0 });
    if (hash(await res.body()) !== assets[path]) return route.abort();
    loaded.add(path);
    return route.fulfill({ response: res });
  }
  if (req.method() === "POST") {
    if (reject) {
      reject = false;
      return route.fulfill({ status: 503, body: "" });
    }
    if (pending) await gate;
  }
  return route.continue();
});
const save = page.locator(".primary"),
  ref = sketch.locator("article"),
  refSave = sketch.locator(".save");
const click = async (locator) => locator.click();
const visible = async (locator) => locator.waitFor({ state: "visible" });
const assertFocus = async () =>
  ensure(
    await save.evaluate(
      (el) =>
        document.activeElement === el &&
        el.matches(":focus-visible") &&
        getComputedStyle(el).outlineStyle === "solid" &&
        getComputedStyle(el).outlineColor === "rgb(20, 33, 61)" &&
        parseFloat(getComputedStyle(el).outlineWidth) >= 2,
    ),
    "focus",
  );
async function inspect() {
  const fault = await page.evaluate(
    ({ spec, width, state }) => {
      const css = (el) => getComputedStyle(el),
        box = (el) => el.getBoundingClientRect();
      const title = document.querySelector("h1"),
        save = document.querySelector(".primary");
      const panels = Array.from(document.querySelectorAll(".spread>section"));
      if (
        !save ||
        !title ||
        title.textContent !== spec.title ||
        panels.length !== 2 ||
        !document.querySelector('link[rel="stylesheet"]')
      )
        return "render";
      const first = spec.layout === "task-first" ? 0 : 1;
      if (
        !panels[first].contains(save) ||
        panels[1 - first].querySelector("h2")?.textContent !== spec.secondary
      )
        return "render";
      if (state === "empty" && save.textContent !== spec.primary)
        return "render";
      const [a, b] = panels.map(box);
      if (
        innerWidth >= spec.breakpoint
          ? b.left < a.right || Math.abs(b.top - a.top) > 1
          : b.top < a.bottom
      )
        return "render";
      if (
        css(document.querySelector(".spread")).gap !== "24px" ||
        parseFloat(css(title).fontSize) < 32 ||
        css(document.querySelector("h2")).fontSize !== "24px" ||
        css(document.body).fontSize !== "16px"
      )
        return "render";
      const lum = (c) =>
        c
          .match(/[0-9.]+/g)
          .slice(0, 3)
          .map((x) => +x / 255)
          .reduce(
            (v, x, i) =>
              v +
              [0.2126, 0.7152, 0.0722][i] *
                (x <= 0.04045 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4),
            0,
          );
      const ratio = (x, y) =>
        (Math.max(lum(x), lum(y)) + 0.05) / (Math.min(lum(x), lum(y)) + 0.05);
      function background(e) {
        while (e) {
          let c = css(e).backgroundColor;
          if (c !== "rgba(0, 0, 0, 0)") return c;
          e = e.parentElement;
        }
        return "rgb(255,255,255)";
      }
      if (
        css(document.body).color !== "rgb(20, 33, 61)" ||
        css(save).backgroundColor !== "rgb(67, 56, 202)" ||
        css(save).color !== "rgb(255, 255, 255)"
      )
        return "contrast";
      for (const e of document.querySelectorAll("body *")) {
        const s = css(e),
          r = box(e);
        if (s.animationName !== "none" || s.transitionDuration !== "0s")
          return "motion";
        if (e.matches("button,input,textarea")) {
          if (
            r.width < 44 ||
            r.height < 44 ||
            r.left < 0 ||
            r.right > innerWidth + 1 ||
            s.visibility !== "visible" ||
            +s.opacity === 0 ||
            (e.matches("button") &&
              (e.scrollWidth > e.clientWidth + 1 ||
                e.scrollHeight > e.clientHeight + 1))
          )
            return "clip";
          if (
            e.matches("input,textarea") &&
            ratio(s.borderTopColor, background(e)) < 3
          )
            return "contrast";
          if (!e.labels?.length && !e.textContent.trim() && !e.ariaLabel)
            return "render";
        }
        if (
          [...e.childNodes].some(
            (n) => n.nodeType === 3 && n.textContent.trim(),
          ) &&
          ratio(s.color, background(e)) <
            (parseFloat(s.fontSize) >= 24 ? 3 : 4.5)
        )
          return "contrast";
      }
      if (document.documentElement.scrollWidth > innerWidth) return "clip";
      if (!matchMedia("(prefers-reduced-motion: reduce)").matches)
        return "motion";
      return "";
    },
    { spec, width, state },
  );
  if (fault) throw Error(fault);
}
// Compare the approved sketch and app as separate surfaces. Browser-native
// fields and extra controls can differ, but the approved task order, headings,
// action, feedback and responsive split must survive the implementation.
async function hierarchy(root) {
  return root.evaluate((el) => {
    const sections = [...el.querySelectorAll("section")];
    const main = el.querySelector(".save,.primary");
    const titles = [...el.querySelectorAll("h1,h2,h3")];
    return {
      title: titles[0]?.textContent,
      summary: sections.find((s) => !s.contains(main))?.querySelector("h2,h3")
        ?.textContent,
      first: sections[0]?.contains(main),
      columns:
        sections.length === 2 &&
        Math.abs(
          sections[0].getBoundingClientRect().top -
            sections[1].getBoundingClientRect().top,
        ) < 1,
      alert: !!el.querySelector('[role="alert"]'),
      busy: main?.ariaDisabled === "true" || main?.disabled,
      action: main?.textContent,
      ink: getComputedStyle(titles[0]).color,
      label: getComputedStyle(main).color,
    };
  });
}
async function capture(name) {
  state = name;
  await inspect();
  const [base, current] = await Promise.all([
    hierarchy(ref),
    hierarchy(page.locator("body")),
  ]);
  for (const k of [
    "title",
    "summary",
    "first",
    "columns",
    "alert",
    "busy",
    "ink",
    "label",
  ])
    ensure(base[k] === current[k]);
  if (state === "empty") ensure(base.action === current.action);
  if (state === "retry") await assertFocus();
  const shots = async () =>
    Promise.all([
      ref.screenshot({ animations: "disabled", caret: "hide" }),
      page.screenshot({
        fullPage: true,
        animations: "disabled",
        caret: "hide",
      }),
    ]);
  // Compare decoded pixels rather than PNG compression or metadata. Native
  // control antialiasing may vary on at most 0.05 percent of the image.
  const stable = async (a, b) => {
    if (hash(a) === hash(b)) return true;
    const diff = await sketch.evaluate(
      async (pair) => {
        const images = await Promise.all(
          pair.map((s) =>
            createImageBitmap(
              new Blob([Uint8Array.from(atob(s), (c) => c.charCodeAt(0))], {
                type: "image/png",
              }),
            ),
          ),
        );
        const [l, r] = images,
          w = l.width,
          h = l.height;
        if (w !== r.width || h !== r.height) return 1;
        const canvas = new OffscreenCanvas(w, h).getContext("2d", {
          willReadFrequently: true,
        });
        const [x, y] = images.map((im) => {
          canvas.clearRect(0, 0, w, h);
          canvas.drawImage(im, 0, 0);
          return new Uint32Array(canvas.getImageData(0, 0, w, h).data.buffer);
        });
        return x.reduce((n, p, i) => n + Number(p !== y[i]), 0) / x.length;
      },
      [a.toString("base64"), b.toString("base64")],
    );
    return diff <= 0.0005;
  };
  const [left, right] = await shots();
  const repeat = await shots();
  ensure((await stable(left, repeat[0])) && (await stable(right, repeat[1])));
  frames.push([width, state, hash(left), hash(right)]);
  heap = Math.max(
    heap,
    Math.ceil((await chrome.send("Runtime.getHeapUsage")).usedSize),
  );
}
// Emulate user styles in a temporary inspector sheet, leaving the app and
// its content policy intact. Discard each test override before capture.
async function stylesheet(content) {
  await chrome.send("DOM.enable");
  await chrome.send("CSS.enable");
  const { frameTree } = await chrome.send("Page.getFrameTree");
  const { styleSheetId } = await chrome.send("CSS.createStyleSheet", {
    frameId: frameTree.frame.id,
  });
  const set = (text) =>
    chrome.send("CSS.setStyleSheetText", { styleSheetId, text });
  await set(content);
  return () => set("");
}
async function probe(name, css) {
  const style = await stylesheet(css);
  try {
    await inspect();
    faults[name] = "missed";
  } catch (e) {
    faults[name] = e.message;
  }
  await style();
}
try {
  await sketch.clock.install();
  await sketch.clock.pauseAt(new Date(Date.now() + 5000));
  await sketch.evaluate(
    ({ spec, amount }) =>
      (window.subject = {
        spec,
        settings: { amount },
        excluded: [],
        objection: {},
        version: 1,
      }),
    { spec, amount },
  );
  await sketch.addScriptTag({ content: reference.outputFiles[0].text });
  await visible(refSave);
  const start = performance.now();
  // Keep dates consistent throughout a capture even across UTC midnight.
  await page.clock.setFixedTime(
    new Date(new Date().toISOString().slice(0, 10) + "T12:00:00Z"),
  );
  await page.goto(url);
  await page.waitForFunction(() =>
    document.querySelector(".primary")?.matches(":enabled"),
  );
  startup = Math.max(1, Math.ceil(performance.now() - start));
  ensure(Object.keys(assets).every((p) => loaded.has(p)));
  ensure(
    (await refSave.innerText()) === spec.primary &&
      (await ref.locator("h2").innerText()) === spec.title,
  );
  ensure(
    (await refSave.evaluate((el) => getComputedStyle(el).backgroundColor)) ===
      (await save.evaluate((el) => getComputedStyle(el).backgroundColor)),
    "contrast",
  );
  if (probes) {
    for (const [name, css] of Object.entries({
      contrast: ".primary{color:#4338ca!important}",
      motion: "button{transition:opacity 1s!important}",
      clip: ".primary{width:38px!important;overflow:hidden}",
      hidden: ".primary{display:none!important}",
      scroll: "body{width:200vw!important}",
      spacing: ".spread{gap:1px!important}",
      css: ".spread{display:block!important;gap:0!important}",
    }))
      await probe(name, css);
  }
  await capture("empty");
  await page.setViewportSize({ width: 320, height: 800 });
  await inspect();
  const large = await stylesheet(
    "body,button,input,textarea,label,small{font-size:32px!important} h2{font-size:48px!important} h1{font-size:64px!important}",
  );
  ensure(
    await page.evaluate(
      () =>
        document.documentElement.scrollWidth <= 320 &&
        [...document.querySelectorAll("button")].every(
          (b) => b.scrollWidth <= b.clientWidth + 1,
        ),
    ),
    "clip",
  );
  await large();
  await page.setViewportSize({ width, height });
  const text = page.locator(
    journal ? "textarea" : 'input[placeholder="Lunch"]',
  );
  if (!journal) await page.locator('input[placeholder="0.00"]').fill("10.00");
  await text.fill("Lunch");
  await page.keyboard.press("Tab");
  if (!journal) await page.keyboard.press("Tab");
  await assertFocus();
  await click(sketch.getByRole("button", { name: "Simulate save error" }));
  await click(refSave);
  await page.keyboard.press("Enter");
  state = "error";
  await visible(page.getByRole("alert"));
  await visible(sketch.getByRole("alert"));
  ensure((await text.inputValue()) === "Lunch", "save");
  await assertFocus();
  await capture("error");
  await page.keyboard.press("Shift+Tab");
  ensure(
    await page.evaluate(() =>
      document.activeElement?.matches("input,textarea"),
    ),
    "focus",
  );
  await page.keyboard.press("Tab");
  await capture("retry");
  pending = true;
  await click(refSave);
  await page.keyboard.press("Enter");
  state = "pending";
  await page.waitForFunction(
    () => document.querySelector(".primary").ariaDisabled === "true",
  );
  await capture("pending");
  const t = performance.now();
  release();
  await sketch.clock.fastForward(220);
  await visible(
    page
      .getByRole("status")
      .filter({ hasText: journal ? "Saved" : "Item added" }),
  );
  response = Math.ceil(performance.now() - t);
  await assertFocus();
  await capture("success");
  state = "populated";
  await page.reload();
  await visible(
    page
      .locator("span")
      .filter({ hasText: /^Lunch$/ })
      .first(),
  );
  if (!journal)
    ensure((await page.locator("strong").innerText()) === "10.00", "aggregate");
  await click(sketch.getByRole("button", { name: "Simulate reload" }));
  await capture("populated");
  await text.fill("Walk ".repeat(16));
  await sketch.locator("input").first().fill("W".repeat(80));
  for (const field of [text, sketch.locator("input").first()])
    await field.evaluate((el) => {
      el.blur();
      el.scrollLeft = 0;
      el.scrollTop = 0;
    });
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("long-content");
  if (tags) {
    await page.getByLabel("Tag (optional)").fill("Walk");
    await page.keyboard.press("Tab");
    await text.fill("Lunch");
    await save.click();
    await visible(page.getByRole("button", { name: "#Walk (1)" }));
    await page.reload();
    await page.getByRole("button", { name: "#Walk (1)" }).click();
    await visible(page.getByText("Showing 1 of 1 days"));
    await page.getByRole("button", { name: "All days (1)" }).click();
    await inspect();
  } else if (journal)
    ensure((await page.getByLabel("Tag (optional)").count()) === 0);
} catch (e) {
  failure = ["clip", "focus", "motion", "contrast", "aggregate"].includes(
    e.message,
  )
    ? e.message
    : ["error", "pending"].includes(state)
      ? "save"
      : "render";
} finally {
  release();
  console.log(
    JSON.stringify({
      frames,
      failure,
      at: failure === "pass" ? [] : [width, state],
      environment: hash(
        browser.version() +
          hash(reference.outputFiles[0].contents) +
          "UTC/en-US/1/system-ui",
      ),
      startup,
      response,
      heap,
      faults,
    }),
  );
  await browser.close();
}
