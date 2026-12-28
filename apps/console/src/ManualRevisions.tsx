import React, { useState } from "react";
import { RevisionSource } from "./RevisionSource";
import { Diff } from "./Workflow";
import { CopyOutput } from "./CopyOutput";

export type Case = { presses: string[] } & (
  | { buttons: string[] }
  | { label: string; expected: string }
  | {
      field: "body" | "title";
      comparison: "equals" | "contains";
      expected: string;
    }
);
type Row = {
  id: string;
  number: number;
  source: string;
  created: number;
  expires: number;
  digest: string;
  parent: string | null;
  parent_digest: string | null;
  role: string;
  model: string;
  micros: number;
  cases: Case[];
  outcome: {
    state: string;
    runner?: string;
    failed?: number[];
    presentation?: number[];
    observations?: string[];
    validation?: unknown;
  };
};
export type Book = {
  rows: Row[];
  version: string;
  days: number;
  selected: string | null;
  restore: string | null;
  verified: string | null;
  runner: string;
};
export type Operation = "restore" | "delete" | "test";

function description(c: Case) {
  const goal =
    "buttons" in c
      ? "buttons " + c.buttons.join(" · ")
      : "label" in c
        ? "body “" + c.expected + "” or “" + c.label + ": " + c.expected + "”"
        : c.field + " " + c.comparison + " “" + c.expected + "”";
  return (c.presses.join(" → ") || "Start") + " · " + goal;
}

export function CaseList({ cases }: { cases: Case[] }) {
  return cases.length ? (
    <ol>
      {cases.map((c, i) => (
        <li key={i}>{description(c)}</li>
      ))}
    </ol>
  ) : (
    <p>Interface and replay only. Add an expectation to check behavior.</p>
  );
}

function split(value: string) {
  return value.trim() ? value.split(",").map((x) => x.trim()) : [];
}

export function Checks({
  saved,
  draft,
  setDraft,
  automatic,
  setAutomatic,
  disabled,
  test,
}: {
  saved: Case[];
  draft: Case[];
  setDraft: (items: Case[]) => void;
  automatic: boolean;
  setAutomatic: (value: boolean) => void;
  disabled: boolean;
  test?: () => void;
}) {
  const [presses, setPresses] = useState("");
  const [expected, setExpected] = useState("");
  const [kind, setKind] = useState("body");
  const [label, setLabel] = useState("");
  const bytes = (s: string) => new TextEncoder().encode(s).length;
  const invalidLabel =
    kind === "labeled" &&
    (!/^[\p{L}\p{N} ]+$/u.test(label) ||
      label !== label.trim() ||
      bytes(label) > 48 ||
      expected !== expected.trim() ||
      /[\t\r\n\u2028\u2029]/.test(expected) ||
      bytes(expected) > 256);
  const actions = split(presses);
  const count = saved.length + draft.length;
  const expectedCase: Case =
    kind === "buttons"
      ? { presses: actions, buttons: split(expected) }
      : kind === "labeled"
        ? { presses: actions, label, expected }
        : {
            presses: actions,
            field: kind === "title" ? "title" : "body",
            comparison: kind === "contains" ? "contains" : "equals",
            expected,
          };
  return (
    <div className="manual-checks">
      <label className="check">
        <input
          type="checkbox"
          checked={automatic}
          disabled={disabled}
          onChange={(e) => setAutomatic(e.target.checked)}
        />
        Run local checks after this Build
      </label>
      <details>
        <summary>Regression checks · {count} of 12</summary>
        <p>
          Each check starts fresh and runs twice in offline Docker. The model
          never receives these tests.
        </p>
        {saved.length > 0 && (
          <>
            <h3>Saved with this source</h3>
            <CaseList cases={saved} />
          </>
        )}
        {draft.length > 0 && (
          <ol start={saved.length + 1}>
            {draft.map((c, i) => (
              <li key={i}>
                {description(c)}{" "}
                <button
                  disabled={disabled}
                  onClick={() => setDraft(draft.filter((_, n) => n !== i))}
                >
                  Remove
                </button>
              </li>
            ))}
          </ol>
        )}
        <label>
          Button presses in order
          <input
            disabled={disabled}
            value={presses}
            placeholder="Add, Add, Reset · leave blank for start"
            onChange={(e) => setPresses(e.target.value)}
          />
        </label>
        <label>
          Check
          <select
            disabled={disabled}
            value={kind}
            onChange={(e) => setKind(e.target.value)}
          >
            <option value="body">Body equals</option>
            <option value="labeled">Body value with optional label</option>
            <option value="contains">Body contains</option>
            <option value="title">Title equals</option>
            <option value="buttons">Buttons in exact order</option>
          </select>
        </label>
        {kind === "labeled" && (
          <>
            <label>
              Allowed label
              <input
                disabled={disabled}
                value={label}
                placeholder="Total"
                onChange={(e) => setLabel(e.target.value)}
              />
            </label>
            <p>
              Allow the whole value alone or after this label and a colon. Only
              spacing around the colon and outer spaces may vary. Use letters,
              numbers and spaces for the label (48 bytes maximum) and a
              single-line value (256 bytes maximum).
            </p>
          </>
        )}
        <label>
          Expected result
          <input
            disabled={disabled}
            value={expected}
            placeholder={kind === "buttons" ? "Add, Reset" : "0"}
            onChange={(e) => setExpected(e.target.value)}
          />
        </label>
        <div className="actions">
          <button
            disabled={
              disabled ||
              !expected.trim() ||
              invalidLabel ||
              count >= 12 ||
              actions.length > 32 ||
              actions.includes("")
            }
            onClick={() => {
              setDraft([...draft, expectedCase]);
              setExpected("");
              setPresses("");
            }}
          >
            Add check
          </button>
          {test && (
            <button disabled={disabled || draft.length === 0} onClick={test}>
              Save &amp; test current revision
            </button>
          )}
        </div>
        <p>
          Added checks go with the next Build unless you save them to the
          current revision. Saved checks carry forward to its changes.
        </p>
      </details>
    </div>
  );
}

const labels: Record<string, string> = {
  passed: "Behavior passed",
  interface: "Interface only",
  failed: "Check failed",
  rejected: "Source rejected",
  incomplete: "Interrupted · retest",
  inconclusive: "Inconclusive · check Docker",
  untested: "Untested",
};
export function stateLabel(book: Book, row: Row) {
  return row.outcome.runner && row.outcome.runner !== book.runner
    ? "Worker changed · retest"
    : labels[row.outcome.state] || "Unknown";
}

export function ManualRevisions({
  book,
  current,
  locked,
  remote,
  act,
  usd,
}: {
  book: Book;
  current?: string;
  locked: boolean;
  remote: boolean;
  act: (op: Operation, id: string, cases?: Case[]) => void;
  usd: (n: number) => string;
}) {
  const [picked, setPicked] = useState("");
  const [other, setOther] = useState("");
  const [deleting, setDeleting] = useState<string>();
  const rows = [...book.rows].reverse();
  const row =
    rows.find((r) => r.id === picked) ||
    rows.find((r) => r.id === current) ||
    rows[0];
  if (!row) return null;
  const options = rows.filter((r) => r !== row);
  const before =
    options.find((r) => r.id === other) ||
    options.find((r) => r.id === row.parent) ||
    options[0];
  const passed = rows.find((r) => r.id === book.verified);
  const parent = rows.find((r) => r.id === row.parent);
  const result = row.outcome;
  const confirm = deleting === row.id;
  return (
    <section className="manual-history">
      <h2>Revision history</h2>
      <p>
        Latest V{rows[0].number} ·{" "}
        {passed
          ? "Last behavior pass V" + passed.number
          : "No behavior pass yet"}{" "}
        · {rows.length} saved
      </p>
      <label>
        Inspect revision
        <select
          value={row.id}
          disabled={locked}
          onChange={(e) => {
            setPicked(e.target.value);
            setOther("");
            setDeleting(undefined);
          }}
        >
          {rows.map((r) => (
            <option key={r.id} value={r.id}>
              V{r.number} · {stateLabel(book, r)}
              {current === r.id ? " · In workspace" : ""}
            </option>
          ))}
        </select>
      </label>
      <p>
        {row.role === "frontend" ? "Frontend engineer" : row.role} · {row.model}{" "}
        · {usd(row.micros)}
        <br />
        {new Date(row.created * 1000).toLocaleString()} · Expires{" "}
        {new Date(row.expires * 1000).toLocaleDateString()}
      </p>
      <div className="actions">
        <button
          disabled={locked || (current === row.id && book.selected === current)}
          onClick={() => act("restore", row.id)}
        >
          Restore V{row.number}
        </button>
        {!remote && (
          <button disabled={locked} onClick={() => act("test", row.id)}>
            Retest locally
          </button>
        )}
        <button
          disabled={locked}
          onClick={() =>
            confirm ? act("delete", row.id) : setDeleting(row.id)
          }
        >
          {confirm ? "Confirm removal" : "Delete revision"}
        </button>
        {confirm && (
          <button disabled={locked} onClick={() => setDeleting(undefined)}>
            Cancel
          </button>
        )}
      </div>
      {confirm && (
        <p>
          Removes this saved revision and discards the last agent reply.
          Downloads and billing records remain.
        </p>
      )}
      <details>
        <summary>
          {stateLabel(book, row)} · {row.cases.length} behavior checks
        </summary>
        <CaseList cases={row.cases} />
        {result.observations?.map((v, i) => (
          <p key={i}>
            {result.failed?.includes(i + 1)
              ? "Failed"
              : result.presentation?.includes(i + 1)
                ? "Presentation difference"
                : "Observed"}{" "}
            {i + 1} · {v}
          </p>
        ))}
        {result.validation != null && (
          <pre>{JSON.stringify(result.validation, null, 2)}</pre>
        )}
      </details>
      <details>
        <summary>Source and identity · V{row.number}</summary>
        <p>
          Revision ID · {row.id}{" "}
          <CopyOutput label="revision ID" text={row.id} />
        </p>
        <p>SHA-256 · {row.digest}</p>
        {row.parent_digest && (
          <p>
            Parent {parent ? "V" + parent.number : "source"} ·{" "}
            {row.parent_digest}
            {row.parent_digest === row.digest ? " · Identical bytes" : ""}
          </p>
        )}
        <RevisionSource source={row.source} copyLabel="saved source" />
      </details>
      {before && (
        <details>
          <summary>Compare saved versions</summary>
          <label>
            Compare V{row.number} with
            <select
              value={before.id}
              onChange={(e) => setOther(e.target.value)}
            >
              {options.map((r) => (
                <option key={r.id} value={r.id}>
                  V{r.number}
                </option>
              ))}
            </select>
          </label>
          {row.source === before.source ? (
            <p>Identical source bytes.</p>
          ) : (
            <Diff
              a={before.source}
              b={row.source}
              before={before.number}
              revision={row.number}
            />
          )}
        </details>
      )}
    </section>
  );
}
