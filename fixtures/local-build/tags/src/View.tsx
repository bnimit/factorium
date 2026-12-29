import { useEffect, useState } from "react";
import { days, request, type Write } from "./api";

function today() {
  const date = new Date();
  return new Date(+date - date.getTimezoneOffset() * 60000)
    .toISOString()
    .slice(0, 10);
}
const moods = ["Low", "Okay", "Good"];
export function View() {
  const [entries, set] = useState<Write[]>([]),
    [day, date] = useState(today),
    [tag, label] = useState(""),
    [filter, choose] = useState(""),
    [note, write] = useState(""),
    [mood, pick] = useState("Okay"),
    [busy, lock] = useState(true),
    [error, fail] = useState(""),
    [status, show] = useState(""),
    [ready, enable] = useState(false);
  const tags = [
    ...new Set(entries.flatMap((e) => (e.tag ? [e.tag] : []))),
  ].sort();
  const visible = entries.filter((e) => !filter || e.tag === filter);
  const active = entries.find((row) => row.day === day);
  function select(value: string, rows = entries) {
    const row = rows.find((r) => r.day === value);
    date(value);
    pick(row?.mood ?? "Okay");
    label(row?.tag ?? "");
    write(row?.note ?? "");
    fail("");
    show("");
  }
  async function sync(body?: Write) {
    lock(true);
    fail("");
    show("");
    try {
      const rows = await request(body);
      set(rows);
      if (body) choose("");
      enable(true);
      if (!body) select(today(), rows);
      show(body ? "Saved on this device." : "");
    } catch (e) {
      fail(e instanceof Error ? e.message : "Could not connect.");
    } finally {
      lock(false);
    }
  }
  useEffect(() => {
    void sync();
  }, []);
  const form = (
    <section>
      <h2>How did the day feel?</h2>
      <fieldset disabled={!ready}>
        <label>
          Day
          <input
            readOnly={busy}
            type="date"
            max={today()}
            value={day}
            onChange={(e) => select(e.target.value)}
          />
        </label>
        <div role="group" aria-label="Mood">
          {moods.map((m, i) => (
            <button
              key={m}
              disabled={busy}
              aria-pressed={m === mood}
              onClick={() => pick(m)}
            >
              <svg viewBox="0 0 44 44" width="44" aria-hidden="true">
                <circle
                  cx="22"
                  cy="22"
                  r="21"
                  fill={["#c4bbff", "#ffd662", "#87e2b7"][i]}
                />
                <path
                  d={
                    "M15 16v4 M29 16v4 M14 29 Q22 " + [20, 29, 38][i] + " 30 29"
                  }
                  stroke="#14213d"
                  strokeWidth="2.5"
                  strokeLinecap="round"
                  fill="none"
                />
              </svg>
              {m}
            </button>
          ))}
        </div>
        <label>
          Tag (optional)
          <input
            readOnly={busy}
            value={tag}
            maxLength={24}
            placeholder="Walk"
            onChange={(e) => label(e.target.value)}
          />
        </label>
        <label>
          Note (optional)
          <textarea
            readOnly={busy}
            maxLength={120}
            rows={3}
            value={note}
            placeholder="A moment to remember"
            onChange={(e) => write(e.target.value)}
          />
        </label>
        <button
          className="primary"
          aria-disabled={busy}
          disabled={!day || day > today()}
          onClick={() =>
            !busy &&
            sync({
              day,
              mood,
              note,
              tag: tag.trim() || null,
              revision: active?.revision ?? 0,
            })
          }
        >
          {busy && ready ? "Saving…" : active ? "Save correction" : "Save mood"}
        </button>
      </fieldset>
      {error && <p role="alert">{error}</p>}
      {!ready && !busy && (
        <button onClick={() => sync()}>Retry connection</button>
      )}
      <p role="status">{status}</p>
    </section>
  );
  const history = (
    <section>
      <h2>Recent days</h2>
      {entries.length > 1 ? (
        <p className="trend">
          Latest change · {entries[1].mood} → {entries[0].mood}
        </p>
      ) : (
        <p>Check in on two days to compare them.</p>
      )}
      <div aria-label="Filter by tag" role="group" className="filters">
        <button aria-pressed={!filter} onClick={() => choose("")}>
          All days ({entries.length})
        </button>
        {tags.map((t) => (
          <button key={t} aria-pressed={filter === t} onClick={() => choose(t)}>
            #{t} ({entries.filter((e) => e.tag === t).length})
          </button>
        ))}
      </div>
      <p aria-live="polite">
        Showing {visible.length} of {entries.length} days
      </p>
      {visible.map((r) => (
        <button
          className="day"
          key={r.day}
          onClick={() => select(r.day)}
          disabled={busy}
        >
          <time>{r.day}</time>
          <b>{r.mood}</b>
          <span>{r.note}</span>
          {r.tag && <small>#{r.tag}</small>}
        </button>
      ))}
      <small>Up to {days} recent entries. Select one to correct it.</small>
    </section>
  );
  return (
    <>
      <header>
        <h1>Daily reflections</h1>
        <p>One check-in per day · Local preview</p>
      </header>
      <div className="spread">
        {__FIRST__ ? (
          <>
            {form}
            {history}
          </>
        ) : (
          <>
            {history}
            {form}
          </>
        )}
      </div>
    </>
  );
}
