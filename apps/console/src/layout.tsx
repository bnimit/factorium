import { useState } from "react";
export type Layout = {
  title: string;
  field: string;
  week: boolean;
  first: string;
};
type Props = {
  history: Layout[];
  dates: boolean;
  total: number;
  apply: (l: Layout) => void;
  fork: () => void;
};
export function LayoutEditor({ history, dates, total, apply, fork }: Props) {
  const original = history.at(-1)!;
  const [draft, set] = useState(original),
    [command, type] = useState(""),
    [hint, tell] = useState("");
  const diff = [
    draft.title !== original.title && original.title + " → " + draft.title,
    draft.field !== original.field && original.field + " → " + draft.field,
    draft.first !== original.first && "Open " + draft.first + " first",
    draft.week !== original.week &&
      (draft.week ? "Add" : "Remove") +
        " Due this week · Today through Sunday inclusive, UTC. Excludes completed and overdue entries.",
  ].filter(Boolean);
  function parse() {
    const text = command.trim().replace(/[.?!]$/, "");
    const rename = /^rename (field|label) to (.+)$/i.exec(text);
    const first = /^(?:open|move) (list|form|filtered) first$/i.exec(text);
    tell("");
    if (
      dates &&
      /^(show me what is due this week( too)?|add due this week|due this week)$/i.test(
        text,
      )
    )
      set({ ...draft, week: true });
    else if (rename)
      set({
        ...draft,
        [rename[1].toLowerCase() === "field" ? "field" : "title"]: rename[2],
      });
    else if (first) set({ ...draft, first: first[1].toLowerCase() });
    else
      tell(
        "Choose a layout option below. Messages, payments and accounts are unavailable. Change the idea to revisit its scope.",
      );
  }
  return (
    <details className="trial-edit">
      <summary>Edit & compare · Revision {history.length} of 20</summary>
      {history.length >= 18 && (
        <p role="status">
          {20 - history.length} revisions left, including restores. Start a
          separate draft for more changes.
        </p>
      )}
      <fieldset disabled={history.length >= 20}>
        <label>
          Describe a change
          <input
            value={command}
            maxLength={120}
            onChange={(e) => type(e.target.value)}
            placeholder={
              dates ? "Show me what is due this week too" : "Move form first"
            }
          />
        </label>
        <button type="button" onClick={parse}>
          Propose change
        </button>
        <p>
          Try “Rename field to Name”, “Rename label to Item” or “Move form
          first”.
        </p>
        {hint && <p role="status">{hint}</p>}
        <label>
          Record label
          <input
            maxLength={48}
            value={draft.title}
            onChange={(e) => set({ ...draft, title: e.target.value })}
          />
        </label>
        <label>
          Name field
          <input
            maxLength={48}
            value={draft.field}
            onChange={(e) => set({ ...draft, field: e.target.value })}
          />
        </label>
        <label>
          Starting view
          <select
            value={draft.first}
            onChange={(e) => set({ ...draft, first: e.target.value })}
          >
            <option value="list">List</option>
            <option value="form">Entry form</option>
            <option value="filtered">Filtered view</option>
          </select>
        </label>
        {dates && (
          <label>
            <input
              type="checkbox"
              checked={draft.week}
              onChange={(e) => set({ ...draft, week: e.target.checked })}
            />{" "}
            Show Due this week
          </label>
        )}
        {history.length > 1 && (
          <div className="line">
            <button onClick={() => set(history.at(-2)!)}>Undo last edit</button>
            <select
              aria-label="Restore revision"
              value=""
              onChange={(e) => set(history[Number(e.target.value)])}
            >
              <option value="" disabled>
                Restore revision…
              </option>
              {history.slice(0, -1).map((l, i) => (
                <option key={i} value={i}>
                  #{i + 1} · {l.title} · {l.week ? "Week" : "Standard"}
                </option>
              ))}
            </select>
          </div>
        )}
        {!!diff.length && (
          <div className="trial-diff">
            <strong>Review changes</strong>
            <ul>
              {diff.map((d, i) => (
                <li key={i}>{d}</li>
              ))}
            </ul>
            <p>
              Keep all {total} records and the scope decision. Rerun entry,
              conflict and view checks. This clears downstream reviews.
            </p>
            <button
              className="primary"
              disabled={!draft.title.trim() || !draft.field.trim()}
              onClick={() => apply(draft)}
            >
              Apply revision
            </button>{" "}
            <button
              onClick={() => {
                set(original);
                tell("");
                type("");
              }}
            >
              Discard changes
            </button>
          </div>
        )}
      </fieldset>
      <button onClick={fork}>Copy idea into a new draft</button>
      <p>
        A copy starts with the original note and answers. Confirm rules again
        for fresh sample data. No approvals transfer.
      </p>
    </details>
  );
}
