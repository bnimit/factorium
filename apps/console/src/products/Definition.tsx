import { useState } from "react";
import { Guidance, discover, ReviewedTurn, type Commit } from "./Conversation";
import { CreatorDesign } from "./Walkthrough";
import { SuppliedExcerpt } from "./Evidence";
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
const releaseFields = {
  risk: "Main risk",
  measure: "How will you know it works?",
  sequence: "Release order",
  conflicts: "Conflicting goals still open",
};
type Plan = Record<keyof typeof releaseFields, string>;
const examples = {
  success: "Success",
  failure: "Failure",
  recovery: "Recovery",
};
type Item = {
  basis?: { kind: string; value: string };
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
  plan?: Plan;
  items: Item[];
  needs?: Needs;
  record?: { category?: boolean; kind: string; unit: string; limit: number };
};
type RecordView = {
  changes?: Array<{ field: string; before: unknown; after: unknown }>;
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
  brief?: string;
  feedback?: string;
  funding_plan?: string;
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
    ...(doc.intent
      ? { plan: { risk: "", measure: "", sequence: "", conflicts: "" } }
      : {}),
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
function Overview({ spec }: { spec: Spec }) {
  return (
    <div>
      {Object.entries({ ...labels, ...releaseFields }).map(([key, label]) => {
        const value =
          spec[key as keyof typeof labels] ?? spec.plan?.[key as keyof Plan];
        return value ? (
          <p key={key}>
            <strong>{label}</strong> · {value}
          </p>
        ) : null;
      })}
      <p>
        Required capabilities ·{" "}
        {Object.entries(needsLabels)
          .filter(([k]) => spec.needs?.[k as keyof Needs])
          .map(([, v]) => v)
          .join(", ") || "None selected"}
      </p>
      {spec.items.map((i) => (
        <div key={i.id}>
          <h4>
            {i.priority} · {i.action}
          </h4>
          <p>{i.benefit}</p>
          {i.basis && (
            <p>
              {i.basis.kind} · {i.basis.value}
            </p>
          )}
          {i.priority === "first" && (
            <p>
              Success · {i.success}
              <br />
              Failure · {i.failure}
              <br />
              Recovery · {i.recovery}
            </p>
          )}
        </div>
      ))}
    </div>
  );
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
      {r.spec.plan && (
        <>
          <p>Risk · {r.spec.plan.risk}</p>
          <p>Success · {r.spec.plan.measure}</p>
          <p>Release order · {r.spec.plan.sequence}</p>
        </>
      )}
      {!!r.changes?.length && (
        <details>
          <summary>Changes since the previous definition</summary>
          {r.changes.map((change) => (
            <div key={change.field}>
              <h4>{change.field}</h4>
              <del>{JSON.stringify(change.before)}</del>
              <p>{JSON.stringify(change.after)}</p>
            </div>
          ))}
        </details>
      )}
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
            {item.basis && (
              <p>
                {item.basis.kind} · {item.basis.value}
              </p>
            )}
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
  const [suggestion, propose] = useState<{
      simulation?: boolean;
      candidate?: Spec;
    }>({}),
    [personal, personalize] = useState(false),
    [reply, respond] = useState(""),
    [expanded, expand] = useState(false);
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
  async function perform(action: string, fields: object) {
    lock(true);
    fail("");
    try {
      await save(action, fields);
    } catch {
      fail(
        "Check evidence rights, open questions and the saved version before continuing.",
      );
    } finally {
      lock(false);
    }
  }
  async function download() {
    try {
      const data = await discover<object>({
        op: "planning_export",
        id: doc.id,
        revision: doc.revision,
      });
      const a = document.createElement("a");
      a.href = URL.createObjectURL(
        new Blob([JSON.stringify(data, null, 2)], { type: "application/json" }),
      );
      a.download = "plan-v" + doc.revision + ".json";
      a.click();
      setTimeout(() => URL.revokeObjectURL(a.href), 5000);
    } catch {
      fail("Check current permissions before exporting.");
    }
  }
  const candidate = suggestion.candidate;
  const canPrepare =
    record?.spec.plan &&
    record.blockers.includes("Review these changes in Discovery") &&
    record.blockers.every((b) =>
      [
        "Current independent funding decision required",
        "Review these changes in Discovery",
      ].includes(b),
    );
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
      {!stale && doc.review?.decision !== "pending" && (
        <>
          <Guidance<Spec>
            task="product"
            doc={doc}
            title="Draft requirements with AI"
            disclosure="Includes the confirmed goal, exclusions and brief. No source excerpts."
            disabled={dirty || busy}
            update={propose}
          />
          {candidate && (
            <div className="brief">
              <h3>
                {suggestion.simulation ? "Simulated" : "Suggested"} first
                release
              </h3>
              <Overview spec={candidate} />
              <button
                disabled={dirty || busy}
                onClick={() =>
                  void perform("define", {
                    spec: {
                      ...candidate,
                      items: candidate.items.map((i) => ({
                        ...i,
                        confirmed: true,
                      })),
                    },
                  })
                }
              >
                Confirm stories and save draft
              </button>
              <button
                disabled={dirty || busy}
                onClick={() => {
                  edit(candidate);
                  expand(true);
                }}
              >
                Edit proposed definition
              </button>
            </div>
          )}
        </>
      )}
      {record && <Brief record={record} />}
      {!stale && (record || doc.definition_input) && (
        <button disabled={dirty || busy} onClick={() => void download()}>
          Download planning copy
        </button>
      )}
      {canPrepare && record && (
        <fieldset disabled={dirty || busy}>
          <p>
            Prepare a private review of this saved plan and the first eligible
            source for each assessment. Check the summary before sharing.
          </p>
          <label>
            <input
              type="checkbox"
              checked={personal}
              onChange={(e) => personalize(e.target.checked)}
            />{" "}
            Personal use only
          </label>
          <button
            onClick={() =>
              void perform("prepare_scope", { digest: record.digest, personal })
            }
          >
            Prepare scope for review
          </button>
        </fieldset>
      )}
      {!stale && doc.funding_plan && !doc.review && (
        <fieldset disabled={dirty || busy}>
          <h3>Check the scope before sharing</h3>
          <pre>{doc.brief}</pre>
          {doc.feedback && (
            <label>
              Response to {doc.feedback}
              <input value={reply} onChange={(e) => respond(e.target.value)} />
            </label>
          )}
          <button
            onClick={() =>
              void perform("share_scope", { consent: true, response: reply })
            }
          >
            Share with independent reviewer
          </button>
        </fieldset>
      )}
      {doc.review && <p>Funding decision · {doc.review.decision}</p>}
      {doc.definition_input?.plan &&
        doc.review?.decision === "fund" &&
        !dirty && (
          <div className="brief">
            <Overview spec={spec} />
            <button
              disabled={busy}
              onClick={() =>
                void perform("define", {
                  spec: {
                    ...spec,
                    items: spec.items.map((i) => ({ ...i, confirmed: true })),
                  },
                })
              }
            >
              Reconfirm reviewed requirements
            </button>
          </div>
        )}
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
        <details open={expanded || undefined}>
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
            {spec.plan ? (
              <>
                {(Object.keys(releaseFields) as (keyof Plan)[]).map((k) => (
                  <label key={k}>
                    {releaseFields[k]}
                    <input
                      maxLength={350}
                      value={spec.plan![k]}
                      onChange={(e) =>
                        edit({ plan: { ...spec.plan!, [k]: e.target.value } })
                      }
                    />
                  </label>
                ))}
              </>
            ) : (
              <button
                onClick={() =>
                  edit({
                    plan: {
                      risk: "",
                      measure: "",
                      sequence: "",
                      conflicts: "",
                    },
                  })
                }
              >
                Add release plan and traceability
              </button>
            )}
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
                {spec.plan && (
                  <>
                    <label>
                      Why include this story?
                      <select
                        value={r.basis?.kind || "assumption"}
                        onChange={(e) =>
                          update(r.id, {
                            basis: { kind: e.target.value, value: "" },
                          })
                        }
                      >
                        <option value="assumption">Assumption</option>
                        <option value="evidence">Permitted evidence</option>
                      </select>
                    </label>
                    {r.basis?.kind === "evidence" ? (
                      <label>
                        Evidence source
                        <select
                          value={r.basis.value}
                          onChange={(e) =>
                            update(r.id, {
                              basis: {
                                kind: "evidence",
                                value: e.target.value,
                              },
                            })
                          }
                        >
                          <option value="">Choose evidence</option>
                          {doc.cards
                            ?.filter(
                              (c) =>
                                c.provenance?.classification !== "synthetic",
                            )
                            .map((c) => (
                              <option key={c.id} value={c.id}>
                                {c.source} · {c.id}
                              </option>
                            ))}
                        </select>
                      </label>
                    ) : (
                      <label>
                        Assumption to check
                        <input
                          maxLength={350}
                          value={r.basis?.value || ""}
                          onChange={(e) =>
                            update(r.id, {
                              basis: {
                                kind: "assumption",
                                value: e.target.value,
                              },
                            })
                          }
                        />
                      </label>
                    )}
                  </>
                )}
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

const smallRelease = {
  alternative: "What could they use instead?",
  validation: "What would you ask a potential user?",
  risk: "What might go wrong?",
  requirement: "Smallest useful feature",
  example: "Example input and expected result",
  success: "How will you know it works?",
  lifecycle: "How will data be stored and deleted?",
  deferred: "What can wait?",
};
type Slice = Record<keyof typeof smallRelease, string>;
type Finding<T> = {
  proposal: T;
  uncertainty: string;
  quote?: { text: string };
};
export type ReleasePlan = {
  advice?: {
    market?: Finding<string>;
    research?: Finding<string>;
    feasibility?: Finding<string>;
    product?: Finding<
      Pick<
        Slice,
        "requirement" | "example" | "success" | "lifecycle" | "deferred"
      >
    >;
  };
  release?: {
    subject: string;
    decision: string;
    scope: Slice;
    profile: string;
    basis: string;
    revision: number;
  };
};
export function ReleaseChoice({
  doc,
  commit,
  mark,
  revise,
}: {
  doc: Product;
  commit: Commit;
  mark: (dirty: boolean) => void;
  revise: () => void;
}) {
  const c = doc.creator!,
    r = c.release,
    a = c.advice;
  const [mode, set] = useState<"review" | "edit" | "source">("review");
  const [ack, agree] = useState(false);
  const [scope, edit] = useState<Slice>(
    r?.scope || {
      alternative: a?.market?.proposal || "",
      validation: a?.research?.proposal || "",
      risk: a?.feasibility?.proposal || "",
      requirement: c.intent.job,
      example: "",
      success: c.intent.outcome,
      lifecycle: "",
      deferred: "",
      ...a?.product?.proposal,
    },
  );
  const fields = Object.keys(smallRelease) as (keyof Slice)[];
  const role = (["market", "research", "feasibility", "product"] as const).find(
    (k) => !a?.[k],
  );
  function switchMode(m: typeof mode) {
    mark(m !== "review");
    set(m);
    agree(false);
    if (r) edit(r.scope);
  }
  const decide = (choice: string) =>
    commit("decide", { subject: r?.subject, choice, acknowledge: ack });
  const norm = (v: string) => v.trim().toLowerCase().replace(/\s+/g, " ");
  const conflicts =
    c.intent.exclusions
      .split(/[,;\n]/)
      .some((v) =>
        [norm(scope.requirement), norm(c.intent.job)].includes(
          norm(v).replace(/^no /, ""),
        ),
      ) ||
    scope.deferred
      .split(/[,;\n]/)
      .some((v) => norm(v) === norm(scope.requirement));
  return (
    <>
      <h2>Brief confirmed</h2>
      <p>
        {c.intent.audience} · {c.intent.devices} · {c.intent.platform}
      </p>
      <p>
        {c.intent.job} → {c.intent.outcome}
      </p>
      <p>
        Data · {c.intent.data}
        <br />
        Excluded · {c.intent.exclusions || "None recorded"}
        <br />
        Unresolved · {c.intent.uncertainties || "None recorded"}
      </p>
      {mode === "review" && <button onClick={revise}>Revise brief</button>}
      {mode !== "edit" && (
        <SuppliedExcerpt
          evidence={c.evidence}
          commit={commit}
          open={mode === "source"}
          close={() => switchMode("review")}
        />
      )}
      {mode === "review" && !c.evidence && (
        <button onClick={() => switchMode("source")}>Add evidence</button>
      )}
      {mode === "review" && (
        <>
          {a &&
            Object.entries(a).map(([name, f]) => (
              <details key={name}>
                <summary>Simulated {name} proposal</summary>
                <pre>
                  {typeof f.proposal === "string"
                    ? f.proposal
                    : JSON.stringify(f.proposal, null, 2)}
                </pre>
                <p>Uncertainty · {f.uncertainty}</p>
                {f.quote ? (
                  <blockquote>{f.quote.text}</blockquote>
                ) : (
                  <p>Unvalidated hypothesis</p>
                )}
              </details>
            ))}
          {c.simulation && role && r?.decision !== "approved" && (
            <ReviewedTurn agent={role} doc={doc} commit={commit} />
          )}
        </>
      )}
      {mode !== "source" && (
        <section>
          <h2>First release</h2>
          <p>
            One private browser on one device. Clearing local data can erase
            records. This plan has a $0 spending limit and grants no build
            permission.
          </p>
          {mode === "edit" ? (
            <>
              {fields.map((k) => (
                <label key={k}>
                  {smallRelease[k]}
                  <textarea
                    rows={2}
                    maxLength={350}
                    value={scope[k]}
                    onChange={(e) => edit({ ...scope, [k]: e.target.value })}
                  />
                </label>
              ))}
              {conflicts && scope.requirement && (
                <p role="alert">
                  Resolve the conflict between required, excluded and deferred
                  work.
                </p>
              )}
              <button
                className="primary"
                disabled={conflicts || fields.some((k) => !scope[k].trim())}
                onClick={() => commit("release", { scope })}
              >
                Review release
              </button>
              <button onClick={() => switchMode("review")}>Cancel edits</button>
            </>
          ) : (
            <>
              {r && (
                <>
                  <p className="tag" role="status">
                    Scope · {r.decision} · v{r.revision}
                  </p>
                  <dl>
                    {fields.map((k) => (
                      <div key={k}>
                        <dt>
                          <strong>{smallRelease[k]}</strong>
                        </dt>
                        <dd>{r.scope[k]}</dd>
                      </div>
                    ))}
                  </dl>
                  <details>
                    <summary>Inspect profile and review reference</summary>
                    <p>
                      {r.profile} · {r.subject}
                    </p>
                  </details>
                  {r.decision === "proposed" && (
                    <>
                      <label>
                        <input
                          type="checkbox"
                          checked={ack}
                          onChange={(e) => agree(e.target.checked)}
                        />
                        {r.basis === "hypothesis"
                          ? " I accept this as an unvalidated hypothesis."
                          : " I reviewed the source and its limitations."}{" "}
                        I checked that the scope respects my exclusions. Demand
                        remains unverified.
                      </label>
                      <button
                        className="primary"
                        disabled={!ack}
                        onClick={() => decide("approve")}
                      >
                        Approve scope
                      </button>
                      <button onClick={() => decide("decline")}>
                        Decline scope
                      </button>
                    </>
                  )}
                </>
              )}
              <button onClick={() => switchMode("edit")}>
                {r ? "Edit or narrow release" : "Plan first release"}
              </button>
            </>
          )}
        </section>
      )}
      {mode === "review" && r?.decision === "approved" && (
        <CreatorDesign doc={doc} mark={mark} commit={commit} />
      )}
    </>
  );
}

type Term = { id: string; text: string; source: string };
type Operation = "split" | "sum" | "save";
export type Terms = {
  goals: (Term & { operation: Operation; unit: string })[];
  constraints: Term[];
  exclusions: Term[];
};
type Check = {
  goal: string;
  operation: Operation;
  unit: string;
  input: string;
  expected: string;
};
export type TrialContract = {
  version: number;
  digest: string;
  confirmed: boolean;
  data: { storage: string };
  risk: string;
  smaller: string;
  gap: boolean;
  conflict: boolean;
  examples: (Check & { id: string; story: string })[];
};
const instructions = {
  save: "Save text unchanged. Enter a fictional value and the text you expect to read back.",
  sum: "Add whole amounts. For example, 2,3 should give 5.",
  split:
    "Enter the whole amount, a colon and one digit per person (1 included, 0 excluded). For 1001:101 expect 501,0,500. Give leftover units to the first eligible people. With nobody eligible, expect reject.",
};
export function TrialScope({
  terms,
  contract: c,
  children,
  act,
}: {
  terms: Terms;
  contract?: TrialContract;
  children?: React.ReactNode;
  act: import("./Evidence").TrialAction;
}) {
  const [editing, edit] = useState(!c),
    [accepted, accept] = useState(false);
  const [storage, store] = useState(c?.data.storage ?? "session"),
    [risk, explain] = useState(c?.risk ?? ""),
    [smaller, offer] = useState(c?.smaller ?? "");
  const [rows, setRows] = useState<Check[]>(() =>
    c
      ? c.examples.map(({ goal, operation, unit, input, expected }) => ({
          goal,
          operation,
          unit,
          input,
          expected,
        }))
      : terms.goals.map((g) => ({
          goal: g.id,
          unit: g.unit,
          operation: g.operation,
          input: "",
          expected: "",
        })),
  );
  const revise = (i: number, patch: Partial<Check>) =>
    setRows(rows.map((r, j) => (i === j ? { ...r, ...patch } : r)));
  const ready =
    smaller.trim() &&
    risk.trim() &&
    rows.length &&
    rows.every((r) => r.input.trim() && r.expected.trim());
  return (
    <section className="trial-study trial-scope" aria-label="First release">
      <h2>First release</h2>
      {c && !editing && (
        <h3 role="status">
          {c.confirmed ? "Confirmed" : "Review"} revision {c.version}
        </h3>
      )}
      <p>
        Check each example against your goal. These rules test the examples
        only. If a goal or rule is wrong, correct the summary before continuing.
      </p>
      {!terms.goals.length && (
        <p role="alert">Add a positive goal to the summary.</p>
      )}
      {terms.goals.map((g) => (
        <div className="trial-goal" key={g.id}>
          <strong>{g.text}</strong>
          <small>
            {g.operation} · {g.unit} · {g.source}
          </small>
          <p>{instructions[g.operation]}</p>
          {rows.map(
            (r, i) =>
              r.goal === g.id &&
              (editing ? (
                <div key={i}>
                  <label>
                    Example input
                    <input
                      maxLength={120}
                      value={r.input}
                      onChange={(e) => revise(i, { input: e.target.value })}
                    />
                  </label>
                  <label>
                    Expected result
                    <input
                      maxLength={256}
                      value={r.expected}
                      onChange={(e) => revise(i, { expected: e.target.value })}
                    />
                  </label>
                  {rows.filter((x) => x.goal === g.id).length > 1 && (
                    <button
                      onClick={() => setRows(rows.filter((_, j) => i !== j))}
                    >
                      Remove example
                    </button>
                  )}
                </div>
              ) : (
                <p key={i}>
                  {r.input} → <strong>{r.expected}</strong>
                </p>
              )),
          )}
          {editing && (
            <button
              disabled={rows.length >= 24}
              onClick={() =>
                setRows([
                  ...rows,
                  {
                    goal: g.id,
                    unit: g.unit,
                    operation: g.operation,
                    input: "",
                    expected: "",
                  },
                ])
              }
            >
              Add example
            </button>
          )}
        </div>
      ))}
      <h3>Constraints</h3>
      {terms.constraints.map((x) => (
        <p key={x.id}>{x.text}</p>
      ))}
      <h3>Out of scope</h3>
      {terms.exclusions.map((x) => (
        <p key={x.id}>{x.text}</p>
      ))}
      {!terms.exclusions.length && (
        <p>No exclusions identified. Check before confirming.</p>
      )}
      {editing ? (
        <>
          <label>
            Keep records
            <select value={storage} onChange={(e) => store(e.target.value)}>
              <option value="session">Until the tab closes</option>
              <option value="local">In this browser across visits</option>
            </select>
          </label>
          <label>
            Smaller alternative
            <input
              value={smaller}
              maxLength={350}
              onChange={(e) => offer(e.target.value)}
            />
          </label>
          <label>
            Unresolved risk
            <input
              value={risk}
              maxLength={350}
              onChange={(e) => explain(e.target.value)}
            />
          </label>
          {c && <p>Saving a new revision clears prior approvals.</p>}
          <button
            className="primary"
            disabled={!ready}
            onClick={() =>
              act("save_scope", {
                terms,
                storage,
                risk,
                smaller,
                examples: rows,
              })
            }
          >
            Check examples and save
          </button>
        </>
      ) : (
        c && (
          <>
            <p>
              Storage ·{" "}
              {storage === "local"
                ? "This browser across visits"
                : "Until the tab closes"}
            </p>
            <p>Smaller alternative · {smaller}</p>
            <p>Open risk · {risk}</p>
            {c.gap && <p>No cited evidence. Demand remains unverified.</p>}
            {c.conflict && (
              <p>Evidence conflicts. Compare sources before proceeding.</p>
            )}
            <details>
              <summary>Trace requirements and checks</summary>
              {[...terms.goals, ...terms.constraints, ...terms.exclusions].map(
                (x) => (
                  <p key={x.id}>
                    {x.id} · {x.source} · {x.text}
                  </p>
                ),
              )}
              {c.examples.map((x) => (
                <p key={x.id}>
                  {x.story} → {x.id} · {x.input} → {x.expected}
                </p>
              ))}
              <small>{c.digest}</small>
            </details>
            {!c.confirmed && (
              <>
                <label>
                  <input
                    type="checkbox"
                    checked={accepted}
                    onChange={(e) => accept(e.target.checked)}
                  />{" "}
                  I accept the scope, examples and limits. No build or spend.
                </label>
                <button
                  disabled={!accepted}
                  className="primary"
                  onClick={() =>
                    act("confirm_scope", {
                      digest: c.digest,
                      accept_limits: true,
                    })
                  }
                >
                  Confirm revision {c.version}
                </button>
              </>
            )}
            <button
              onClick={() => {
                accept(false);
                edit(true);
              }}
            >
              Edit scope
            </button>
            {c.confirmed && children}
          </>
        )
      )}
    </section>
  );
}
