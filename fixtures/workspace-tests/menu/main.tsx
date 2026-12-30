import {headers} from "./transport";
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
  const items: Record<string, number> = {};
  for (const r of rows) {
    const k = r.ingredient + " · " + r.unit;
    items[k] = (items[k] || 0) + r.amount;
  }
  return (
    <>
      <small>Your week / Kitchen</small>
      <h1>Sunday kitchen</h1>
      <p>Plan your week. Bring one list.</p>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          const v = Object.fromEntries(new FormData(e.currentTarget));
          void save({ ...v, amount: Number(v.amount) });
        }}
      >
        <label>
          Day
          <select name="day">
            {["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"].map((d) => (
              <option key={d}>{d}</option>
            ))}
          </select>
        </label>
        {["Meal", "Ingredient", "Amount", "Unit"].map((k) => (
          <label key={k}>
            {k}
            <input
              name={k.toLowerCase()}
              required
              type={k === "Amount" ? "number" : "text"}
              min={1}
            />
          </label>
        ))}
        <button disabled={busy}>Add</button>
      </form>
      {error && <p role="alert">{error}</p>}
      <section>
        <article>
          <h2>Menu</h2>
          {!rows.length &&
            (busy ? "Loading…" : "Add a meal to start your list.")}
          {rows.map((r, i) => (
            <p key={i}>
              <b>{r.day}</b> · {r.meal} / {r.ingredient}
            </p>
          ))}
        </article>
        <aside>
          <h2>Shopping list</h2>
          {Object.entries(items).map(([k, n]) => (
            <p key={k}>
              {k.split(" · ")[0]}{" "}
              <b>
                {n} {k.split(" · ")[1]}
              </b>
            </p>
          ))}
        </aside>
      </section>
    </>
  );
}
type Row = {
  day: string;
  meal: string;
  ingredient: string;
  unit: string;
  amount: number;
};
if (typeof document !== "undefined")
  createRoot(document.getElementById("app")!).render(<App />);
