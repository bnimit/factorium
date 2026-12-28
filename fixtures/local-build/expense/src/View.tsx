import { useEffect, useRef, useState } from "react";
import { people, request, type Collection, type Write } from "./api";
export function money(c: number) {
  return (c / 100).toFixed(2);
}
export function View() {
  const [bill, set] = useState<Collection>(),
    [label, write] = useState(""),
    [price, enter] = useState(""),
    [busy, lock] = useState(true),
    [error, fail] = useState(""),
    [status, show] = useState("");
  const pending = useRef<Write | undefined>(undefined);
  async function sync(body?: Write) {
    lock(true);
    fail("");
    show("");
    try {
      const b = await request(body);
      set(b);
      pending.current = undefined;
      if (body) {
        write("");
        enter("");
        show("Item added.");
      }
    } catch (e) {
      fail(e instanceof Error ? e.message : "Could not connect.");
    } finally {
      lock(false);
    }
  }
  useEffect(() => {
    void sync();
  }, []);
  function add() {
    if (
      !label.trim() ||
      !/^\d{1,6}(\.\d{1,2})?$/.test(price) ||
      Number(price) <= 0
    ) {
      fail("Enter an item and a positive price with up to two decimals.");
      return;
    }
    const item = {
      id: pending.current?.id ?? crypto.randomUUID(),
      label: label.trim(),
      amount_cents: Math.round(Number(price) * 100),
      people,
    };
    pending.current = item;
    void sync(item);
  }
  const form = (
    <section>
      <h2>Line items</h2>
      <fieldset disabled={!bill || bill.items.length >= 50}>
        <label>
          Item name
          <input
            readOnly={busy}
            maxLength={80}
            placeholder="Lunch"
            value={label}
            onChange={(e) => write(e.target.value)}
          />
        </label>
        <label>
          Price
          <input
            readOnly={busy}
            inputMode="decimal"
            placeholder="0.00"
            value={price}
            onChange={(e) => enter(e.target.value)}
          />
        </label>
        <button
          className="primary"
          aria-disabled={busy}
          onClick={() => !busy && add()}
        >
          {busy ? "Working…" : pending.current ? "Retry save" : "Add item"}
        </button>
      </fieldset>
      {bill?.items.length === 50 && <p>All 50 lines are filled.</p>}
      {error && <p role="alert">{error}</p>}
      {!bill && !busy && (
        <button onClick={() => sync()}>Retry connection</button>
      )}
      <p role="status">{status}</p>
      {bill?.items.map((i) => (
        <p key={i.id} className="row">
          <span>{i.label}</span>
          <b>{money(i.amount_cents)}</b>
        </p>
      ))}
    </section>
  );
  const summary = (
    <section className="ticket">
      <h2>Allocation</h2>
      <p>
        Total <strong>{money(bill?.total_cents ?? 0)}</strong>
      </p>
      {bill?.shares_cents.map((share, i) => (
        <p key={i} className="row">
          Person {i + 1}
          <b>{money(share)}</b>
        </p>
      ))}
      <small>
        Any spare cents go to the first people in order. All shares add up to
        the total.
      </small>
    </section>
  );
  return (
    <>
      <header>
        <h1>Split the bill</h1>
        <p>{people} people · Equal shares · Local preview</p>
      </header>
      <div className="spread">
        {__FIRST__ ? (
          <>
            {form}
            {summary}
          </>
        ) : (
          <>
            {summary}
            {form}
          </>
        )}
      </div>
    </>
  );
}
