import { chromium } from "playwright-core";
import assert from "node:assert/strict";
const browser = await chromium.launch({ channel: "chrome" });
const base = "http://127.0.0.1:" + process.env.FACTORIUM_PORT;
const page = await browser.newPage();
page.setDefaultTimeout(9000);
const button = (name) => page.getByRole("button", { name, exact: true });
const headers = { "X-Factorium": "local" };
try {
  const req = page.request;
  const start = async () =>
    (
      await req.post(base + "/v1/github/start", {
        headers,
        data: { link: false },
      })
    ).json();
  const auth = await start();
  const callback = new URL(auth.url).searchParams.get("redirect_uri");
  const state = new URL(auth.url).searchParams.get("state");
  const bad = await req.get(callback + "?state=incorrect&code=ok");
  assert.equal(bad.status(), 403);
  const stolen = await browser.newContext();
  assert.equal(
    (
      await stolen.request.get(callback + "?state=" + state + "&code=ok")
    ).status(),
    403,
  );
  await stolen.close();
  await page.goto(auth.url);
  await page.getByText(/GitHub sign-in failed/).waitFor();
  assert.equal(
    (await req.get(callback + "?state=" + state + "&code=ok")).status(),
    403,
  );
  const user = {
    email: "example@example.test",
    password: "Synthetic login for testing",
  };
  assert.ok(
    (
      await req.post(base + "/v1/accounts/signup", { headers, data: user })
    ).ok(),
  );
  const pending = await (
    await req.post(base + "/v1/github/start", { headers, data: { link: true } })
  ).json();
  await req.post(base + "/v1/accounts/logout", { headers });
  await page.goto(pending.url);
  await page.getByText(/GitHub sign-in failed/).waitFor();
  await req.post(base + "/v1/accounts/login", { headers, data: user });
  await page.goto(base + "/?account=home");
  await button("Link GitHub").click();
  await page.getByText("@example-dev").waitFor();
  await button("Sign out").click();
  await button("Sign in with GitHub").click();
  await page.getByText("Project role · viewer").waitFor();
  const another = await browser.newContext();
  await another.request.post(base + "/v1/accounts/login", {
    headers,
    data: user,
  });
  await button("Unlink GitHub").click();
  await button("Link GitHub").waitFor();
  assert.equal(
    (await another.request.get(base + "/v1/accounts/me")).status(),
    401,
  );
  await another.close();
  console.log(
    "PASS GH1 PKCE, browser binding, one-time state, explicit linking, login and unlink",
  );
} finally {
  await browser.close();
}
