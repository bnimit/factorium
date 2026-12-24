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
  draft = null;
  context = null;
  el("journal").replaceChildren();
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
        507: "Draft limit reached. Export before starting a new draft or deleting an older one.",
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
  if (r.comparison) {
    const report = r.comparison;
    add(
      panel,
      "small",
      "Local comparison only · " +
        (report.blocked
          ? "blocked · " + report.blocked
          : report.model + " · " + money(report.maximum)) +
        " · no change to the approved route",
    );
  }
  if (r.scope)
    add(
      panel,
      "p",
      "Simulated permission · intake only, up to three calls including two follow-ups with the same selected words. Maximum " +
        money(r.scope.max_micros) +
        ". Allowed answer fields · " +
        r.scope.fields.join(", ") +
        ". Expires with either identity within five minutes.",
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
  if (r.book && r.candidate)
    add(
      card,
      "small",
      "Refresh to review in the editor. Save other edits first.",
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
  if (r.book)
    add(
      card,
      "p",
      r.agent + " · " + r.book.slice(0, 8) + " · revision " + r.revision,
    );
  if (r.candidate && !r.book) {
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
async function load(poll = false) {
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
  if (!poll || !d.enabled) await editor(d);
  if (!session) return;
  el("workspace").hidden = false;
  if (d.items.some((i) => ["queued", "sending"].includes(i.state)))
    refresh = setTimeout(() => run(() => load(true)), 700);
}
for (const id of ["note", "vendor"])
  el(id).oninput = () => el("preview").replaceChildren();
el("prepare").onclick = () => run(prepare);
el("refresh").onclick = () => run(load);
// Keep private working text in memory only. Server snapshots contain saved choices.
let draft, context;
const book = (op, fields = {}) =>
  api({
    action: "book",
    command: {
      op,
      ...(draft ? { id: draft.id, revision: draft.revision } : {}),
      ...fields,
    },
  });
function button(panel, label, fn, primary = false) {
  const b = add(panel, "button", label, primary ? "primary" : "");
  b.type = "button";
  b.onclick = () => run(fn);
  return b;
}
function input(panel, label, value = "", rows = 2) {
  const l = add(panel, "label", label);
  const f = add(l, "textarea", "");
  f.rows = rows;
  f.value = value;
  f.autocomplete = "off";
  f.spellcheck = false;
  return f;
}
function fold(panel, title) {
  const box = add(panel, "details", "");
  add(box, "summary", title);
  return box;
}
async function change(op, fields) {
  const saved = await book(op, fields);
  if (!session) return;
  draft = saved.id ? saved : null;
  await load();
}
async function editor(data) {
  context = data;
  const panel = el("journal");
  panel.replaceChildren();
  if (data.role === "reviewer" && data.enabled) return reviews(panel);
  if (data.role !== "operator") return;
  if (draft) {
    const latest = await book("read");
    if (!session) return;
    draft = latest;
  }
  const drafts = await book("index");
  const requested = new URLSearchParams(location.search).get("product");
  if (requested && !draft && drafts.some((x) => x.id === requested)) {
    draft = await book("read", { id: requested });
    window.history.replaceState(null, "", "/discovery");
  }
  if (!session) return;
  add(
    panel,
    "h2",
    draft ? "Your idea · revision " + draft.revision : "Start privately",
  );
  add(
    panel,
    "p",
    "Use fictional text only. Saved on this project server for 30 days after each save. Temporary suggestions expire within 24 hours. Saving is free.",
  );
  if (drafts.length) {
    const nav = fold(panel, "Saved ideas (" + drafts.length + ")");
    for (const d of drafts)
      button(
        nav,
        d.id.slice(0, 8) +
          " · v" +
          d.revision +
          " · " +
          new Date(d.saved).toLocaleString(),
        () => change("read", { id: d.id }),
      );
  }
  if (!draft) {
    const raw = input(panel, "What do you want to make?", "", 4);
    button(
      panel,
      "Save private idea",
      () => change("create", { note: raw.value }),
      true,
    );
    return;
  }
  const d = draft;
  add(
    panel,
    "small",
    "Private · " +
      d.id.slice(0, 8) +
      " · Expires " +
      new Date(d.expires * 1000).toLocaleString(),
  );
  if (d.expired) {
    add(
      panel,
      "p",
      "Evidence expired. Remove the source set to continue with a fresh assessment.",
    );
    button(panel, "Clear expired evidence", () =>
      change("sources", { cards: [] }),
    );
    button(panel, "Delete expired draft", () => change("delete", {}));
    return;
  }
  add(panel, "h3", "You said");
  add(panel, "p", d.note);
  for (const [key, value] of Object.entries(d.answers))
    add(panel, "p", key + " · " + value);
  const goal = input(
    panel,
    "Your understanding · who, when, outcome and constraints",
    d.goal,
  );
  const excluded = input(panel, "Leave out", d.excluded);
  const save = (confirmed, reset = false) =>
    change("edit", {
      goal: goal.value,
      excluded: excluded.value,
      confirmed,
      reset,
    });
  button(panel, "Work manually · Save changes", () => save(false));
  button(panel, "Confirm understanding", () => save(true));
  button(panel, "Correct and clear answers", () => save(false, true));
  add(
    panel,
    "small",
    "Corrections retire earlier suggestions and approvals. Save edits before refreshing.",
  );
  const results = data.items.filter(
    (r) => r.book === d.id && r.revision === d.revision,
  );
  for (const r of results.filter((r) => r.candidate && r.agent === "intake")) {
    const c = r.candidate,
      box = add(panel, "article", "", "intake");
    add(
      box,
      "h3",
      "Suggested · " + (data.simulation ? "scripted example" : "AI"),
    );
    add(box, "p", c.understanding);
    if (c.grounded) add(box, "blockquote", "Selected passage · " + c.quote);
    else add(box, "p", "Unverified suggestion. No matching quote.");
    button(box, "Copy suggestion to editor", async () => {
      goal.value = c.understanding;
    });
    button(box, "None of these", async () => {
      await api({ action: "withdraw", digest: r.digest });
      await load();
    });
    for (const k of [
      "capabilities",
      "exclusions",
      "alternatives",
      "unknowns",
      "conflicts",
      "change",
      "complexity",
      "routing",
    ])
      add(box, "p", k + " · " + c[k]);
    if (!c.questions.length)
      add(
        box,
        "p",
        "No more questions. Review the open issues and confirm your understanding.",
      );
    const fields = {};
    for (const q of c.questions) {
      add(box, "strong", q.kind + " · " + q.question);
      add(box, "p", q.why + " · Affects " + q.decision);
      add(
        box,
        "p",
        "Suggestion · " +
          q.recommendation +
          " · " +
          q.consequence +
          " · Alternatives · " +
          q.alternatives,
      );
      const answer = input(box, "Your answer · " + q.field);
      fields[q.field] = answer;
      for (const option of ["Unsure", "None of these"])
        button(box, option, async () => {
          answer.value = option;
        });
    }
    if (c.questions.length)
      button(
        box,
        "Save answers privately",
        () =>
          change("answer", {
            source: r.digest,
            answers: Object.fromEntries(
              Object.entries(fields)
                .filter(([, f]) => f.value.trim())
                .map(([k, f]) => [k, f.value]),
            ),
          }),
        true,
      );
  }
  if (d.grant)
    button(panel, "End session", async () => {
      await api({ action: "withdraw", digest: d.grant });
      await load();
    });
  if (data.enabled && !d.confirmed) {
    const box = add(panel, "article", "", "intake");
    const text = input(
      box,
      "Selected words for AI · only these words and saved answers will be shared",
    );
    button(box, "Use original wording", async () => {
      text.value = d.note;
      text.dispatchEvent(new Event("input"));
    });
    const vendor = add(add(box, "label", "AI provider"), "select", "");
    for (const name of data.providers) add(vendor, "option", name);
    const mode = add(add(box, "label", "Approval"), "select", "");
    add(mode, "option", "Review each request").value = "exact";
    if (data.sessions && (d.grant || !d.round))
      add(
        mode,
        "option",
        d.grant
          ? "Continue approved simulation"
          : "Simulate one approval for up to three calls",
      ).value = "session";
    const preview = add(box, "div", "");
    box.oninput = () => preview.replaceChildren();
    button(
      box,
      "Ask AI to understand this idea",
      () => guided(preview, "intake", vendor.value, text.value, mode.value),
      true,
    );
  }
  if (d.confirmed)
    add(panel, "strong", "Understanding confirmed · review evidence next");
  if (d.confirmed && (d.definition || d.definition_input))
    button(panel, "Download planning copy", async () => {
      const packet = await book("planning_export");
      if (!session) return;
      const a = document.createElement("a");
      a.href = URL.createObjectURL(
        new Blob([JSON.stringify(packet, null, 2)], {
          type: "application/json",
        }),
      );
      a.download = "plan-v" + packet.revision + ".json";
      a.click();
      setTimeout(() => URL.revokeObjectURL(a.href), 5000);
    });
  if (d.confirmed) research(panel, d, data, results);
  if (d.reports) releaseEditor(panel, d, data, results);
  if (d.brief) handoff(panel, d, data);
  const status = await book("activity");
  if (!session) return;
  const ops = fold(
    panel,
    "Workflow · " +
      status.requests +
      "/8 calls · " +
      status.approvals +
      " approvals · " +
      money(status.charged) +
      " charged · " +
      money(status.held) +
      " held",
  );
  add(
    ops,
    "p",
    "Current inputs · revision " +
      d.revision +
      ". Earlier receipts remain in history. Unused roles have no measured result.",
  );
  add(
    ops,
    "p",
    "Outstanding · " +
      (status.blocked?.join(", ") || "Check evidence and next owner"),
  );
  for (const n of status.nodes) {
    const row = fold(
      ops,
      (n.label || n.key) + " · " + n.state + " · " + n.producer,
    );
    add(
      row,
      "p",
      "After " +
        (n.after.join(", ") || "admission") +
        " · Next owner · " +
        n.next,
    );
    for (const call of n.calls) add(row, "pre", JSON.stringify(call, null, 2));
  }
  const history = fold(panel, "Revision history");
  button(history, "Show saved versions", async () => {
    const rows = await book("history");
    if (session) add(history, "pre", JSON.stringify(rows, null, 2));
  });
  button(panel, "New idea", async () => {
    draft = null;
    await load();
  });
  button(panel, "Delete private idea", async () => {
    if (
      confirm(
        "Delete saved revisions and remove suggestions? Previous downloads and provider copies cannot be recalled.",
      )
    )
      await change("delete", {});
  });
}
function choice(panel, label, names) {
  const select = add(add(panel, "label", label), "select", "");
  for (const name of names) add(select, "option", name);
  return select;
}
function tick(panel, label) {
  const l = add(panel, "label", label);
  const checkbox = add(l, "input", "");
  checkbox.type = "checkbox";
  l.prepend(checkbox);
  return checkbox;
}
async function reviews(panel) {
  const rows = await book("reviews");
  if (!session) return;
  for (const r of rows) {
    const card = add(panel, "article", "", "intake");
    add(card, "h2", "Product decision · revision " + r.revision);
    add(
      card,
      "p",
      (r.personal ? "Personal" : "Commercial") +
        " · " +
        (r.critical ? "Critical risk" : "Check risk") +
        " · " +
        (r.blockers.join(", ") || "Verify evidence independently"),
    );
    add(card, "pre", r.brief);
    add(card, "pre", JSON.stringify(r.review, null, 2));
    const decision = choice(card, "Decision", [
      "investigate",
      "keep",
      "stop",
      "experiment",
      "fund",
    ]);
    const fields = {};
    for (const k of ["reason", "challenge", "owner"])
      fields[k] = input(card, k);
    add(
      card,
      "p",
      "Challenge a material assumption or explain why none remains. Use role names and fictional evidence only. Funding concerns further definition only.",
    );
    const checks = {};
    for (const [k, text] of Object.entries({
      rights: "Safety, access and rights checked",
      supported: "Claims, opposition and planned checks independently verified",
      costed: "Costs and responsible owners confirmed",
      low_risk: "Low risk · no additional approvals needed",
    }))
      checks[k] = tick(card, text);
    const trial = fold(
      card,
      "Limited experiment · fictional data only, $0, seven days",
    );
    for (const k of ["uncertainty", "method", "pass", "stop"])
      fields[k] = input(trial, k);
    button(
      card,
      "Record decision",
      async () => {
        await book("decide", {
          id: r.id,
          revision: r.revision,
          digest: r.review.digest,
          decision: decision.value,
          cap: 0,
          end: Math.floor(Date.now() / 1000) + 604800,
          ...Object.fromEntries(
            Object.entries(fields).map(([k, v]) => [k, v.value]),
          ),
          ...Object.fromEntries(
            Object.entries(checks).map(([k, v]) => [k, v.checked]),
          ),
        });
        await load();
      },
      true,
    );
  }
}
function handoff(panel, d, data) {
  add(panel, "h3", "Review and handoff");
  add(
    panel,
    "p",
    "Check the brief and comparison for personal information before sharing. Source cards and private answers stay here. Copies already shared cannot be recalled.",
  );
  if (d.review) {
    add(
      panel,
      "p",
      "Recorded state · " +
        d.review.decision +
        " · valid at most until " +
        new Date(d.review.until * 1000).toLocaleString(),
    );
    add(panel, "pre", JSON.stringify(d.review, null, 2));
    button(panel, "Withdraw review", () => change("revoke", {}));
  }
  if (data.enabled && d.review?.decision !== "pending") {
    const response = d.feedback
      ? input(panel, "Respond to the challenge · " + d.feedback)
      : null;
    const consent = tick(
      panel,
      "Share the saved brief, blockers and response with the independent reviewer for up to 48 hours.",
    );
    button(
      panel,
      "Submit for product review",
      () =>
        change("share", {
          response: response?.value || "",
          consent: consent.checked,
        }),
      true,
    );
  }
  button(panel, "Download planning package", async () => {
    const packet = await book("export");
    if (!session) return;
    const a = document.createElement("a");
    a.href = URL.createObjectURL(
      new Blob([JSON.stringify(packet)], { type: "application/json" }),
    );
    a.download = "discovery-v" + d.revision + ".json";
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 5000);
  });
  const checksum = input(
    panel,
    "Check a previously verified package checksum against this saved version",
    "",
    1,
  );
  button(panel, "Check current status", async () => {
    await book("verify", { checksum: checksum.value.trim() });
    if (session)
      add(panel, "p", "Current match · planning only. No build authority.");
  });
}
function releaseEditor(panel, d, data, results) {
  add(panel, "h3", "Define your smallest release");
  const proposal = d.definition?.spec || d.definition_input;
  const s =
    d.scope ||
    (proposal
      ? {
          ...proposal,
          access: proposal.accessibility,
          critical: !!proposal.critical,
        }
      : {});
  if (proposal && !d.scope)
    add(
      panel,
      "p",
      "Draft steps copied for review. Check every field before sharing.",
    );
  if (d.brief) {
    add(
      panel,
      "p",
      "Definition blockers · " +
        (d.blockers.join(", ") || "Independent decision required"),
    );
    add(fold(panel, "Trace goals to proposed checks"), "pre", d.brief);
  }
  if (data.enabled) {
    const vendor = choice(panel, "Product advisor", data.providers);
    const preview = add(panel, "div", "");
    vendor.oninput = () => preview.replaceChildren();
    button(panel, "Compare release options with AI", () =>
      guided(preview, "product", vendor.value, d.goal),
    );
  }
  const candidate = results.find(
    (x) => x.agent === "product" && x.candidate,
  )?.candidate;
  if (candidate) {
    add(
      panel,
      "p",
      data.simulation ? "Scripted example" : "Unconfirmed proposal",
    );
    add(panel, "pre", JSON.stringify(candidate, null, 2));
  }
  const personal = tick(panel, "Personal tool · no commercial demand claim");
  personal.checked = !!s.personal;
  const critical = tick(panel, "Open critical issue · blocks funding");
  critical.checked = s.critical ?? true;
  const fields = {};
  for (const [k, name] of Object.entries({
    recommendation: "Why build, investigate or stop?",
    alternative: "No-change option",
    tradeoff: "Rank options by value, uncertainty and effort",
    counter: "Strongest objection",
    experiment: "Cheapest disproof",
    stop: "When to stop",
    estimates: "Cost range and assumptions or Unknown",
    owner: "Responsible owner",
    platform: "Platform",
    access: "Accessibility needs",
    data: "Data handling",
    risk: "Operational risk",
    metric: "Performance target",
    unit: "Unit",
    condition: "Measurement conditions",
    method: "Measurement method",
    objections: "Unresolved decisions for review",
  }))
    fields[k] = input(panel, name, s[k] || "", 1);
  if (candidate)
    button(panel, "Copy comparison for editing", async () => {
      for (const k of Object.keys(fields))
        if (candidate[k]) fields[k].value = candidate[k];
    });
  add(panel, "h3", "Ordered steps · proposed checks");
  add(
    panel,
    "p",
    "Use short unique IDs. Each dependency must refer to an earlier included step. Moving a step out of the release removes its checks on save.",
  );
  const rows = [];
  function step(item = {}) {
    const group = add(steps, "fieldset", "");
    add(group, "legend", "Capability");
    const fields = {};
    for (const k of ["id", "action", "benefit"])
      fields[k] = input(group, k, item[k] || "", 1);
    const priority = choice(group, "Priority", ["first", "later", "excluded"]);
    priority.value = item.priority || "first";
    const tests = add(group, "div", "");
    const depends = input(
      tests,
      "Depends on · comma separated IDs",
      item.depends?.join(", ") || "",
      1,
    );
    for (const k of ["success", "failure", "recovery"])
      fields[k] = input(tests, k, item[k] || "", 1);
    priority.onchange = () => (tests.hidden = priority.value !== "first");
    priority.onchange();
    button(group, "Remove step", async () => group.remove());
    rows.push(() =>
      group.isConnected
        ? {
            ...Object.fromEntries(
              Object.entries(fields).map(([k, f]) => [
                k,
                tests.contains(f) && tests.hidden ? "" : f.value,
              ]),
            ),
            priority: priority.value,
            depends: tests.hidden
              ? []
              : depends.value
                  .split(",")
                  .map((x) => x.trim())
                  .filter(Boolean),
          }
        : null,
    );
  }
  const steps = add(panel, "div", "");
  for (const item of s.items || [{}]) step(item);
  button(panel, "Add step", async () => step());
  button(
    panel,
    "Save proposed release",
    () =>
      change("scope", {
        scope: {
          ...Object.fromEntries(
            Object.entries(fields).map(([k, f]) => [k, f.value]),
          ),
          personal: personal.checked,
          critical: critical.checked,
          items: rows.map((fn) => fn()).filter(Boolean),
        },
      }),
    true,
  );
}
function research(panel, d, data, results) {
  const roles = ["market", "research", "feasibility"];
  const box = fold(
    panel,
    "Evidence · " + (d.cards?.length || 0) + " selected excerpts",
  );
  add(
    box,
    "p",
    "Use fictional, permitted excerpts. Changing evidence retires previous revisions, suggestions and approvals. No search or interviews are performed.",
  );
  const cards = d.cards || [];
  const clean = cards.map(({ id, provenance, ...card }) => card);
  cards.forEach((card, i) => {
    add(
      box,
      "p",
      card.branch +
        " · " +
        card.source +
        " · " +
        card.kind +
        " · " +
        card.id +
        " · " +
        new Date(card.expires * 1000).toLocaleString(),
    );
    add(box, "blockquote", card.excerpt);
    button(box, "Withdraw excerpt", () =>
      change("sources", { cards: clean.filter((_, j) => j !== i) }),
    );
  });
  const role = choice(box, "Grant to one role", roles),
    kind = choice(box, "Evidence type", [
      "workaround",
      "report",
      "observation",
      "measurement",
      "price",
      "opposing",
    ]),
    source = input(box, "Source name"),
    excerpt = input(box, "Exact excerpt"),
    days = choice(box, "Permission in days", ["1", "7", "14"]),
    allow = tick(box, "I may use this fictional excerpt for this assessment.");
  button(box, "Save excerpt", () =>
    change("sources", {
      cards: [
        ...clean,
        {
          branch: role.value,
          kind: kind.value,
          source: source.value,
          excerpt: excerpt.value,
          expires: Math.floor(Date.now() / 1000) + 86400 * Number(days.value),
          allowed: allow.checked,
        },
      ],
    }),
  );
  add(panel, "h3", "Compare the evidence");
  add(
    panel,
    "p",
    "Check each claim yourself. A quote can be accurate and still miss the point. State unknowns and how to resolve them. One observation cannot establish market demand.",
  );
  const drafts = {};
  for (const k of roles) {
    const pane = fold(
      panel,
      {
        market: "Market · alternatives and existing workarounds",
        research: "Research · reported need vs observed behavior",
        feasibility: "Feasibility · risks and measurable spike",
      }[k],
    );
    const options = cards
      .filter((x) => x.branch === k)
      .map((x) => [x.id, tick(pane, x.source + " · " + x.excerpt)]);
    if (data.enabled) {
      const vendor = choice(pane, "Provider", data.providers);
      const preview = add(pane, "div", "");
      pane.oninput = () => preview.replaceChildren();
      button(pane, "Preview " + k + " request", () =>
        guided(preview, k, vendor.value, d.goal, "exact", {
          refs: options.filter(([, f]) => f.checked).map(([id]) => id),
        }),
      );
    }
    const candidate = results.find(
      (r) => r.agent === k && r.candidate,
    )?.candidate;
    if (candidate) {
      add(
        pane,
        "p",
        data.simulation
          ? "Scripted example · unverified"
          : "AI proposal · unverified",
      );
      add(pane, "pre", JSON.stringify(candidate, null, 2));
    }
    drafts[k] = {};
    for (const key of [
      "claim",
      "opposition",
      "limitation",
      "method",
      "reference",
      "quote",
    ])
      drafts[k][key] = input(
        pane,
        key +
          ({
            reference: " · excerpt ID or blank",
            quote: " · exact passage or blank",
          }[key] || ""),
        d.reports?.[k][key] || "",
      );
    if (candidate)
      button(pane, "Copy proposal for correction", async () => {
        for (const [key, f] of Object.entries(drafts[k]))
          f.value = candidate[key];
      });
  }
  button(
    panel,
    "Confirm three assessments",
    () =>
      change("join", {
        reports: Object.fromEntries(
          roles.map((k) => [
            k,
            Object.fromEntries(
              Object.entries(drafts[k]).map(([key, f]) => [key, f.value]),
            ),
          ]),
        ),
      }),
    true,
  );
}
async function guided(panel, task, provider, text, mode = "exact", extra = {}) {
  const fields = {
    key: crypto.randomUUID(),
    task,
    provider,
    text,
    mode,
    grant: mode === "session" ? draft.grant : "",
    ...extra,
  };
  const p = await book("preview", fields);
  if (!session) return;
  panel.replaceChildren();
  details(panel, p);
  add(
    panel,
    "p",
    "Used or pending · " +
      p.used +
      " of 8. I consent to share the displayed fictional input with the reviewer and selected provider under these limits.",
  );
  button(
    panel,
    fields.grant
      ? "Send within approved limits"
      : "Consent and request approval",
    async () => {
      await book("send", { ...fields, consent: true, digest: p.digest });
      await load();
    },
    true,
  );
}
window.addEventListener("pagehide", clear);
run(load);
