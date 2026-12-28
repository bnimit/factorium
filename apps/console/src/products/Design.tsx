import { useEffect, useRef, useState } from "react";
import { Advisor, Rationale, type Job } from "./Advisor";
import type { Command } from "./Evidence";
import type { Product, request } from "./Workspace";
import type { Contract } from "./Architecture";
import { Walkthrough, SketchPanel, type TrialDesign } from "./Walkthrough";
import { Build } from "./Build";

type Options = {
  layout: string;
  palette: string;
  control: string;
  title: string;
  breakpoint: number;
  order: string[];
  captions: Record<string, string>;
};
type Screen = { requirement: string; caption: string };
type DesignRecord = {
  advice?: Job;
  options: Options;
  digest: string;
  screens: Screen[];
  states: string[];
};
type Review = {
  digest: string;
  subject: { until: number; starter?: string };
  checks: unknown;
};
export type DesignData = {
  qa?: {
    digest: string;
    plan: {
      graph?: {
        version: number;
        skills: string[];
        critical_path: string[];
        projected_micros: number;
        maximum_micros: number;
        nodes: {
          id: string;
          role: string;
          requirements: string[];
          write: string[];
        }[];
      };
      examples: { id: string; example: string }[];
      suite: string[];
      baseline: {
        metric: string;
        target: string;
        unit: string;
        states: string[];
        widths: number[];
      };
      verification?: unknown;
    };
  };
  design?: DesignRecord;
  alternatives?: DesignRecord[];
  admission?: Review & { state: string; reason?: string };
};
type Item = Review & {
  id: string;
  revision: number;
  design: DesignRecord;
  spec: unknown;
  architecture: unknown;
};
type PendingDesign = {
  id: string;
  revision: number;
  until: number;
  walkthrough: Contract;
  scope: Record<string, string>;
  exclusions: string;
  uncertainties: string;
};
type PendingSketch = {
  product: string;
  run: string;
  expected_seq: number;
  design: TrialDesign;
};
type Inbox = {
  trial_review?: boolean;
  sketches?: PendingSketch[];
  designs?: PendingDesign[];
  items: Item[];
  valid_for: number;
  simulation: boolean;
};

const messages: Record<string, string> = {
  ready: "Try a fictional entry",
  loading: "Loading example records…",
  empty: "Nothing here yet. Add your first example.",
  permission: "Access denied. Check access and try again.",
  error: "Could not save the example. Your input is still here.",
  recovery: "Example recovered. You can try again.",
};
const layouts = { guided: "Guided steps", overview: "Overview" };
const choices = {
  layout: layouts,
  palette: { plum: "Plum", ocean: "Ocean", citrus: "Citrus" },
  control: { field: "Short answer", note: "Long answer", toggle: "Check box" },
};

function Prototype({
  options: o,
  steps,
}: {
  options: Options;
  steps: Screen[];
}) {
  const [screen, setScreen] = useState(0),
    [state, transition] = useState("ready"),
    [count, add] = useState(0),
    [small, narrow] = useState(true);
  const [answers, set] = useState<Record<string, string>>({});
  const frame = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const observer = new ResizeObserver(([e]) =>
      narrow(e.contentRect.width < o.breakpoint),
    );
    observer.observe(frame.current!);
    return () => observer.disconnect();
  }, [o.breakpoint]);
  const current = steps[screen] || steps[0];
  const id = current.requirement;
  const value = answers[id] || "";
  const input = (v: string) => set({ ...answers, [id]: v });
  const overview = o.layout === "overview";
  const retry = ["permission", "error"].includes(state);
  return (
    <div
      className={"prototype " + o.palette + (small ? " small" : " wide")}
      ref={frame}
      role="region"
      aria-label="Interactive design"
    >
      <div className="preview-top">
        <strong>{o.title}</strong>
        <small>Fictional data · preview</small>
      </div>
      <div className={overview ? "prototype-grid" : "guided"}>
        {overview && (
          <nav aria-label="Preview screens">
            {steps.map((s, i) => (
              <button
                key={s.requirement}
                aria-current={i === screen ? "step" : undefined}
                onClick={() => setScreen(i)}
              >
                {s.caption}
              </button>
            ))}
            <p>Example entries · {count}</p>
          </nav>
        )}
        <div>
          <div aria-live="polite" aria-atomic="true">
            {!overview && (
              <small>
                Step {screen + 1} of {steps.length}
              </small>
            )}
            <h3>{current.caption}</h3>
          </div>
          <p role="status">
            {messages[state]} {count > 0 && "Examples saved · " + count}
          </p>
          {retry ? (
            <button onClick={() => transition("recovery")}>Try again</button>
          ) : (
            state !== "loading" && (
              <>
                <label>
                  Example value
                  {o.control === "toggle" ? (
                    <input
                      type="checkbox"
                      checked={value === "yes"}
                      onChange={(e) => input(e.target.checked ? "yes" : "")}
                    />
                  ) : o.control === "note" ? (
                    <textarea
                      value={value}
                      onChange={(e) => input(e.target.value)}
                      maxLength={100}
                    />
                  ) : (
                    <input
                      value={value}
                      onChange={(e) => input(e.target.value)}
                      maxLength={100}
                    />
                  )}
                </label>
                {!overview && screen > 0 && (
                  <button onClick={() => setScreen(screen - 1)}>Back</button>
                )}
                <button
                  className="sample"
                  onClick={() => {
                    if (!overview && screen + 1 < steps.length)
                      setScreen(screen + 1);
                    else {
                      add(count + 1);
                      transition("ready");
                    }
                  }}
                >
                  {!overview && screen + 1 < steps.length
                    ? "Next step"
                    : "Save example"}
                </button>
              </>
            )
          )}
        </div>
      </div>
      <label>
        Preview state
        <select value={state} onChange={(e) => transition(e.target.value)}>
          {Object.keys(messages).map((k) => (
            <option key={k}>{k}</option>
          ))}
        </select>
      </label>
    </div>
  );
}
function Receipt({ item }: { item: Review }) {
  return (
    <details>
      <summary>Protected checks and approval scope</summary>
      <pre>{JSON.stringify(item.checks, null, 2)}</pre>
      <pre>{JSON.stringify(item.subject, null, 2)}</pre>
      <p>Reference · {item.digest}</p>
    </details>
  );
}
function WorkPlan({
  graph,
}: {
  graph: NonNullable<NonNullable<DesignData["qa"]>["plan"]["graph"]>;
}) {
  return (
    <div className="brief">
      <h4>Engineering plan · {graph.nodes.length} tasks</h4>
      <p>Skills · {graph.skills.join(", ")}</p>
      <p>
        Longest sequence ·{" "}
        {graph.critical_path
          .map((id) => graph.nodes.find((n) => n.id === id)?.role)
          .join(" → ")}
      </p>
      <p>
        Local estimate ${graph.projected_micros / 1e6} · maximum $
        {graph.maximum_micros / 1e6}. No paid calls.
      </p>
      <details>
        <summary>Task responsibilities</summary>
        {graph.nodes.map((n) => (
          <p key={n.id}>
            <b>{n.role}</b> · {n.requirements.join(", ")} · {n.write.join(", ")}
          </p>
        ))}
      </details>
    </div>
  );
}
export function Design({
  doc,
  save,
  begin,
  enabled,
  call,
  stale,
}: {
  doc: Product;
  save: Command;
  begin: () => void;
  enabled: boolean;
  call: typeof request;
  stale: boolean;
}) {
  const saved = doc.design;
  const rows = doc.definition!.spec.items.filter((r) => r.priority === "first");
  const [options, set] = useState<Options>(
    () =>
      saved?.options || {
        title: "My workspace",
        control: "field",
        palette: "plum",
        layout: "guided",
        order: rows.map((r) => r.id),
        captions: {},
        breakpoint: 640,
      },
  );
  const [proposal, suggest] = useState<string>(),
    [input, ask] = useState(""),
    [error, fail] = useState(""),
    [consent, agree] = useState(false);
  const steps = options.order.map((id) => ({
    requirement: id,
    caption: options.captions[id] ?? rows.find((r) => r.id === id)!.action,
  }));
  const changed =
    !!proposal || JSON.stringify(options) !== JSON.stringify(saved?.options);
  const admission = doc.admission;
  function edit(p: Partial<Options>) {
    suggest(undefined);
    begin();
    set({ ...options, ...p });
    agree(false);
  }
  function move(i: number) {
    const order = [...options.order];
    [order[i - 1], order[i]] = [order[i], order[i - 1]];
    if (
      rows.some((r) =>
        r.depends.some((dep) => order.indexOf(dep) >= order.indexOf(r.id)),
      )
    ) {
      fail("The required step must come first.");
      return;
    }
    fail("");
    edit({ order });
  }
  async function act(restore?: string, accept = false) {
    fail("");
    try {
      if (accept)
        await save("accept_design", {
          digest: saved!.digest,
          qa: doc.qa?.digest,
          cap_micros: 0,
          consent,
        });
      else
        await save("design", {
          architecture: doc.architecture!.digest,
          ...(restore ? { restore } : { ...options, proposal }),
        });
    } catch {
      fail(
        "Could not save. Check the current revision, plain-text labels and approval status.",
      );
    }
  }
  return (
    <section>
      <h2>05 / Try the design</h2>
      <p>
        Use fictional examples only. Trying a screen never sends data, records
        audio or starts a build.
      </p>
      <p>
        Guided steps focus on one task at a time. Overview keeps the screen list
        and entry count visible.
      </p>
      <div className="layout-choice">
        {Object.entries(layouts).map(([key, v]) => (
          <button
            key={key}
            aria-pressed={key === options.layout}
            onClick={() => edit({ layout: key })}
          >
            {v}
          </button>
        ))}
      </div>
      <Prototype options={options} steps={steps} />
      {saved?.advice && !changed && <Rationale reply={saved.advice} />}
      {proposal && (
        <p role="status">
          Save this design to include the designer’s advice. Manual changes keep
          just your layout.
        </p>
      )}
      <details>
        <summary>Edit screens and style</summary>
        <label>
          Product title
          <input
            maxLength={100}
            value={options.title}
            onChange={(e) => edit({ title: e.target.value })}
          />
        </label>
        {(["palette", "control"] as const).map((k) => (
          <label key={k}>
            {k === "control" ? "Input style" : "Accent palette"}
            <select
              value={options[k]}
              onChange={(e) => edit({ [k]: e.target.value })}
            >
              {Object.entries(choices[k]).map(([id, name]) => (
                <option value={id} key={id}>
                  {name}
                </option>
              ))}
            </select>
          </label>
        ))}
        <label>
          Stack below this width in pixels
          <input
            type="number"
            min={400}
            max={1100}
            value={options.breakpoint}
            onChange={(e) => edit({ breakpoint: Number(e.target.value) })}
          />
        </label>
        {steps.map((s, i) => (
          <div key={s.requirement}>
            <label>
              Screen {i + 1} · {s.requirement}
              <input
                maxLength={100}
                value={s.caption}
                onChange={(e) =>
                  edit({
                    captions: {
                      ...options.captions,
                      [s.requirement]: e.target.value,
                    },
                  })
                }
              />
            </label>
            {i > 0 && <button onClick={() => move(i)}>Move earlier</button>}
          </div>
        ))}
      </details>
      <label>
        Describe a change to the saved version
        <textarea
          value={input}
          onChange={(e) => ask(e.target.value)}
          maxLength={350}
          placeholder="Make the list more compact and use blue."
        />
      </label>
      <Advisor
        key={input}
        doc={doc}
        task="design"
        instruction={
          input.trim() ||
          "Propose an accessible layout with keyboard navigation and error recovery."
        }
        onSuggestion={(a, digest) => {
          edit({
            title: a.title,
            layout: a.layout,
            palette: a.palette,
            control: a.control,
          });
          suggest(digest);
        }}
      />
      <button
        className="primary"
        disabled={!changed}
        onClick={() => void act()}
      >
        Save design
      </button>
      {error && <p role="alert">{error}</p>}
      {doc.alternatives?.map((v) => (
        <details key={v.digest}>
          <summary>
            Compare · {v.options.title} · {v.options.layout} ·{" "}
            {v.digest.slice(0, 6)}
          </summary>
          {v.advice && <Rationale reply={v.advice} />}
          <Prototype options={v.options} steps={v.screens} />
          <button disabled={changed} onClick={() => void act(v.digest)}>
            Restore this version
          </button>
        </details>
      ))}
      {doc.architecture?.profile.planning_only && (
        <p role="status">{doc.architecture.profile.planning_only}</p>
      )}
      {saved &&
        !changed &&
        !stale &&
        !doc.architecture?.profile.planning_only && (
          <>
            <h3>06 / Build review</h3>
            <p>
              Changing this design retires earlier decisions. Only a separate
              engineering lead can approve this exact version.
            </p>
            {doc.qa?.plan.graph && <WorkPlan graph={doc.qa.plan.graph} />}
            {doc.qa && (
              <details>
                <summary>What will be tested?</summary>
                <p>
                  Proposed checks for this design. Private test cases will be
                  created when you consent.
                </p>
                <ul>
                  {doc.qa.plan.examples.map((c) => (
                    <li key={c.id}>
                      {c.id} · {c.example}
                    </li>
                  ))}
                </ul>
                <p>
                  {doc.qa.plan.baseline.metric} · {doc.qa.plan.baseline.target}{" "}
                  {doc.qa.plan.baseline.unit}
                </p>
                <p>
                  Preview states · {doc.qa.plan.baseline.states.join(", ")} at{" "}
                  {doc.qa.plan.baseline.widths.join(" and ")} pixels
                </p>
                <p>Additional checks · {doc.qa.plan.suite.join(", ")}</p>
                {doc.qa.plan.verification != null && (
                  <pre>{JSON.stringify(doc.qa.plan.verification, null, 2)}</pre>
                )}
              </details>
            )}
            {admission && (
              <>
                <p role="status">Build review · {admission.state}</p>
                <p>{admission.reason}</p>
                <Receipt item={admission} />
              </>
            )}
            {!enabled ? (
              <p>
                Your administrator must configure a separate engineering lead
                and a zero-cost trial limit.
              </p>
            ) : (
              (!admission ||
                ["declined", "parked"].includes(admission.state)) && (
                <>
                  <label>
                    <input
                      type="checkbox"
                      checked={consent}
                      onChange={(e) => agree(e.target.checked)}
                    />{" "}
                    I accept this saved design and agree to share the
                    specification, architecture, design and checks with the
                    engineering lead for a $0 fictional trial.
                  </label>
                  <button
                    disabled={!consent || !doc.qa}
                    onClick={() => void act(undefined, true)}
                  >
                    Request build review
                  </button>
                </>
              )
            )}
            {admission?.state === "granted" && admission.subject.starter ? (
              <Build doc={doc} call={call} />
            ) : (
              <p>
                Project creation requires an enabled browser starter and current
                engineering approval.
              </p>
            )}
          </>
        )}
    </section>
  );
}
async function review(command?: object): Promise<Inbox> {
  const r = await fetch("/v1/products/engineering-review", {
    method: command ? "POST" : "GET",
    headers: { "Content-Type": "application/json", "X-Factorium": "pilot" },
    cache: "no-store",
    body: command && JSON.stringify(command),
  });
  if (!r.ok) throw Error();
  const data: Inbox = await r.json();
  if (!command && data.trial_review) {
    const trials = await fetch("/v1/products/trial-review", {
      headers: { "X-Factorium": "pilot" },
      cache: "no-store",
    });
    if (!trials.ok) throw Error();
    const result = await trials.json();
    data.sketches = result.items;
    data.valid_for = Math.min(data.valid_for, result.valid_for);
  }
  return data;
}
function Decision({ item, refresh }: { item: Item; refresh: () => void }) {
  const [reason, set] = useState(""),
    [busy, lock] = useState(false),
    [consent, confirm] = useState(false);
  async function decide(action: string) {
    lock(true);
    try {
      await review({
        action,
        id: item.id,
        expected_revision: item.revision,
        command_id: crypto.randomUUID(),
        digest: item.digest,
        consent,
        reason,
      });
    } catch {
      window.dispatchEvent(new Event("review-failed"));
    } finally {
      refresh();
      lock(false);
    }
  }
  return (
    <article>
      <h2>{item.design.options.title}</h2>
      <Prototype options={item.design.options} steps={item.design.screens} />
      <details>
        <summary>Specification and architecture</summary>
        <pre>{JSON.stringify(item.spec, null, 2)}</pre>
        <pre>{JSON.stringify(item.architecture, null, 2)}</pre>
      </details>
      <Receipt item={item} />
      <p>Expires {new Date(item.subject.until * 1000).toLocaleString()}</p>
      <label>
        Review reason
        <textarea
          value={reason}
          maxLength={350}
          onChange={(e) => set(e.target.value)}
        />
      </label>
      <label>
        <input
          type="checkbox"
          checked={consent}
          onChange={(e) => confirm(e.target.checked)}
        />{" "}
        I reviewed the checks and exact $0 trial scope.
      </label>
      <button
        disabled={busy || !consent || !reason.trim()}
        onClick={() => void decide("grant")}
      >
        Grant trial approval
      </button>
      <button
        disabled={busy || !consent || !reason.trim()}
        onClick={() => void decide("decline")}
      >
        Decline
      </button>
    </article>
  );
}
export function EngineeringReview() {
  const [data, show] = useState<Inbox>(),
    [error, fail] = useState(false),
    [version, reload] = useState(0);
  useEffect(() => {
    let stopped = false;
    const failed = () => fail(true);
    window.addEventListener("review-failed", failed);
    async function refresh() {
      try {
        const items = await review();
        if (!stopped) show(items);
      } catch {
        if (!stopped) {
          show(undefined);
          fail(true);
        }
      }
    }
    void refresh();
    const poll = setInterval(refresh, 10000);
    return () => {
      stopped = true;
      clearInterval(poll);
      window.removeEventListener("review-failed", failed);
    };
  }, [version]);
  useEffect(() => {
    if (!data) return;
    const clear = () => show(undefined);
    const end = setTimeout(
      clear,
      Math.min(
        data.valid_for,
        ...(data.sketches || []).map(
          (i) => i.design.subject.until - Date.now() / 1000,
        ),
        ...(data.designs || []).map((i) => i.until - Date.now() / 1000),
        ...data.items.map((i) => i.subject.until - Date.now() / 1000),
      ) * 1000,
    );
    window.addEventListener("pagehide", clear);
    return () => {
      clearTimeout(end);
      window.removeEventListener("pagehide", clear);
    };
  }, [data]);
  return (
    <main className="engineering">
      <h1>Engineering review</h1>
      {error && (
        <p role="alert">
          Check access and the current version. Refresh before retrying.
        </p>
      )}
      {data && (
        <>
          <p>
            {data.simulation ? "Simulation" : "Pilot"} · Independent review · no
            execution
          </p>
          {data.sketches?.map((item) => (
            <SketchDecision
              item={item}
              key={item.design.digest + item.expected_seq}
              refresh={() => reload((v) => v + 1)}
            />
          ))}
          {data.designs?.map((item) => (
            <ReviewDesign
              item={item}
              key={item.walkthrough.review}
              refresh={() => reload((v) => v + 1)}
            />
          ))}
          {!data.sketches?.length &&
            !data.items.length &&
            !data.designs?.length && <p role="status">No pending designs</p>}
          {data.items.map((item) => (
            <Decision
              key={item.digest}
              item={item}
              refresh={() => reload((v) => v + 1)}
            />
          ))}
        </>
      )}
    </main>
  );
}

function ReviewDesign({
  item,
  refresh,
}: {
  item: PendingDesign;
  refresh: () => void;
}) {
  const [reason, set] = useState(""),
    [busy, lock] = useState(false),
    [ack, confirm] = useState(false);
  const w = item.walkthrough;
  async function decide(approve: boolean) {
    lock(true);
    try {
      const result = await fetch("/v1/products/design-review", {
        method: "POST",
        headers: { "Content-Type": "application/json", "X-Factorium": "pilot" },
        body: JSON.stringify({
          action: "decide",
          id: item.id,
          expected_revision: item.revision,
          command_id: crypto.randomUUID(),
          review: w.review,
          reason,
          approve,
        }),
      });
      if (!result.ok) throw Error();
    } catch {
      window.dispatchEvent(new Event("review-failed"));
    } finally {
      refresh();
      lock(false);
    }
  }
  return (
    <article>
      <h2>{item.scope.requirement}</h2>
      <p>Example · {item.scope.example}</p>
      <p>Success · {item.scope.success}</p>
      <p>Storage · {item.scope.lifecycle}</p>
      <p>
        Excluded · {item.exclusions} · Deferred · {item.scope.deferred}
      </p>
      <p>
        Risk · {item.scope.risk} · Unresolved ·{" "}
        {item.uncertainties || "None recorded"}
      </p>
      <Walkthrough w={w} />
      <label>
        Design review reason
        <textarea
          maxLength={350}
          value={reason}
          onChange={(e) => set(e.target.value)}
        />
      </label>
      <label>
        <input
          type="checkbox"
          checked={ack}
          onChange={(e) => confirm(e.target.checked)}
        />{" "}
        I verified that the checks cover the entire requirement, including
        exclusions and storage.
      </label>
      <button
        disabled={busy || !reason.trim() || !ack}
        onClick={() => void decide(true)}
      >
        Approve design
      </button>
      <button
        disabled={busy || !reason.trim()}
        onClick={() => void decide(false)}
      >
        Decline design
      </button>
    </article>
  );
}

function SketchDecision({
  item,
  refresh,
}: {
  item: PendingSketch;
  refresh: () => void;
}) {
  const [reason, write] = useState(""),
    [busy, lock] = useState(false);
  async function decide(approve: boolean) {
    lock(true);
    const { product, run, expected_seq, design } = item;
    try {
      const r = await fetch("/v1/products/trial-review", {
        method: "POST",
        headers: { "X-Factorium": "pilot", "Content-Type": "application/json" },
        body: JSON.stringify({
          product,
          run,
          expected_seq,
          digest: design.digest,
          command_id: crypto.randomUUID(),
          approve,
          reason,
        }),
      });
      if (!r.ok) throw Error();
    } catch {
      window.dispatchEvent(new Event("review-failed"));
    } finally {
      lock(false);
      refresh();
    }
  }
  return (
    <section>
      {item.design.subject.schema === "ux_spec.v2" && (
        <p>
          Offline product rehearsal · $0. Check both examples, simulated
          recovery and the stated limits. No generated app is running.
        </p>
      )}
      <SketchPanel design={item.design} />
      <p>
        Check the behavior, exclusions, storage limits and dependencies. This
        decision cannot start a build.
      </p>
      <label>
        Feasibility reason
        <textarea
          value={reason}
          maxLength={350}
          onChange={(e) => write(e.target.value)}
        />
      </label>
      <button
        className="primary"
        disabled={!reason.trim() || busy}
        onClick={() => decide(true)}
      >
        Accept feasibility
      </button>
      <button disabled={!reason.trim() || busy} onClick={() => decide(false)}>
        Request changes
      </button>
    </section>
  );
}
