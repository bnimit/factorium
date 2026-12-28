import { createRoot } from "react-dom/client";
import { useEffect, useState } from "react";
import { week } from "./domain.mjs";
import "./style.css";

document.title = "Daylight · Mood journal";
const labels = ["Low", "Uneasy", "Okay", "Good", "Great"];
const mouths = [
  "M25 45Q34 33 43 45",
  "M27 43L41 39",
  "M26 41H42",
  "M24 38Q34 49 44 38",
  "M23 37Q34 55 45 37Z",
];
const shapes = [
  "M3 34C3 18 14 8 34 8S65 18 65 34 54 60 34 60 3 50 3 34",
  "M3 46Q1 60 14 61H54Q68 60 64 47L44 12Q34 -4 24 12Z",
  "M6 19Q6 6 19 6H49Q62 6 62 19V49Q62 62 49 62H19Q6 62 6 49Z",
  "M34 9C48 -6 64 12 58 23 75 33 65 52 52 51 49 69 24 70 19 53 0 56 -3 33 9 26 1 10 22 -3 34 9",
  "M34 1 42 12 55 8 56 21 67 27 60 38 65 51 51 53 45 66 34 60 21 66 16 54 2 50 8 38 1 26 14 21 15 8 27 12Z",
];
function Face({ m }: { m: number }) {
  return (
    <svg viewBox="0 0 68 68" aria-hidden="true">
      <path
        d={shapes[m - 1]}
        fill={["#bfb1ed", "#f89e85", "#bfd8ec", "#a6d8ac", "#ffca44"][m - 1]}
      />
      <g fill="currentColor">
        <ellipse cx="26" cy="29" rx="2.3" ry="3.5" />
        <ellipse cx="42" cy="29" rx="2.3" ry="3.5" />
      </g>
      <path
        d={mouths[m - 1]}
        fill={m === 5 ? "currentColor" : "none"}
        stroke="currentColor"
        strokeWidth="2.8"
        strokeLinecap="round"
      />
    </svg>
  );
}

type Entry = { day: string; mood: number; note: string; revision: number };
const days = week(new Date());
const today = days[6];
const display = (day: string, short = false) =>
  new Date(day + "T12:00:00").toLocaleDateString(
    "en-US",
    short ? { weekday: "short" } : { month: "short", day: "numeric" },
  );
const ticket =
  location.hash.slice(1) || sessionStorage.getItem("preview") || "";
history.replaceState(null, "", location.pathname);
sessionStorage.setItem("preview", ticket);

async function api(data?: Entry) {
  const resp = await fetch("/entries", {
    method: data ? "POST" : "GET",
    headers: {
      Authorization: "Bearer " + ticket,
      "Content-Type": "application/json",
    },
    body: data ? JSON.stringify(data) : undefined,
    signal: AbortSignal.timeout(12000),
  });
  if (!resp.ok) throw new Error(String(resp.status));
  return resp.json();
}
function Journal() {
  const [items, setItems] = useState<Entry[]>([]);
  const [draft, edit] = useState<Entry>({
    day: today,
    note: "",
    mood: 0,
    revision: 0,
  });
  const [state, set] = useState("loading");
  const [message, say] = useState("");
  const busy = state === "loading" || state === "saving";
  function choose(day: string, list = items) {
    edit(
      list.find((r) => r.day === day) || {
        day,
        note: "",
        mood: 0,
        revision: 0,
      },
    );
    say("");
    set("ready");
  }
  async function load() {
    set("loading");
    try {
      const rows: Entry[] = await api();
      setItems(rows);
      choose(draft.day, rows);
      set("ready");
    } catch {
      set("offline");
      say("Couldn’t load this journal. Check the preview and try again.");
    }
  }
  useEffect(() => {
    void load();
  }, []);
  async function submit() {
    set("saving");
    say("Saving…");
    try {
      const row: Entry = await api(draft);
      setItems(
        [row, ...items.filter((r) => r.day !== row.day)].sort((a, b) =>
          b.day.localeCompare(a.day),
        ),
      );
      edit(row);
      say("Check-in saved.");
      set("ready");
    } catch (error) {
      const code = error instanceof Error ? error.message : "";
      say(
        code === "409"
          ? "This day changed elsewhere. Copy your note before reloading."
          : code === "403"
            ? "Preview ended. Reopen it from Factorium."
            : "Save unconfirmed. Your draft is here. Try saving again.",
      );
      set(code === "409" ? "conflict" : "error");
    }
  }
  const recent = items.filter((r) => days.includes(r.day));
  const selected = items.find((r) => r.day === draft.day);
  const changed =
    draft.note !== (selected?.note || "") ||
    draft.mood !== (selected?.mood || 0);
  const selectDay = (day: string) => {
    if (
      day !== draft.day &&
      (!changed || confirm("Discard the unsaved check-in?"))
    )
      choose(day);
  };
  const disabled = busy || state === "offline";
  return (
    <>
      <header>
        <strong>
          <Face m={5} />
          Daylight
        </strong>
        <span>Offline demo · Fictional entries only</span>
      </header>
      <div className="spread">
        <form
          onSubmit={(e) => {
            e.preventDefault();
            void submit();
          }}
        >
          <div className="date">
            <span>
              {draft.day === today ? "Today" : "Check-in"} ·{" "}
              {display(draft.day)}
            </span>
            {draft.day !== today && (
              <button
                type="button"
                disabled={disabled}
                onClick={() => selectDay(today)}
              >
                Back to today
              </button>
            )}
          </div>
          <h1>
            {draft.day === today
              ? "How do you feel today?"
              : "How did you feel?"}
          </h1>
          <fieldset disabled={disabled}>
            <legend>Choose a mood</legend>
            <div className="faces">
              {labels.map((s, i) => (
                <button
                  type="button"
                  aria-pressed={draft.mood === i + 1}
                  key={s}
                  onClick={() => {
                    edit({ ...draft, mood: i + 1 });
                    say("");
                  }}
                >
                  <Face m={i + 1} />
                  {s}
                </button>
              ))}
            </div>
            <label htmlFor="note">
              A little context <small>Optional</small>
            </label>
            <textarea
              id="note"
              rows={4}
              maxLength={280}
              value={draft.note}
              placeholder="What stood out?"
              onChange={(e) => {
                edit({ ...draft, note: e.target.value });
                say("");
              }}
            />
            <button
              className="save"
              disabled={
                !draft.mood ||
                (!changed && state !== "error") ||
                state === "conflict"
              }
            >
              {state === "saving"
                ? "Saving…"
                : draft.revision
                  ? "Save changes"
                  : "Save check-in"}
            </button>
          </fieldset>
          <p role="status">
            {state === "loading" ? "Opening journal…" : message}
          </p>
          {(state === "offline" || state === "conflict") && (
            <button
              type="button"
              onClick={() => {
                if (!changed || confirm("Discard the unsaved check-in?"))
                  void load();
              }}
            >
              Reload journal
            </button>
          )}
        </form>
        <aside>
          <h2>Last seven days</h2>
          <p>{recent.length} of 7 days recorded</p>
          <div className="week">
            {days.map((day) => {
              const entry = items.find((r) => r.day === day);
              return (
                <button
                  type="button"
                  key={day}
                  disabled={disabled}
                  aria-pressed={day === draft.day}
                  aria-label={
                    display(day) +
                    ", " +
                    (entry ? labels[entry.mood - 1] : "No entry")
                  }
                  onClick={() => selectDay(day)}
                >
                  {display(day, true)}
                  {entry ? <Face m={entry.mood} /> : <span>·</span>}
                  {day.slice(-2)}
                </button>
              );
            })}
          </div>
          <h2>Journal</h2>
          {!items.length && state === "ready" && (
            <p>Choose a day above to add your first check-in.</p>
          )}
          {items.map((e) => (
            <button
              type="button"
              disabled={disabled}
              key={e.day}
              className="row"
              onClick={() => selectDay(e.day)}
            >
              <Face m={e.mood} />
              <span>
                <b>{labels[e.mood - 1]}</b>
                {e.note && <span>{e.note}</span>}
              </span>
              <time dateTime={e.day}>{display(e.day)}</time>
            </button>
          ))}
        </aside>
      </div>
    </>
  );
}
createRoot(document.getElementById("app")!).render(<Journal />);
