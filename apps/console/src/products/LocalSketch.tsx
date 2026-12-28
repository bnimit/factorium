import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { TrialDesign } from "./Walkthrough";

export type LocalSubject = {
  version: number;
  spec: {
    title: string;
    widget: "timeline" | "receipt";
    primary: string;
    secondary: string;
    layout: "task-first" | "summary-first";
    rationale: string;
    screens: { acceptance: string; outcome: string }[];
  };
  settings: { amount: number; unit: string; skipped: boolean };
  objection: { approach: string; objection: string; mitigation: string };
  excluded: string[];
};

// Fixed local controls only. Neither the stylesheet nor the markup comes from a reply.
const styles = `
:host{display:block;min-width:0}
*{box-sizing:border-box}
article{color:#14213d;background:#fff;container-type:inline-size;font:16px/1.5 system-ui;border:1px solid #cbd5e1;border-radius:16px;overflow-wrap:anywhere;margin:auto}
article.phone{max-width:360px}
header{background:#efefff;border-radius:16px 16px 0 0;padding:16px 24px}
h2,h3,p{margin:0}h2{font-size:32px;line-height:1.2;letter-spacing:-.04em}h3{font-size:24px;letter-spacing:-.03em}
small{font-weight:700;color:#4338ca}
main{display:grid;padding:16px;gap:24px}
section{display:grid;gap:8px;min-width:0;align-content:start}
button,input,select{color:inherit;border:1px solid #94a3b8;border-radius:8px;font:inherit;background:white;max-width:100%;width:100%;padding:8px;min-height:44px}
button{font-weight:600;cursor:pointer}button:disabled{opacity:.65}
.save{background:#4338ca;color:white;border:0}
:focus-visible{outline:3px solid #14213d;outline-offset:2px}
[role=alert]{color:#9f1239}
ol{margin:0;list-style:none;padding:0;max-height:16rem;overflow:auto}
li{flex-wrap:wrap;border-bottom:1px solid #e2e8f0;display:flex;justify-content:space-between;gap:8px;padding:8px 0;font-variant-numeric:tabular-nums}
li span:nth-child(3){flex-basis:100%}b{white-space:nowrap}
@container(min-width:600px){main{grid-template-columns:1fr 1fr;padding:24px}}
`;
type Line = { label: string; cents: number; day: number; note: string };
function Task({
  subject,
  phone,
  report,
}: {
  subject: LocalSubject;
  phone: boolean;
  report?: (done: boolean) => void;
}) {
  const { spec, settings } = subject,
    journal = spec.widget === "timeline";
  const [lines, set] = useState<Line[]>([]),
    [label, write] = useState(journal ? "Okay" : "Lunch"),
    [amount, price] = useState("10.00"),
    [note, annotate] = useState(""),
    [editing, correct] = useState(false),
    [status, show] = useState(""),
    [failure, simulate] = useState(false),
    [busy, lock] = useState(false);
  const recovery = useRef<"untested" | "failed" | "retried">("untested");
  const snapshot = useRef("[]");
  const timer = useRef<number | undefined>(undefined);
  useEffect(() => () => window.clearTimeout(timer.current), []);
  const total = lines.reduce((a, b) => a + b.cents, 0),
    n = settings.amount;
  const money = (c: number) => (c / 100).toFixed(2);
  function save() {
    const cents = journal ? 0 : Math.round(Number(amount) * 100);
    if (
      !label.trim() ||
      (!journal && (!/^\d{1,6}(\.\d{1,2})?$/.test(amount) || cents <= 0))
    ) {
      show("Enter a name and a positive price with up to two decimals.");
      return;
    }
    if (failure) {
      recovery.current = "failed";
      report?.(false);
      show("Save failed. Your entry is still here.");
      simulate(false);
      return;
    }
    lock(true);
    show("Saving…");
    timer.current = window.setTimeout(() => {
      const day = (lines[0]?.day ?? 0) + (editing ? 0 : 1);
      const updated = [
        { label: label.trim(), cents, day, note },
        ...lines.slice(editing ? 1 : 0),
      ].slice(0, journal ? n : 50);
      snapshot.current = JSON.stringify(updated);
      set(updated);
      correct(false);
      annotate("");
      write(journal ? "Good" : "");
      price("");
      lock(false);
      show("Saved in this sketch.");
      if (recovery.current === "failed") recovery.current = "retried";
      report?.(updated.length >= 2 && recovery.current === "retried");
    }, 180);
  }
  const entry = (
    <section>
      <h3>{journal ? "Check in" : "Line item"}</h3>
      {journal ? (
        <label>
          Mood
          <select
            disabled={busy}
            value={label}
            onChange={(e) => write(e.target.value)}
          >
            {["Okay", "Good", "Low"].map((m) => (
              <option key={m}>{m}</option>
            ))}
          </select>
        </label>
      ) : (
        <>
          <label>
            Item name
            <input
              disabled={busy}
              value={label}
              maxLength={80}
              onChange={(e) => write(e.target.value)}
            />
          </label>
          <label>
            Price
            <input
              disabled={busy}
              inputMode="decimal"
              value={amount}
              onChange={(e) => price(e.target.value)}
            />
          </label>
        </>
      )}
      {journal && (
        <label>
          Optional fictional note
          <input
            maxLength={120}
            disabled={busy}
            value={note}
            onChange={(e) => annotate(e.target.value)}
          />
        </label>
      )}
      <button
        className="save"
        disabled={busy || (!journal && lines.length === 50)}
        onClick={save}
      >
        {status.startsWith("Save failed")
          ? "Retry save"
          : editing
            ? "Save correction"
            : spec.primary}
      </button>
      <button
        disabled={busy || failure}
        onClick={() => {
          simulate(true);
          show("The next save will fail.");
        }}
      >
        Simulate save error
      </button>
      <p
        role={
          status.startsWith("Save failed") || status.startsWith("Enter")
            ? "alert"
            : "status"
        }
      >
        {status}
      </p>
    </section>
  );
  const summary = (
    <section>
      <h3>{spec.secondary}</h3>
      {journal && lines.length > 1 && (
        <p>
          Latest change · {lines[1].label} → {lines[0].label}
        </p>
      )}
      {journal && lines.length > 0 && (
        <button
          disabled={busy || editing}
          onClick={() => {
            write(lines[0].label);
            annotate(lines[0].note);
            correct(true);
            show("Editing the latest day.");
          }}
        >
          Correct latest entry
        </button>
      )}
      {!lines.length ? (
        <p>
          {journal
            ? "No check-ins yet. Each save represents a new day."
            : "No items yet."}
        </p>
      ) : (
        <>
          <ol>
            {lines.map((l, i) => (
              <li key={i}>
                <span>{journal ? "Day " + l.day : l.label}</span>
                <b>{journal ? l.label : money(l.cents)}</b>
                {l.note && <span>{l.note}</span>}
              </li>
            ))}
          </ol>
          {!journal && (
            <>
              <strong>Total {money(total)}</strong>
              <ol>
                {Array.from({ length: n }, (_, i) => (
                  <li key={i}>
                    Person {i + 1}
                    <b>
                      {money(Math.floor(total / n) + (i < total % n ? 1 : 0))}
                    </b>
                  </li>
                ))}
              </ol>
            </>
          )}
          <button
            disabled={busy}
            onClick={() => {
              if (recovery.current === "failed") recovery.current = "untested";
              set(JSON.parse(snapshot.current));
              correct(false);
              annotate("");
              write(journal ? "Okay" : "");
              price("");
              simulate(false);
              show("Saved entries restored in simulation.");
            }}
          >
            Simulate reload
          </button>
        </>
      )}
    </section>
  );
  return (
    <article className={phone ? "phone" : ""}>
      <header>
        <small>
          SKETCH · {n} {settings.unit}
        </small>
        <h2>{spec.title}</h2>
      </header>
      <main>
        {spec.layout === "task-first" ? (
          <>
            {entry}
            {summary}
          </>
        ) : (
          <>
            {summary}
            {entry}
          </>
        )}
      </main>
    </article>
  );
}

export function LocalSketch({
  design,
  report,
}: {
  design: Pick<TrialDesign, "subject"> | { subject: LocalSubject };
  report?: (done: boolean) => void;
}) {
  const subject = design.subject as LocalSubject;
  const host = useRef<HTMLDivElement>(null);
  const [root, mount] = useState<ShadowRoot>(),
    [phone, resize] = useState(false),
    [reset, restart] = useState(0);
  useEffect(() => {
    const node = host.current;
    if (!node) return;
    const shadow = node.shadowRoot ?? node.attachShadow({ mode: "open" });
    const sheet = new CSSStyleSheet();
    sheet.replaceSync(styles);
    shadow.adoptedStyleSheets = [sheet];
    mount(shadow);
  }, []);
  const s = subject.spec;
  if (
    !s ||
    !["timeline", "receipt"].includes(s.widget) ||
    !["summary-first", "task-first"].includes(s.layout)
  )
    return <p role="alert">Unrecognized sketch.</p>;
  return (
    <section aria-label="Interactive sketch">
      <p>
        Version {subject.version} · Fictional data. Reload and saving are
        simulated. A page refresh clears entries.
      </p>
      <p>{s.rationale}</p>
      <ul>
        {s.screens.map((g) => (
          <li key={g.acceptance}>{g.outcome}</li>
        ))}
      </ul>
      <p>
        {subject.objection.approach} {subject.objection.objection}{" "}
        {subject.objection.mitigation}
      </p>
      <p>Outside this design · {subject.excluded.join(", ")}</p>
      <div className="plan-tools">
        <button aria-pressed={phone} onClick={() => resize(true)}>
          Phone
        </button>
        <button aria-pressed={!phone} onClick={() => resize(false)}>
          Desktop
        </button>
        <button
          onClick={() => {
            restart(reset + 1);
            report?.(false);
          }}
        >
          Reset sketch
        </button>
      </div>
      <div ref={host} />
      {root &&
        createPortal(
          <Task key={reset} subject={subject} phone={phone} report={report} />,
          root,
        )}
    </section>
  );
}
