const root = document.querySelector("main");
let epoch = 0,
  expiry;
function add(parent, tag, text) {
  const el = document.createElement(tag);
  if (text != null) el.textContent = text;
  parent.append(el);
  return el;
}
function reset(msg) {
  ++epoch;
  clearTimeout(expiry);
  root.replaceChildren();
  add(root, "p", msg).setAttribute("role", "status");
}
function button(parent, label, click) {
  const el = add(parent, "button", label);
  el.type = "button";
  el.onclick = click;
}
async function load(agent, edit) {
  const current = ++epoch;
  root.inert = true;
  try {
    const res = await fetch("/v1/agent-prompts/" + encodeURIComponent(agent), {
      method: edit ? "POST" : "GET",
      headers: { "Content-Type": "application/json", "X-Factorium": "pilot" },
      body: edit ? JSON.stringify(edit) : undefined,
      cache: "no-store",
      redirect: "error",
    });
    if (current !== epoch) return;
    if (!res.ok) {
      if (res.status === 422 && edit) {
        document.querySelector("#notice").textContent =
          "Use 80 to 2,000 bytes of plain instructions without private details or placeholders.";
        return;
      }
      reset(
        res.status === 409
          ? "The version or review state changed. Reload before continuing."
          : "Prompt controls unavailable. Check pilot policy and your signed-in role.",
      );
      return;
    }
    if (edit) return await load(agent);
    const data = await res.json();
    if (current !== epoch) return;
    clearTimeout(expiry);
    expiry = setTimeout(
      () => reset("Session expired. Sign in again to continue."),
      data.valid_for * 1000,
    );
    render(agent, data);
  } catch {
    if (current === epoch)
      reset("Could not verify the saved version. Refresh to reconnect.");
  } finally {
    if (current === epoch) root.inert = false;
  }
}
function render(agent, data) {
  root.replaceChildren();
  const note = add(
    root,
    "p",
    "These instructions apply to reviewed product advice. Changes cannot grant tools or increase spending.",
  );
  note.id = "notice";
  note.setAttribute("role", "status");
  const choose = add(add(root, "label", "Agent role"), "select");
  for (const a of data.roles) add(choose, "option", a.name).value = a.id;
  choose.value = agent;
  choose.onchange = () => void load(choose.value);
  const compare = add(root, "section");
  const left = add(compare, "article"),
    right = add(compare, "article");
  add(left, "h2", "Active · v" + data.active);
  add(left, "p", data.versions[data.active].text);
  const versions = add(add(right, "label", "Compare version"), "select");
  for (const [i, v] of data.versions.entries())
    add(
      versions,
      "option",
      "v" +
        i +
        " · " +
        (v.approved ? "Approved" : v.tested ? "Tested" : "Draft"),
    ).value = i;
  versions.value = data.versions.length - 1;
  const body = add(right, "div");
  function show() {
    const i = Number(versions.value);
    const v = data.versions[i];
    body.replaceChildren();
    add(body, "p", v.text);
    if (v.checks) add(body, "p", "Passed " + v.checks + " local checks");
    const act = (name, action) =>
      button(body, name, () =>
        load(agent, { action, revision: data.revision, version: i }),
      );
    if (data.reviewer) {
      if (v.tested && !v.approved) act("Approve", "approve");
    } else if (!v.tested) act("Test draft", "test");
    else if (!v.approved)
      add(body, "p", "Awaiting independent approval on this page.");
    else if (i !== data.active)
      i === 0 || v.used
        ? act("Roll back", "rollback")
        : act("Activate", "activate");
  }
  versions.onchange = show;
  show();
  if (!data.reviewer) {
    const field = add(add(root, "label", "New instructions"), "textarea");
    field.rows = 5;
    field.maxLength = 2000;
    field.value = data.versions[data.active].text;
    button(root, "Save draft", () =>
      load(agent, {
        revision: data.revision,
        action: "draft",
        version: data.active,
        text: field.value,
      }),
    );
    add(
      root,
      "p",
      "Test the draft locally, then have the independent reviewer open this page. Activation requires a separate action.",
    );
  }
}
window.addEventListener("pagehide", () => reset("Refresh to reconnect."));
const selected = new URLSearchParams(location.search).get("agent") || "";
load(/^[a-z]{1,32}$/.test(selected) ? selected : "intake");
