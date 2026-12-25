const el = (id) => document.getElementById(id);
const usd = (n) => String(n / 1e6);
const money = (n) => "$" + usd(n);
const names = {
  openrouter: "OpenRouter",
  anthropic: "Anthropic",
  openai: "OpenAI",
};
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
  el("quote").replaceChildren();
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
            action(controls, "Cancel", () => {
              reset();
              controls.firstElementChild.focus();
            });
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
  el("reconnect").hidden = true;
  renderSummary(data);
  loadVault(data);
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
      if (data.turns) {
        const route = agent.recommendation;
        add(
          title,
          "small",
          route
            ? route.model +
                " · " +
                route.reason +
                " · " +
                money(route.maximum) +
                " max"
            : "No eligible route for this preference",
        );
        add(title, "a", "Prompt versions").href =
          "/prompts?agent=" + encodeURIComponent(agent.id);
      }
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
  el("reconnect").hidden = false;
  for (const id of [
    "vault",
    "notice",
    "quote",
    "evidence",
    "direct",
    "ledger",
    "holds",
  ])
    el(id).replaceChildren();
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
  if (save && el("vault").querySelector("input[type=password]")?.value) {
    message("Save or cancel the separate connection first.", true);
    return;
  }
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
    const data = await response.json();
    if (save && !state) return;
    render(data);
    message(
      save ? "Settings saved. Request a fresh review before sending." : "",
    );
  } catch (err) {
    if (!state) el("reconnect").hidden = false;
    message(err.message, true);
    el("message").scrollIntoView({ block: "nearest" });
  } finally {
    busy = false;
    el("form").inert = false;
    el("save").disabled = !dirty;
  }
}
el("form").oninput = (e) => {
  if (e.target.closest("#vault") || e.target.id === "team") return;
  if (["role", "vendor", "preference", "scenario"].includes(e.target.id)) {
    el("quote").replaceChildren();
    return;
  }
  changed();
};
el("save").onclick = () => update(true);
window.addEventListener("pagehide", () => clear("Refresh to reconnect."));
window.addEventListener("pageshow", (e) => {
  if (e.persisted) update();
});
function renderSummary(data) {
  for (const id of [
    "role",
    "vendor",
    "quote",
    "direct",
    "ledger",
    "notice",
    "vault",
    "evidence",
  ])
    el(id).replaceChildren();
  for (const a of data.catalog) add(el("role"), "option", a.name).value = a.id;
  for (const p of Object.keys(data.keys))
    add(el("vendor"), "option", names[p]).value = p;
  for (const m of data.models) {
    const row = add(el("direct"), "article");
    add(row, "b", names[m.provider] + " / " + m.model);
    add(
      row,
      "small",
      m.class +
        " · " +
        money(m.maximum) +
        " maximum · " +
        (data.enabled ? statusText[data.keys[m.provider]] : "Stopped"),
    );
  }
  el("holds").replaceChildren();
  for (const hold of data.holds || [])
    add(
      el("holds"),
      "small",
      hold.kind +
        " · " +
        hold.state +
        " · " +
        money(hold.maximum) +
        " · " +
        hold.attempt,
    );
  el("compare").hidden = !data.comparison_payer;
  el("payer").textContent = data.comparison_payer
    ? "Simulation · " + data.comparison_payer + " · USD, excluding funding fees"
    : data.simulation
      ? "Local simulation · simulated USD only"
      : "Direct provider account pays · USD · project " + data.project;
  for (const [title, value] of [
    ["Settled", data.billing.settled],
    ["On hold", data.billing.held],
  ]) {
    const box = add(el("ledger"), "div");
    add(box, "span", title).className = "label";
    add(box, "b", money(value));
  }
}
el("reconnect").onclick = () => update();
async function post(path, payload) {
  const response = await fetch(path, {
    method: "POST",
    headers: { "X-Factorium": "pilot", "Content-Type": "application/json" },
    cache: "no-store",
    redirect: "error",
    body: JSON.stringify(payload),
  });
  if (response.status === 401 || response.status === 403) {
    clear("Sign in again with administrator access and MFA.");
    throw Error("Session unavailable.");
  }
  if (!response.ok)
    throw Error(
      {
        404: "This check is unavailable. Verify project enrollment.",
        409: "Stale or blocked. Check the stop state and reload connections.",
        422: "Check the key format and provider.",
        502: "Check failed. Review upstream revocation before trying again.",
      }[response.status] ||
        "Connection unavailable. Refresh to verify the outcome.",
    );
  return response.json();
}
function renderComparison(box, report) {
  const title = report.blocked
    ? "Comparison blocked · " + report.blocked.replaceAll("_", " ")
    : "Comparison only · " +
      report.model +
      " · " +
      money(report.maximum) +
      " maximum";
  add(box, "p", title);
  add(
    box,
    "small",
    report.policy +
      " v" +
      report.version +
      " · target " +
      report.target +
      " · quality floor " +
      report.quality_floor +
      " · " +
      money(report.remaining) +
      " available",
  );
  if (report.pinned)
    add(
      box,
      "small",
      "Pinned to " +
        report.pinned +
        ". Change the override in Agent Configuration to compare alternatives.",
    );
  for (const item of report.eligible) {
    add(
      box,
      "small",
      item.model +
        " · " +
        item.class +
        " · " +
        money(item.maximum) +
        " · quality " +
        item.quality +
        (item.quality_default ? " (default)" : "") +
        " · " +
        item.latency_ms +
        " ms" +
        (item.latency_default ? " (default)" : ""),
    );
  }
  for (const [model, reason] of Object.entries(report.rejected))
    add(box, "small", model + " · blocked · " + reason.replaceAll("_", " "));
  if (report.blocked)
    add(
      box,
      "small",
      "Check the model policy, key and remaining spending limits. No automatic fallback.",
    );
}
el("preview").onclick = async () => {
  const current = state,
    agent = el("role").value,
    provider = el("vendor").value,
    task = el("scenario").value,
    preference = el("preference").value;
  const box = el("quote");
  if (dirty) {
    box.textContent = "Save or reload your changes before previewing.";
    return;
  }
  el("preview").disabled = true;
  try {
    const plan = await post("/pilot", {
      action: "preview",
      generation: current.generation,
      comparison: current.comparison_payer ? { task, preference } : undefined,
      agent,
      provider,
    });
    if (
      state !== current ||
      dirty ||
      agent !== el("role").value ||
      task !== el("scenario").value ||
      preference !== el("preference").value ||
      provider !== el("vendor").value
    )
      return;
    if (plan.blocked) {
      box.textContent = "Blocked · " + plan.blocked;
      if (plan.comparison) renderComparison(box, plan.comparison);
      return;
    }
    box.replaceChildren();
    add(
      box,
      "b",
      "Reviewer → " +
        (current.simulation ? "Local simulation of " : "External account at ") +
        names[plan.provider] +
        " / " +
        plan.model,
    );
    add(
      box,
      "p",
      plan.selection.reason +
        " · " +
        plan.selection.mode +
        " · " +
        plan.selection.class +
        " · maximum " +
        money(plan.maximum) +
        " USD",
    );
    add(
      box,
      "small",
      "Shared on approval only · fixed fictional exercise, role instructions and response format.",
    );
    if (plan.comparison) renderComparison(box, plan.comparison);
  } catch (e) {
    box.textContent = e.message + " Reconnect to load saved settings.";
    el("reconnect").hidden = false;
  } finally {
    el("preview").disabled = false;
  }
};
const connection = (action, values = {}) =>
  post("/v1/connections", { action, ...values });
function vaultButton(parent, title, fn) {
  const button = add(parent, "button", title);
  button.onclick = async () => {
    if (busy) return;
    const current = state;
    busy = true;
    el("save").disabled = true;
    el("vault").inert = true;
    el("evidence").inert = true;
    el("notice").textContent = "Checking…";
    try {
      const msg = await fn();
      if (state === current && msg) el("notice").textContent = msg;
    } catch (e) {
      if (state === current) el("notice").textContent = e.message;
    } finally {
      busy = false;
      el("save").disabled = !dirty;
      el("vault").inert = false;
      el("evidence").inert = false;
      if (current === state)
        (button.isConnected
          ? button
          : el("vault").querySelector("input, a, button")
        )?.focus();
    }
  };
  return button;
}
function mutation(parent, label, cmd, args, msg) {
  vaultButton(parent, label, async () => {
    const current = state;
    const result = await connection(cmd, args);
    if (current !== state) return;
    await loadVault(current);
    return msg + (result.status ? " · " + result.status : "");
  });
}
async function loadVault(current) {
  const area = el("vault"),
    evidence = el("evidence");
  area.replaceChildren();
  evidence.replaceChildren();
  add(area, "h3", "Additional connections · dispatch disabled");
  if (!current.enrollment) {
    add(
      area,
      "p",
      "OpenRouter and compatible endpoints require the optional connection vault. Ask your administrator to enable enrollment.",
    );
    return;
  }
  try {
    const { connections, setup, revoke_upstream } = await connection("list");
    const { endpoints } = current.enabled
      ? await connection("endpoints")
      : { endpoints: [] };
    if (state !== current) return;
    add(
      area,
      "p",
      "Saved separately. Key checks are local. Network checks use fixed samples on loopback only. No paid runs.",
    );
    if (revoke_upstream) {
      add(
        area,
        "p",
        "Uncertain exchange. Revoke the key upstream first, then confirm after expiry.",
      );
      mutation(
        area,
        "I revoked the upstream key",
        "confirm_revocation",
        {},
        "Revocation recorded",
      );
    } else if (setup) {
      if (setup === "returned")
        mutation(
          area,
          "Finish guided simulation",
          "finish",
          {},
          "Connection saved",
        );
      else
        add(
          area,
          "p",
          "Waiting for the simulated provider. Cancel if you lost the authorization page.",
        );
      mutation(area, "Cancel setup", "cancel", {}, "Setup cancelled");
    } else if (current.enabled) {
      vaultButton(area, "Set up OpenRouter", () => showSetup(area, current));
    }
    vaultButton(area, "Reload connections", () =>
      loadVault(current).then(() => "Connections refreshed"),
    );
    for (const c of connections) {
      const row = add(area, "article"),
        ref = { id: c.id, revision: c.revision };
      add(
        row,
        "b",
        names[c.provider] +
          " · " +
          c.scope +
          " · " +
          c.state +
          " · v" +
          c.revision,
      );
      if (c.state === "saved" && current.enabled) {
        vaultButton(row, "Check local key", async () => {
          await connection("verify", ref);
          return "Local key verified. Provider access remains untested.";
        });
        mutation(row, "Disable", "disable", ref, "Key removed");
        if (current.simulation && c.provider === "openrouter") {
          mutation(
            row,
            "Refresh network catalog",
            "refresh",
            ref,
            "Catalog refreshed",
          );
          await showCatalog(current, c, ref);
          if (state !== current) return;
        }
      }
      if (current.enabled)
        vaultButton(row, "Replace saved key", () =>
          showSetup(area, current, ref, c.provider),
        );
      mutation(row, "Disconnect", "disconnect", ref, "Connection disconnected");
    }
    for (const ep of endpoints) {
      const item = add(evidence, "article");
      add(item, "b", ep.kind + " / " + ep.id + " / " + ep.model);
      add(
        item,
        "small",
        "Dispatch disabled · " + ep.remaining_today + " checks left today",
      );
      for (const f of ep.features) {
        add(item, "small", f + " · " + (ep.checks[f] || "unverified"));
        if (ep.testable && !ep.checks[f])
          mutation(
            item,
            "Check " + f + " on loopback",
            "check_endpoint",
            { id: ep.id, digest: ep.digest, feature: f },
            "Endpoint checked",
          );
      }
    }
  } catch (e) {
    if (current !== state) return;
    add(area, "p", e.message);
    vaultButton(area, "Reload connections", () => loadVault(current));
  }
}
async function showCatalog(current, c, ref) {
  let catalog;
  try {
    catalog = await connection("catalog", ref);
  } catch (e) {
    if (current === state)
      add(
        el("evidence"),
        "p",
        "OpenRouter · " +
          c.scope +
          " · no usable catalog. Check enrollment and refresh.",
      );
    return;
  }
  if (current !== state) return;
  for (const r of catalog.routes) {
    const row = add(el("evidence"), "article");
    add(
      row,
      "b",
      "OpenRouter · " +
        c.scope +
        " → " +
        r.provider +
        " / " +
        r.tag +
        " / " +
        r.model,
    );
    add(
      row,
      "small",
      (catalog.fresh ? catalog.status : "Stale · refresh required") +
        " · " +
        (catalog.receipt?.evidence || catalog.evidence) +
        " · " +
        catalog.region +
        " · dispatch disabled",
    );
    if (catalog.fresh && catalog.status === "fresh")
      mutation(
        row,
        "Check route on loopback",
        "check_route",
        { ...ref, digest: catalog.digest, model: r.model },
        "Route checked",
      );
  }
}
function showSetup(area, current, ref, provider = "openrouter") {
  area.replaceChildren();
  add(
    area,
    "h3",
    names[provider] + " · " + (ref ? "replacement" : "personal connection"),
  );
  add(
    area,
    "p",
    current.simulation
      ? "Use fixture keys only."
      : "Paste a key to store it encrypted. Dispatch remains disabled.",
  );
  const field = add(area, "input");
  field.type = "password";
  field.autocomplete = "new-password";
  field.maxLength = 1024;
  field.setAttribute("aria-label", names[provider] + " API key");
  vaultButton(area, "Save connection", async () => {
    const key = field.value.trim();
    field.value = "";
    await connection(ref ? "rotate" : "create", {
      ...(ref || { scope: "personal", provider }),
      key,
    });
    if (current === state) await loadVault(current);
    return "Connection saved";
  });
  if (!ref && current.simulation)
    vaultButton(area, "Start guided simulation", async () => {
      if (dirty)
        return "Save or discard direct changes before leaving settings.";
      const { authorization_url } = await connection("begin");
      if (current !== state) return;
      const url = new URL(authorization_url);
      if (
        url.protocol !== "http:" ||
        url.hostname !== "127.0.0.1" ||
        url.pathname !== "/auth" ||
        url.username ||
        url.password
      )
        throw Error("Invalid simulation URL.");
      area.replaceChildren();
      const link = add(area, "a", "Continue to simulated authorization");
      link.href = url.href;
      link.rel = "noreferrer";
      mutation(area, "Cancel setup", "cancel", {}, "Setup cancelled");
      return "Return here in the same session to finish within five minutes.";
    });
  vaultButton(area, "Cancel setup", async () => {
    await loadVault(current);
    return "Setup cancelled";
  });
  return "Choose how to save this connection.";
}
update();
