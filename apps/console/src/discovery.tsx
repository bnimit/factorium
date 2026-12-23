import { useRef, useState } from "react";
import { capabilities } from "./idea-match";
import { validDraft, type Draft } from "./discovery-contract";
type Source = {
  id: string;
  version: number;
  state: { input: { note: string } };
};
type Item = { id: string; source?: string; version: number; title: string };
type Saved = Item & {
  data: Draft;
  expires: string;
  history: { version: number; saved: string; data: Draft }[];
};
async function request<T>(path: string, body?: unknown): Promise<T> {
  const res = await fetch("/v1/discoveries" + path, {
    method: body ? "POST" : "GET",
    headers: { "x-factorium": "local", "content-type": "application/json" },
    body: JSON.stringify(body),
    cache: "no-store",
  });
  if (!res.ok)
    throw Error(
      res.status === 409
        ? "This draft changed. Your edits are still here. Copy them before opening the latest revision."
        : res.status === 422 || res.status === 413
          ? "Check lengths, duplicate entries and possible credentials."
          : "Discovery unavailable. Check your session and try again.",
    );
  return res.json();
}
const initial = (source?: Source): Draft => ({
  note: source?.state.input.note ?? "",
  goal: "",
  features: [],
  excluded: [],
  answers: [],
  evidence: [],
});
export function Discovery({ source }: { source?: Source }) {
  const [open, show] = useState(false),
    [busy, wait] = useState(false),
    [message, say] = useState(""),
    [error, warn] = useState(""),
    [items, list] = useState<Item[]>([]),
    [saved, select] = useState<Saved>(),
    [draft, set] = useState(initial(source)),
    [custom, write] = useState(""),
    [confirm, ask] = useState(false);
  const pending = useRef({ body: "", key: "" });
  const edit = (patch: Partial<Draft>) => {
    set({ ...draft, ...patch });
    say("Unsaved changes");
    ask(false);
  };
  async function run(fn: () => Promise<void>) {
    wait(true);
    warn("");
    try {
      await fn();
    } catch (e) {
      warn((e as Error).message);
    } finally {
      wait(false);
    }
  }
  async function load(id?: string) {
    const record = id ? await request<Saved>("/" + id) : undefined;
    if (record && !validDraft(record.data)) throw Error("Invalid draft format");
    select(record);
    set(record?.data ?? initial(source));
    write("");
    ask(false);
    say("");
    show(true);
  }
  const dirty = message === "Unsaved changes" || !!custom;
  async function start() {
    const { items } = await request<{ items: Item[] }>("");
    list(items);
    await load(
      source ? items.find((i) => i.source === source.id)?.id : undefined,
    );
  }
  async function save(remove = false) {
    if (!remove && !validDraft(draft))
      throw Error(
        "Check for duplicate choices, long entries or possible credentials.",
      );
    const path = saved ? "/" + saved.id + "/commands" : "";
    const body = {
      version: saved?.version ?? 0,
      action: remove ? "delete" : "save",
      data: remove ? undefined : draft,
      source:
        !saved && source
          ? { id: source.id, version: source.version }
          : undefined,
    };
    const serialized = path + JSON.stringify(body);
    if (serialized !== pending.current.body)
      pending.current = { body: serialized, key: crypto.randomUUID() };
    const result = await request<Item>(path, {
      ...body,
      key: pending.current.key,
    });
    if (remove) {
      await load();
      list(items.filter((i) => i.id !== saved?.id));
      say("Discovery deleted");
    } else {
      await load(result.id);
      say("Saved revision " + result.version);
    }
    pending.current = { body: "", key: "" };
  }
  const suggestions = capabilities(draft.note)
    .map((c) => c.title)
    .filter((s) => ![...draft.features, ...draft.excluded].includes(s));
  return (
    <div className="discovery">
      <fieldset disabled={busy}>
        <button
          onClick={() =>
            open ? show(false) : dirty ? show(true) : void run(start)
          }
        >
          {open ? "Close private discovery" : "Open private discovery"}
        </button>
        {open && (
          <>
            <details>
              <summary>Use a separate AI pilot</summary>
              Open Discovery in your pilot operator window. Copy only the
              fictional words you choose into a new private idea. No answers,
              permissions or credentials transfer automatically.
            </details>
            <p>
              <strong>Private discovery · $0</strong> · Local rules only. Use
              fictional details. Saves expire after 30 days of inactivity or
              when the original idea is deleted. Changes here stay separate from
              Studio.
            </p>
            {!source &&
              items
                .filter((i) => !i.source)
                .map((i) => (
                  <button
                    disabled={dirty}
                    key={i.id}
                    onClick={() => run(() => load(i.id))}
                  >
                    Resume {i.title}
                  </button>
                ))}
            <label>
              Discovery note
              <textarea
                value={draft.note}
                onChange={(e) => edit({ note: e.target.value })}
              />
            </label>
            <label>
              What outcome matters most?
              <input
                value={draft.goal}
                onChange={(e) => edit({ goal: e.target.value })}
              />
            </label>
            {suggestions.length > 0 && (
              <small>Suggestions from your words</small>
            )}
            {suggestions.map((title) => (
              <div key={title} className="line">
                <strong>{title}</strong>
                {(["features", "excluded"] as const).map((k) => {
                  const label = k === "features" ? "Include" : "Exclude";
                  return (
                    <button
                      key={k}
                      aria-label={label + " " + title}
                      onClick={() => edit({ [k]: [...draft[k], title] })}
                    >
                      {label}
                    </button>
                  );
                })}
              </div>
            ))}
            <label>
              Custom capability
              <input
                maxLength={200}
                value={custom}
                onChange={(e) => write(e.target.value)}
              />
            </label>
            <button
              disabled={!custom.trim()}
              onClick={() => {
                edit({ features: [...draft.features, custom.trim()] });
                write("");
              }}
            >
              Add capability
            </button>
            {(["features", "excluded"] as const).map(
              (k) =>
                draft[k].length > 0 && (
                  <div key={k}>
                    <small>{k === "features" ? "Include" : "Excluded"}</small>
                    {draft[k].map((f, i) => (
                      <div key={i} className="line">
                        <strong>{f}</strong>
                        <button
                          onClick={() =>
                            edit({ [k]: draft[k].filter((_, j) => i !== j) })
                          }
                        >
                          {k === "features" ? "Remove" : "Undo exclusion"}
                        </button>
                      </div>
                    ))}
                  </div>
                ),
            )}
            <div className="actions">
              <button
                disabled={!draft.note.trim() || !!custom.trim()}
                onClick={() => run(() => save())}
              >
                Save discovery
              </button>
              {saved && (
                <button
                  onClick={() =>
                    confirm ? void run(() => save(true)) : ask(true)
                  }
                >
                  {confirm ? "Confirm deletion" : "Delete discovery"}
                </button>
              )}
            </div>
            {saved && (
              <details>
                <summary>
                  History · expires{" "}
                  {new Date(saved.expires).toLocaleDateString()}
                </summary>
                {saved.history.map((h) => (
                  <p key={h.version}>
                    Revision {h.version} · {new Date(h.saved).toLocaleString()}{" "}
                    · {h.data.note} {h.data.goal} · Included{" "}
                    {h.data.features.join(", ") || "none"} · Excluded{" "}
                    {h.data.excluded.join(", ") || "none"}
                  </p>
                ))}
              </details>
            )}
            <div role="status">{message}</div>
          </>
        )}
      </fieldset>
      {error && (
        <p role="alert">
          {error} <button onClick={() => run(start)}>Open latest</button>
        </p>
      )}
    </div>
  );
}
