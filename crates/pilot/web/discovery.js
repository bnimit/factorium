"use strict";
const el = (id) => document.getElementById(id);
const money = (n) => "$" + (n / 1e6).toFixed(6);
let busy = false,
  expiry,
  refresh,
  session;
function add(parent, tag, text, cls = "") {
  const item = document.createElement(tag);
  item.textContent = text;
  item.className = cls;
  parent.append(item);
  return item;
}
function clear() {
  clearTimeout(refresh);
  session = null;
  el("workspace").hidden = true;
  el("note").value = "";
  for (const id of [
    "preview",
    "items",
    "vendor",
    "account",
    "scope",
    "budget",
    "amounts",
  ])
    el(id).replaceChildren();
}
async function api(body) {
  const response = await fetch("/v1/discoveries", {
    method: "POST",
    headers: { "Content-Type": "application/json", "X-Factorium": "pilot" },
    body: JSON.stringify(body),
    cache: "no-store",
  });
  if (!response.ok) {
    if ([401, 403, 404].includes(response.status)) clear();
    throw Error(
      {
        401: "Sign in again with MFA.",
        403: "Your pilot role cannot perform this action.",
        404: "Discovery unavailable.",
        409: "Check approval expiry, provider key, routing, stop and budget. Refresh before retrying.",
        422: "Remove sensitive details or shorten the selection. The entire request must fit 8 KiB.",
      }[response.status] || "Check the request list before retrying.",
    );
  }
  return response.json();
}
async function run(fn) {
  if (busy) return;
  busy = true;
  el("notice").textContent = "Checking…";
  el("workspace").inert = true;
  try {
    await fn();
    el("notice").textContent = "";
  } catch (error) {
    el("notice").textContent = error.message;
  } finally {
    busy = false;
    el("workspace").inert = false;
  }
}
function details(panel, r) {
  add(
    panel,
    "strong",
    r.tariff.provider +
      " · " +
      r.tariff.model +
      " · maximum " +
      money(r.maximum),
  );
  add(
    panel,
    "small",
    r.selection.mode + " · " + r.selection.class + " · " + r.selection.reason,
  );
  if (r.envelope) {
    const input = r.envelope.input ?? r.envelope.messages[0].content;
    add(panel, "pre", JSON.parse(input).untrusted_note);
    const more = add(panel, "details", "");
    add(more, "summary", "Exact provider request and rates");
    add(
      more,
      "pre",
      JSON.stringify({ request: r.envelope, rates: r.tariff }, null, 2),
    );
  }
}
function action(panel, label, body, primary = false) {
  add(panel, "button", label, primary ? "primary" : "").onclick = () =>
    run(async () => {
      await api(body);
      if (body.action === "submit") {
        el("preview").replaceChildren();
        el("note").value = "";
      }
      await load();
    });
}
async function prepare() {
  const fields = {
    key: crypto.randomUUID(),
    provider: el("vendor").value,
    text: el("note").value,
  };
  const active = session;
  const r = await api({ action: "preview", ...fields });
  if (!session || session !== active) return;
  const panel = el("preview");
  panel.replaceChildren();
  details(panel, r);
  add(
    panel,
    "p",
    "I confirm this is fictional text and consent to share this request with the pilot reviewer and, if approved, the selected provider once. Temporary content expires within 24 hours.",
  );
  action(
    panel,
    "Consent and request review",
    { ...fields, action: "submit", digest: r.digest, consent: true },
    true,
  );
}
function display(parent, r, role) {
  const card = add(parent, "article", "", "intake");
  add(card, "span", r.state, "state " + r.state);
  details(card, r);
  add(
    card,
    "small",
    "Receipt " +
      r.digest.slice(0, 12) +
      (r.charged != null ? " · charged " + money(r.charged) : ""),
  );
  if (r.state === "review")
    add(
      card,
      "p",
      "Review by " +
        new Date(r.expires).toLocaleTimeString() +
        (role === "operator" ? " · Refresh after the reviewer decides." : ""),
    );
  if (role === "reviewer") {
    action(
      card,
      "Approve one request",
      { action: "approve", digest: r.digest },
      true,
    );
    action(card, "Reject", { action: "reject", digest: r.digest });
  }
  if (r.candidate) {
    add(card, "small", "AI suggestion · unconfirmed");
    add(card, "p", r.candidate.understanding);
    add(card, "p", r.candidate.question);
  }
  if (r.state === "uncertain")
    add(
      card,
      "p",
      "Maximum held. Ask the pilot administrator to reconcile usage before trying again.",
    );
  if (r.state === "stale")
    add(
      card,
      "p",
      "The review, budget or access changed. Prepare a fresh request if needed.",
    );
  if (r.state === "failed")
    add(card, "p", "The output could not be used. Known usage was recorded.");
  if (
    role === "operator" &&
    ["review", "queued", "sending", "complete"].includes(r.state)
  ) {
    action(
      card,
      r.state === "complete" ? "Remove result" : "Withdraw request",
      { action: "withdraw", digest: r.digest },
    );
    if (r.state === "sending")
      add(
        card,
        "small",
        "Withdrawal cannot recall text already sent or cancel usage charges.",
      );
  }
}
async function load() {
  clearTimeout(refresh);
  const d = await api({ action: "list" });
  if (!session || session !== d.role) {
    clear();
    session = d.role;
  }
  clearTimeout(expiry);
  expiry = setTimeout(() => {
    clear();
    el("notice").textContent = "Session expired. Refresh to sign in again.";
  }, d.valid_for * 1000);
  el("mode").textContent =
    (d.simulation ? "Simulation" : "Live pilot") +
    " · " +
    (d.enabled ? "Active" : "Disabled");
  el("scope").textContent = d.project + " / Intake analyst";
  el("account").textContent = d.role;
  el("amounts").textContent =
    "Discovery · " +
    money(d.charged) +
    " charged · " +
    money(d.held) +
    " held · " +
    money(d.discovery_cap) +
    " limit";
  el("budget").textContent = money(d.committed) + " / " + money(d.cap);
  el("compose").hidden = d.role !== "operator" || !d.enabled;
  if (!d.enabled) el("preview").replaceChildren();
  if (!el("vendor").options.length)
    for (const name of d.providers) add(el("vendor"), "option", name);
  const list = el("items");
  list.replaceChildren();
  if (!d.items.length)
    add(
      list,
      "p",
      d.role === "reviewer" ? "No pending reviews" : "No requests yet",
    );
  for (const r of d.items) display(list, r, d.role);
  el("workspace").hidden = false;
  if (d.items.some((i) => ["queued", "sending"].includes(i.state)))
    refresh = setTimeout(() => run(load), 700);
}
for (const id of ["note", "vendor"])
  el(id).oninput = () => el("preview").replaceChildren();
el("prepare").onclick = () => run(prepare);
el("refresh").onclick = () => run(load);
window.addEventListener("pagehide", clear);
run(load);
