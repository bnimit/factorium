import { useState, useEffect, useRef } from "react";
import library from "../../../config/studio-runtime.json";
import type { Task } from "./studio";
import "./preview.css";
import { PackagePanel } from "./package";
import { Checks, type Evidence } from "./checks";
import { LayoutEditor, type Layout } from "./layout";

type Row = {
  id: string;
  name: string;
  resource: string | null;
  due: string | null;
  start: string | null;
  end: string | null;
  closed: boolean;
};
type Spec = {
  format: string;
  task: Task;
  app: (typeof library.templates)[keyof typeof library.templates];
  zone: "UTC";
};
type Snapshot = {
  evidence: Evidence;
  history: Layout[];
  revision: string;
  definition: Spec;
  data_version: number;
  records: Row[];
  today: string;
  opened: boolean;
  actions: string[];
};
type Action = { type: string; [key: string]: unknown };
type Command = {
  key: string;
  revision: string;
  data_version: number;
  action: Action;
};

const messages: Record<string, string> = {
  stale_evidence:
    "Check results changed. Refresh before recording another attempt.",
  stale_layout:
    "The layout changed. Refresh and compare revisions before reapplying.",
  revision_limit: "Revision limit reached. Copy this idea into a new draft.",
  stale_data:
    "A newer save exists. Refresh and check the current records before trying again.",
  stale_review:
    "This review has expired or changed. Reopen discovery to continue.",
  already_lent: "This item is already on loan. Record a return first.",
  duplicate_name: "That name is already in use. Choose a different name.",
  invalid_interval: "The end must be after the start.",
  invalid_date: "Enter a valid calendar date.",
  overlap:
    "That time overlaps another booking. Choose a different time or resource.",
  invalid_label: "Use a fictional name in plain text, up to 80 characters.",
  row_limit:
    "This sample is full. Reset only if you no longer need these records.",
  access_required: "Access changed. Reopen the idea with the original account.",
  unknown_resource: "The record is unavailable. Refresh to check for changes.",
};

// Reject a client/server template mismatch even when the format version is unchanged.
function matches(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (
    !a ||
    !b ||
    typeof a !== "object" ||
    typeof b !== "object" ||
    Array.isArray(a) !== Array.isArray(b)
  )
    return false;
  return (
    Object.keys(a).length === Object.keys(b).length &&
    Object.entries(a).every(
      ([k, v]) =>
        Object.hasOwn(b, k) && matches(v, (b as Record<string, unknown>)[k]),
    )
  );
}
export function Preview({
  id,
  task,
  fork,
  replay,
}: {
  id: string;
  task: Task;
  fork?: () => void;
  replay?: object;
}) {
  const log = useRef<Action[]>([]);
  const endpoint = "/v1/factory/ideas/" + encodeURIComponent(id) + "/previews";
  const [state, set] = useState<Snapshot>(),
    [busy, lock] = useState(false),
    [retry, pending] = useState<Command>(),
    [notice, say] = useState(""),
    [error, warn] = useState("");
  const [tab, select] = useState("list"),
    [resource, choose] = useState(""),
    [name, rename] = useState(""),
    [person, who] = useState(""),
    [due, date] = useState(""),
    [start, from] = useState(""),
    [end, to] = useState("");
  const [goal, setGoal] = useState("monitor");
  const seq = useRef(0);
  const heading = useRef<HTMLHeadingElement>(null);
  const next = (t: string) => {
    select(t);
    heading.current?.focus();
  };
  async function sync(cmd?: Command) {
    const token = ++seq.current;
    lock(true);
    warn("");
    say("");
    let saved = false;
    try {
      const init = {
        cache: "no-store" as const,
        headers: { "Content-Type": "application/json", "X-Factorium": "local" },
      };
      const events = cmd ? [...log.current, cmd.action] : log.current;
      if (cmd && !replay) {
        const res = await fetch(endpoint, {
          ...init,
          method: "POST",
          body: JSON.stringify(cmd),
        });
        if (token !== seq.current) return;
        if (!res.ok) {
          if (res.status >= 500) throw new Error();
          const details = await res.json().catch(() => ({}));
          if (token !== seq.current) return;
          if (
            [401, 403, 404].includes(res.status) ||
            details.reason === "stale_review"
          )
            set(undefined);
          pending(undefined);
          warn(
            messages[details.reason] ??
              "Check the fields and access before trying again.",
          );
          return;
        }
        saved = true;
        pending(undefined);
      }
      const res = replay
        ? await fetch("/v1/factory/ideas/replay", {
            ...init,
            method: "POST",
            body: JSON.stringify({
              workspace: id,
              file: replay,
              actions: events,
            }),
          })
        : await fetch(endpoint, init);
      if (token !== seq.current) return;
      if (!res.ok) {
        if (replay && res.status === 422 && cmd) {
          pending(undefined);
          warn(
            "Invalid replay action. Check dates, duplicates and sample limits.",
          );
          return;
        }
        set(undefined);
        pending(undefined);
        warn(
          res.status === 409 ? messages.stale_review : messages.access_required,
        );
        return;
      }
      const s: Snapshot = await res.json();
      if (token !== seq.current) return;
      if (
        s.definition.format !== library.version ||
        s.definition.zone !== "UTC" ||
        !matches(task, s.definition.task) ||
        !matches(s.definition.app, library.templates[task.mode])
      ) {
        set(undefined);
        warn("Preview format changed. Reload this page before continuing.");
        return;
      }
      if (replay) log.current = events;
      const changed = s.revision !== state?.revision;
      if (changed) select(s.history.at(-1)!.first);
      set(s);
      pending(undefined);
      if (cmd) {
        if (
          !["close", "check", "practice", "withdraw"].includes(cmd.action.type)
        ) {
          next(changed ? s.history.at(-1)!.first : "list");
          rename("");
          who("");
          date("");
          from("");
          to("");
          choose("");
        }
        say(
          cmd.action.type === "reset"
            ? "Sample restored."
            : cmd.action.type === "open"
              ? "Preview ready."
              : replay
                ? "Replayed locally."
                : "Saved.",
        );
      }
    } catch {
      if (token !== seq.current) return;
      if (cmd && !saved) {
        pending(cmd);
        warn(
          "Save unconfirmed. Retry this exact request to check its receipt.",
        );
      } else {
        warn(
          saved
            ? "Saved, but the latest data could not load. Refresh before continuing."
            : "Unable to refresh. Reconnect before continuing.",
        );
      }
      set(undefined);
    } finally {
      if (token === seq.current) lock(false);
    }
  }
  useEffect(() => {
    void sync();
    return () => {
      seq.current++;
    };
  }, [endpoint]);
  function commit(action: Action) {
    if (!state || busy || retry || !state.actions.includes(action.type)) return;
    void sync({
      key: crypto.randomUUID(),
      revision: state.revision,
      data_version: state.data_version,
      action,
    });
  }
  const rows = state?.records ?? [];
  const loan = task.mode === "loan",
    book = task.mode === "reserve",
    track = task.mode === "track";
  const resources = rows.filter((r) => !r.resource);
  const active = rows.filter(
    (r) => !r.closed && (track || r.resource !== null),
  );
  const dueBefore = (r: Row) =>
    !!r.due && r.due < (state?.today ?? "") && !r.closed;
  const filtered = book
    ? active.slice().sort((a, b) => a.start!.localeCompare(b.start!))
    : active.filter(dueBefore);
  const layout = state?.history.at(-1);
  const today = state?.today ?? "";
  const sunday = new Date((today || "2000-01-01") + "T00:00:00Z");
  sunday.setUTCDate(sunday.getUTCDate() + ((7 - sunday.getUTCDay()) % 7));
  const weekEnd = sunday.toISOString().slice(0, 10);
  const shown =
    tab === "week"
      ? active.filter((r) => r.due && r.due >= today && r.due <= weekEnd)
      : tab === "filtered"
        ? filtered
        : resources;
  const catalog = (id: string) => resources.find((r) => r.id === id)?.name;
  const formAction = loan ? "Lend item" : book ? "Book time" : "Add item";
  const title = layout?.title ?? task.record;
  const closedLabel = book
    ? "Cancel booking"
    : loan
      ? "Record return"
      : "Complete";
  const startForm = (item: string) => {
    choose(item);
    next("form");
  };
  const utc = (s: string) => (s.length === 16 ? s + ":00Z" : s + "Z");
  function entry(row: Row) {
    return (
      <div key={row.id} className="trial-row">
        <div>
          <strong>{row.resource ? catalog(row.resource) : row.name}</strong>
          {row.resource && <span>{row.name}</span>}
          {row.due ? (
            <span className={dueBefore(row) ? "late" : ""}>
              {row.closed ? "Completed" : dueBefore(row) ? "Overdue" : "Due"} ·{" "}
              {row.due}
            </span>
          ) : (
            <span>
              {row.start?.slice(0, 16).replace("T", " ")} –{" "}
              {row.end?.slice(0, 16).replace("T", " ")} UTC
            </span>
          )}
        </div>
        {!row.closed && (
          <button
            type="button"
            onClick={() => commit({ type: "close", id: row.id })}
          >
            {closedLabel}
          </button>
        )}
      </div>
    );
  }
  const screens = [...(state?.definition.app.screens ?? [])].sort(
    (a, b) => Number(b.id === layout?.first) - Number(a.id === layout?.first),
  );
  if (layout?.week) screens.push({ id: "week", title: "Due this week" });
  const current = screens.find((s) => s.id === tab);
  return (
    <section className="trial" aria-label="Working preview">
      <div className="line">
        <small>
          {replay ? "Unreviewed copy · Temporary" : "Product Studio · Private"}
        </small>
        <span className="trial-status">
          {busy
            ? "Syncing…"
            : retry
              ? "Unconfirmed"
              : state?.opened
                ? (replay ? "Replay · " : "Saved · v") + state.data_version
                : "Local"}
        </span>
      </div>
      <h3 tabIndex={-1} ref={heading}>
        {title} {book ? "bookings" : loan ? "loans" : "tracker"}
      </h3>
      {error && (
        <p role="alert" className="trial-alert">
          {error}
        </p>
      )}
      <div
        role="status"
        className={notice === "Saved." ? "trial-announce" : ""}
      >
        {notice}
      </div>
      <fieldset disabled={busy}>
        {retry ? (
          <button onClick={() => void sync(retry)}>Retry save</button>
        ) : !state ? (
          <button onClick={() => void sync()}>Refresh preview</button>
        ) : !state.opened ? (
          <>
            <p>
              Try your task with fictional data. Records survive reloads in this
              workspace. Stopping the disposable demo clears them. Reopening
              discovery, editing the original idea or withdrawing clears this
              preview.
            </p>
            <button
              className="primary"
              onClick={() => commit({ type: "open" })}
            >
              Open working preview
            </button>
          </>
        ) : (
          <>
            <div className="trial-counts">
              <div>
                <b>{resources.length}</b>
                {track ? "Total" : "Catalog"}
              </div>
              <div>
                <b>{active.length}</b>
                {book ? "Booked" : loan ? "On loan" : "Open"}
              </div>
              <div>
                <b>
                  {book
                    ? resources.filter(
                        (r) => !active.some((a) => a.resource === r.id),
                      ).length
                    : filtered.length}
                </b>
                {book ? "Unbooked" : "Overdue"}
              </div>
            </div>
            <div
              className="trial-nav"
              role="group"
              aria-label="Preview screens"
            >
              {screens.map((s) => (
                <button
                  key={s.id}
                  aria-pressed={tab === s.id}
                  onClick={() => next(s.id)}
                >
                  {s.title}
                </button>
              ))}
            </div>
            <h4>{current?.title}</h4>
            {tab === "form" ? (
              <form
                onSubmit={(e) => {
                  e.preventDefault();
                  if (track) commit({ type: "add", name: name.trim(), due });
                  else if (loan)
                    commit({
                      type: "lend",
                      person: person.trim(),
                      resource,
                      due,
                    });
                  else
                    commit({
                      type: "reserve",
                      resource,
                      person: person.trim(),
                      start: utc(start),
                      end: utc(end),
                    });
                }}
              >
                {track ? (
                  <label>
                    {layout?.field}
                    <input
                      required
                      maxLength={80}
                      value={name}
                      onChange={(e) => rename(e.target.value)}
                    />
                  </label>
                ) : (
                  <>
                    <label>
                      {title}
                      <select
                        required
                        value={resource}
                        onChange={(e) => choose(e.target.value)}
                      >
                        <option value="">Choose an item</option>
                        {resources.map((r) => (
                          <option
                            key={r.id}
                            value={r.id}
                            disabled={
                              loan && active.some((a) => a.resource === r.id)
                            }
                          >
                            {r.name}
                          </option>
                        ))}
                      </select>
                    </label>
                    <label>
                      {layout?.field}
                      <input
                        required
                        maxLength={80}
                        placeholder="Fictional name"
                        value={person}
                        onChange={(e) => who(e.target.value)}
                      />
                    </label>
                  </>
                )}
                {book ? (
                  <>
                    <label>
                      Start · UTC
                      <input
                        required
                        type="datetime-local"
                        value={start}
                        onChange={(e) => from(e.target.value)}
                      />
                    </label>
                    <label>
                      End · UTC
                      <input
                        required
                        type="datetime-local"
                        value={end}
                        onChange={(e) => to(e.target.value)}
                      />
                    </label>
                  </>
                ) : (
                  <label>
                    Due date
                    <input
                      required
                      type="date"
                      value={due}
                      onChange={(e) => date(e.target.value)}
                    />
                  </label>
                )}
                <button className="primary" type="submit">
                  {formAction}
                </button>
              </form>
            ) : (
              <>
                {!shown.length && (
                  <p>
                    {tab === "week"
                      ? "Nothing due this week."
                      : tab === "filtered"
                        ? book
                          ? "No bookings yet."
                          : "Nothing overdue."
                        : "No records yet. Choose New item above."}
                  </p>
                )}
                {shown.map((r) => {
                  if (track || tab === "week" || tab === "filtered")
                    return entry(r);
                  const existing = active.filter((a) => a.resource === r.id);
                  if (loan && existing.length) return entry(existing[0]);
                  return (
                    <div key={r.id} className="trial-row">
                      <div>
                        <strong>{r.name}</strong>
                        <span>
                          {existing.length
                            ? existing.length + " scheduled"
                            : "Available"}
                        </span>
                      </div>
                      <button onClick={() => startForm(r.id)}>
                        {loan ? "Lend" : "Book"}
                      </button>
                    </div>
                  );
                })}
                {tab === "list" && !track && (
                  <form
                    className="trial-add"
                    onSubmit={(e) => {
                      e.preventDefault();
                      commit({ type: "add", name: name.trim() });
                    }}
                  >
                    <label>
                      New {title}
                      <input
                        required
                        maxLength={80}
                        placeholder="Record name"
                        value={name}
                        onChange={(e) => rename(e.target.value)}
                      />
                    </label>
                    <button type="submit">Add to catalog</button>
                  </form>
                )}
              </>
            )}
            {replay ? (
              <p>
                Seed replay ·{" "}
                {state.evidence.checks
                  .map((c) => c.id + " " + c.status)
                  .join(" · ")}
              </p>
            ) : (
              <>
                <PackagePanel
                  key={"handoff" + state.revision + state.evidence.version}
                  id={id}
                  revision={state.revision}
                />
                <Checks
                  key={state.revision}
                  evidence={state.evidence}
                  mode={task.mode}
                  commit={commit}
                />
                <LayoutEditor
                  key={state.revision + ":" + state.data_version}
                  history={state.history}
                  dates={!book}
                  total={rows.length}
                  fork={fork!}
                  apply={(layout) =>
                    commit({ type: "edit", layout, confirm: true })
                  }
                />
              </>
            )}
            <div className="line trial-foot">
              <span>{state.today} · UTC</span>
              <button onClick={() => void sync()}>Refresh preview</button>
              <button
                onClick={() => {
                  if (
                    confirm(
                      "Replace this preview’s records with its original examples?",
                    )
                  )
                    commit({ type: "reset", confirm: true });
                }}
              >
                Reset sample
              </button>
            </div>
            <p>
              Fictional records only · No external actions. The disposable
              workspace clears on shutdown.
            </p>
          </>
        )}
      </fieldset>
      {!replay && state?.opened && (
        <details>
          <summary>Optional model advice · Starting view</summary>
          <p>
            Guided mode costs $0. If you have a separate pilot operator account,
            copy this request into Product Studio in Pilot review. Only task
            type and goal reach the model after consent and review.
          </p>
          <label>
            Priority
            <select value={goal} onChange={(e) => setGoal(e.target.value)}>
              <option value="monitor">Monitor deadlines or bookings</option>
              <option value="find">Find records</option>
              <option value="enter">Add entries</option>
            </select>
          </label>
          <textarea
            readOnly
            aria-label="Layout request"
            value={JSON.stringify({
              revision: state.revision,
              mode: task.mode,
              goal,
            })}
          />
          <p>
            Use advice only for the matching revision. No change is applied
            automatically.
          </p>
        </details>
      )}
    </section>
  );
}
