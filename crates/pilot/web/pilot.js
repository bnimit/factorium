const el = (id) => document.getElementById(id);
const money = (n) => "$" + (n / 1e6).toFixed(6);
const title = (s) => s[0].toUpperCase() + s.slice(1);
let selected,
  expiry,
  busy = false;
function add(parent, tag, text = "", cls = "") {
  const x = document.createElement(tag);
  x.textContent = text;
  x.className = cls;
  parent.append(x);
  return x;
}
function button(parent, name, fn, cls = "") {
  const btn = add(parent, "button", name, cls);
  btn.onclick = fn;
  return btn;
}
function choose(label, options) {
  const field = add(el("actions"), "label", label);
  const menu = add(field, "select");
  menu.setAttribute("aria-label", label);
  for (const [value, text] of options) add(menu, "option", text).value = value;
  return menu;
}
async function send(cmd) {
  const response = await fetch("/pilot", {
    method: "POST",
    headers: { "Content-Type": "application/json", "X-Factorium": "pilot" },
    body: JSON.stringify(cmd),
    cache: "no-store",
  });
  if (!response.ok)
    throw new Error(
      {
        401: "Sign in again with MFA.",
        403: "Access denied. Check your pilot role.",
        409: "Review blocked. Check the source, policy, remaining budget and review expiry.",
        422: "The assignment exceeds the pilot limits.",
      }[response.status] ||
        "Service unavailable. Check the ledger before retrying.",
    );
  return response.json();
}
async function update(cmd) {
  if (busy) return;
  busy = true;
  document.querySelectorAll("button").forEach((b) => (b.disabled = true));
  el("notice").textContent =
    cmd?.action === "approve"
      ? "Checking the source and reserving spend…"
      : "Refreshing…";
  try {
    if (cmd) {
      const row = await send(cmd);
      selected = row.digest;
    }
    const data = await send({ action: "list" });
    clearTimeout(expiry);
    expiry = setTimeout(
      () => {
        el("workspace").hidden = true;
        el("detail").replaceChildren();
        el("queue").replaceChildren();
        el("notice").textContent = "Session expired. Refresh to sign in again.";
      },
      Math.max(0, data.valid_for * 1000),
    );
    render(data);
    el("workspace").hidden = false;
    el("notice").textContent = "";
  } catch (e) {
    el("workspace").hidden = true;
    el("detail").replaceChildren();
    el("queue").replaceChildren();
    el("notice").textContent = e.message;
  } finally {
    busy = false;
    el("refresh").disabled = false;
  }
}
function state(j, d) {
  if (j.state === "review" && (j.generation !== d.generation || j.expired))
    return "Closed";
  return j.state === "review" ? "In review" : title(j.state);
}
function render(d) {
  el("mode").textContent =
    (d.simulation ? "Simulation" : "Live pilot") +
    " · " +
    (d.enabled ? "Active" : "Stopped");
  el("account").textContent = title(d.role) + " / " + d.actor;
  el("source").textContent = d.repository + " #" + d.issue;
  el("scope").textContent =
    d.project + " / " + (d.share_body ? "Title and body" : "Title only");
  el("budget").textContent = money(d.committed) + " / " + money(d.cap);
  el("meter").max = d.cap;
  el("meter").value = d.committed;
  const actions = el("actions");
  const prior = Array.from(
    actions.querySelectorAll("select"),
    (menu) => menu.value,
  );
  actions.replaceChildren();
  if (d.role === "operator" && d.enabled) {
    const agent = choose("Agent", [
      ["intake", "Intake"],
      ["feasibility", "Feasibility"],
    ]);
    const provider = choose(
      "Provider",
      d.providers.map((t) => [
        t.provider,
        (t.provider === "openai" ? "OpenAI" : "Anthropic") + " / " + t.model,
      ]),
    );
    if (prior[0]) agent.value = prior[0];
    if (d.providers.some((t) => t.provider === prior[1]))
      provider.value = prior[1];
    button(
      actions,
      "Request review",
      () =>
        update({
          action: "request",
          agent: agent.value,
          provider: provider.value,
        }),
      "primary",
    );
  } else if (d.role === "admin") {
    button(
      actions,
      d.enabled ? "Stop" : "Resume",
      () => update({ action: d.enabled ? "stop" : "resume" }),
      "danger",
    );
    add(
      actions,
      "small",
      "Changing this setting closes all pending reviews. Existing sends may finish.",
    );
  }
  const queue = el("queue"),
    detail = el("detail");
  queue.replaceChildren();
  detail.replaceChildren();
  const current = d.jobs.find((j) => j.digest === selected) || d.jobs[0];
  if (!current) {
    add(detail, "h2", "No assignments yet");
    add(detail, "small", "An operator can request a review for this issue.");
    return;
  }
  for (const j of d.jobs) {
    const btn = button(
      queue,
      title(j.agent),
      () => {
        selected = j.digest;
        render(d);
        el("detail").scrollIntoView({ block: "nearest" });
      },
      j.agent,
    );
    btn.setAttribute("aria-pressed", j === current);
    add(
      btn,
      "small",
      j.tariff.model + " · " + state(j, d) + " · " + j.digest.slice(0, 7),
    );
  }
  const j = current;
  detail.className = j.agent;
  const row = add(detail, "div", "", "row");
  add(
    row,
    "h2",
    title(j.agent) +
      " → " +
      (j.tariff.provider === "openai" ? "OpenAI" : "Anthropic"),
  );
  add(row, "span", state(j, d), "state " + j.state);
  add(
    detail,
    "small",
    j.tariff.model +
      " · Maximum " +
      money(j.maximum) +
      " · Requested by " +
      j.requested_by,
  );
  add(detail, "span", "Issue text for model", "label");
  add(detail, "pre", j.evidence);
  add(
    detail,
    "small",
    j.repository + " #" + j.issue + " · " + j.branch + " · " + j.revision,
  );
  if (j.result) {
    for (const [name, text] of Object.entries(j.result.answer)) {
      add(detail, "span", "Model output / " + name, "label");
      add(detail, "pre", text);
    }
    add(
      detail,
      "small",
      money(j.result.micros) +
        " · " +
        j.result.input_tokens +
        " input / " +
        j.result.output_tokens +
        " output tokens · " +
        j.result.message_id,
    );
  } else if (["uncertain", "sending"].includes(j.state))
    add(
      detail,
      "small",
      "Full amount held. Reconcile with the provider before another request.",
    );
  if (j.reviewer) add(detail, "small", "Reviewed by " + j.reviewer);
  const info = add(detail, "details");
  add(info, "summary", "Review record");
  for (const k of ["digest", "request", "policy", "updated"])
    add(info, "code", title(k) + " / " + j[k]);
  if (state(j, d) === "In review") {
    add(detail, "small", "Expires " + new Date(j.expires).toLocaleString());
    if (d.role === "reviewer" && d.enabled) {
      const opts = add(detail, "div", "", "row");
      button(
        opts,
        "Reject",
        () => update({ action: "reject", digest: j.digest }),
        "danger",
      );
      if (d.committed + j.maximum <= d.cap)
        button(
          opts,
          "Approve and send",
          () => update({ action: "approve", digest: j.digest }),
          "primary",
        );
      else add(opts, "small", "Insufficient remaining budget");
    }
  }
}
el("refresh").onclick = () => update();
update();
