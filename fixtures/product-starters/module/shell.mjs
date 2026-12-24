const main = document.querySelector("main");
let revision = 0;
const key = "module-state";
function render(action) {
  const worker = new Worker("./worker.mjs", { type: "module" });
  main.inert = true;
  const fail = () => {
    worker.terminate();
    main.dataset.error = "failed";
    main.querySelector("p").textContent =
      "The application stopped. Reload to try again.";
  };
  const timer = setTimeout(fail, 2400);
  worker.onerror = fail;
  worker.onmessage = ({ data }) => {
    clearTimeout(timer);
    worker.terminate();
    const {
      screen: { title, body, actions },
      state,
    } = data;
    const valid = (s, n) =>
      typeof s === "string" &&
      s.trim() &&
      new TextEncoder().encode(s).length <= n;
    const serialized = JSON.stringify(state);
    if (
      !valid(title, 96) ||
      !valid(body, 512) ||
      !Array.isArray(actions) ||
      !actions.length ||
      actions.length > 8 ||
      !actions.every((a) => valid(a, 64)) ||
      new Set(actions).size !== actions.length ||
      !valid(serialized, 4096) ||
      !state ||
      Array.isArray(state) ||
      typeof state !== "object"
    )
      return fail();
    localStorage.setItem(key, serialized);
    document.title = main.querySelector("h1").textContent = title;
    main.querySelector("p").textContent = body;
    main.querySelector("div").replaceChildren(
      ...actions.map((a) => {
        const button = document.createElement("button");
        button.textContent = a;
        button.onclick = () => render(a);
        return button;
      }),
    );
    main.dataset.revision = String(++revision);
    main.inert = false;
    if (action !== null) main.querySelector("button").focus();
  };
  worker.postMessage({
    state: JSON.parse(localStorage.getItem(key) || "{}"),
    action,
  });
}
render(null);
