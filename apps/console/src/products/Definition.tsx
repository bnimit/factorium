import { useState } from "react";
import type { Product } from "./Workspace";
import type { Command } from "./Evidence";

const labels = {
  persona: "Who will use it?",
  journey: "What will they do from start to finish?",
  value: "Why does it matter?",
  platform: "Platform",
  owner: "Who owns this?",
  estimates: "Estimated cost and assumptions",
  rules: "Business rules",
  entities: "Records to keep",
  data: "Data classes",
  access: "Who may read or change them?",
  offline: "What should work offline?",
  accessibility: "Accessibility needs",
  metric: "Performance measure",
  target: "Target number",
  unit: "Unit",
  critical: "What important decisions are still open?",
  resolution: "How did you resolve conflicting evidence?",
};
const examples = {
  success: "Success",
  failure: "Failure",
  recovery: "Recovery",
};
type Item = {
  id: string;
  action: string;
  benefit: string;
  priority: string;
  depends: string[];
  confirmed: boolean;
  success: string;
  failure: string;
  recovery: string;
};
const needsLabels = {
  shared: "Shared records with separate member accounts",
  offline: "Must save offline",
  microphone: "Microphone capture",
  transcription: "Automatic transcription or audio classification",
  native: "Native device integration",
  external: "Third-party service or payment",
};
type Needs = Record<keyof typeof needsLabels, boolean>;
const local: Needs = {
  shared: false,
  offline: true,
  microphone: false,
  transcription: false,
  native: false,
  external: false,
};
type Spec = Record<keyof typeof labels, string> & {
  items: Item[];
  needs?: Needs;
  record?: { category?: boolean; kind: string; unit: string; limit: number };
};
type RecordView = {
  schema: string;
  digest: string;
  stale?: boolean;
  spec: Spec;
  blockers: string[];
  source: {
    revision: number;
    goal: string;
    receipt?: string;
    excluded: string;
  };
  checks: Array<{ id: string; requirement: string; example: string }>;
  approval?: { digest: string; until: number };
};
export type DefinitionData = {
  definition?: RecordView;
  definition_input?: Spec;
  scope?: Partial<Spec> & { personal: boolean; access: string };
  blockers?: string[];
};
function requirementId() {
  // Encode every hex digit as a letter so generated IDs pass the same
  // phone-number screening as the rest of the definition.
  const prefix = crypto.randomUUID().slice(0, 8);
  return (
    "req-" +
    prefix.replace(
      /[0-9a-f]/g,
      (digit) => "abcdefghijklmnop"[parseInt(digit, 16)],
    )
  );
}
const blank = (action = ""): Item => ({
  id: requirementId(),
  action,
  priority: "first",
  depends: [],
  benefit: "",
  confirmed: false,
  success: "",
  failure: "",
  recovery: "",
});
function initial(doc: Product): Spec {
  if (doc.definition) return doc.definition.spec;
  if (doc.definition_input) return doc.definition_input;
  const s = doc.scope;
  const values = Object.fromEntries(
    Object.keys(labels).map((k) => [k, s?.[k as keyof typeof labels] || ""]),
  ) as Record<keyof typeof labels, string>;
  return {
    ...values,
    persona:
      doc.intent?.audience ??
      (["Unsure", "Skipped"].includes(doc.answers.audience)
        ? ""
        : doc.answers.audience || ""),
    rules: values.rules || doc.intent?.constraints || "",
    critical: values.critical || doc.intent?.unknowns || "",
    access: "",
    accessibility: s?.access || "",
    items: s?.items?.map((r) => ({ ...r, confirmed: false })) || [
      blank(doc.goal.slice(0, 350)),
    ],
  };
}
function Brief({ record: r }: { record: RecordView }) {
  return (
    <div className="brief">
      <h3>{r.approval ? "Definition approved" : "Saved definition"}</h3>
      <p>
        {r.spec.persona || "Audience open"} · {r.spec.value || r.source.goal}
      </p>
      <p>{r.spec.journey}</p>
      {r.spec.record?.category && <p>Category field and list filter enabled</p>}
      {r.spec.record && (
        <p>
          Private records ·{" "}
          {r.spec.record.kind === "text"
            ? "Text and count · maximum " + r.spec.record.limit + " code units"
            : "Monthly totals · maximum " +
              r.spec.record.limit +
              " " +
              r.spec.record.unit +
              " per entry"}
        </p>
      )}
      <p>Excluded · {r.source.excluded || "None listed"}</p>
      {r.stale && (
        <p role="alert">Refresh the independent review before approval.</p>
      )}
      {r.blockers.length > 0 && (
        <ul>
          {r.blockers.map((b) => (
            <li key={b}>{b}</li>
          ))}
        </ul>
      )}
      <details>
        <summary>Backlog and proposed checks</summary>
        {r.spec.items.map((item) => (
          <div key={item.id}>
            <h4>
              {item.id} · {item.priority} ·{" "}
              {item.confirmed ? "confirmed" : "proposed"}
            </h4>
            <p>
              {item.action} · {item.benefit}
            </p>
            {!!item.depends.length && <p>After {item.depends.join(", ")}</p>}
            <ul>
              {r.checks
                .filter((c) => c.requirement === item.id)
                .map((c) => (
                  <li key={c.id}>
                    {c.id} · {c.example}
                  </li>
                ))}
            </ul>
            <p>
              From revision {r.source.revision} · {r.source.goal}
            </p>
          </div>
        ))}
        <p>Discovery receipt · {r.source.receipt || "Unreviewed"}</p>
        <code>
          {r.schema} · {r.digest}
        </code>
      </details>
    </div>
  );
}
export function Definition({
  doc,
  save,
  begin,
  stale,
}: {
  doc: Product;
  save: Command;
  begin: () => void;
  stale: boolean;
}) {
  const [spec, set] = useState(() => initial(doc)),
    [busy, lock] = useState(false),
    [error, fail] = useState(""),
    [dirty, mark] = useState(false);
  const record = stale ? undefined : doc.definition;
  function edit(p: Partial<Spec>) {
    set({ ...spec, ...p });
    mark(true);
    begin();
  }
  function update(id: string, patch: Partial<Item>) {
    edit({
      items: spec.items.map((r) =>
        r.id === id
          ? { ...r, confirmed: false, ...patch }
          : patch.priority && r.depends.includes(id)
            ? {
                ...r,
                confirmed: false,
                depends: r.depends.filter((k) => k !== id),
              }
            : r,
      ),
    });
  }
  async function act(approve = false) {
    lock(true);
    fail("");
    try {
      await (approve
        ? save("approve_definition", { digest: record?.digest, consent: true })
        : save("define", { spec }));
    } catch {
      fail(
        "Could not save. Check review status, field lengths and dependencies, then compare the saved version.",
      );
    } finally {
      lock(false);
    }
  }
  return (
    <section>
      <h2>03 / Define your product</h2>
      <p>
        Save a draft with open questions. Get independent funding for this scope
        in Discovery before approving the definition. No code will run.
      </p>
      <p>
        {doc.scope?.personal
          ? "Personal tool · measured feasibility required."
          : "Commercial plans need comparison evidence, observed demand and measured feasibility."}{" "}
        {doc.blockers?.join(" · ")}
      </p>
      {doc.definition_input && (
        <p>
          Earlier details restored for editing. Review each requirement and save
          a new definition.
        </p>
      )}
      {record && <Brief record={record} />}
      {record &&
        !record.stale &&
        !record.approval &&
        !record.blockers.length && (
          <button
            disabled={busy || dirty}
            className="primary"
            onClick={() => void act(true)}
          >
            Approve this saved definition
          </button>
        )}
      {error && <p role="alert">{error}</p>}
      {doc.review?.decision === "pending" ? (
        <p>Waiting for the reviewer.</p>
      ) : (
        <details>
          <summary>{record ? "Edit definition" : "Draft definition"}</summary>
          <p>
            Enter Web or Browser for a web product. You can still plan an
            unsupported platform. Save changes before leaving this section.
          </p>
          <fieldset disabled={busy}>
            {doc.scope && (
              <button
                onClick={() => {
                  const reviewed = initial({
                    ...doc,
                    definition: undefined,
                    definition_input: undefined,
                  });
                  edit({
                    items: reviewed.items,
                    accessibility: reviewed.accessibility,
                    platform: reviewed.platform,
                    metric: reviewed.metric,
                    unit: reviewed.unit,
                    owner: reviewed.owner,
                    estimates: reviewed.estimates,
                    data: reviewed.data,
                  });
                }}
              >
                Use current Discovery steps and targets
              </button>
            )}
            {(Object.keys(labels) as (keyof typeof labels)[]).map((k) => (
              <label key={k}>
                {labels[k]}
                <input
                  value={spec[k]}
                  maxLength={350}
                  onChange={(e) => edit({ [k]: e.target.value })}
                />
              </label>
            ))}
            <h3>Private records</h3>
            <p>
              Optional for one first requirement. Save, edit and delete records
              on this device. Choose the behavior that matches the requirement.
            </p>
            <label>
              Record behavior
              <select
                value={spec.record?.kind || ""}
                onChange={(e) => {
                  const kind = e.target.value;
                  edit({
                    record: kind
                      ? {
                          kind,
                          unit: kind === "decimal" ? "USD" : "",
                          limit: 100,
                        }
                      : undefined,
                  });
                }}
              >
                <option value="">Starter only</option>
                <option value="text">Text with a count</option>
                <option value="decimal">
                  Positive amounts with monthly totals
                </option>
              </select>
            </label>
            {spec.record && (
              <>
                <label>
                  {spec.record.kind === "decimal"
                    ? "Maximum amount (1–1000000)"
                    : "Maximum length (1–500)"}
                  <input
                    type="number"
                    min={1}
                    max={spec.record.kind === "decimal" ? 1000000 : 500}
                    value={spec.record.limit}
                    onChange={(e) =>
                      edit({
                        record: {
                          ...spec.record!,
                          limit: Number(e.target.value),
                        },
                      })
                    }
                  />
                </label>
                {spec.record.kind === "decimal" && (
                  <label>
                    Unit (three letters)
                    <input
                      maxLength={3}
                      value={spec.record.unit}
                      onChange={(e) =>
                        edit({
                          record: {
                            ...spec.record!,
                            unit: e.target.value.toUpperCase(),
                          },
                        })
                      }
                    />
                  </label>
                )}
              </>
            )}
            <h3>Runtime needs</h3>
            <p>
              Choose every hard requirement. Leave shared access off for a
              private, local tool.
            </p>
            {(Object.keys(needsLabels) as (keyof Needs)[]).map((k) => (
              <label key={k}>
                <input
                  type="checkbox"
                  checked={(spec.needs || local)[k]}
                  onChange={(e) =>
                    edit({
                      needs: {
                        ...(spec.needs || local),
                        [k]: e.target.checked,
                      },
                    })
                  }
                />
                {needsLabels[k]}
              </label>
            ))}
            {!spec.needs && (
              <button onClick={() => edit({ needs: local })}>
                Confirm local-only defaults
              </button>
            )}
            <h3>What belongs in the first release?</h3>
            {spec.items.map((r, i) => (
              <div className="requirement" key={r.id}>
                <strong>{r.id}</strong>
                <label>
                  Release
                  <select
                    value={r.priority}
                    onChange={(e) =>
                      update(r.id, {
                        priority: e.target.value,
                        depends: [],
                        success: "",
                        failure: "",
                        recovery: "",
                      })
                    }
                  >
                    <option value="first">First release</option>
                    <option value="later">Later</option>
                    <option value="excluded">Excluded</option>
                  </select>
                </label>
                <label>
                  Action
                  <input
                    maxLength={350}
                    value={r.action}
                    onChange={(e) => update(r.id, { action: e.target.value })}
                  />
                </label>
                <label>
                  Benefit
                  <input
                    maxLength={350}
                    value={r.benefit}
                    onChange={(e) => update(r.id, { benefit: e.target.value })}
                  />
                </label>
                {r.priority === "first" && (
                  <>
                    {spec.items
                      .slice(0, i)
                      .filter((p) => p.priority === "first")
                      .map((p) => (
                        <label key={p.id}>
                          <input
                            type="checkbox"
                            checked={r.depends.includes(p.id)}
                            onChange={(e) =>
                              update(r.id, {
                                depends: e.target.checked
                                  ? [...r.depends, p.id]
                                  : r.depends.filter((id) => id !== p.id),
                              })
                            }
                          />{" "}
                          Requires {p.action}
                        </label>
                      ))}
                    {(Object.keys(examples) as (keyof typeof examples)[]).map(
                      (k) => (
                        <label key={k}>
                          {examples[k]} example
                          <input
                            maxLength={350}
                            value={r[k]}
                            onChange={(e) =>
                              update(r.id, { [k]: e.target.value })
                            }
                          />
                        </label>
                      ),
                    )}
                  </>
                )}
                <label>
                  <input
                    type="checkbox"
                    checked={r.confirmed}
                    onChange={(e) =>
                      update(r.id, { confirmed: e.target.checked })
                    }
                  />{" "}
                  I confirm this requirement
                </label>
                {spec.items.length > 1 && (
                  <button
                    onClick={() =>
                      edit({
                        items: spec.items
                          .filter((item) => item.id !== r.id)
                          .map((item) =>
                            item.depends.includes(r.id)
                              ? {
                                  ...item,
                                  confirmed: false,
                                  depends: item.depends.filter(
                                    (id) => id !== r.id,
                                  ),
                                }
                              : item,
                          ),
                      })
                    }
                  >
                    Remove requirement
                  </button>
                )}
              </div>
            ))}
            <button
              disabled={spec.items.length >= 12}
              onClick={() => edit({ items: [...spec.items, blank()] })}
            >
              Add requirement
            </button>
            <button className="primary" onClick={() => void act()}>
              Save definition
            </button>
          </fieldset>
        </details>
      )}
    </section>
  );
}
