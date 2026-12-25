import { useState, useEffect } from "react";
import { WorkPlan, type Work } from "./WorkPlan";
import type { Product } from "./Workspace";
import {
  Acceptance,
  type Contract,
  type WalkthroughPlan,
} from "./Architecture";
import { ReviewedTurn, type Commit } from "./Conversation";

export type CreatorDesignData = {
  local_builder?: boolean;
  local_evaluator?: boolean;
  work?: Work;
  work_provider?: string;
  design_review: boolean;
  components?: {
    design?: { proposal: WalkthroughPlan["sketch"] };
    lead?: { proposal: WalkthroughPlan["model"] };
    qa?: { proposal: WalkthroughPlan["criteria"] };
  };
  walkthrough?: Contract;
};
const captions = {
  title: "App title",
  field: "Field label",
  action: "Save button label",
  records: "Saved entries heading",
  empty: "Empty list message",
  error: "Invalid entry message",
};
export function Walkthrough({ w }: { w: Contract }) {
  const { sketch: s, model } = w.plan;
  const [list, view] = useState(false),
    [value, type] = useState(""),
    [record, save] = useState(""),
    [error, invalid] = useState(false);
  const tabs = s.navigation === "tabs";
  function add() {
    if (
      model.format === "count"
        ? !/^(0|[1-9]\d{0,5})$/.test(value)
        : !value.trim()
    ) {
      invalid(true);
      return;
    }
    save(value);
    type("");
    invalid(false);
    view(true);
  }
  return (
    <>
      <section className="walkthrough" aria-label="Design walkthrough">
        <strong>Design walkthrough · fictional data</strong>
        <h2>{s.title}</h2>
        <p>Try one entry. Refreshing this page clears the sample.</p>
        {tabs && (
          <div>
            <button aria-pressed={!list} onClick={() => view(false)}>
              New entry
            </button>
            <button aria-pressed={list} onClick={() => view(true)}>
              {s.records}
            </button>
          </div>
        )}
        {list ? (
          <>
            <h3>{s.records}</h3>
            <p role="status">{record || s.empty}</p>
            {!tabs && (
              <button onClick={() => view(false)}>Back to entry</button>
            )}
          </>
        ) : (
          <>
            <label>
              {s.field}
              <input
                value={value}
                aria-invalid={error}
                maxLength={100}
                onChange={(e) => type(e.target.value)}
              />
            </label>
            {error && <p role="alert">{s.error}</p>}
            <button className="primary" onClick={add}>
              {s.action}
            </button>
          </>
        )}
      </section>
      <Acceptance w={w} />
    </>
  );
}
export function CreatorDesign({
  doc,
  commit,
  mark,
}: {
  doc: Product;
  commit: Commit;
  mark: (b: boolean) => void;
}) {
  const c = doc.creator!,
    w = c.walkthrough,
    a = c.components;
  const [editing, edit] = useState(false),
    [ack, agree] = useState(false);
  const [sketch, set] = useState(
    w?.plan.sketch ||
      a?.design?.proposal || {
        title: "",
        navigation: "tabs",
        field: "",
        action: "Save",
        records: "Saved entries",
        empty: "No entries yet",
        error: "Enter a valid value",
      },
  );
  const [model, configure] = useState(
    w?.plan.model ||
      a?.lead?.proposal || {
        entity: "Entry",
        property: "value",
        format: "text",
        storage: "indexeddb",
        write: "add",
        read: "list",
      },
  );
  const example = (w?.plan.criteria || a?.qa?.proposal)?.[0];
  const [input, type] = useState(example?.input || "");
  const role = (["design", "lead", "qa"] as const).find((k) => !a?.[k]);
  const count = model.format === "count";
  const valid = count ? /^[1-9]\d{0,5}$/.test(input) : input.trim().length > 0;
  function start(b: boolean) {
    mark(b);
    edit(b);
    agree(false);
  }
  function draft() {
    const edge = example?.boundary ?? "A";
    const boundary = count
      ? "0"
      : edge !== input
        ? edge
        : input === "A"
          ? "B"
          : "A";
    commit("design", {
      plan: {
        sketch,
        model,
        criteria: [
          {
            id: "AC1",
            requirement: "R1",
            owner: "qa",
            severity: "critical",
            method: "save_reload",
            input,
            expected: input,
            boundary,
            negative: count ? "-1" : "",
            error: sketch.error,
          },
        ],
      },
    });
  }
  const [expired, expire] = useState(false);
  useEffect(() => {
    if (!w) return;
    const timer = setTimeout(
      () => expire(true),
      w.subject.until * 1000 - Date.now(),
    );
    return () => clearTimeout(timer);
  }, [w]);
  const state = expired ? "stale" : w?.state;
  return (
    <section>
      <h2>Design one local record</h2>
      <p>
        <strong>{c.release?.scope.requirement}</strong> ·{" "}
        {c.release?.scope.success}
      </p>
      <p>
        Use this path only if saving one value and finding it after reload
        covers the entire critical requirement. Otherwise narrow the release
        first.
      </p>
      {editing ? (
        <>
          <label>
            Navigation
            <select
              value={sketch.navigation}
              onChange={(e) => set({ ...sketch, navigation: e.target.value })}
            >
              <option value="tabs">Two views</option>
              <option value="steps">Step by step</option>
            </select>
          </label>
          {(Object.keys(captions) as (keyof typeof captions)[]).map((k) => (
            <label key={k}>
              {captions[k]}
              <input
                maxLength={100}
                value={sketch[k]}
                onChange={(e) => set({ ...sketch, [k]: e.target.value })}
              />
            </label>
          ))}
          <label>
            Entry type
            <select
              value={model.format}
              onChange={(e) => {
                configure({ ...model, format: e.target.value });
                type("");
              }}
            >
              <option value="text">Text</option>
              <option value="count">Whole number</option>
            </select>
          </label>
          <label>
            Fictional example to save {count ? "(1–999999)" : ""}
            <input
              maxLength={100}
              value={input}
              onChange={(e) => type(e.target.value)}
            />
          </label>
          <details>
            <summary>Data names</summary>
            {(["entity", "property"] as const).map((k) => (
              <label key={k}>
                Record {k}
                <input
                  value={model[k]}
                  maxLength={40}
                  onChange={(e) => configure({ ...model, [k]: e.target.value })}
                />
              </label>
            ))}
          </details>
          <p>Saving replaces the previous design and clears its approvals.</p>
          <button
            className="primary"
            disabled={
              !valid ||
              !Object.values({ ...sketch, ...model }).every((v) => v.trim())
            }
            onClick={draft}
          >
            Save design
          </button>
          <button onClick={() => start(false)}>Close editor</button>
        </>
      ) : (
        <>
          {a && (
            <details>
              <summary>Simulated design suggestions</summary>
              <pre>
                {JSON.stringify(
                  Object.values(a).map((v) => v.proposal),
                  null,
                  2,
                )}
              </pre>
            </details>
          )}
          {!w && c.simulation && role && (
            <ReviewedTurn agent={role} doc={doc} commit={commit} />
          )}
          {w && (
            <>
              <Walkthrough w={w} />
              <p role="status">Design review · {state}</p>
              {w.reason && <p>{w.reason}</p>}
              {state === "draft" &&
                (c.design_review ? (
                  <>
                    <label>
                      <input
                        type="checkbox"
                        checked={ack}
                        onChange={(e) => agree(e.target.checked)}
                      />{" "}
                      This check covers my full requirement and respects my
                      exclusions. Run independent local checks for $0.
                    </label>
                    <button
                      disabled={!ack}
                      className="primary"
                      onClick={() =>
                        commit("choose_design", {
                          digest: w.digest,
                          confirmed: true,
                        })
                      }
                    >
                      Request design review
                    </button>
                  </>
                ) : (
                  <p>Independent evaluation is unavailable here.</p>
                ))}
              {state === "checking" && (
                <p>
                  Checking the starter and test examples. Reload for status. If
                  checks fail, check the local worker and save a new design.
                </p>
              )}
              {state === "pending" && (
                <p>
                  Waiting for an independent engineering decision. Reload for
                  status.
                </p>
              )}
              {state === "stale" && (
                <p>
                  Review expired or the project changed. Save a fresh design.
                </p>
              )}
              {state === "approved" && (
                <>
                  <p>Design approved. No build has started.</p>
                  <WorkPlan doc={doc} commit={commit} />
                </>
              )}
            </>
          )}
          <button onClick={() => start(true)}>
            {w ? "Edit design" : "Draft design"}
          </button>
        </>
      )}
    </section>
  );
}
