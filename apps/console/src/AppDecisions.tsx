import type { Route, Plan } from "./AdaptiveRun";
import { PromptEditor } from "./PromptEditor";
import React, { useState, useRef, useEffect } from "react";
import "./AppDecisions.css";
import { BuildApp } from "./BuildApp";

type Question = {
  topic: string;
  question: string;
  recommendation: string;
  consequence: string;
  alternative: string;
  tradeoff: string;
};
type Brief = {
  title: string;
  scope: string;
  assumptions: string[];
  examples: { id: string; action: string; expected: string }[];
  questions: Question[];
};
type Design = {
  title: string;
  layout: string;
  accent: string;
  action: string;
  fields: { kind: string; label: string; sample: string }[];
  reason: string;
  empty: string;
  loading: string;
  error: string;
  populated: string;
};
type Evidence = {
  intake?: { goal: string; facts: { quote: string }[] };
  market?: { substitute: string; tradeoff: string; hypothesis: string };
  research?: { hypothesis: string; test: string };
  feasibility?: {
    fit: string;
    constraint: string;
    alternative: string;
    loss: string;
  };
};
type Engineering = {
  contract: {
    fields: { id: string; label: string; kind: string }[];
    validation: string;
    tests: string[];
  };
  frontend?: { headline: string; filter: string; total: string };
  backend?: { index: string };
  source_digest?: string;
  folder?: string;
};
type Assessment = {
  candidate: string;
  location: string;
  expected: string;
  examples: { id: string; check: string }[];
};
type Version = {
  run: string;
  revision: number;
  project: string;
  source: string;
  rollback: boolean;
  previous?: string;
};
type Rejection = {
  role: string;
  issue?: { field: string; reason: string };
  inspectable?: boolean;
  adjustments?: string[];
  repaired?: string;
  strategy?: "field" | "constrained" | "regenerate" | "stopped" | "rechecked";
};
type Report = { summary: string; steps: string[] };
export type AppRun = {
  route?: Route;
  adaptive_enabled?: boolean;
  delivery?: {
    source: string;
    title: string;
    guide: Report;
    walkthrough: Report;
    draft?: Report;
    storage: string;
    rollback: string;
  };
  can_recheck?: boolean;
  recoverable?: boolean;
  recovery?: {
    allowed: boolean;
    calls_needed: number;
    calls_left: number;
    short_seconds: number;
    short_micros: number;
  };
  corrections_left?: number;
  versions?: Version[];
  project?: string;
  elapsed?: number;
  seconds_left?: number;
  calls_left?: number;
  call_ceiling?: number;
  proposal_build?: { calls: number; capacity: number };
  repairs_left?: number;
  local_client?: boolean;
  can_switch?: boolean;
  turns?: (Rejection & { time: number; valid: boolean; micros?: number })[];
  history?: {
    revision: number;
    rejected?: (Rejection & { turn: number })[];
    run: string;
    project: string;
    started: number;
    state: string;
    reason: string;
    source?: string;
    spent: number;
  }[];
  repairs?: number;
  checks?: {
    measurements: { width: number; contrast: number; startup_ms?: number }[];
    previous?: Assessment[];
    assessments: Assessment[];
    repair?: {
      role: string;
      location: string;
      expected: string;
      observed: string;
      reproduce: string;
    };
  };
  lease?: [string, number];
  preview?: {
    seconds_left?: number;
    state: string;
    url?: string;
    stage?: string;
    failure?: string;
  };
  scope?: string;
  engineering?: Engineering;
  origin: string;
  cursor: number;
  state: string;
  reason: string;
  gate?: string;
  decision?: string;
  edit_subject?: string;
  alternative?: { constraint: string; alternative: string; loss: string };
  run: string;
  revision: number;
  autonomy: string;
  note: string;
  feedback: string[];
  prior?: Evidence;
  brief?: Brief;
  sketch?: Design;
  answer?: Record<string, string>;
  decisions?: { gate: string; by: string; reason: string }[];
  role?: string;
  in_flight: boolean;
  calls: number;
  spent: number;
  deadline: number;
};
type Quote = {
  required_seconds?: number;
  call_seconds?: number;
  plan?: Plan;
  from_proposal?: boolean;
  recover?: boolean;
  released_repair?: boolean;
  correction?: boolean;
  repairs?: number;
  scope?: string;
  dispatch_calls?: number;
  dispatch_maximum?: number;
  id?: string;
  run: string;
  revision: number;
  note: string;
  endpoint: string;
  autonomy: string;
  body: unknown;
  maximum: number;
  calls: number;
  shortfall: number;
  disclosure: string;
  seconds: number;
  retention_days: number;
  expires: number;
  real_cost: number;
};
type API = <T>(data: object) => Promise<T>;

function RejectedTurn({
  api,
  run,
  revision,
  turn,
  entry,
  current = false,
}: {
  current?: boolean;
  api: API;
  run: string;
  revision: number;
  turn: number;
  entry: Rejection;
}) {
  const [reply, setReply] = useState("");
  const [error, setError] = useState(false);
  const [loading, setLoading] = useState(false);
  async function inspect() {
    setError(false);
    setLoading(true);
    try {
      const result = await api<{ reply: string }>({
        action: "app_run",
        control: {
          op: "inspect_rejection",
          operation: crypto.randomUUID(),
          run,
          revision,
          turn,
        },
      });
      setReply(result.reply);
    } catch {
      setError(true);
    } finally {
      setLoading(false);
    }
  }
  useEffect(() => {
    if (!reply) return;
    const timer = setTimeout(() => setReply(""), 60000);
    return () => clearTimeout(timer);
  }, [reply]);
  if (!entry.issue && !entry.adjustments?.length && !entry.repaired)
    return null;
  return (
    <div className="rejected-turn">
      <strong>
        Turn {turn + 1} · {entry.role}
        {entry.issue && (
          <>
            {" "}
            · <code>{entry.issue.field}</code>
          </>
        )}
      </strong>
      {entry.issue && <p>{entry.issue.reason}</p>}
      {!!entry.adjustments?.length && (
        <p>Local formatting · {entry.adjustments.join(", ")}</p>
      )}
      {entry.strategy === "rechecked" && (
        <p>The saved sketch passed a local recheck. No new charge.</p>
      )}
      {entry.repaired && !entry.issue && (
        <p>
          Corrected {entry.repaired}. The complete response passed validation.
        </p>
      )}
      {current && entry.strategy === "field" && (
        <p>
          Only the flagged field will be requested. The other fields stay local
          for revalidation.
        </p>
      )}
      {current && entry.strategy === "regenerate" && (
        <p>
          A complete reply is needed. The previous response cannot be safely
          merged.
        </p>
      )}
      {current && entry.strategy === "constrained" && (
        <p>
          Repeated error. The next approved request will ask for the shortest
          valid answer.
        </p>
      )}
      {current && entry.strategy === "stopped" && (
        <p>
          Recovery stopped after three failures on this field. Inspect the reply
          before revising the task.
        </p>
      )}
      {entry.inspectable && (
        <button
          disabled={loading}
          onClick={() => (reply ? setReply("") : void inspect())}
        >
          {reply
            ? "Hide reply"
            : entry.issue
              ? "Inspect rejected reply"
              : "Inspect original reply"}
        </button>
      )}
      {error && (
        <p role="alert">
          Reply unavailable. Refresh to check the retained history.
        </p>
      )}
      {reply && (
        <>
          <p>Private model output · Untrusted text · Hides after one minute</p>
          <pre>{reply}</pre>
        </>
      )}
    </div>
  );
}
const money = (n: number) => "$" + (n / 1e6).toFixed(6);
const policies = [
  [
    "collaborative",
    "Collaborative",
    "Decide what matters and review a single proposal.",
  ],
  [
    "fully_autonomous",
    "Fully autonomous",
    "Delegate reversible choices and see the reasons.",
  ],
  [
    "supervised",
    "Supervised",
    "Approve requirements, design and any build contract separately.",
  ],
];
const states: Record<string, string> = {
  report: "Private report ready",
  ready: "Verified · ready to try",
  accepted: "Accepted",
  running: "Working",
  awaiting_input: "Your input",
  awaiting_approval: "Ready for review",
  paused: "Paused",
  blocked: "Needs attention",
  failed: "Request failed",
  stopped: "Stopped",
};
const reasons: Record<string, string> = {
  specialist_blocked:
    "A specialist flagged a conflict. Inspect the report before changing the brief.",
  observation_complete:
    "Follow-up complete. Open Insights to read the findings.",
  missing_delivery_evidence:
    "A current guide, checklist or measurement is missing. This version cannot open.",
  correcting_reply:
    "Using the approved response correction. The same role receives a validation hint.",
  policy_changed:
    "Involvement changed. Check the remaining work and cost before continuing.",
  startup_target:
    "Local startup exceeded the 60 second target. This candidate cannot open.",
  local_checks_failed:
    "Local verification failed. The candidate cannot open. Check Docker and Chrome before trying again.",
  assessment_conflict:
    "The assessments conflict or a requirement could not be verified. Revisit the scope.",
  repair_unfunded:
    "A correction is needed. No repair was approved, so this version stopped.",
  repeat_defect:
    "The replacement still has a finding. The repair allowance is exhausted.",
  migration_conflict:
    "The saved records or field definitions changed. Your accepted app is intact.",
  rolled_back: "Previous version restored. Both copies remain on disk.",
  candidate_generated:
    "Generated source is available locally. Verification is pending and preview is unavailable.",
  contract_conflict:
    "The sketch cannot be represented within the local field limits. Review the examples before starting again.",
  legacy_history:
    "This earlier run is read-only. Start a new draft to use the current discovery contracts.",
  unsupported:
    "This idea requires capabilities outside the local web app profile.",
  conflict: "The requirements conflict. Resolve the scope before continuing.",
  design_conflict:
    "The designer found an unresolved constraint. Review the idea before trying again.",
  revision_needs_quote:
    "Your change invalidated the earlier design. Review the remaining cost before continuing.",
  alternative_needs_quote:
    "The original note is preserved. Confirm the cost to explore the narrower scope.",
  segment_complete:
    "Discovery is complete. Continuing to design requires a new quote.",
  restart:
    "Recovered from an encrypted checkpoint. Reconnect and review the remaining cost.",
  deadline: "The ten-minute window has expired.",
  billing_conflict: "Check the billing report before requesting more work.",
  unconfirmed_dispatch: "The request outcome is unknown. No automatic retry.",
  invalid_reply:
    "The response failed validation. Your last valid work is preserved.",
  preflight_or_storage:
    "Check Docker, storage, time remaining and the available balance.",
  late_result: "A late response was discarded. Its usage still counts.",
  declined: "You declined this version.",
};

function BuildDetails({ work }: { work: Engineering }) {
  const { contract, frontend, backend, source_digest } = work;
  const label = (id: string) =>
    contract.fields.find((f) => f.id === id)?.label ?? "None";
  return (
    <section className="plan-engineering">
      <h2>Build contract</h2>
      <p>React and CSS · Rust API · PostgreSQL</p>
      <div className="plan-line">
        {contract.fields.map((f) => (
          <span key={f.id}>
            <b>{f.label}</b> · {f.kind}
          </span>
        ))}
      </div>
      <p>{contract.validation}</p>
      <p>
        One entries table with versioned records. Read, add, edit and delete
        through /entries. Stale writes are rejected.
      </p>
      <p>
        <b>Test plan</b> · {contract.tests.join(" · ")}
      </p>
      <div className="plan-grid">
        <div>
          <b>Frontend</b>
          <p>
            {frontend ? (
              <>
                Headline · {label(frontend.headline)}
                <br />
                Filter · {label(frontend.filter)}
                <br />
                Total · {label(frontend.total)}
              </>
            ) : (
              "Select the record display, filter and summary."
            )}
          </p>
        </div>
        <div>
          <b>Backend</b>
          <p>
            {backend ? (
              <>
                Validated {contract.fields.length} field rules
                <br />
                Lookup index · {label(backend.index)}
              </>
            ) : (
              "Map field validation and plan the database index."
            )}
          </p>
        </div>
      </div>
      <small>
        Both agents use the same contract. Requests run one at a time. Factorium
        prepares the client while the backend agent responds. Local templates
        generate the client, service, migration and tests.
      </small>
      {source_digest && (
        <details>
          <summary>Generated files</summary>
          <p>Under the sandbox data folder</p>
          <code>candidates/apps/{work.folder}/source</code>
          <p>Source SHA-256</p>
          <code>{source_digest}</code>
        </details>
      )}
    </section>
  );
}

function Sketch({ design: d }: { design: Design }) {
  const [scene, setScene] = useState<
    "empty" | "populated" | "loading" | "error"
  >("populated");
  const [values, setValues] = useState(d.fields.map((f) => f.sample));
  const [rows, setRows] = useState([values]);
  return (
    <section className="plan-sketch">
      <h2>Interactive sketch</h2>
      <p>{d.reason}</p>
      <div className="plan-line" role="group" aria-label="Sketch state">
        {(["empty", "populated", "loading", "error"] as const).map((s) => (
          <button
            key={s}
            aria-pressed={scene === s}
            onClick={() => setScene(s)}
          >
            {s[0].toUpperCase() + s.slice(1)}
          </button>
        ))}
      </div>
      <div className="plan-device" data-ink={d.accent}>
        <h3>{d.title}</h3>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            setRows([values, ...(scene === "empty" ? [] : rows)].slice(0, 5));
            setScene("populated");
          }}
        >
          {d.fields.map((f, i) => (
            <label key={i}>
              {f.label}
              <input
                type={f.kind}
                step={f.kind === "number" ? "any" : undefined}
                required
                maxLength={100}
                value={values[i]}
                onChange={(e) =>
                  setValues(
                    values.map((v, j) => (j === i ? e.target.value : v)),
                  )
                }
              />
            </label>
          ))}
          <button
            disabled={scene === "loading" || scene === "error"}
            className="ink"
          >
            {d.action}
          </button>
        </form>
        <p role="status">{d[scene]}</p>
        {scene === "error" && (
          <button onClick={() => setScene("populated")}>Try again</button>
        )}
        {scene === "populated" && (
          <div className={"plan-rows " + d.layout}>
            {rows.map((row, i) => (
              <div key={i}>
                <strong>{row[0]}</strong>
                {row.slice(1).map((v, j) => (
                  <span key={j}>{v}</span>
                ))}
              </div>
            ))}
          </div>
        )}
      </div>
      <small>
        Fictional sample data. Changes stay in this sketch and disappear when
        you leave.
      </small>
    </section>
  );
}

function Questions({
  questions,
  initial,
  busy,
  submit,
}: {
  questions: Question[];
  initial?: Record<string, string>;
  busy: boolean;
  submit: (a: string[]) => void;
}) {
  const [answers, set] = useState(
    questions.map((q) => initial?.[q.topic] ?? ""),
  );
  const [other, custom] = useState(
    questions.map(
      (q, i) =>
        !!answers[i] && ![q.recommendation, q.alternative].includes(answers[i]),
    ),
  );
  function update(i: number, value: string, free = false) {
    set(answers.map((v, j) => (i === j ? value : v)));
    custom(other.map((v, j) => (i === j ? free : v)));
  }
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        submit(answers);
      }}
    >
      {questions.map((q, i) => (
        <fieldset key={q.topic} disabled={busy}>
          <legend>{q.question}</legend>
          <small>Recommended</small>
          <button
            type="button"
            aria-pressed={!other[i] && answers[i] === q.recommendation}
            onClick={() => update(i, q.recommendation)}
          >
            {q.recommendation}
          </button>
          <p>{q.consequence}</p>
          <button
            type="button"
            aria-pressed={!other[i] && answers[i] === q.alternative}
            onClick={() => update(i, q.alternative)}
          >
            {q.alternative}
          </button>
          <p>{q.tradeoff}</p>
          <div className="plan-line">
            <button
              type="button"
              onClick={() => update(i, "", true)}
              aria-pressed={other[i]}
            >
              Other
            </button>
            <button type="button" onClick={() => update(i, q.recommendation)}>
              Use your recommendation
            </button>
          </div>
          {other[i] && (
            <label>
              Your answer
              <input
                required
                maxLength={140}
                value={answers[i]}
                onChange={(e) => update(i, e.target.value, true)}
              />
            </label>
          )}
        </fieldset>
      ))}
      {answers.some((v) => new TextEncoder().encode(v).length > 140) && (
        <p role="alert">Keep each answer within 140 UTF-8 bytes.</p>
      )}
      <button
        className="primary"
        disabled={
          busy ||
          answers.some(
            (v) => !v.trim() || new TextEncoder().encode(v).length > 140,
          )
        }
      >
        {initial ? "Save changed answers" : "Confirm answers"}
      </button>
    </form>
  );
}

function Findings({ run: r }: { run: AppRun }) {
  const { intake, market, research, feasibility } = r.prior ?? {};
  return (
    <details className="plan-findings">
      <summary>Discovery findings</summary>
      {intake && (
        <>
          <h3>What you said</h3>
          <p>{r.note}</p>
          {intake.facts.map((f, i) => (
            <p key={i}>“{f.quote}”</p>
          ))}
          <h3>Proposed goal</h3>
          <p>{intake.goal}</p>
        </>
      )}
      {market && (
        <>
          <h3>Market hypothesis</h3>
          <p>{market.hypothesis}</p>
          <p>
            {market.substitute} · {market.tradeoff}
          </p>
        </>
      )}
      {research && (
        <>
          <h3>User hypothesis</h3>
          <p>{research.hypothesis}</p>
          <h3>Suggested research</h3>
          <p>{research.test}</p>
        </>
      )}
      {feasibility && (
        <>
          <h3>Feasibility</h3>
          <p>{feasibility.constraint}</p>
        </>
      )}
      {r.decisions?.map((v, i) => (
        <p key={i}>
          <strong>
            {v.gate} · {v.by}
          </strong>{" "}
          — {v.reason}
        </p>
      ))}
    </details>
  );
}

export function AppDecisions({
  run: r,
  lab,
  note: idea,
  setNote,
  oldEntry,
  model,
  balance,
  api,
  refresh,
  lost,
  billingBlocked,
}: {
  run: AppRun;
  lab: () => void;
  note: string;
  setNote: (s: string) => void;
  oldEntry: boolean;
  model: string | null;
  balance: { limit: number; spent: number; held: number; hold_id: string };
  api: API;
  refresh: () => Promise<void>;
  lost: boolean;
  billingBlocked: boolean;
}) {
  const fixture = r.origin === "loopback_fixture";
  const note = fixture ? "Keep a fictional garden diary" : idea;
  const [mode, setMode] = useState("collaborative"),
    [scope, setScope] = useState(r.adaptive_enabled ? "proposal" : "verify");
  const [prompts, setPrompts] = useState<Record<string, string>>({});
  const [performance, measure] = useState(false);
  const [confirmed, confirmLocal] = useState("");
  const [copy, chooseCopy] = useState(false);
  const badPrompt = Object.values(prompts).some(
    (v) => !v.trim() || new TextEncoder().encode(v).length > 480,
  );
  const [quote, setQuote] = useState<Quote>(),
    [busy, setBusy] = useState(false),
    [error, setError] = useState("");
  const [edit, setEdit] = useState(""),
    [feedback, setFeedback] = useState("");
  const [repairs, setRepairs] = useState(0);
  const [correction, setCorrection] = useState(false);
  const correctionChoice = (
    <label className="plan-line">
      <input
        type="checkbox"
        checked={correction}
        onChange={(e) => setCorrection(e.target.checked)}
      />
      Allow one response correction (+{money(r.call_ceiling ?? 60672)} maximum)
    </label>
  );
  const [observation, setObservation] = useState({
    run: "",
    note: "",
    consent: false,
  });
  const [change, setChange] = useState("");
  const [nextPolicy, choosePolicy] = useState("");
  const preview = r.preview;
  const launched = !!preview && preview.state !== "idle";
  const checks = r.checks;
  const key = useRef<HTMLInputElement>(null);
  const active = [
    "running",
    "awaiting_input",
    "awaiting_approval",
    "paused",
  ].includes(r.state);
  const complete = ["rehearsal_complete", "proposal_complete"].includes(
    r.reason,
  );
  const paused = r.state === "paused",
    ready = r.state === "awaiting_approval";
  const brief = r.brief,
    fit = r.alternative;
  const canAsk =
    (fixture ? !!model : model === "claude-sonnet-4-6") &&
    !billingBlocked &&
    !balance.held &&
    !busy &&
    !lost;
  const showAlt = fit && ["conflict", "unsupported"].includes(r.reason);
  const canEdit = !busy && !lost && r.feedback?.length < 3 && r.calls < 13;
  const [newDraft, draft] = useState(
    oldEntry &&
      !r.proposal_build &&
      !active &&
      !launched &&
      r.state !== "ready",
  );
  const drafting = r.state === "idle" || (!active && newDraft && !r.in_flight);
  useEffect(() => {
    setCorrection(false);
    setEdit("");
    choosePolicy("");
    setQuote(undefined);
    setFeedback("");
  }, [r.revision, r.run]);
  async function send(data: object, preview = false) {
    setBusy(true);
    setError("");
    try {
      const result = await api<Quote>(data);
      if (preview) setQuote(result);
      else {
        setQuote(undefined);
        if (
          !("action" in data) ||
          (data.action !== "connect" &&
            !(
              "control" in data &&
              (data.control as { op: string }).op === "reconnect"
            ))
        )
          draft(false);
      }
    } catch (e) {
      setError((e as Error).message);
      setQuote(undefined);
    } finally {
      try {
        await refresh();
      } catch {
        setError("Refresh the page to check the current run.");
      }
      setBusy(false);
    }
  }
  function command(op: string, args: object = {}, preview = false) {
    const identity = ["preview", "plan", "reconnect", "cancel_quote"].includes(
      op,
    )
      ? {}
      : { run: r.run, revision: r.revision };
    return send(
      {
        action: "app_run",
        control: {
          operation: crypto.randomUUID(),
          op,
          ...identity,
          ...(preview && op !== "build_proposal" && op !== "observe_version"
            ? { correction }
            : {}),
          ...args,
        },
      },
      preview,
    );
  }
  const decide = (choice: unknown) =>
    command("decide", { decision: r.decision, choice });
  function revise(args: object) {
    void command("revise", { decision: r.edit_subject ?? r.decision, ...args });
  }
  const policy = policies.find((p) => p[0] === r.autonomy)?.[1];
  const proposal = r.proposal_build;
  const nextStep = useRef<HTMLElement>(null);
  const continuing = !!proposal && !drafting && !quote;
  useEffect(() => {
    if (model && (continuing || quote?.from_proposal))
      nextStep.current?.focus();
  }, [model, continuing, quote?.from_proposal]);
  const handoff = r.route ? (
    <>
      The technical and QA leads prepare the build. Frontend and backend feed
      integration, then local checks, independent reviews, a guide and user
      testing.
    </>
  ) : (
    <>
      Keep the approved brief and sketch. Frontend and backend build the app,
      then QA and code review check it.{" "}
      {r.autonomy === "supervised"
        ? "You’ll approve the contract before coding."
        : "You’ll try the app before accepting it."}
    </>
  );
  const quotePanel = quote && (
    <section
      className="plan-quote"
      ref={quote.from_proposal ? nextStep : undefined}
      tabIndex={-1}
    >
      <h2>
        {quote.from_proposal
          ? quote.scope === "build"
            ? "Approve source generation only"
            : "Approve engineering and verification"
          : quote.calls === 0
            ? "Resume your review"
            : "Review before sending"}
      </h2>
      <p>{quote.note}</p>
      {quote.from_proposal && (
        <p>
          {quote.scope === "build"
            ? "Stop after assembling the source."
            : handoff}{" "}
          The new work window starts with this quote. Earlier spending still
          counts.
        </p>
      )}
      <p>
        {policies.find((p) => p[0] === quote.autonomy)?.[1]} ·{" "}
        {quote.dispatch_calls ?? quote.calls} calls at most ·{" "}
        {money(quote.dispatch_maximum ?? quote.maximum)} maximum{" "}
        {fixture ? "(simulated)" : ""}
      </p>
      {quote.required_seconds != null && (
        <p>
          {quote.required_seconds} seconds reserved for work ·{" "}
          {quote.call_seconds} seconds per call. Local verification reserves two
          minutes per pass.
        </p>
      )}
      {quote.plan && (
        <p>
          Plan {quote.plan.digest.slice(0, 10)} ·{" "}
          {Object.entries(quote.plan.roles)
            .filter(([, v]) => v.selected)
            .map(([k]) => k)
            .join(" · ")}
          .{" "}
          {quote.repairs === 1 &&
            "Includes one repair and repeat verification if time permits."}
        </p>
      )}
      {quote.scope === "build" && !quote.plan && (
        <p>
          Required balance · {money(quote.maximum)} for {quote.calls} calls
          including verification.
        </p>
      )}
      {quote.recover && (
        <p>
          Recovery starts at the rejected role with a new time window from this
          quote. Earlier usage still counts.
        </p>
      )}
      {quote.released_repair && (
        <p role="alert">
          This recovery drops the unused code repair to stay within 13 calls.
          Verification will stop on findings.
        </p>
      )}
      {quote.correction && (
        <p>
          Includes one optional paid response correction. The same agent
          receives the original inputs and a format hint. Where possible it
          replaces just the flagged field. The host checks the whole response
          again. A second rejection stops this approval.
        </p>
      )}
      <p>
        Rejected reply text is kept in encrypted local history. It is never sent
        back for correction.
      </p>
      <p>{quote.disclosure}</p>
      <p>{quote.endpoint}</p>
      <p>
        Up to {quote.seconds} seconds including feedback. Encrypted history for
        up to {quote.retention_days} days. Stop prevents new calls.{" "}
        {quote.repairs
          ? "One repair and fresh assessments included."
          : "No repairs."}
      </p>
      <p>
        Quote expires at {new Date(quote.expires * 1000).toLocaleTimeString()}.
      </p>
      <details>
        <summary>Inspect first request</summary>
        <pre>
          {quote.body
            ? JSON.stringify(
                quote.body,
                (key, v) => {
                  if (key === "content" && typeof v === "string") {
                    try {
                      return JSON.parse(v);
                    } catch {
                      return v;
                    }
                  }
                  return v;
                },
                2,
              )
            : "Waiting for your decision."}
        </pre>
      </details>
      {quote.shortfall > 0 && (
        <p role="alert">
          Short by {money(quote.shortfall)}. No work started.
          {drafting &&
            scope !== "discovery" &&
            " Cancel and choose Discovery only for a smaller first step. This stops after the brief."}
        </p>
      )}
      <div className="plan-line">
        <button
          disabled={busy}
          onClick={() =>
            quote.from_proposal && quote.id
              ? command("cancel_quote", { quote: quote.id })
              : setQuote(undefined)
          }
        >
          Cancel
        </button>
        {quote.id && (
          <button
            className="primary"
            disabled={!canAsk}
            onClick={() =>
              command(
                paused || quote.recover || quote.from_proposal
                  ? "resume"
                  : "start",
                {
                  run: quote.run,
                  revision: quote.revision,
                  quote: quote.id,
                },
              )
            }
          >
            {quote.calls === 0
              ? "Return to review"
              : fixture
                ? "Start rehearsal"
                : "Approve and send"}
          </button>
        )}
      </div>
    </section>
  );
  return (
    <div className="plan">
      <header>
        <div className="bar">
          <div className="brand">
            <span className="mark" aria-hidden="true">
              <i />
              <i />
              <i />
            </span>
            Factorium
          </div>
          <span>
            {fixture ? "Offline rehearsal" : "Anthropic · Sonnet 4.6"}
          </span>
          {!fixture && (
            <button
              disabled={busy || (active && !paused) || launched || !!quote}
              onClick={lab}
            >
              Developer Lab
            </button>
          )}
          {model && (
            <button
              disabled={busy}
              onClick={() => send({ action: "disconnect" })}
            >
              Disconnect
            </button>
          )}
        </div>
      </header>
      <main>
        <div className="plan-title">
          <div>
            <h1>
              Build an app<span>.</span>
            </h1>
            <p>
              {fixture
                ? "Fixed garden example · Simulated usage only. No API key needed."
                : "Describe one collection. Your team will plan, build and test a private web app on this computer."}
            </p>
          </div>
          <div>
            <small>{fixture ? "Simulated spend" : "Checkout spend"}</small>
            <strong>
              {money(balance.spent)} / {money(balance.limit)}
            </strong>
          </div>
        </div>
        {oldEntry && (
          <p>
            Personal app and Run with agents now share this workflow. Start with
            a fresh approval. Find earlier work in Developer Lab.
          </p>
        )}
        {!fixture && model && model !== "claude-sonnet-4-6" && (
          <p role="alert">
            Disconnect the Developer Lab provider and connect Anthropic Sonnet
            4.6 for this build.
          </p>
        )}
        {lost && (
          <p role="alert">Connection lost. Showing the last known state.</p>
        )}
        {error && <p role="alert">{error}</p>}
        {billingBlocked && (
          <p role="alert">
            Check the billing report in Developer Lab before starting more work.
          </p>
        )}
        {!!balance.held && !r.in_flight && (
          <div role="alert">
            {money(balance.held)} held. Check provider activity first. This
            permanently deducts the maximum from the local balance without
            sending another request.{" "}
            <button
              disabled={busy}
              onClick={() =>
                send({ action: "count_maximum", hold_id: balance.hold_id })
              }
            >
              Count maximum as spent
            </button>
          </div>
        )}
        {!model && (
          <section>
            {fixture ? (
              <button disabled={busy} onClick={() => command("reconnect")}>
                Reconnect rehearsal
              </button>
            ) : (
              <form
                onSubmit={(e) => {
                  e.preventDefault();
                  const value = key.current!.value;
                  key.current!.value = "";
                  void send({
                    action: "connect",
                    key: value,
                    model: "claude-sonnet-4-6",
                    limit: balance.limit,
                  });
                }}
              >
                <label>
                  Anthropic API key
                  <input
                    ref={key}
                    type="password"
                    autoComplete="off"
                    required
                  />
                </label>
                <div className="plan-line">
                  <button disabled={busy}>Connect</button>
                  <small>Session only. Connecting makes no paid calls.</small>
                </div>
              </form>
            )}
          </section>
        )}
        {launched && r.lease && (
          <section className="plan-engineering">
            <h2>Private preview</h2>
            {preview?.url && (
              <p>
                Expires in about {Math.ceil((preview.seconds_left ?? 0) / 60)}{" "}
                min
              </p>
            )}
            <p>
              {preview?.url
                ? "Private to this computer. Try the examples before accepting."
                : preview?.stage}
            </p>
            <div className="plan-line">
              {preview?.url && (
                <a
                  className="preview-launch"
                  href={preview.url}
                  target="_blank"
                  rel="noreferrer"
                >
                  Open app ↗
                </a>
              )}
              {preview?.url && r.state === "ready" && r.lease[0] === r.run && (
                <button
                  disabled={busy || lost}
                  onClick={() => command("accept", { decision: r.decision })}
                >
                  Accept this version
                </button>
              )}
              <button
                disabled={busy || preview?.state === "stopping"}
                onClick={() =>
                  command("close_preview", {
                    run: r.lease?.[0],
                    revision: r.lease?.[1],
                  })
                }
              >
                Close preview
              </button>
            </div>
          </section>
        )}
        {preview?.failure && !launched && (
          <p role="alert">
            Preview stopped during {preview.failure}. Check local dependencies
            and project files.
          </p>
        )}
        {!active && !launched && !quote && !!r.versions?.length && (
          <section>
            <h2>Accepted apps</h2>
            {r.versions.map((v) => (
              <details key={v.run}>
                <summary>
                  Project {v.project.slice(0, 8)} · {v.source.slice(0, 12)}
                </summary>
                <div className="plan-line">
                  <button
                    disabled={busy || lost}
                    onClick={() =>
                      command("open", { run: v.run, revision: v.revision })
                    }
                  >
                    Reopen app
                  </button>
                  {v.rollback && (
                    <button
                      disabled={busy || lost}
                      onClick={() =>
                        command("rollback", {
                          run: v.run,
                          revision: v.revision,
                        })
                      }
                    >
                      Restore previous version
                    </button>
                  )}
                </div>
                {v.rollback && (
                  <p>
                    Previous source {v.previous?.slice(0, 12)}. Restore is
                    blocked if either version has newer records.
                  </p>
                )}
                {r.adaptive_enabled && (
                  <details>
                    <summary>Ask Insights for a follow-up</summary>
                    <label>
                      Fictional observations only
                      <textarea
                        maxLength={500}
                        value={
                          observation.run === v.run ? observation.note : ""
                        }
                        onChange={(e) =>
                          setObservation({
                            run: v.run,
                            note: e.target.value,
                            consent: false,
                          })
                        }
                      />
                    </label>
                    <label>
                      <input
                        type="checkbox"
                        checked={
                          observation.run === v.run && observation.consent
                        }
                        onChange={(e) =>
                          setObservation({
                            ...observation,
                            consent: e.target.checked,
                          })
                        }
                      />{" "}
                      I agree to share these observations and the version
                      reference for one private report.
                    </label>
                    <button
                      disabled={
                        !canAsk ||
                        observation.run !== v.run ||
                        !observation.note.trim() ||
                        !observation.consent
                      }
                      onClick={() =>
                        command(
                          "observe_version",
                          {
                            ...observation,
                            revision: v.revision,
                            limit: Math.min(balance.limit, 1000000),
                          },
                          true,
                        )
                      }
                    >
                      Review follow-up cost
                    </button>
                  </details>
                )}
                <label>
                  Request a change
                  <textarea
                    value={change}
                    onChange={(e) => setChange(e.target.value)}
                    maxLength={500}
                  />
                </label>
                <p>
                  Preserve field names and types. A new Collaborative run tests
                  a copy. The original stays available. No repair allowance.{" "}
                  {r.adaptive_enabled &&
                    "Security reviews the plan and the tested copy. Release reviews a round-trip data mapping before preview."}
                </p>
                {correctionChoice}
                <button
                  disabled={!change.trim() || !canAsk}
                  onClick={() =>
                    command(
                      "change",
                      {
                        run: v.run,
                        revision: v.revision,
                        note: change,
                        limit: Math.min(balance.limit, 1000000),
                      },
                      true,
                    )
                  }
                >
                  Review change cost
                </button>
              </details>
            ))}
          </section>
        )}
        {!drafting && (
          <div className="plan-run">
            <div className="plan-line plan-status">
              <strong role="status">
                {r.reason === "candidate_generated"
                  ? "Source generated"
                  : complete
                    ? "Proposal complete"
                    : (states[r.state] ?? r.state)}
              </strong>
              <span>
                {policy} · {r.brief?.title ?? "App draft"}
              </span>
              {active && (
                <button disabled={busy} onClick={() => command("stop")}>
                  Stop
                </button>
              )}
              {active && !paused && (
                <button disabled={busy} onClick={() => command("pause")}>
                  Pause
                </button>
              )}
              {r.state === "ready" && !launched && (
                <button
                  disabled={busy || lost}
                  className="primary"
                  onClick={() => command("open")}
                >
                  Start preview
                </button>
              )}
              {brief && (ready || r.state === "awaiting_input") && (
                <button
                  onClick={() =>
                    document.getElementById("build-decision")?.focus()
                  }
                >
                  Go to decision
                </button>
              )}
              {!active && !launched && !r.in_flight && !quote && (
                <button
                  onClick={() => {
                    draft(true);
                    setMode("collaborative");
                    setNote("");
                    setScope(r.adaptive_enabled ? "proposal" : "verify");
                    setCorrection(false);
                    setRepairs(0);
                    setFeedback("");
                  }}
                >
                  New draft
                </button>
              )}
            </div>
            {quote?.from_proposal && quotePanel}
            {continuing && (
              <section
                className="plan-next"
                aria-label="Next step"
                ref={nextStep}
                tabIndex={-1}
              >
                <div>
                  <h2>Next step · Build and verify</h2>
                  <p>{handoff}</p>
                  {proposal.capacity < proposal.calls ? (
                    <strong>
                      This run has {proposal.capacity} calls left. Building
                      needs {proposal.calls}. The 13-call limit still applies.
                    </strong>
                  ) : (
                    <strong>
                      {proposal.calls} calls
                      {r.call_ceiling && (
                        <>
                          {" "}
                          · {money(proposal.calls * r.call_ceiling)} maximum
                          {fixture && " (simulated)"}
                        </>
                      )}{" "}
                      ·{" "}
                      {r.route?.options.repair
                        ? "One repair if needed"
                        : "No repairs or corrections"}
                    </strong>
                  )}
                </div>
                <div>
                  <button
                    className="primary"
                    disabled={
                      !canAsk || !!edit || proposal.capacity < proposal.calls
                    }
                    onClick={() => command("build_proposal", {}, true)}
                  >
                    Build this version
                  </button>
                  {r.route &&
                    !r.route.options.repair &&
                    !r.route.options.copy &&
                    !r.route.options.performance &&
                    !r.route.options.migration && (
                      <button
                        disabled={!canAsk || !!edit}
                        onClick={() =>
                          command("build_proposal", { source_only: true }, true)
                        }
                      >
                        Source only · no preview
                      </button>
                    )}
                  <small>
                    {edit
                      ? "Finish editing before building."
                      : !model
                        ? "Connect above to review the cost."
                        : "Review the cost before sending."}
                  </small>
                </div>
              </section>
            )}
            <BuildApp key={r.run} run={r} held={balance.held} />
            {r.state === "running" && (
              <p>
                Working on {r.role}. Closing this tab leaves the run active.
              </p>
            )}
            {reasons[r.reason] && <p>{reasons[r.reason]}</p>}
            {r.route && r.gate === "architecture" && (
              <p>
                The approved design is frozen. Reject this build to start a
                revised proposal.
              </p>
            )}
            {r.turns?.map((entry, i) => (
              <RejectedTurn
                current={
                  r.state === "failed" &&
                  !r.can_recheck &&
                  i === (r.turns?.length ?? 0) - 1
                }
                key={r.run + "-" + r.revision + "-" + i}
                api={api}
                run={r.run}
                revision={r.revision}
                entry={entry}
                turn={i}
              />
            ))}
            {r.can_recheck && !quote && (
              <section>
                <h2>Review the saved sketch · $0</h2>
                <p>
                  Factorium can shorten the explanation and check the entire
                  sketch on this computer. The original reply stays in history.
                  No key or model call is needed.
                </p>
                <button
                  className="primary"
                  disabled={
                    busy || lost || launched || !!balance.held || billingBlocked
                  }
                  onClick={() => command("recheck_design")}
                >
                  Recheck saved design locally
                </button>
              </section>
            )}
            {!r.can_recheck &&
              r.recoverable &&
              r.recovery &&
              !r.recovery.allowed && (
                <section role="status">
                  <h2>Recovery paused</h2>
                  <p>
                    {r.recovery.calls_needed} calls needed,{" "}
                    {r.recovery.calls_left} left.{" "}
                    {r.recovery.short_seconds > 0 &&
                      `Need ${r.recovery.short_seconds} more seconds.`}{" "}
                    {r.recovery.short_micros > 0 &&
                      `Short by $${(r.recovery.short_micros / 1000000).toFixed(6)}.`}
                  </p>
                  <p>
                    Keep the saved source and checks for inspection. A new
                    project requires fresh scope, design, build and verification
                    approval.
                  </p>
                </section>
              )}
            {!r.can_recheck &&
              r.recoverable &&
              r.recovery?.allowed !== false &&
              !quote &&
              !launched && (
                <section>
                  <h2>Continue from {r.turns?.at(-1)?.role}</h2>
                  <p>
                    The earlier steps stay saved. Review a new spending approval
                    before sending again. The original spending and call limits
                    still apply.
                  </p>
                  {correctionChoice}
                  <button
                    className="primary"
                    disabled={!canAsk}
                    onClick={() => command("recover", {}, true)}
                  >
                    Review recovery cost
                  </button>
                </section>
              )}
            {r.delivery && (
              <section className="plan-engineering">
                <h2>Try {r.delivery.title}</h2>
                <small>
                  Checked version · {r.delivery.source.slice(0, 12)}
                </small>
                {(
                  [
                    ["Creator checklist", r.delivery.walkthrough],
                    ["User guide", r.delivery.guide],
                    [
                      "Private copy draft · check before sharing",
                      r.delivery.draft,
                    ],
                  ] as const
                ).map(
                  ([title, report]) =>
                    report && (
                      <div key={title}>
                        <h3>{title}</h3>
                        <p>{report.summary}</p>
                        <ol>
                          {report.steps.map((step) => (
                            <li key={step}>{step}</li>
                          ))}
                        </ol>
                      </div>
                    ),
                )}
                <p>
                  {r.delivery.storage} {r.delivery.rollback}
                </p>
              </section>
            )}
            {r.engineering && <BuildDetails work={r.engineering} />}
            {r.scope === "verify" && checks && (
              <section aria-label="Verification results">
                {checks.repair && (
                  <p>
                    Repair · {checks.repair.role} · {checks.repair.location}{" "}
                    from {checks.repair.observed} to {checks.repair.expected}.{" "}
                    {checks.repair.reproduce}.
                  </p>
                )}
                {checks.measurements.length > 0 && (
                  <>
                    <h2>Local checks passed</h2>
                    <p>
                      Keyboard, layout, reduced motion, API validation, error
                      recovery and records after restart.
                    </p>
                    {checks.measurements.map((m) => (
                      <p key={m.width}>
                        {m.width} px · minimum contrast{" "}
                        {(m.contrast / 100).toFixed(2)} to 1{" "}
                        {m.startup_ms != null && (
                          <>· Local startup {m.startup_ms} ms</>
                        )}
                      </p>
                    ))}
                  </>
                )}
                {checks.assessments.map((a, i) => (
                  <p key={i}>
                    <b>{i ? "Contract review" : "QA"}</b> ·{" "}
                    {a.location === "pass"
                      ? "Passed"
                      : a.location + " · " + a.expected}{" "}
                    · {a.examples.map((e) => e.id + " " + e.check).join(", ")}
                  </p>
                ))}
              </section>
            )}
            {r.feedback?.map((v, i) => (
              <p key={i}>Your revision · {v}</p>
            ))}
            {showAlt && (
              <section>
                <h2>Consider a narrower scope</h2>
                <p>{fit.constraint}</p>
                <p>{fit.alternative}</p>
                <p>What you lose · {fit.loss}</p>
                <button disabled={busy} onClick={() => command("narrow")}>
                  Choose this alternative
                </button>{" "}
                <small>Requires a fresh quote.</small>
              </section>
            )}
          </div>
        )}
        {quote ? (
          quote.from_proposal ? null : (
            quotePanel
          )
        ) : drafting ? (
          <section>
            <label>
              Your idea
              <textarea
                rows={3}
                maxLength={1500}
                readOnly={fixture}
                placeholder="What would you like to make?"
                value={note}
                onChange={(e) => setNote(e.target.value)}
              />
            </label>
            <p>
              {fixture
                ? "This rehearsal always uses the same fictional example."
                : "One collection with two to six fields. Leave out personal details and secrets."}
            </p>
            <h2>How involved do you want to be?</h2>
            <div className="plan-modes">
              {policies.map(([id, label, description]) => (
                <button
                  key={id}
                  aria-pressed={mode === id}
                  onClick={() => setMode(id)}
                >
                  <strong>{label}</strong>
                  <span>{description}</span>
                </button>
              ))}
            </div>
            {r.adaptive_enabled && (
              <>
                <h2>Specialist workflow</h2>
                <p>
                  Start with five discovery roles and a designer. Review the
                  proposal before funding engineering and verification. A
                  standard project uses 6 + 9 calls across two approvals.
                </p>
                <label>
                  <input
                    type="checkbox"
                    checked={copy}
                    onChange={(e) => chooseCopy(e.target.checked)}
                    disabled={repairs === 1}
                  />{" "}
                  Include private marketing copy
                </label>
                <label>
                  <input
                    type="checkbox"
                    checked={performance}
                    disabled={repairs === 1}
                    onChange={(e) => measure(e.target.checked)}
                  />{" "}
                  Check local startup against a 60 second limit before and after
                  restart
                </label>
                <label>
                  <input
                    type="checkbox"
                    checked={repairs === 1}
                    onChange={(e) => setRepairs(e.target.checked ? 1 : 0)}
                    disabled={copy || performance}
                  />{" "}
                  Reserve one engineering repair and repeat verification
                </label>
                <p>
                  Whole project maximum ·{" "}
                  {money(
                    (15 +
                      Number(performance) * 2 +
                      Number(copy) +
                      repairs * 4 +
                      Number(correction)) *
                      (r.call_ceiling ?? 60672),
                  )}{" "}
                  before settlement. The next stage needs a fresh balance check
                  and approval. Unused reservations stay unspent.
                </p>
                {!fixture && (
                  <label>
                    <input
                      type="checkbox"
                      checked={!!note && confirmed === note}
                      onChange={(e) =>
                        confirmLocal(e.target.checked ? note : "")
                      }
                    />{" "}
                    I confirm this is a fictional local collection with no
                    secrets or sensitive data.
                  </label>
                )}
                <PromptEditor values={prompts} set={setPrompts} />
                {badPrompt && (
                  <p role="alert">
                    Each instruction must contain text within 480 bytes.
                  </p>
                )}
              </>
            )}
            {!(scope === "verify" && repairs === 1) && correctionChoice}
            {r.call_ceiling && (
              <p className="estimate">
                Up to{" "}
                {money(
                  r.call_ceiling *
                    (Number(correction) +
                      (scope === "verify"
                        ? 10 + repairs * 3
                        : scope === "build"
                          ? 8
                          : scope === "proposal"
                            ? 6
                            : 5)),
                )}
                {fixture ? " simulated" : ""} ·{" "}
                {money(
                  Math.max(
                    0,
                    Math.min(balance.limit, 1000000) -
                      balance.spent -
                      balance.held,
                  ),
                )}{" "}
                available · 10 minutes including decisions
                {scope === "build" &&
                  " · Requires " +
                    money((10 + Number(correction)) * r.call_ceiling) +
                    " in available funds."}
              </p>
            )}
            <div className="plan-line">
              <select
                aria-label="Work to approve"
                value={scope}
                onChange={(e) => {
                  setScope(e.target.value);
                  setCorrection(false);
                }}
              >
                {!r.adaptive_enabled && (
                  <>
                    <option value="verify">Build and verify a local app</option>
                    <option value="build">
                      Brief, sketch and full-stack source
                    </option>
                  </>
                )}
                <option value="proposal">Brief and sketch</option>
                <option value="discovery">Discovery only</option>
              </select>
              {scope === "verify" && (
                <select
                  aria-label="Repair allowance"
                  value={repairs}
                  onChange={(e) => {
                    setRepairs(Number(e.target.value));
                    setCorrection(false);
                  }}
                >
                  <option value={0}>Stop on findings</option>
                  <option value={1}>Allow one repair and retest</option>
                </select>
              )}
              <button
                disabled={
                  !canAsk ||
                  !note.trim() ||
                  launched ||
                  badPrompt ||
                  (r.adaptive_enabled && !fixture && confirmed !== note)
                }
                className="primary"
                onClick={() =>
                  command(
                    r.adaptive_enabled ? "plan" : "preview",
                    {
                      note,
                      autonomy: mode,
                      scope,
                      ...(r.adaptive_enabled
                        ? {
                            options: {
                              prompts,
                              copy,
                              performance,
                              data_class:
                                fixture || confirmed === note
                                  ? "local"
                                  : "unknown",
                              repair: repairs === 1,
                            },
                          }
                        : { repairs: scope === "verify" ? repairs : 0 }),
                      limit: Math.min(balance.limit, 1000000),
                    },
                    true,
                  )
                }
              >
                Review cost
              </button>
            </div>
          </section>
        ) : (
          paused && (
            <div className="plan-line">
              {!r.repairs && correctionChoice}
              <button
                className="primary"
                disabled={!canAsk || r.in_flight}
                onClick={() =>
                  command(
                    "requote",
                    {
                      scope:
                        r.scope === "verify"
                          ? "verify"
                          : r.scope === "build"
                            ? "build"
                            : "proposal",
                      repairs: r.repairs ?? 0,
                    },
                    true,
                  )
                }
              >
                {r.scope === "discovery"
                  ? "Review cost for proposal only"
                  : "Review continuation"}
              </button>
              {r.can_switch && (
                <details>
                  <summary>Change involvement</summary>
                  <p>
                    A change may reopen decisions. Existing spending stays on
                    this run. Review a new quote before continuing.
                  </p>
                  <select
                    aria-label="New involvement"
                    value={nextPolicy}
                    onChange={(e) => choosePolicy(e.target.value)}
                  >
                    <option value="">Choose a level</option>
                    {policies
                      .filter(([id]) => id !== r.autonomy)
                      .map(([id, label]) => (
                        <option key={id} value={id}>
                          {label}
                        </option>
                      ))}
                  </select>
                  <p>{policies.find(([id]) => id === nextPolicy)?.[2]}</p>
                  <button
                    disabled={!nextPolicy || busy || lost}
                    onClick={() => command("switch", { autonomy: nextPolicy })}
                  >
                    Apply and stay paused
                  </button>
                </details>
              )}
              {!r.route && r.scope === "discovery" && (
                <button
                  disabled={!canAsk || r.in_flight}
                  onClick={() => command("requote", { scope: "verify" }, true)}
                >
                  Review cost through verification
                </button>
              )}
              {!r.route && r.scope === "discovery" && (
                <button
                  disabled={!canAsk || r.in_flight}
                  onClick={() => command("requote", { scope: "build" }, true)}
                >
                  Review cost through build
                </button>
              )}
            </div>
          )
        )}
        {!drafting && (
          <div className="plan-grid">
            <div>
              {brief && (
                <section>
                  <h2 tabIndex={-1} id="build-decision">
                    {brief.title}
                  </h2>
                  <p>{brief.scope}</p>
                  {brief.assumptions.map((v, i) => (
                    <p key={i}>Assumption · {v}</p>
                  ))}
                  <h3>What should work</h3>
                  {brief.examples.map((e) => (
                    <p key={e.id}>
                      <strong>{e.id}</strong> · {e.action} — {e.expected}
                    </p>
                  ))}
                  {r.answer &&
                    Object.entries(r.answer).map(([k, v]) => (
                      <p key={k}>
                        {k} · {v}
                      </p>
                    ))}
                  {r.state === "awaiting_input" && (
                    <Questions
                      key={r.decision}
                      questions={brief.questions}
                      busy={busy}
                      submit={(a) => decide({ answer: JSON.stringify(a) })}
                    />
                  )}
                  {(ready || complete) && (
                    <>
                      {ready &&
                        r.scope === "proposal" &&
                        r.gate === "proposal" && (
                          <p>
                            Approving saves this proposal. Choose Build this
                            version next to review engineering and verification
                            costs.
                          </p>
                        )}
                      <div className="plan-line">
                        {ready && !edit && (
                          <button
                            disabled={busy || lost}
                            className="primary"
                            onClick={() => decide("approve")}
                          >
                            {r.gate === "repair"
                              ? "Approve repair"
                              : r.gate === "release"
                                ? "Release to preview"
                                : r.gate === "requirements"
                                  ? "Approve requirements"
                                  : r.gate === "sketch"
                                    ? "Approve design"
                                    : r.gate === "architecture"
                                      ? "Approve build contract"
                                      : r.scope === "build" ||
                                          r.scope === "verify"
                                        ? "Build this version"
                                        : "Approve proposal"}
                          </button>
                        )}
                        {!quote &&
                          (!r.route || !!r.edit_subject) &&
                          r.gate !== "repair" &&
                          r.gate !== "release" && (
                            <>
                              <button
                                disabled={!edit && !canEdit}
                                onClick={() => setEdit(edit ? "" : "scope")}
                              >
                                {edit ? "Cancel edit" : "Revise"}
                              </button>
                              {!edit && r.sketch && (
                                <button
                                  disabled={!canEdit}
                                  onClick={() => setEdit("sketch")}
                                >
                                  Revise sketch
                                </button>
                              )}
                              {!edit &&
                                r.answer &&
                                brief.questions.length > 0 && (
                                  <button onClick={() => setEdit("answer")}>
                                    Edit answers
                                  </button>
                                )}
                            </>
                          )}
                        {ready && (
                          <button
                            disabled={busy}
                            onClick={() => decide("reject")}
                          >
                            Reject
                          </button>
                        )}
                      </div>
                      {edit && (
                        <p>
                          {edit === "sketch"
                            ? "Keep the agreed brief. Only the design is redrawn."
                            : edit === "answer"
                              ? "Review the changed answer and a new design."
                              : "Replace the product brief and sketch."}{" "}
                          Saving pauses work for a new quote.
                        </p>
                      )}
                      {edit === "answer" && (
                        <Questions
                          questions={brief.questions}
                          initial={r.answer}
                          busy={busy}
                          submit={(answers) => revise({ answers })}
                        />
                      )}
                      {(edit === "sketch" || edit === "scope") && (
                        <>
                          <label>
                            What should change?
                            <textarea
                              maxLength={320}
                              value={feedback}
                              onChange={(e) => setFeedback(e.target.value)}
                            />
                          </label>
                          <button
                            disabled={
                              busy ||
                              !feedback.trim() ||
                              new TextEncoder().encode(feedback).length > 320
                            }
                            onClick={() =>
                              revise({
                                feedback,
                                design_only: edit === "sketch",
                              })
                            }
                          >
                            Save revision
                          </button>
                        </>
                      )}
                    </>
                  )}
                </section>
              )}
              <Findings run={r} />
            </div>
            {r.sketch && <Sketch key={r.revision} design={r.sketch} />}
          </div>
        )}
        {!!r.history?.length && (
          <details className="build-history">
            <summary>
              Version history · {r.history.length}{" "}
              {r.history.length === 1 ? "run" : "runs"}
            </summary>
            {[...r.history]
              .sort((a, b) => b.started - a.started)
              .map((item) => (
                <div key={item.run}>
                  <p>
                    Project {item.project?.slice(0, 8)} ·{" "}
                    {new Date(item.started * 1000).toLocaleString()} ·{" "}
                    {states[item.state] ?? item.state} · {money(item.spent)}{" "}
                    {item.source && <code>{item.source.slice(0, 12)}</code>}
                  </p>
                  {item.run !== r.run &&
                    item.rejected?.map((entry) => (
                      <RejectedTurn
                        key={entry.turn}
                        api={api}
                        run={item.run}
                        revision={item.revision}
                        turn={entry.turn}
                        entry={entry}
                      />
                    ))}
                </div>
              ))}
          </details>
        )}
      </main>
    </div>
  );
}
