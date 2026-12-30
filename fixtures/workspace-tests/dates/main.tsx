import { headers } from "./transport";
import React, { useState, useEffect } from "react";
import { createRoot } from "react-dom/client";
import "./style.css";
export function App() {
  const [rows, set] = useState<Row[]>([]),
    [error, warn] = useState(""),
    [busy, wait] = useState(true);
  async function save(data?: object) {
    wait(true);
    try {
      const r = await fetch("/entries", {
        method: data ? "POST" : "GET",
        headers: headers(),
        body: JSON.stringify(data),
      });
      if (!r.ok) throw Error();
      set(await r.json());
      warn("");
    } catch {
      warn("Couldn’t complete that. Check the details or refresh.");
    } finally {
      wait(false);
    }
  }
  useEffect(() => {
    void save();
  }, []);
  const [actor, as] = useState("Ada"),
    [tool, type] = useState("");
  return (
    <>
      <small>Neighbourhood / 01</small>
      <h1>Tool circle</h1>
      <p>Share what you have. Borrow what you need.</p>
      <nav>
        Viewing as{" "}
        {["Ada", "Bea", "Cy"].map((a) => (
          <button key={a} aria-pressed={actor === a} onClick={() => as(a)}>
            {a}
          </button>
        ))}
      </nav>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          void save({ actor, tool, action: "list" });
        }}
      >
        <label>
          Tool name
          <input required value={tool} onChange={(e) => type(e.target.value)} />
        </label>
        <button disabled={busy}>List tool</button>
      </form>
      {error && <p role="alert">{error}</p>}
      <h2>Shared shelf</h2>
      <section>
        {!rows.length &&
          (busy ? "Loading…" : "Nothing listed yet. Add your first tool.")}
        {rows.map((t) => {
          const act = (action: string, borrower?: string) =>
            save({ actor, action, borrower, tool: t.name });
          return (
            <article key={t.name}>
              <small>From {t.owner}</small>
              <h2>{t.name}</h2>
              <b>{t.borrower ? "On loan to " + t.borrower : "Available"}</b>
              {t.due && <p>Due {t.due}</p>}
              {actor === t.owner && t.borrower && (
                <form
                  onSubmit={(e) => {
                    e.preventDefault();
                    void save({
                      actor,
                      tool: t.name,
                      action: "date",
                      due: new FormData(e.currentTarget).get("due"),
                    });
                  }}
                >
                  <label>
                    Due date
                    <input required name="due" type="date" />
                  </label>
                  <button disabled={busy}>Set date</button>
                </form>
              )}
              <div>
                {actor === t.owner ? (
                  t.borrower ? (
                    <button disabled={busy} onClick={() => act("return")}>
                      Return
                    </button>
                  ) : (
                    t.pending.map((n) => (
                      <button
                        key={n}
                        aria-label={
                          t.pending.length === 1 ? "Approve" : undefined
                        }
                        disabled={busy}
                        onClick={() => act("approve", n)}
                      >
                        Approve {n}
                      </button>
                    ))
                  )
                ) : (
                  !t.borrower &&
                  (t.pending.includes(actor) ? (
                    "Requested"
                  ) : (
                    <button disabled={busy} onClick={() => act("request")}>
                      Request
                    </button>
                  ))
                )}
              </div>
            </article>
          );
        })}
      </section>
    </>
  );
}
type Row = {
  name: string;
  owner: string;
  borrower: string | null;
  pending: string[];
  due: string | null;
};
if (typeof document !== "undefined")
  createRoot(document.getElementById("app")!).render(<App />);
