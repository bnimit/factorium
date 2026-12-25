const providerName = (key) =>
  ({ openai: "OpenAI", anthropic: "Anthropic", openrouter: "OpenRouter" })[
    key
  ] ?? key;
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
  el("products").hidden = !d.products;
  el("create").hidden = !d.products || !d.creator;
  el("discovery").hidden = !d.discovery;
  el("settings").hidden = d.role !== "admin";
  el("source").textContent = d.routing.issues
    ? d.repository + " #" + d.issue
    : "Agent tests";
  el("scope").textContent =
    d.project +
    " / " +
    (!d.routing.issues
      ? "Synthetic input"
      : d.share_body
        ? "Title and body"
        : "Title only");
  el("budget").textContent = money(d.committed) + " / " + money(d.cap);
  el("meter").max = d.cap;
  el("meter").value = d.committed;
  const box = el("idea");
  const oldNote = box.querySelector("textarea")?.value;
  box.replaceChildren();
  if (d.engineering && d.role === "operator" && d.enabled) {
    add(box, "h2", "What would you like to change?");
    add(
      box,
      "p",
      "Describe the result in your own words. A reviewer approves sharing the note, issue and selected file before an AI call.",
    );
    const note = add(box, "textarea");
    note.placeholder = "Make negative numbers display as positive distances.";
    note.setAttribute("aria-label", "Your idea");
    note.maxLength = 1500;
    note.value =
      oldNote ||
      (d.simulation ? "Always display distances as positive values" : "");
    if (d.simulation)
      add(
        box,
        "small",
        "Simulation uses one fixed example about distances. Provider answers and GitHub writes are simulated. The tests run locally.",
      );
    requestFor(box, d, "product", "Request a plan", () =>
      note.value.trim() ? { kind: "idea", note: note.value } : null,
    );
  }
  if (d.studio && d.enabled && d.role === "operator") {
    const panel = add(box, "details");
    add(panel, "summary", "Product Studio · Suggest a starting view");
    add(
      panel,
      "p",
      "Paste the Studio request. Only mode and goal go to the provider after independent review. Confirm any suggestion separately in Studio.",
    );
    const input = add(panel, "textarea");
    input.setAttribute("aria-label", "Studio request");
    const agree = add(
      panel,
      "label",
      "I authorize sharing this task type and goal",
    );
    const consent = add(agree, "input");
    consent.type = "checkbox";
    const warning = add(panel, "small");
    requestFor(panel, d, "product", "Request layout review", () => {
      try {
        const { revision, mode, goal } = JSON.parse(input.value);
        if (
          consent.checked &&
          /^[a-f0-9]{64}$/.test(revision) &&
          ["loan", "reserve", "track"].includes(mode) &&
          ["find", "enter", "monitor"].includes(goal)
        )
          return { kind: "studio", revision, mode, goal, consent: true };
      } catch {
        /* Local validation only */
      }
      warning.textContent = "Check the Studio request and confirm sharing.";
      return null;
    });
  }
  const actions = el("actions");
  const prior = Array.from(
    actions.querySelectorAll("select"),
    (menu) => menu.value,
  );
  actions.replaceChildren();
  if (d.role === "operator" && d.enabled) {
    const r = d.routing;
    const source = choose("Source", [
      ...(r.issues ? [["issue", "GitHub issue"]] : []),
      ...(d.engineering ? [["code", "Repository change"]] : []),
      ...(r.agent_tests ? [["test", "Synthetic test"]] : []),
    ]);
    const agent = choose("Agent", []);
    const provider = choose("Provider", []);
    const model = choose("Model", []);
    const request = button(
      actions,
      "Request review",
      () =>
        update({
          action: "request",
          agent: agent.value,
          provider: provider.value,
          model: model.value || null,
          test: source.value === "test",
        }),
      "primary",
    );
    const hint = add(actions, "small");
    function options(menu, items, previous) {
      const before = previous ?? menu.value;
      menu.replaceChildren();
      for (const [id, text] of items) add(menu, "option", text).value = id;
      if (items.some(([id]) => id === before)) menu.value = before;
    }
    function models() {
      const selected = r.agents[agent.value]?.model;
      const vendor = r.agents[agent.value]?.provider;
      return r.models.filter(
        (t) =>
          (!vendor || vendor === t.provider) &&
          (!selected || t.model === selected),
      );
    }
    function info() {
      const item = models().find((m) => m.model === model.value);
      if (!model.value && model.options.length) {
        request.disabled = false;
        hint.textContent =
          "Auto chooses an approved model for this task. Review its cost before sending.";
        return;
      }
      request.disabled = !item;
      hint.textContent = item
        ? "Maximum " + money(item.maximum) + " per request"
        : "No key or model available. Check Settings.";
    }
    function fillModels(prev) {
      const items = models()
        .filter((t) => t.provider === provider.value)
        .map((t) => [t.model, t.model + " · " + t.class]);
      if (items.length && !r.agents[agent.value]?.model)
        items.unshift(["", "Auto · match task"]);
      options(model, items, prev ?? "");
      info();
    }
    function fillProviders(prev, prevModel) {
      const allowed = new Set(models().map((t) => t.provider));
      options(
        provider,
        Object.keys(r.keys)
          .filter(
            (n) => allowed.has(n) && ["mounted", "saved"].includes(r.keys[n]),
          )
          .map((n) => [n, providerName(n)]),
        prev,
      );
      fillModels(prevModel);
    }
    function fillAgents(prev) {
      options(
        agent,
        r.catalog
          .filter(
            (a) =>
              source.value === "test" ||
              (source.value === "code"
                ? a.id === "backend"
                : ["intake", "feasibility"].includes(a.id)),
          )
          .map((a) => [a.id, a.name]),
        prev,
      );
    }
    if (prior[0]) source.value = prior[0];
    fillAgents(prior[1]);
    fillProviders(prior[2], prior[3]);
    source.onchange = () => {
      fillAgents();
      fillProviders();
    };
    agent.onchange = () => fillProviders();
    provider.onchange = () => fillModels();
    model.onchange = info;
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
      providerName(j.tariff.provider) +
        " / " +
        j.tariff.model +
        " · " +
        state(j, d) +
        " · " +
        j.digest.slice(0, 7),
    );
  }
  const j = current;
  detail.className = j.agent;
  const row = add(detail, "div", "", "row");
  add(
    row,
    "h2",
    title(j.agent) +
      (j.test ? " test → " : " → ") +
      providerName(j.tariff.provider),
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
  add(
    detail,
    "span",
    j.intent?.kind === "studio"
      ? "Studio input for model"
      : j.test
        ? "Synthetic test input"
        : "Issue text for model",
    "label",
  );
  if (j.inspection) {
    const content = JSON.parse(j.evidence);
    if (content.untrusted_idea) add(detail, "pre", content.untrusted_idea);
    if (content.proposed_plan)
      add(
        detail,
        "pre",
        content.proposed_plan.criteria + "\\n" + content.operator_answers,
      );
    const disclosure = add(detail, "details");
    add(disclosure, "summary", "Exact input for the provider");
    add(disclosure, "pre", j.evidence);
  } else add(detail, "pre", j.evidence);
  add(
    detail,
    "small",
    j.intent?.kind === "studio"
      ? "Studio revision " +
          j.intent.revision +
          " · Policy generation " +
          j.generation
      : j.test
        ? "Uses the agent prompt and sample text only. No GitHub access."
        : j.repository + " #" + j.issue + " · " + j.branch + " · " + j.revision,
  );
  if (j.selection)
    add(
      detail,
      "small",
      title(j.selection.mode) +
        " · " +
        j.selection.reason +
        " · Target " +
        j.selection.target +
        " · Selected " +
        j.selection.class,
    );
  if (j.comparison) {
    const report = j.comparison;
    add(
      detail,
      "small",
      "Local comparison only · " +
        (report.blocked
          ? "blocked · " + report.blocked
          : report.model + " · " + money(report.maximum)) +
        " · no change to the approved route",
    );
  }
  if (
    j.intent?.kind === "studio" &&
    (j.expired || !d.enabled || j.generation !== d.generation)
  ) {
    add(detail, "p", "Expired suggestion. Request a new review.");
  } else if (j.result) {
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
  if (j.intent?.kind === "idea") {
    if (
      j.result &&
      d.role === "operator" &&
      d.enabled &&
      j.generation === d.generation
    ) {
      const plan = add(detail, "section", "", "engineering");
      add(plan, "h3", "Review the plan");
      add(
        plan,
        "p",
        "Confirm what to build and answer any questions. Request a new plan above if the scope is wrong.",
      );
      const answers = add(plan, "textarea");
      answers.placeholder = "What should we keep or change?";
      answers.maxLength = 1000;
      answers.setAttribute("aria-label", "Plan feedback");
      requestFor(
        plan,
        d,
        "backend",
        "Request code review and generation",
        () =>
          answers.value.trim()
            ? { kind: "build", plan: j.digest, answers: answers.value }
            : null,
      );
    }
  } else if (j.inspection) engineering(detail, j, d);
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
      if (
        d.committed + j.maximum <= d.cap &&
        (d.routing.spent[j.agent] || 0) + j.maximum <=
          (d.routing.agents[j.agent]?.limit ?? d.cap)
      )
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
function requestFor(panel, d, agent, label, task) {
  const r = d.routing,
    choice = r.agents[agent] || {};
  const providers = Object.keys(r.keys).filter(
    (p) =>
      ["mounted", "saved"].includes(r.keys[p]) &&
      (!choice.provider || choice.provider === p) &&
      r.models.some(
        (t) => t.provider === p && (!choice.model || choice.model === t.model),
      ),
  );
  const row = add(panel, "div", "", "row");
  if (!providers.length) {
    add(row, "p", "Ask the administrator to configure a provider in Settings.");
    return;
  }
  const picker = add(row, "select");
  picker.setAttribute(
    "aria-label",
    panel.tagName === "DETAILS" ? "Studio AI service" : agent + " provider",
  );
  for (const p of providers) add(picker, "option", providerName(p)).value = p;
  add(row, "small", choice.model || "Auto · choose a model for this task");
  button(
    row,
    label,
    () => {
      const intent = task();
      if (!intent) {
        panel.querySelector("textarea").focus();
        return;
      }
      update({ action: "request", agent, provider: picker.value, intent });
    },
    "primary",
  );
}
function engineering(panel, j, d) {
  const v = j.verification;
  const section = add(panel, "section", "", "engineering");
  add(section, "h3", j.inspection.source);
  const current = j.generation === d.generation && d.enabled;
  const parent = add(section, "details");
  add(parent, "summary", "Inspect original and verification inputs");
  add(parent, "pre", j.inspection.content);
  add(parent, "code", j.inspection.sha256);
  add(parent, "pre", JSON.stringify(j.inspection.vectors, null, 2));
  if (!j.result) return;
  add(
    section,
    "b",
    !v
      ? "Waiting for the isolated test runner"
      : v.status === "passed"
        ? "Verification passed"
        : "Verification blocked",
  );
  if (v?.results) {
    add(
      section,
      "p",
      v.results
        .map(
          (pass, i) =>
            "Example " +
            (i + 1) +
            " · " +
            (v.baseline[i] ? "Pass" : "Fail") +
            " → " +
            (pass ? "Pass" : "Fail"),
        )
        .join("  /  "),
    );
    add(section, "code", "Candidate " + v.candidate);
  }
  if (!current || !d.publishing || v?.status !== "passed") return;
  for (const kind of ["branch", "draft"]) {
    const name = kind === "branch" ? "branch" : "draft PR";
    const record = j.delivery.find((x) => x.kind === kind);
    if (record) {
      const entry = add(section, "details");
      entry.open = record.state !== "confirmed";
      add(
        entry,
        "summary",
        title(name) +
          " · " +
          (record.expired && record.state === "review"
            ? "Expired"
            : record.state),
      );
      add(entry, "pre", JSON.stringify(record.proposal, null, 2));
      if (record.reason)
        add(entry, "p", record.reviewer + " · " + record.reason);
      if (record.state === "sending") {
        add(
          entry,
          "p",
          "GitHub may have received the request. Check the existing result before taking further action.",
        );
        if (d.role !== "admin")
          button(entry, "Reconcile with GitHub", () =>
            update({
              action: "reconcile",
              digest: j.digest,
              subject: record.subject,
            }),
          );
        return;
      }
      if (record.state === "confirmed") {
        if (record.receipt.url) {
          const link = add(
            section,
            "a",
            "View draft PR #" + record.receipt.number,
          );
          if (d.simulation)
            link.textContent = "Simulated draft PR #" + record.receipt.number;
          else link.href = record.receipt.url;
          link.rel = "noreferrer";
        } else
          add(
            section,
            "code",
            "Branch " + record.receipt.branch + " · " + record.receipt.head,
          );
        continue;
      }
      if (!record.expired && record.state === "review") {
        if (d.role === "reviewer") {
          add(
            entry,
            "p",
            kind === "branch"
              ? "Creates a new branch and may start CI. Review the complete replacement above."
              : "Opens a draft only. Review both commits and the PR text above.",
          );
          const reason = add(entry, "textarea");
          reason.placeholder = "Reason for your decision";
          reason.maxLength = 512;
          reason.setAttribute("aria-label", "Decision reason");
          for (const approve of [false, true]) {
            button(
              entry,
              approve ? "Approve and create " + name : "Reject " + name,
              () => {
                if (!reason.value.trim()) {
                  reason.focus();
                  return;
                }
                update({
                  action: "decide",
                  digest: j.digest,
                  subject: record.subject,
                  approve,
                  reason: reason.value,
                });
              },
              approve ? "primary" : "danger",
            );
          }
        }
        return;
      }
    }
    if (d.role === "operator")
      button(
        section,
        "Request " + name + " review",
        () => update({ action: "propose", digest: j.digest, kind }),
        "primary",
      );
    return;
  }
}
el("refresh").onclick = () => update();
update();
