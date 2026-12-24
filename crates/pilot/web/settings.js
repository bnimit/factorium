const el = (id) => document.getElementById(id);
const usd = (n) => String(n / 1e6);
const money = (n) => "$" + usd(n);
const names = { anthropic: "Anthropic", openai: "OpenAI" };
const teams = {
  Discover: "Discovery",
  Define: "Definition",
  Build: "Engineering",
  Verify: "Verification",
  Release: "Release",
};
const statusText = {
  saved: "Saved",
  mounted: "Server key",
  removed: "Removed",
  missing: "No key",
  unavailable: "Key unavailable",
};
let state,
  timeout,
  busy = false,
  dirty = false;
function add(parent, tag, text = "") {
  const child = document.createElement(tag);
  child.textContent = text;
  parent.append(child);
  return child;
}
function message(text, error = false) {
  const target = el("message");
  target.classList.toggle("error", error);
  target.textContent = text;
}
function changed() {
  dirty = true;
  el("save").disabled = busy;
  message("Unsaved changes. Saving closes all pending reviews.");
}
function action(parent, label, run) {
  const button = add(parent, "button", label);
  button.onclick = () => {
    run();
    changed();
  };
  return button;
}
function limit(input, spent, optional) {
  const value = input.value.trim();
  if (optional && !value) return null;
  const n = Math.round(Number(value) * 1e6);
  if (!/^\d+(\.\d{1,6})?$/.test(value) || n < spent || n > state.ceiling) {
    input.focus();
    throw Error(
      "Enter a USD amount from " +
        money(spent) +
        " to " +
        money(state.ceiling) +
        " with up to six decimal places.",
    );
  }
  return n;
}
function renderKeys(data) {
  const panel = el("keys");
  panel.replaceChildren();
  el("hint").textContent = data.simulation
    ? "Simulation accepts test keys only. No paid requests."
    : !data.can_store_keys
      ? "Mount settings.key to enable encrypted key entry."
      : "Keys are encrypted on the server. Saved values cannot be displayed.";
  for (const [name, status] of Object.entries(data.keys)) {
    const box = add(panel, "div");
    box.dataset.provider = name;
    const line = add(box, "div");
    line.className = "row";
    add(line, "b", names[name]);
    const badge = add(
      line,
      "small",
      data.simulation && status === "mounted" ? "Test key" : statusText[status],
    );
    const controls = add(box, "div");
    const active = ["mounted", "saved", "unavailable"].includes(status);
    function reset() {
      controls.replaceChildren();
      badge.textContent =
        data.simulation && status === "mounted"
          ? "Test key"
          : statusText[status];
      delete box.dataset.change;
      if (data.can_store_keys)
        action(
          controls,
          data.simulation ? "Use test key" : active ? "Replace key" : "Add key",
          () => {
            controls.replaceChildren();
            box.dataset.change = "replace";
            badge.textContent = "Pending save";
            if (!data.simulation) {
              const field = add(controls, "input");
              field.type = "password";
              field.autocomplete = "new-password";
              field.spellcheck = false;
              field.setAttribute("aria-label", names[name] + " API key");
              field.placeholder = "New " + names[name] + " API key";
              field.maxLength = 1024;
              field.focus();
            }
            action(controls, "Cancel", reset);
          },
        );
      if (active)
        action(controls, "Remove", () => {
          controls.replaceChildren();
          box.dataset.change = "remove";
          badge.textContent = "Remove on save";
          action(controls, "Undo", reset);
        }).className = "danger";
    }
    reset();
  }
}
function render(data) {
  el("prompts-link").hidden = !data.turns;
  el("routing-panel").hidden = !data.turns;
  if (data.turns) el("routing").value = data.routing;
  state = data;
  dirty = false;
  el("save").disabled = true;
  clearTimeout(timeout);
  timeout = setTimeout(
    () => clear("Session expired. Sign in again and refresh."),
    data.valid_for * 1000,
  );
  el("mode").textContent = data.simulation ? "Simulation" : "Live pilot";
  el("account").textContent = data.project + " / Admin";
  el("context").textContent = data.agent_tests
    ? "Synthetic tests available for all " + data.catalog.length + " agents."
    : "Model choices apply when each role is enabled.";
  renderKeys(data);
  const spent = Object.values(data.spent).reduce((a, b) => a + b, 0);
  el("cap").value = usd(data.cap);
  el("usage").max = data.cap || 1;
  el("usage").value = spent;
  el("spent").textContent =
    money(spent) +
    " committed · " +
    money(Math.max(0, data.cap - spent)) +
    " left";
  el("ceiling").textContent = "Approved ceiling " + money(data.ceiling);
  const defaults = el("automatic");
  defaults.replaceChildren();
  for (const key of Object.keys(data.keys)) {
    action(defaults, "Auto for all · " + names[key], () => {
      for (const select of document.querySelectorAll("[data-agent] select"))
        select.value = "auto:" + key;
    });
  }
  const area = el("agents");
  area.replaceChildren();
  const filter = el("team");
  filter.length = 1;
  filter.value = "";
  for (const [team, name] of Object.entries(teams)) {
    const list = data.catalog.filter((a) => a.team === team);
    if (!list.length) continue;
    add(filter, "option", name).value = team;
    const group = add(area, "div");
    group.className = team;
    add(group, "h3", name + " / " + list.length);
    for (const agent of list) {
      const choice = data.agents[agent.id] || {};
      const row = add(group, "div");
      row.dataset.agent = agent.id;
      const title = add(row, "div");
      add(title, "b", agent.name);
      const used = data.spent[agent.id] || 0;
      if (used) add(title, "small", money(used) + " committed");
      const select = add(row, "select");
      select.setAttribute("aria-label", "Model for " + agent.name);
      add(select, "option", "Auto · operator chooses provider").value = "";
      for (const key of Object.keys(data.keys))
        add(select, "option", "Auto · " + names[key]).value = "auto:" + key;
      for (const model of data.models) {
        const opt = add(
          select,
          "option",
          names[model.provider] + " / " + model.model + " · " + model.class,
        );
        opt.value = model.model;
        opt.title = "Maximum " + money(model.maximum) + " per request";
      }
      if (choice.model && !data.models.some((m) => m.model === choice.model)) {
        const option = add(select, "option", "Retired · choose another");
        option.disabled = true;
        option.value = choice.model;
      }
      select.value = choice.provider
        ? "auto:" + choice.provider
        : choice.model || "";
      const input = add(row, "input");
      input.inputMode = "decimal";
      input.placeholder = "Shared";
      input.maxLength = 15;
      input.setAttribute("aria-label", "USD limit for " + agent.name);
      if (choice.limit != null) input.value = usd(choice.limit);
    }
  }
  filter.onchange = () => {
    for (const group of area.children)
      group.hidden = !!filter.value && filter.value !== group.className;
  };
  el("form").hidden = false;
}
function clear(reason) {
  el("prompts-link").hidden = true;
  clearTimeout(timeout);
  state = null;
  dirty = false;
  el("form").hidden = true;
  el("keys").replaceChildren();
  el("agents").replaceChildren();
  el("save").disabled = true;
  message(reason, true);
}
function configuration() {
  const cap = limit(
    el("cap"),
    Object.values(state.spent).reduce((a, b) => a + b, 0),
    false,
  );
  const keys = {},
    agents = {};
  for (const box of el("keys").children) {
    const name = box.dataset.provider;
    if (box.dataset.change === "remove") keys[name] = "";
    if (box.dataset.change === "replace") {
      const secret = state.simulation
        ? "fixture-" + name + "-test"
        : box.querySelector("input").value.trim();
      if (!secret)
        throw Error(
          "Enter the new " + names[name] + " key or cancel replacement.",
        );
      keys[name] = secret;
    }
  }
  for (const row of document.querySelectorAll("[data-agent]")) {
    const id = row.dataset.agent;
    const selected = row.querySelector("select").value;
    const provider = selected.startsWith("auto:") ? selected.slice(5) : null;
    const model = provider ? null : selected || null;
    const value = limit(row.querySelector("input"), state.spent[id] || 0, true);
    if (model || provider || value !== null)
      agents[id] = { model, provider, limit: value };
  }
  return {
    action: "configure",
    routing: state.turns ? el("routing").value : undefined,
    generation: state.generation,
    cap,
    agents,
    keys,
  };
}
async function update(save = false) {
  if (busy) return;
  busy = true;
  try {
    if (!window.isSecureContext) throw Error("Open settings over HTTPS.");
    const payload = save ? configuration() : { action: "settings" };
    el("save").disabled = true;
    el("form").inert = true;
    const response = await fetch("/pilot", {
      method: "POST",
      headers: { "X-Factorium": "pilot", "Content-Type": "application/json" },
      cache: "no-store",
      redirect: "error",
      body: JSON.stringify(payload),
    });
    if (response.status === 401 || response.status === 403)
      return clear(
        "Sign in as a project administrator with MFA to manage settings.",
      );
    if (response.status === 409)
      return clear("Settings changed elsewhere. Refresh before editing.");
    if (response.status === 422)
      throw Error(
        "Check the provider key format, approved models and remaining budget.",
      );
    if (!response.ok)
      throw Error("Settings unavailable. Refresh to verify the saved state.");
    render(await response.json());
    message(
      save ? "Settings saved. Request a fresh review before sending." : "",
    );
  } catch (err) {
    message(err.message, true);
    el("message").scrollIntoView({ block: "nearest" });
  } finally {
    busy = false;
    el("form").inert = false;
    el("save").disabled = !dirty;
  }
}
el("form").oninput = (e) => {
  if (e.target.id !== "team") changed();
};
el("save").onclick = () => update(true);
window.addEventListener("pagehide", () => clear("Refresh to reconnect."));
window.addEventListener("pageshow", (e) => {
  if (e.persisted) update();
});
update();
