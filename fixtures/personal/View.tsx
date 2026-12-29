import { useEffect, useRef, useState } from "react";
import { design } from "./design";
type Entry = { day: string; revision: number; cells: string[] };
const fields = design.fields;
const empty = () => fields.map(() => "");
const category = fields.findIndex((f) => f.kind === "choice");
const numeric = fields.findIndex((f) => f.kind === "number");
const format = new Intl.NumberFormat(undefined, { maximumFractionDigits: 4 });

async function request(body?: object): Promise<Entry[]> {
  const secret = location.hash.slice(1) || sessionStorage.getItem("local");
  if (location.hash) {
    sessionStorage.setItem("local", location.hash.slice(1));
    history.replaceState(null, "", "/");
  }
  const res = await fetch("/entries", {
    method: body ? "POST" : "GET",
    headers: {
      Authorization: "Bearer " + secret,
      "Content-Type": "application/json",
    },
    body: body ? JSON.stringify(body) : undefined,
    signal: AbortSignal.timeout(15000),
  });
  if (!res.ok)
    throw Error(
      res.status === 409
        ? "Records changed or the collection is full. Reload before editing."
        : res.status === 422
          ? "Check the values and try again."
          : "Reopen this app from the sandbox.",
    );
  return res.json();
}

export function View() {
  const [rows, setRows] = useState<Entry[]>([]);
  const [active, setActive] = useState<Entry>();
  const [draft, setDraft] = useState(empty);
  const [filter, setFilter] = useState("");
  const [query, search] = useState("");
  const [busy, setBusy] = useState(true);
  const [error, fail] = useState("");
  const [confirm, ask] = useState(false);
  const [message, show] = useState("");
  const panel = useRef<HTMLFormElement>(null);
  function edit(entry?: Entry) {
    setActive(entry);
    setDraft(entry?.cells || empty());
    ask(false);
    show("");
    panel.current?.querySelector("input")?.focus();
  }
  async function sync(mode: "read" | "save" | "delete") {
    setBusy(true);
    fail("");
    show("");
    try {
      const data = await request(
        mode === "read"
          ? undefined
          : {
              day:
                active?.day ??
                Date.now() + "-" + crypto.randomUUID().replaceAll("-", ""),
              revision: active?.revision ?? 0,
              cells: mode === "delete" ? null : draft.map((v) => v.trim()),
            },
      );
      setRows(data);
      if (mode !== "read") {
        edit();
        search("");
        setFilter("");
        show(mode === "save" ? "Saved on this device." : "Deleted.");
      }
    } catch (e) {
      fail(e instanceof Error ? e.message : "Could not reach this app.");
    } finally {
      setBusy(false);
    }
  }
  useEffect(() => {
    void sync("read");
  }, []);
  const visible = rows.filter(
    (r) =>
      (!filter || r.cells[category] === filter) &&
      r.cells.some((v) => v.toLowerCase().includes(query.trim().toLowerCase())),
  );
  return (
    <div className={design.accent}>
      <header>
        <div className="heading">
          <svg width="40" height="40" aria-hidden="true" viewBox="0 0 40 40">
            <rect width="40" height="40" rx="10" fill="currentColor" />
            <path d="M10 11h20L10 29zm20 18H17l13-12z" fill="white" />
          </svg>
          <span>{design.collection}</span>
          <small>On this device</small>
        </div>
        <h1>{design.title}</h1>
        <p>{design.description}</p>
      </header>
      <div className="workspace">
        <form
          ref={panel}
          onSubmit={(e) => {
            e.preventDefault();
            if (!busy && !confirm) void sync("save");
          }}
        >
          <h2>
            {active ? "Edit" : "New"} {design.item}
          </h2>
          <fieldset disabled={busy || !!error}>
            {fields.map((f, i) => {
              const control = {
                "aria-label": f.label,
                value: draft[i],
                required: f.required,
                onChange: (e: { target: { value: string } }) => {
                  setDraft(draft.map((v, j) => (j === i ? e.target.value : v)));
                  ask(false);
                },
              };
              return (
                <label key={i}>
                  {f.label}
                  {!f.required && <small>Optional</small>}
                  {f.kind === "choice" ? (
                    <select {...control}>
                      <option value="">Choose…</option>
                      {f.options.map((o) => (
                        <option key={o}>{o}</option>
                      ))}
                    </select>
                  ) : f.kind === "note" ? (
                    <textarea rows={3} maxLength={200} {...control} />
                  ) : (
                    <input
                      type={f.kind}
                      maxLength={120}
                      step="any"
                      {...control}
                    />
                  )}
                </label>
              );
            })}
            {confirm ? (
              <>
                <p>Delete this record permanently?</p>
                <button
                  className="danger"
                  type="button"
                  onClick={() => sync("delete")}
                >
                  Confirm delete
                </button>
                <button type="button" onClick={() => ask(false)}>
                  Keep record
                </button>
              </>
            ) : (
              <>
                <button type="submit" disabled={!active && rows.length >= 100}>
                  {busy
                    ? "Working…"
                    : active
                      ? "Save changes"
                      : "Add " + design.item}
                </button>
                {active && (
                  <div className="tools">
                    <button type="button" onClick={() => edit()}>
                      Cancel
                    </button>
                    <button type="button" onClick={() => ask(true)}>
                      Delete
                    </button>
                  </div>
                )}
              </>
            )}
          </fieldset>
          {rows.length >= 100 && (
            <p>All 100 spaces are used. Remove a record to add another.</p>
          )}
          {error && (
            <p role="alert">
              {error}{" "}
              <button type="button" onClick={() => location.reload()}>
                Reload
              </button>
            </p>
          )}
          <div role="status">{message}</div>
        </form>
        <section>
          <div className="summary">
            <h2>
              {design.collection} <span>{visible.length}</span>
            </h2>
            {numeric >= 0 && (
              <p>
                {fields[numeric].label} total{" "}
                <b>
                  {format.format(
                    visible.reduce(
                      (sum, r) => sum + Number(r.cells[numeric]),
                      0,
                    ),
                  )}
                </b>
              </p>
            )}
          </div>
          <div className="tools">
            <input
              type="search"
              placeholder={"Search " + design.collection.toLowerCase()}
              aria-label="Search records"
              value={query}
              onChange={(e) => search(e.target.value)}
            />
            {category >= 0 && (
              <select
                value={filter}
                aria-label={"Filter by " + fields[category].label}
                onChange={(e) => setFilter(e.target.value)}
              >
                <option value="">All · {fields[category].label}</option>
                {fields[category].options.map((o) => (
                  <option key={o}>{o}</option>
                ))}
              </select>
            )}
          </div>
          {!busy && !error && !visible.length && (
            <div className="empty">
              <strong>
                {rows.length ? "No results" : "Your collection starts here"}
              </strong>
              <p>
                {rows.length
                  ? "Try a different search or filter."
                  : "Add your first record using the form."}
              </p>
            </div>
          )}
          <div className={design.layout}>
            {visible.map((r) => (
              <button
                key={r.day}
                className="record"
                disabled={busy}
                aria-pressed={active?.day === r.day}
                onClick={() => edit(r)}
              >
                <strong>{r.cells[0]}</strong>
                {r.cells.map((value, i) =>
                  i > 0 && value ? (
                    <span
                      key={i}
                      className={fields[i].kind === "choice" ? "tag" : ""}
                    >
                      {fields[i].label} · {value}
                    </span>
                  ) : null,
                )}
                <span className="edit">Edit ↗</span>
              </button>
            ))}
          </div>
        </section>
      </div>
    </div>
  );
}
