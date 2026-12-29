import React, { useEffect, useRef, useState } from "react";
import { WorkflowCanvas, nameOf, type Snapshot } from "./WorkflowCanvas";
import "./workflow.css";
import { transportIssues } from "./sandboxTransport";
import { CopyOutput } from "./CopyOutput";
import { RunHistory } from "./RunHistory";
import { RevisionSource } from "./RevisionSource";

type Finding = {
  criterion: string;
  severity: string;
  location: string;
  actions: string[];
  expected: string | string[];
  observed: string;
  fix: string;
  test: string;
  evidence: string;
};
type Assessment = { verdict: string; resolved: string[]; findings: Finding[] };
const countBytes = (source: string) => new TextEncoder().encode(source).length;
const digits = (n: number) => n.toLocaleString("en-US");
type Version = {
  generated_bytes: number;
  source_limit: number;
  revision: number;
  source: string;
  digest: string;
  parent?: string;
  addressed: string[];
  validation?: { rule: string; line: number; column: number; guidance: string };
  checks?: { failed: string[]; observations: string[] };
  automation?: Assessment;
  review?: Assessment;
};
type Quote = {
  history_days: number;
  discovery: boolean;
  source_limit: number;
  id: string;
  run: string;
  note: string;
  base?: string;
  seconds: number;
  expires_in: number;
  retention_seconds: number;
  maximum: number;
  calls: number;
  repairs: number;
  full_repairs: number;
  correction_limit: number;
  corrections_per_turn: number;
  inputs: string[];
  scope: { endpoint: string; tariff: { model: string } };
};
type Props = {
  historyOnly?: boolean;
  s: Snapshot;
  api: <T>(data: object) => Promise<T>;
  connected: boolean;
  lost: boolean;
  reload: () => Promise<void>;
  onTry: (src: string, revision: number) => void;
  usd: (v: number) => string;
};
const tasks: Record<string, string> = {
  intake: "Turn the idea into testable examples and flag unsupported requests.",
  market: "Identify a competing approach and an opportunity to explore.",
  research: "Propose a user need and a usability test.",
  feasibility:
    "Check the idea against the local module constraints before building.",
  frontend: "Write the module or revise its exact parent using the findings.",
  worker:
    "Validate the source, then replay each example twice and compare every state and screen.",
  automation: "Check observed behavior against the agreed examples.",
  review: "Review correctness and replay independently of QA.",
};
const outcomes: Record<string, string> = {
  history_error:
    "Could not save local history. Check free space and permissions before continuing.",
  infeasible:
    "Feasibility stopped this build. Review the recommendation below.",
  verified:
    "Local checks passed. Try the module and decide whether to keep it.",
  question: "Answer the intake question in a new request.",
  unsupported:
    "This idea needs capabilities beyond a local button and text module.",
  needs_decision:
    "Clarify the requirements or regression test before starting again.",
  repeated_source:
    "A previous version was repeated. Review the findings before trying again.",
  no_progress:
    "The same failures remain. Review the findings or narrow the scope.",
  unresolved: "An earlier blocker has no confirmed resolution.",
  blocked: "An assessor needs a decision. Review the findings.",
  insufficient_budget:
    "Too little budget remains to finish verification. No further request was sent.",
  insufficient_time: "Too little time remains for independent checks.",
  ambiguous_assessment:
    "The original findings could not be identified safely. Inspect the rejected reply under Handoffs.",
  decision_changed:
    "A correction changed a decision or dropped a blocker. Review the handoffs before continuing.",
  context_limit:
    "Request too large. This step was stopped before sending or reserving funds.",
  correction_limit:
    "Correction limit reached for this turn or run. Check the rejected reply under Handoffs.",
  source_limit:
    "The complete source exceeds the approved size. Choose a larger limit or simplify the idea.",
  repair_limit: "Repair limit reached. Review the last revision.",
  expired: "Time expired. Review the last completed step.",
  cancelled: "Stopped. In-flight calls may still be billed.",
  unconfirmed:
    "Delivery uncertain. Check the pending charge before another run.",
  accounting: "Check the checkout balance before continuing.",
  invalid_reply: "A reply failed validation. Review the request history.",
  inconclusive_checks:
    "Local checks could not finish. Check the worker and Docker before retrying.",
  worker_unavailable:
    "Check local Docker, the pinned image and console dependencies.",
  claim_failed:
    "Check time, request size and available funds before a new approval.",
  revoked: "The connection or approved scope changed.",
  stale_checks: "Checks expired or no longer match this revision.",
};

function Findings({ report, label }: { report?: Assessment; label: string }) {
  if (!report) return <p>No assessment for this revision yet.</p>;
  return (
    <>
      <div className="output-heading">
        <h3>Verdict · {report.verdict}</h3>
        <CopyOutput label={label} text={JSON.stringify(report, null, 2)} />
      </div>
      {report.resolved.length > 0 && (
        <p>Resolved · {report.resolved.join(", ")}</p>
      )}
      {report.findings.map((f, i) => (
        <article className="wf-finding" key={i}>
          <strong>
            {f.criterion} · {f.severity} · {f.location}
          </strong>
          <p>{f.fix}</p>
          <p>
            {f.actions.join(" → ") || "Initial screen"} · Expected{" "}
            {Array.isArray(f.expected)
              ? "buttons · " + f.expected.join(", ")
              : f.expected}{" "}
            · Observed {f.observed}
          </p>
          <p>Test · {f.test}</p>
          <p>Evidence · {f.evidence}</p>
        </article>
      ))}
    </>
  );
}
export function Diff({
  a,
  b,
  revision,
  before = revision - 1,
}: {
  a: string;
  b: string;
  revision: number;
  before?: number;
}) {
  let start = 0,
    end = 0;
  const max = Math.min(a.length, b.length);
  while (start < max && a[start] === b[start]) start++;
  while (end < max - start && a[a.length - end - 1] === b[b.length - end - 1])
    end++;
  const render = (s: string, Tag: "del" | "ins") => (
    <pre>
      {s.slice(0, start)}
      <Tag>{s.slice(start, s.length - end)}</Tag>
      {s.slice(s.length - end)}
    </pre>
  );
  return (
    <div className="wf-diff">
      <div>
        <div className="output-heading">
          {before === revision - 1 ? "Previous" : "Compared"}
          <CopyOutput label={"revision " + before + " source"} text={a} />
        </div>
        {render(a, "del")}
      </div>
      <div>
        <div className="output-heading">
          Selected
          <CopyOutput label={"revision " + revision + " source"} text={b} />
        </div>
        {render(b, "ins")}
      </div>
    </div>
  );
}
function ApprovalSummary({ quote, usd }: { quote: Quote; usd: Props["usd"] }) {
  const limits: [number, string][] = [
    [quote.calls, "model call"],
    [quote.repairs, "code repair"],
    [quote.correction_limit, "response correction"],
    [quote.seconds / 60, "minute"],
  ];
  return (
    <>
      <div className="wf-approval-heading">
        <div>
          <h2 id="approval-title">Approve one workflow</h2>
          <div className="wf-model">{quote.scope.tariff.model}</div>
          <div className="wf-endpoint">{quote.scope.endpoint}</div>
        </div>
        <div className="wf-price">
          Maximum cost<strong>{usd(quote.maximum)}</strong>
        </div>
      </div>
      <div
        className="wf-approval-body"
        role="region"
        aria-label="Workflow details"
        tabIndex={0}
      >
        <div className="wf-request">
          <h3>Your idea</h3>
          <p dir="auto">{quote.note}</p>
          {quote.base && (
            <strong>
              The selected revision will be sent as the starting source.
            </strong>
          )}
        </div>
        <h3>Run limits</h3>
        <ul className="wf-limits" aria-label="Run limits">
          {limits.map(([n, label]) => (
            <li key={label}>
              <strong>{n}</strong> {label}
              {n === 1 ? "" : "s"}
            </li>
          ))}
        </ul>
        <h3>What happens when you approve</h3>
        <ul className="wf-terms">
          <li>
            <strong>
              {quote.discovery ? "Seven" : "Four"} agents share this model.
            </strong>{" "}
            {quote.discovery
              ? "Intake → Market → User research → Feasibility → Frontend → QA → Code review. Three paid discovery steps produce hypotheses without web searches or interviews. Feasibility can stop the build."
              : "Quick prototype · Intake → Frontend → QA → Code review."}{" "}
            Later requests may include your note,{" "}
            {quote.discovery ? "discovery recommendations, " : ""}
            {quote.inputs.join(", ")}.
          </li>
          <li>
            {quote.correction_limit ? (
              <>
                <strong>Each correction is a paid call.</strong> Factorium first
                cleans up text and clear code references locally for free. Each
                turn allows one correction using the same task inputs.
                {quote.corrections_per_turn === 2
                  ? " QA and code review can use a second correction for a different formatting issue. Other agents must repeat the same eligible error. Corrections must preserve blockers."
                  : ""}{" "}
                Corrections share the run limits and can leave fewer calls for
                repairs.
              </>
            ) : (
              <>
                <strong>Automatic corrections are off.</strong> A malformed
                reply stops the run.
              </>
            )}
          </li>
          <li>
            <strong>Source limit · {digits(quote.source_limit)} bytes.</strong>{" "}
            Factorium first tries to remove extra spacing locally.
            {quote.correction_limit > 0
              ? " If needed, Frontend can make one paid attempt per run to shorten the module within the same limits."
              : " Oversized source stops the workflow."}
          </li>
          <li>
            <strong>Code is checked before Docker.</strong>{" "}
            {quote.repairs
              ? "Frontend can receive the failing excerpt and a repair strategy. Each new revision is a paid call. Invalid code skips QA and review."
              : "Code repairs are off. Invalid code stops the run."}
          </li>
          {quote.full_repairs < quote.repairs && (
            <li>
              <strong>
                Up to {quote.repairs}{" "}
                {quote.repairs === 1 ? "repair" : "repairs"} with saved calls.
              </strong>{" "}
              At maximum cost, {quote.full_repairs} complete repair
              {quote.full_repairs === 1 ? " round fits" : " rounds fit"} before
              corrections. Extra attempts require enough calls, time and money
              for both reviews within this approval.
            </li>
          )}
          <li>
            <strong>Generated code runs automatically.</strong> Tests run on
            this computer in temporary Docker containers with networking
            disabled.
          </li>
          <li>
            <strong>Closing this tab leaves the workflow running.</strong> Stop
            prevents new work. Requests already sent may still be billed.
          </li>
          <li>
            <strong>Starting replaces the live view.</strong> Session data,
            including screened rejected replies held in memory for inspection,
            clears {quote.retention_seconds / 60} minutes after completion, or
            sooner if you clear it, replace it, disconnect or shut down.
          </li>
          <li>
            {quote.history_days ? (
              <>
                <strong>Encrypted history · {quote.history_days} days.</strong>{" "}
                This checkout keeps up to 30 runs including the brief, findings,
                generated code, handoffs and checks. Anyone with access to your
                local account can read them. Delete runs in Run history.
              </>
            ) : (
              "Persistent workflow history is off. The separate spending ledger is retained."
            )}
          </li>
        </ul>
        <details>
          <summary>First request, templates and data scope</summary>
          <pre tabIndex={0}>{JSON.stringify(quote, null, 2)}</pre>
        </details>
      </div>
    </>
  );
}
function RejectedReply({
  run,
  sequence,
  api,
}: {
  run: string;
  sequence: number;
  api: Props["api"];
}) {
  const [answer, setAnswer] = useState<string>();
  const [loading, setLoading] = useState(false);
  const [failed, setFailed] = useState(false);
  async function inspect() {
    if (answer !== undefined) {
      setAnswer(undefined);
      return;
    }
    setLoading(true);
    setFailed(false);
    try {
      const result = await api<{ answer: string }>({
        action: "workflow",
        control: { kind: "inspect_rejected", run, sequence },
      });
      setAnswer(result.answer);
    } catch {
      setFailed(true);
    } finally {
      setLoading(false);
    }
  }
  return (
    <>
      <button
        aria-expanded={answer !== undefined}
        disabled={loading}
        onClick={() => void inspect()}
      >
        {answer === undefined ? "Inspect rejected reply " : "Hide reply "}
        {sequence}
      </button>
      {failed && (
        <span role="status">Reply unavailable. Check the current run.</span>
      )}
      {answer !== undefined && (
        <>
          <div className="output-heading">
            <strong>Rejected output · For inspection only</strong>
            <CopyOutput label={"rejected reply " + sequence} text={answer} />
          </div>
          <pre tabIndex={0}>{answer}</pre>
        </>
      )}
    </>
  );
}
export function Workflow({
  historyOnly = false,
  s,
  api,
  connected,
  lost,
  reload,
  onTry,
  usd,
}: Props) {
  const [discovery, setDiscovery] = useState(true);
  const [correct, setCorrect] = useState(true);
  const [note, setNote] = useState("");
  const [limit, setLimit] = useState("1.00"),
    [sourceLimit, setSourceLimit] = useState(8192),
    [repairs, setRepairs] = useState("3"),
    [minutes, setMinutes] = useState("10");
  const [base, setBase] = useState<Version>();
  const [quote, setQuote] = useState<Quote>();
  const dialog = useRef<HTMLDialogElement>(null);
  const [error, setError] = useState(""),
    [pending, setPending] = useState(false);
  const [selected, select] = useState<string>();
  const [revision, setRevision] = useState<number>();
  const [compare, setCompare] = useState(false);
  const [versions, setVersions] = useState<Version[]>([]);
  const [draft, setDraft] = useState(false);
  const [starting, setStarting] = useState<string>();
  const events = s.transitions ?? [],
    last = events.at(-1);
  const role = selected || last?.stage || "intake";
  const active = s.active || (!!starting && starting !== s.run);
  const current = revision ?? s.versions;
  const chosen = versions.find((v) => v.revision === current);
  const prev = versions.find((v) => v.revision === current - 1);
  const history = events.filter((e) => e.stage === role);
  const event =
    revision && role !== "intake"
      ? history.filter((e) => e.revision === revision).at(-1)
      : history.at(-1);
  const issue = event?.problem
    ? event
    : event?.correction || event?.resize
      ? events[event.sequence - 2]
      : undefined;
  const next = event ? events[event.sequence] : undefined;
  const ask = <T,>(control: object) => api<T>({ action: "workflow", control });
  const checking = s.state === "checking_worker";
  useEffect(() => {
    if (quote) dialog.current?.showModal();
    else dialog.current?.close();
  }, [quote]);
  useEffect(() => {
    setVersions([]);
    setStarting(undefined);
    setRevision(undefined);
    setCompare(false);
    select(undefined);
    setBase(undefined);
    setDraft(false);
    setNote("");
    setQuote(undefined);
  }, [s.run]);
  useEffect(() => {
    if (!s.run || !s.versions || lost) return;
    let ignore = false;
    Promise.all(
      Array.from({ length: s.versions }, (_, i) =>
        ask<Version>({ kind: "inspect", run: s.run, revision: i + 1 }),
      ),
    )
      .then((v) => {
        if (!ignore) setVersions(v);
      })
      .catch(() => {
        if (!ignore)
          setError("Could not read this revision. Reload to reconnect.");
      });
    return () => {
      ignore = true;
    };
  }, [s.run, s.versions, s.state, events.length, lost]);
  async function act(task: () => Promise<void>) {
    setPending(true);
    setError("");
    try {
      await task();
    } catch (e) {
      setError(e instanceof Error ? e.message : "Reconnect to the sandbox.");
    } finally {
      setPending(false);
    }
  }
  function decide(approve: boolean) {
    if (!quote) return;
    setQuote(undefined);
    if (!approve) {
      void act(async () => {
        await ask({ kind: "cancel", run: quote.run });
      });
      return;
    }
    setError("");
    setStarting(quote.run);
    void ask({ kind: "start", id: quote.id })
      .catch(() =>
        setError(
          "Could not confirm start or completion. Check the run and balance before approving again.",
        ),
      )
      .finally(() => {
        setStarting(undefined);
        void reload().catch(() => {});
      });
  }
  const idea = useRef<HTMLTextAreaElement>(null);
  useEffect(() => {
    if (draft) idea.current?.focus();
  }, [draft, base]);
  function choose(v?: Version) {
    setDraft(true);
    setBase(v);
    if (v && countBytes(v.source) > sourceLimit) setSourceLimit(8192);
    setNote("");
    setError("");
  }
  const available = connected && !s.held && !lost && !pending && !active;
  const hasRun = !!s.run;
  const repairing = last?.stage === "frontend" && events.at(-2)?.validation;
  const phase = last?.resize
    ? "Frontend · Shortening code"
    : repairing
      ? "Frontend · Repairing code"
      : checking
        ? "Checking local Docker"
        : last
          ? nameOf(last.stage)
          : "Preparing";
  return (
    <div className="workflow">
      <RunHistory
        api={api}
        usd={usd}
        reload={reload}
        busy={active || lost || pending || !!quote}
        live={s.run}
        diff={Diff}
      />
      {error && (
        <div role="alert" className="message warn">
          {error}
        </div>
      )}
      {!historyOnly && (!hasRun || draft) && !active && (
        <section className="wf-form">
          <h2>
            {base ? "Revise version " + base.revision : "Start with an idea"}
          </h2>
          <p>
            {discovery
              ? "Intake → Market → User research → Feasibility → Frontend → Local checks → QA → Code review"
              : "Quick prototype · Intake → Frontend → Local checks → QA → Code review"}
          </p>
          <p>
            The local module uses a fixed text and button layout. Backend and
            UX/UI design stay idle.
          </p>
          <p>
            Use fictional details only. Exclude personal data and secrets.
            Review workflow tests the built-in starter in local Docker before
            showing the approval. No model call is made until you approve.
          </p>
          <form
            onSubmit={(e) => {
              e.preventDefault();
              void act(async () =>
                setQuote(
                  await ask<Quote>({
                    kind: "preview",
                    discovery,
                    correct,
                    note,
                    base: base?.source ?? null,
                    limit: Math.round(Number(limit) * 1e6),
                    source_limit: sourceLimit,
                    repairs: Number(repairs),
                    seconds: Number(minutes) * 60,
                  }),
                ),
              );
            }}
          >
            <label>
              Your idea
              <textarea
                ref={idea}
                rows={3}
                maxLength={1500}
                required
                value={note}
                disabled={pending}
                placeholder="I want to journal my mood and see how I’ve been feeling lately."
                onChange={(e) => setNote(e.target.value)}
              />
            </label>
            <label className="wf-correct">
              <input
                type="checkbox"
                checked={discovery}
                disabled={pending}
                onChange={(e) => setDiscovery(e.target.checked)}
              />
              Include discovery before building · Three paid turns for market
              and user hypotheses and a feasibility decision. No web searches or
              interviews.
            </label>
            <label className="wf-correct">
              <input
                type="checkbox"
                checked={correct}
                disabled={pending}
                onChange={(e) => setCorrect(e.target.checked)}
              />
              Correct malformed replies and shorten oversized code within the
              same limits
            </label>
            <div className="wf-options">
              <label>
                Run limit · USD
                <input
                  type="number"
                  min=".01"
                  max="1"
                  step=".01"
                  required
                  disabled={pending}
                  value={limit}
                  onChange={(e) => setLimit(e.target.value)}
                />
              </label>
              <label>
                Repairs
                <select
                  disabled={pending}
                  value={repairs}
                  onChange={(e) => setRepairs(e.target.value)}
                >
                  {[0, 1, 2, 3].map((n) => (
                    <option key={n}>{n}</option>
                  ))}
                </select>
              </label>
              <label>
                Source limit
                <select
                  aria-label="Source limit"
                  disabled={pending}
                  value={sourceLimit}
                  onChange={(e) => setSourceLimit(Number(e.target.value))}
                >
                  {[1024, 2048, 4096, 8192].map((n) => (
                    <option
                      key={n}
                      value={n}
                      disabled={!!base && countBytes(base.source) > n}
                    >
                      {digits(n)} bytes
                    </option>
                  ))}
                </select>
              </label>
              <label>
                Minutes
                <input
                  type="number"
                  min="4"
                  max="10"
                  required
                  disabled={pending}
                  value={minutes}
                  onChange={(e) => setMinutes(e.target.value)}
                />
              </label>
              <button className="primary" disabled={!available || !note.trim()}>
                {pending ? "Checking local Docker…" : "Review workflow"}
              </button>
              {draft && (
                <button
                  type="button"
                  disabled={pending}
                  onClick={() => setDraft(false)}
                >
                  Keep current run
                </button>
              )}
            </div>
            {!connected && (
              <p>Connect a direct provider above to review a workflow.</p>
            )}
            {base && (
              <p>
                Revision {base.revision} will be included as source. Previous
                approval does not carry over.
              </p>
            )}
          </form>
        </section>
      )}
      <dialog
        ref={dialog}
        onCancel={(e) => {
          e.preventDefault();
          decide(false);
        }}
        className="wf-approval"
        aria-labelledby="approval-title"
      >
        {quote && (
          <>
            <ApprovalSummary quote={quote} usd={usd} />
            <div className="wf-approval-actions">
              <span>Preview valid for {quote.expires_in / 60} minutes</span>
              <button onClick={() => decide(false)}>Cancel</button>
              <button
                className="primary"
                disabled={!available}
                onClick={() => decide(true)}
              >
                Approve and start
              </button>
            </div>
          </>
        )}
      </dialog>
      {(hasRun || active) && (
        <section className="wf-status">
          <div className="inline">
            <div>
              <h2 role="status">
                {active
                  ? phase
                  : s.state === "verified"
                    ? "Verified locally"
                    : "Workflow stopped"}
              </h2>
              <p>
                {s.fixture ? "Test fixture" : s.model || "Local workflow"} ·{" "}
                {active
                  ? "Agent workflow in progress"
                  : outcomes[s.state] || "Review the run before continuing."}
              </p>
              {!active && last?.problem && transportIssues[last.problem] && (
                <p>
                  <strong>{nameOf(last.stage)}</strong> ·{" "}
                  {transportIssues[last.problem]}
                </p>
              )}
              {!active && last?.guidance && (
                <p>
                  <strong>
                    {nameOf(last.stage)} ·{" "}
                    {last.unsent
                      ? "Not sent"
                      : last.problem === "candidate_size"
                        ? "Source too large"
                        : last.validation
                          ? "Code rejected"
                          : "Reply rejected"}
                  </strong>{" "}
                  · {last.guidance}
                </p>
              )}
              {s.note && <p>{s.note}</p>}
            </div>
            {active ? (
              <button
                className="wf-stop"
                autoFocus
                onClick={() =>
                  void act(async () => {
                    await ask({
                      kind: "cancel",
                      run: s.active ? s.run : starting,
                    });
                    await reload();
                  })
                }
              >
                Stop run
              </button>
            ) : (
              <div className="actions">
                <CopyOutput
                  label="workflow outcome"
                  text={[s.state, outcomes[s.state], last?.guidance]
                    .filter(Boolean)
                    .join(" · ")}
                />
                {!historyOnly && (
                  <button disabled={pending} onClick={() => choose()}>
                    New idea
                  </button>
                )}
                <button
                  disabled={pending}
                  onClick={() =>
                    void act(async () => {
                      await ask({ kind: "clear", run: s.run });
                      await reload();
                    })
                  }
                >
                  Clear run
                </button>
              </div>
            )}
          </div>
          {s.run && (
            <div className="wf-stats">
              {[
                ["Time left", s.seconds_left + "s"],
                ["Model calls", s.calls + " / " + s.call_limit],
                [
                  "Repairs",
                  Math.max(
                    0,
                    events.filter(
                      (t) =>
                        t.stage === "frontend" &&
                        !t.unsent &&
                        !t.correction &&
                        !t.resize,
                    ).length - 1,
                  ) +
                    " / " +
                    s.repair_limit,
                ],
                ["Corrections", s.corrections + " / " + s.correction_limit],
                ["Source limit", digits(s.source_limit) + " B"],
                ["Size retries", String(s.size_retries)],
                ["Run spend", usd(s.run_spent)],
                ["Held", usd(s.held)],
                ["Available", usd(s.available)],
              ].map(([label, value]) => (
                <div key={label}>
                  {label}
                  <strong>{value}</strong>
                </div>
              ))}
            </div>
          )}
          {!!s.insights?.length && (
            <div className="wf-request">
              <h3>Discovery · AI hypotheses</h3>
              <p>No external research or user interviews.</p>
              {s.insights.map((i) => (
                <article className="wf-finding" key={i.stage}>
                  <strong>
                    {nameOf(i.stage)}
                    {i.decision === "blocked" ? " · Blocked" : ""}
                  </strong>
                  <p>{i.finding}</p>
                  <p>{i.recommendation}</p>
                </article>
              ))}
            </div>
          )}
          {s.brief && <p className="answer">{s.brief.intent}</p>}
          {!!s.brief?.assumptions?.length && (
            <div className="wf-request">
              <h3>Intake assumptions</h3>
              <ul className="wf-assumptions">
                {s.brief.assumptions.map((item, i) => (
                  <li key={i} dir="auto">
                    {item}
                  </li>
                ))}
              </ul>
            </div>
          )}
        </section>
      )}
      <section className="wf-graph">
        <WorkflowCanvas
          events={events}
          usd={usd}
          stopped={!!s.run && !s.active && s.state !== "verified"}
          describe={(id, rev) => {
            const version = versions.find((v) => v.revision === rev);
            const report =
              id === "review" || id === "automation"
                ? version?.[id]
                : undefined;
            if (report)
              return (
                "Verdict · " +
                report.verdict +
                " · " +
                (report.findings[0]?.fix || "No findings")
              );
            if (id === "worker" && s.state === "inconclusive_checks")
              return outcomes.inconclusive_checks;
            if (id === "worker" && version?.checks)
              return version.checks.failed.length
                ? "Failed · " + version.checks.failed.join(", ")
                : "All local checks passed.";
            const insight = s.insights?.find((i) => i.stage === id);
            if (insight) return insight.finding;
            if (id === "intake" && s.brief) return s.brief.intent;
            return (
              tasks[id] ||
              "Outside the current module workflow. No task or inputs assigned."
            );
          }}
          active={!!s.active}
          selected={role}
          select={(id) => {
            select(id);
            setRevision(undefined);
          }}
        />
        <div className="wf-detail">
          <div>
            <div className="inline">
              <h2>{nameOf(role)}</h2>
              <button
                disabled={!selected}
                onClick={() => {
                  select(undefined);
                  setRevision(undefined);
                }}
              >
                Follow run
              </button>
            </div>
            <p>
              {tasks[role] ||
                "Idle for this module. No input was sent to this agent."}
            </p>
            {s.insights
              ?.filter((i) => i.stage === role)
              .map((i) => (
                <div className="wf-request" key={i.stage}>
                  <strong>AI assessment · {i.decision}</strong>
                  <p>{i.finding}</p>
                  <p>{i.recommendation}</p>
                  <CopyOutput
                    label={nameOf(role) + " findings"}
                    text={JSON.stringify(i, null, 2)}
                  />
                </div>
              ))}
            {issue?.problem && (
              <p>
                <strong>
                  {issue === event
                    ? "Last issue"
                    : active && event === last
                      ? "Correcting"
                      : "Earlier issue"}
                </strong>{" "}
                ·{" "}
                {issue.guidance ||
                  transportIssues[issue.problem] ||
                  issue.problem}
              </p>
            )}
            {event && (
              <p>
                {history.length} {history.length === 1 ? "turn" : "turns"} ·{" "}
                {next
                  ? next.unsent
                    ? "Request to " + nameOf(next.stage) + " was not sent"
                    : next.resize
                      ? "Shorter source requested"
                      : next.correction
                        ? "Response correction requested"
                        : "Handed to " + nameOf(next.stage)
                  : active
                    ? "Current step"
                    : "Last step"}
              </p>
            )}
            {s.brief && tasks[role] && (
              <details>
                <summary>Idea and acceptance examples</summary>
                <div className="output-heading">
                  <p>{s.note}</p>
                  <CopyOutput
                    label="intake brief"
                    text={JSON.stringify(s.brief, null, 2)}
                  />
                </div>
                <pre>{JSON.stringify(s.brief, null, 2)}</pre>
              </details>
            )}
            {chosen?.validation &&
            (role === "automation" || role === "review") ? (
              <p>Skipped because the source failed validation.</p>
            ) : (
              chosen &&
              (role === "automation" || role === "review") && (
                <Findings
                  report={chosen[role]}
                  label={role === "automation" ? "QA findings" : "code review"}
                />
              )
            )}
            {chosen && role === "frontend" && (
              <>
                <p>
                  Addressed · {chosen.addressed.join(", ") || "Initial version"}
                </p>
                {prev && (
                  <details>
                    <summary>Repair input</summary>
                    {prev.validation ? (
                      <p>{prev.validation.guidance}</p>
                    ) : (
                      <>
                        <Findings
                          report={prev.automation}
                          label="previous QA findings"
                        />
                        <Findings
                          report={prev.review}
                          label="previous code review"
                        />
                      </>
                    )}
                  </details>
                )}
              </>
            )}
            {chosen && tasks[role] && role !== "intake" && (
              <div className="output-heading">
                <p>
                  Checks ·{" "}
                  {chosen.validation
                    ? "Code rejected before Docker"
                    : chosen.checks
                      ? chosen.checks.failed.join(", ") || "Passed"
                      : !active
                        ? "Incomplete"
                        : "Pending"}{" "}
                  {chosen.checks?.observations.join(" · ")}
                </p>
                {chosen.checks && (
                  <CopyOutput
                    label="check results"
                    text={JSON.stringify(
                      {
                        failed: chosen.checks.failed,
                        observations: chosen.checks.observations,
                      },
                      null,
                      2,
                    )}
                  />
                )}
              </div>
            )}
          </div>
          <div>
            <div className="output-heading">
              <h2>Handoffs</h2>
              {!!events.length && (
                <CopyOutput
                  label="handoff history"
                  text={JSON.stringify(
                    events.map(
                      ({
                        sequence,
                        stage,
                        revision,
                        correction,
                        correction_attempt,
                        normalized,
                        category,
                        unsent,
                        resize,
                        validation,
                        repair_strategy,
                        elapsed_ms,
                        duration_ms,
                        micros,
                        problem,
                        guidance,
                      }) => ({
                        sequence,
                        stage,
                        revision,
                        correction,
                        correction_attempt,
                        normalized,
                        category,
                        unsent,
                        resize,
                        validation,
                        repair_strategy,
                        elapsed_ms,
                        duration_ms,
                        micros,
                        problem,
                        guidance,
                      }),
                    ),
                    null,
                    2,
                  )}
                />
              )}
            </div>
            {!events.length && (
              <p>
                Transfers appear here when work starts. Unused agents stay idle.
              </p>
            )}
            <ol className="wf-log">
              {events.map((e, i) => (
                <li key={e.sequence} data-event={e.sequence}>
                  <button
                    onClick={() => {
                      select(e.stage);
                      setRevision(e.revision || undefined);
                    }}
                  >
                    <span>
                      {e.unsent
                        ? "Not sent · "
                        : e.correction_attempt === 2
                          ? "Final correction · "
                          : e.resize
                            ? "Shorten code · "
                            : e.correction
                              ? "Correct reply · "
                              : events[i - 1]?.validation
                                ? "Repair code · "
                                : i
                                  ? nameOf(events[i - 1].stage) + " → "
                                  : ""}
                      {nameOf(e.stage)}
                      {e.repair_strategy && (
                        <small> · {e.repair_strategy}</small>
                      )}
                      {e.normalized && <small> · Text cleaned locally</small>}
                      {e.problem && <small> · {e.problem}</small>}
                    </span>
                    <small>
                      {e.revision ? "v" + e.revision : "Brief"} ·{" "}
                      {e.duration_ms == null ? "at " : ""}
                      {((e.duration_ms ?? e.elapsed_ms) / 1000).toFixed(1)}s
                      {e.micros ? " · " + usd(e.micros) : ""}
                    </small>
                  </button>
                  {e.guidance && (
                    <div className="wf-rejection">
                      <div className="output-heading">
                        <span>{e.guidance}</span>
                        <CopyOutput
                          label={"validation issue " + e.sequence}
                          text={[nameOf(e.stage), e.problem, e.guidance]
                            .filter(Boolean)
                            .join(" · ")}
                        />
                      </div>
                      {e.inspectable && s.run && !lost && !starting && (
                        <RejectedReply
                          key={s.run + "-" + e.sequence}
                          run={s.run}
                          sequence={e.sequence}
                          api={api}
                        />
                      )}
                    </div>
                  )}
                </li>
              ))}
            </ol>
          </div>
        </div>
      </section>
      {chosen && (
        <section className="wf-source">
          <div className="inline">
            <h2>Revision {chosen.revision}</h2>
            <div className="actions">
              <select
                aria-label="Select revision"
                value={chosen.revision}
                onChange={(e) => setRevision(Number(e.target.value))}
              >
                {versions.map((v) => (
                  <option key={v.revision} value={v.revision}>
                    Revision {v.revision}
                  </option>
                ))}
              </select>
              {prev && (
                <button onClick={() => setCompare(!compare)}>
                  {compare ? "Show source" : "Compare revisions"}
                </button>
              )}
            </div>
          </div>
          <p className="wf-bytes">
            <strong>
              {digits(countBytes(chosen.source))} of{" "}
              {digits(chosen.source_limit)} bytes
            </strong>{" "}
            · UTF-8
            {chosen.generated_bytes > countBytes(chosen.source) &&
              " · Compacted from " + digits(chosen.generated_bytes) + " bytes"}
          </p>
          {chosen.validation && (
            <div className="wf-rejection">
              <strong>Code rejected before Docker · Original source</strong>
              <p>{chosen.validation.guidance}</p>
            </div>
          )}
          {compare && prev ? (
            <Diff
              a={prev.source}
              b={chosen.source}
              revision={chosen.revision}
            />
          ) : (
            <RevisionSource
              key={chosen.digest}
              revision={chosen.revision}
              source={chosen.source}
            />
          )}
          <div className="actions">
            {s.verified?.revision === chosen.revision && (
              <button
                className="primary"
                disabled={active || lost}
                onClick={() => onTry(chosen.source, chosen.revision)}
              >
                Try revision {chosen.revision}
              </button>
            )}
            {!historyOnly && (
              <button
                disabled={active || lost || pending}
                onClick={() => choose(chosen)}
              >
                Use revision {chosen.revision} as base
              </button>
            )}
            <button
              onClick={() => {
                const url = URL.createObjectURL(
                  new Blob([chosen.source], { type: "text/plain" }),
                );
                const link = document.createElement("a");
                link.href = url;
                link.download = "app.mjs";
                link.click();
                setTimeout(() => URL.revokeObjectURL(url), 1000);
              }}
            >
              Download revision
            </button>
          </div>
          <p>
            Local development only. Download saves this source file. Nothing is
            published or deployed.
          </p>
        </section>
      )}
    </div>
  );
}
