import { Workspace, type WorkspaceState } from "./Workspace";
import { AppDecisions, type AppRun } from "./AppDecisions";
import React, { useEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import "./sandbox.css";
import { PersonalApp, type PersonalStatus } from "./PersonalApp";
import { transportIssues } from "./sandboxTransport";
import { CopyOutput } from "./CopyOutput";
import {
  CaseList,
  Checks,
  ManualRevisions,
  stateLabel,
  type Book,
  type Case,
  type Operation,
} from "./ManualRevisions";
import { RevisionSource } from "./RevisionSource";
import { Workflow } from "./Workflow";
import { nameOf, projection, type Snapshot } from "./WorkflowCanvas";

const oldEntry = [
  "personal",
  "agents",
  "personal-app",
  "run-with-agents",
].includes(new URLSearchParams(location.search).get("mode") ?? "");
const token = location.hash.slice(1) || sessionStorage.getItem("sandbox") || "";
if (location.hash) {
  history.replaceState(null, "", "/");
  sessionStorage.setItem("sandbox", token);
}
const options = [
  ["claude-sonnet-4-6", "Anthropic · Sonnet 4.6"],
  ["gpt-5.4-mini-2026-03-17", "OpenAI · GPT-5.4 mini"],
];
const roles = [
  [
    "intake",
    "Clarify",
    "Intake analyst",
    "Describe your idea. The analyst will ask one question.",
  ],
  [
    "frontend",
    "Build",
    "Frontend engineer",
    "Describe a single screen with a title, text and up to eight buttons.",
  ],
  [
    "review",
    "Review",
    "Code reviewer",
    "Describe the behavior to check. The reviewer will also see the source.",
  ],
];
const example = `export function view(s) {
  return {
    title: "Water tracker",
    body: (s.glasses || 0) + " of 8 glasses",
    actions: ["Add glass", "Undo", "Reset"]
  };
}
export function update(s, action) {
  const n = s.glasses || 0;
  return {
    glasses: action === "Reset" ? 0
      : Math.max(0, n + (action === "Add glass" ? 1 : -1))
  };
}`;
type HistoryItem = {
  time: number;
  role: string;
  model: string;
  resolution: "verified" | "held" | "maximum" | "reported" | "unsent";
  micros: number;
  http?: number;
  stop?: string;
  problem?: string;
  guidance?: string;
  input?: number;
  output?: number;
};
type Status = {
  workspace?: WorkspaceState;
  app_run?: AppRun;
  personal?: PersonalStatus;
  billing?: Billing;
  report_error?: boolean;
  workflow?: Snapshot;
  last?: Result;
  review_source?: string;
  model: string | null;
  worker: string;
  legacy_tariff?: Quote["tariff"];
  balance: {
    reported?: number;
    history: HistoryItem[];
    limit: number;
    spent: number;
    held: number;
    hold_id: string;
  };
};
type Quote = {
  local?: {
    automatic: boolean;
    days: number;
    cases: Case[];
    parent_digest?: string;
  };
  role: string;
  id: string;
  maximum: number;
  endpoint: string;
  body: object;
  tariff: {
    model: string;
    input_micros_per_million: number;
    output_micros_per_million: number;
  };
};
type Result = {
  revisions?: Book;
  persistence?: "disabled" | "error";
  id: string;
  model: string;
  role: string;
  http?: number;
  request_id?: string;
  inspectable: boolean;
  problem?: string;
  micros?: number;
  input?: number;
  output?: number;
  result?: { summary: string; next: string };
};
type Frame = { title: string; body: string; actions: string[] };
const usd = (v: number) => "$" + (v / 1e6).toFixed(6).replace(/0{1,4}$/, "");
async function api<T>(data: object, signal?: AbortSignal): Promise<T> {
  const r = await fetch("/api", {
    signal,
    method: "POST",
    headers: { "content-type": "application/json", "x-sandbox-token": token },
    body: JSON.stringify(data),
  });
  if (!r.ok)
    throw Error(
      r.headers.get("content-type")?.startsWith("application/json")
        ? "Check your input."
        : await r.text(),
    );
  return r.json();
}
const explanation: Record<string, string> = {
  unsupported: "The idea needs features outside a personal app.",
  personal_format: "The app design was invalid.",
  workflow_json: "The reply could not be parsed as JSON.",
  workflow_shape:
    "The reply contained missing, extra or incorrectly typed fields.",
  brief_text:
    "Check the length and contents of intent, assumptions and exclusions.",
  brief_profile: "Unsupported intake profile.",
  brief_examples:
    "A ready brief needs one to three examples. Questions and unsupported ideas need none.",
  brief_actions:
    "Check the list of button presses. Repeated presses are allowed.",
  brief_expected: "Expected values must be nonempty and at most 256 bytes.",
  brief_comparison: "Only equals and contains comparisons are allowed.",
  brief_labels:
    "Check the list of visible buttons. Use one to eight distinct labels.",
  brief_buttons_empty:
    "The expected screen has no buttons. List the visible buttons even before the first press.",
  brief_buttons_duplicate:
    "A visible button was listed twice. Put repeated taps in presses.",
  brief_field: "Check the title, body or visible buttons.",
  candidate_source: "The module must contain valid source text.",
  candidate_size: "Source exceeds the approved byte limit.",
  candidate_addressed:
    "The repair did not identify the expected findings in order.",
  assessment_findings: "At most three findings are supported.",
  assessment_verdict: "Verdict and blocking findings disagree.",
  assessment_criterion: "Unknown criterion or severity.",
  assessment_location: "Location does not match the module.",
  assessment_details: "Invalid finding description, action list or test.",
  assessment_evidence: "The finding does not cite the required evidence.",
  workflow_output:
    "The agent response did not match the required workflow format.",
  unconfirmed: "No final result was recorded. Delivery is uncertain.",
  legacy: "Older reservation. No diagnostic details were saved.",
  request: "Could not prepare the approved request.",
  ...transportIssues,
  http: "The provider returned an HTTP error. Check the status and provider log.",
  oversized: "The response exceeded the local size limit.",
  envelope: "The provider response was incomplete or unreadable.",
  identity: "The reply did not match the approved model or provider format.",
  usage: "Final token usage is missing or outside the approved bounds.",
  unpriced_usage:
    "The reply includes costs outside the supported standard rates.",
  completion: "The provider did not finish a normal response.",
  truncated: "Output stopped early. Shorten the requested answer.",
  refusal: "The model declined this task.",
  content: "Expected exactly one assistant text block.",
  unsafe_text:
    "The reply was empty or failed local text checks. No copy retained.",
  invalid_json: "The answer is not valid JSON.",
  fields: "Use exactly two nonempty string fields, summary and next.",
  summary_limit: "The summary exceeds 2,048 UTF-8 bytes.",
  next_limit: "The next field exceeds 1,024 UTF-8 bytes.",
  ledger:
    "Could not confirm the local balance update. Check the ledger before continuing.",
};

function Reply({
  last,
  locked,
  work,
  clear,
}: {
  last: Result;
  locked: boolean;
  work: (label: string, task: () => Promise<void>) => Promise<void>;
  clear: () => void;
}) {
  const [copy, setCopy] = useState<string>();
  const [check, setCheck] = useState<
    Pick<Result, "result" | "problem"> & { edited: boolean }
  >();
  return (
    <>
      <div className="output-heading reply-byline">
        <div>
          <h3>{roles.find((r) => r[0] === last.role)?.[2] ?? last.role}</h3>
          {last.model && <span>{last.model}</span>}
        </div>
        {last.micros != null && <strong>{usd(last.micros)}</strong>}
        {last.result && (
          <CopyOutput
            label={
              last.role === "frontend" ? "build summary" : "agent response"
            }
            text={
              last.role === "frontend"
                ? last.result.summary
                : [last.result.summary, last.result.next].join("\n\n")
            }
          />
        )}
        {last.problem && (
          <CopyOutput
            label="reply issue"
            text={[last.problem, explanation[last.problem]]
              .filter(Boolean)
              .join(" · ")}
          />
        )}
      </div>
      {last.problem && (
        <div className="message warn" role="alert">
          {explanation[last.problem] || "Reply unavailable."}{" "}
          <code>{last.problem}</code>
        </div>
      )}
      {last.result && (
        <>
          <div className="reply-summary">
            <p className="answer">{last.result.summary}</p>
          </div>
          {last.role === "frontend" ? (
            <details className="reply-source">
              <summary>Generated source</summary>
              <RevisionSource
                source={last.result.next}
                copyLabel="generated source"
              />
            </details>
          ) : (
            <div className="reply-next">
              <h4>
                {last.role === "intake"
                  ? "Question for you"
                  : "Suggested next step"}
              </h4>
              <p className="answer">{last.result.next}</p>
            </div>
          )}
        </>
      )}
      <div className="reply-usage">
        {last.input != null && (
          <span>{last.input.toLocaleString("en-US")} input tokens</span>
        )}
        {last.output != null && (
          <span>{last.output.toLocaleString("en-US")} output tokens</span>
        )}
        {last.http != null && <span>HTTP {last.http}</span>}
      </div>
      {last.request_id && (
        <div className="output-heading reply-reference">
          <code>{last.request_id}</code>
          <CopyOutput label="provider request ID" text={last.request_id} />
        </div>
      )}
      <div className="actions reply-actions">
        {last.inspectable && (
          <button
            disabled={locked}
            onClick={() =>
              work("Reading local reply", async () => {
                const saved = await api<{ answer: string }>({
                  action: "inspect",
                  id: last.id,
                });
                setCheck(undefined);
                setCopy(saved.answer);
              })
            }
          >
            {copy === undefined ? "Inspect reply" : "Restore original"}
          </button>
        )}
        <button
          disabled={locked}
          onClick={() =>
            work("Discarding reply", async () => {
              await api({ action: "discard", id: last.id });
              clear();
            })
          }
        >
          Discard reply
        </button>
      </div>
      {copy !== undefined && (
        <>
          <label>
            Reply copy
            <textarea
              rows={7}
              disabled={locked}
              value={copy}
              spellCheck={false}
              onChange={(e) => {
                setCheck(undefined);
                setCopy(e.target.value);
              }}
            />
          </label>
          <p>
            Check the JSON here. Changes stay local and never replace the
            original, run code or change spending.
          </p>
          <div className="actions reply-actions">
            <button
              disabled={locked}
              onClick={() =>
                work("Checking local copy", async () =>
                  setCheck(
                    await api({ action: "recheck", id: last.id, answer: copy }),
                  ),
                )
              }
            >
              Recheck locally
            </button>
            <CopyOutput label="reply text" text={copy} />
          </div>
          {check && (
            <div role="status">
              {check.problem ? (
                <p>{explanation[check.problem]}</p>
              ) : (
                <>
                  <h3>
                    {check.edited
                      ? "Edited copy passed"
                      : "Original reply passed"}{" "}
                    · format only
                  </h3>
                  <p className="answer">{check.result?.summary}</p>
                  {check.result && last.role === "frontend" ? (
                    <RevisionSource
                      source={check.result.next}
                      copyLabel="rechecked source"
                    />
                  ) : (
                    <p className="answer">{check.result?.next}</p>
                  )}
                </>
              )}
            </div>
          )}
        </>
      )}
    </>
  );
}

type UsageCheck = {
  id: string;
  state: "pending" | "matched" | "conflict";
  identified: boolean;
  role: string;
  model: string;
  time: number;
  input: number;
  output: number;
  micros: number;
};
type Billing = {
  rows: UsageCheck[];
  pending: number;
  matched: number;
  conflicts: number;
};

function BillingPanel({
  billing,
  locked,
  compare,
}: {
  billing: Billing;
  locked: boolean;
  compare: (id: string, record: object) => void;
}) {
  const [selected, setSelected] = useState("");
  const [limit, setLimit] = useState(8);
  const { pending, matched, conflicts, rows } = billing;
  const order = { conflict: 0, pending: 1, matched: 2 };
  const sorted = [...rows].sort((a, b) => order[a.state] - order[b.state]);
  if (!rows.length) return null;
  return (
    <>
      {conflicts > 0 && (
        <div role="alert" className="message warn">
          Billing conflict · Paid requests paused. Check the provider record,
          correct any conflicting local report and compare again.
        </div>
      )}
      <details className="billing">
        <summary>
          Billing checks{" "}
          <span>
            {pending} pending · {matched} matched · {conflicts} conflict
            {conflicts === 1 ? "" : "s"}
          </span>
        </summary>
        <p>
          Pending usage is already included in spend. Keep working within the
          remaining limit. Compare individual provider records here or supply a
          local billing report. No requests are sent to the provider.
        </p>
        {sorted.slice(0, limit).map((row) => (
          <article key={row.id}>
            <div className="inline">
              <strong>
                {nameOf(row.role)} · {usd(row.micros)}
              </strong>
              <b className={row.state}>
                {
                  {
                    pending: "Pending",
                    matched: "Matched",
                    conflict: "Conflict",
                  }[row.state]
                }
              </b>
            </div>
            <p>
              {new Date(row.time * 1000)
                .toISOString()
                .slice(0, 19)
                .replace("T", " ")}{" "}
              UTC · {row.model} · {row.input} in / {row.output} out
            </p>
            {row.state !== "matched" && (
              <>
                <button
                  disabled={locked}
                  aria-expanded={selected === row.id}
                  onClick={() => setSelected(selected === row.id ? "" : row.id)}
                >
                  {selected === row.id ? "Close comparison" : "Compare usage"}
                </button>
                {selected === row.id && (
                  <form
                    autoComplete="off"
                    onSubmit={(e) => {
                      e.preventDefault();
                      const data = new FormData(e.currentTarget);
                      const time =
                        Date.parse(String(data.get("time")) + "Z") / 1000;
                      compare(row.id, {
                        time,
                        model: data.get("model"),
                        request_id: String(data.get("request_id")).trim(),
                        input: Number(data.get("input")),
                        output: Number(data.get("output")),
                        ...(data.get("micros")
                          ? { micros: Number(data.get("micros")) }
                          : {}),
                      });
                    }}
                  >
                    <p>
                      {row.identified
                        ? "The request ID must match the response fingerprint."
                        : "This response has no saved ID. Only use a unique matching provider record."}{" "}
                      Enter the provider values in UTC. A discrepancy pauses
                      paid requests.
                    </p>
                    <div className="bill-fields">
                      <label>
                        Provider request ID
                        <input
                          name="request_id"
                          required
                          maxLength={128}
                          pattern="[A-Za-z0-9_\-]+"
                        />
                      </label>
                      <label>
                        Provider time (UTC)
                        <input
                          type="datetime-local"
                          name="time"
                          step="1"
                          required
                        />
                      </label>
                      <label>
                        Provider model
                        <select name="model" defaultValue="" required>
                          <option value="" disabled>
                            Select model
                          </option>
                          {options.map(([id]) => (
                            <option key={id}>{id}</option>
                          ))}
                        </select>
                      </label>
                      <label>
                        Provider input tokens
                        <input type="number" min="0" name="input" required />
                      </label>
                      <label>
                        Provider output tokens
                        <input type="number" min="0" name="output" required />
                      </label>
                      <label>
                        Cost in microdollars (optional)
                        <input name="micros" type="number" min="0" />
                      </label>
                    </div>
                    <button className="primary" disabled={locked}>
                      Check record
                    </button>
                  </form>
                )}
              </>
            )}
          </article>
        ))}
        {rows.length > limit && (
          <button onClick={() => setLimit(limit + 8)}>Show more records</button>
        )}
      </details>
    </>
  );
}

function RequestHistory({ entries }: { entries: HistoryItem[] }) {
  if (!entries.length) return null;
  const methods = {
    verified: "Provider usage",
    maximum: "Maximum counted",
    reported: "Operator reported",
    held: "Held",
    unsent: "Stopped before send",
  };
  return (
    <details className="history">
      <summary>Request history · {entries.length}</summary>
      <p>Latest 20 attempts in this checkout. Reply text is excluded.</p>
      {[...entries].reverse().map((entry, index) => (
        <article key={entries.length - index}>
          <div className="output-heading">
            <strong>
              {roles.find((r) => r[0] === entry.role)?.[2] ||
                (entry.role === "product"
                  ? "Personal app"
                  : entry.role === "legacy"
                    ? "Previous session"
                    : nameOf(entry.role))}{" "}
              · {methods[entry.resolution]} {usd(entry.micros)}
            </strong>
            <CopyOutput
              label={"request diagnostic " + (entries.length - index)}
              text={JSON.stringify(
                {
                  time: entry.time,
                  role: entry.role,
                  model: entry.model,
                  resolution: entry.resolution,
                  micros: entry.micros,
                  http: entry.http,
                  stop: entry.stop,
                  problem: entry.problem,
                  guidance: entry.guidance,
                  input: entry.input,
                  output: entry.output,
                },
                null,
                2,
              )}
            />
          </div>
          <p>
            {entry.time > 0 &&
              new Date(entry.time * 1000).toLocaleString() + " · "}
            {entry.model !== "unknown" && entry.model}
          </p>
          <p>
            {[
              entry.http && "HTTP " + entry.http,
              entry.stop,
              entry.input && entry.input + " in / " + entry.output + " out",
            ]
              .filter(Boolean)
              .join(" · ")}
          </p>
          <p>
            {entry.problem ? (
              <>
                <code>{entry.problem}</code> ·{" "}
                {entry.guidance ??
                  explanation[entry.problem] ??
                  "Check the workflow details."}
              </>
            ) : (
              "Valid reply"
            )}
          </p>
        </article>
      ))}
    </details>
  );
}
function ReportUsage({
  rate,
  locked,
  save,
}: {
  rate: Quote["tariff"];
  locked: boolean;
  save: (input: number, output: number) => void;
}) {
  const [input, setInput] = useState("");
  const [output, setOutput] = useState("");
  const [confirmed, setConfirmed] = useState(false);
  const amount = Math.ceil(
    (Number(input) * rate.input_micros_per_million +
      Number(output) * rate.output_micros_per_million) /
      1e6,
  );
  return (
    <details className="report-usage">
      <summary>Use provider log counts</summary>
      <p>
        Only for an older reservation. Verify the matching standard request for{" "}
        {rate.model}. If you cannot confirm usage, keep the hold or count the
        maximum.
      </p>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          if (confirmed && !locked) save(Number(input), Number(output));
        }}
      >
        <div className="actions">
          <label>
            Input tokens
            <input
              required
              type="number"
              min="1"
              max="16384"
              value={input}
              disabled={locked}
              onChange={(e) => {
                setInput(e.target.value);
                setConfirmed(false);
              }}
            />
          </label>
          <label>
            Output tokens
            <input
              required
              type="number"
              min="1"
              max="768"
              value={output}
              disabled={locked}
              onChange={(e) => {
                setOutput(e.target.value);
                setConfirmed(false);
              }}
            />
          </label>
        </div>
        <label className="check">
          <input
            type="checkbox"
            required
            disabled={locked || !input || !output}
            checked={confirmed}
            onChange={(e) => setConfirmed(e.target.checked)}
          />
          I matched this request to the provider log and verified there were no
          cache, tool or premium charges.
        </label>
        <button className="reply-actions" disabled={locked || !confirmed}>
          Record {usd(amount)} locally
        </button>
      </form>
    </details>
  );
}
function App() {
  const [status, setStatus] = useState<Status>();
  const [busy, setBusy] = useState("");
  const [error, setError] = useState("");
  const [model, setModel] = useState(options[0][0]);
  const [limit, setLimit] = useState("1.00");
  const key = useRef<HTMLInputElement>(null);
  const [agent, setAgent] = useState(1);
  const [note, setNote] = useState("");
  const [code, setCode] = useState("");
  const [previous, setPrevious] = useState<{
    source: string;
    label: string;
    id?: string;
  }>();
  const [book, setBook] = useState<Book>();
  const [current, setCurrent] = useState<string>();
  const [draft, setDraft] = useState<Case[]>([]);
  const [automatic, setAutomatic] = useState(false);
  const active = book?.rows.find((r) => r.id === current);
  const [source, setSource] = useState(false);
  const [quote, setQuote] = useState<Quote>();
  const [last, setLast] = useState<Result>();
  const [frame, setFrame] = useState<Frame>();
  const [steps, setSteps] = useState<number[]>([]);
  const [consent, setConsent] = useState(false);
  const [sourceLabel, setSourceLabel] = useState("Unverified source");
  const dialog = useRef<HTMLDialogElement>(null);
  const remote = status?.worker.startsWith("ssh://");
  const balance = status?.balance;
  const heldAttempt = balance?.held ? balance.history.at(-1) : undefined;
  const conflict = !!status?.billing?.conflicts;
  const role = roles[agent];
  const connected = !!status?.model;
  const [lab, setLab] = useState(false);
  const [idea, setIdea] = useState("");
  const [personal, setPersonal] = useState(false);
  const [agents, setAgents] = useState(false);
  const [lost, setLost] = useState(false);
  const snapshot = useRef<Snapshot | undefined>(undefined);
  const locked = !!busy || !!quote || !!status?.workflow?.active;
  async function refresh(initial = false, poll = false) {
    const value = await api<Status>(
      { action: "status" },
      AbortSignal.timeout(initial ? 120000 : 5000),
    );
    if (value.app_run) {
      if (value.workflow?.active) {
        setAgents(true);
        setLab(true);
        setPersonal(false);
      }
      if (value.personal?.projects.some((p) => p.id === value.personal?.id)) {
        setLab(true);
        setPersonal(true);
        setAgents(false);
      }
      if (initial) {
        setLab(
          !!value.review_source ||
            !!value.workflow?.active ||
            (!!value.personal &&
              value.personal.state !== "idle" &&
              !value.app_run.lease),
        );
      }
      setStatus((previous) =>
        (previous?.app_run?.cursor ?? -1) > value.app_run!.cursor
          ? previous
          : value,
      );
      setLost(false);
      if (poll || value.app_run.origin === "loopback_fixture") return;
    }
    if (value.workflow && !value.app_run) {
      const current = projection(value.workflow, snapshot.current);
      if (!current) {
        setLost(true);
        return;
      }
      if (current === snapshot.current) return;
      snapshot.current = current;
      value.workflow = current;
      setLost(false);
      if (
        initial &&
        value.personal &&
        value.personal.state !== "idle" &&
        !current.active
      )
        setPersonal(true);
      else if ((initial && current.run) || current.active) {
        setAgents(true);
        setPersonal(false);
      }
    }
    if (!value.app_run) setStatus(value);
    if (initial) {
      const history = await api<Book>({
        action: "revisions",
        query: { op: "list" },
      });
      setBook(history);
      const saved = history.rows.find((r) => r.id === history.restore);
      if (saved) load(saved.source, "V" + saved.number, true, saved.id);
      else if (value.review_source) {
        load(value.review_source);
        setAgent(2);
        setNote(
          "Check correctness, state changes and deterministic replay. Give one specific test.",
        );
      }
      if (value.last) setLast(value.last);
    }
    if (poll) return;
    setLimit(String(value.balance.limit / 1e6));
    if (value.model) setModel(value.model);
  }
  async function work(name: string, action: () => Promise<void>) {
    setBusy(name);
    setError("");
    try {
      await action();
    } catch (e) {
      setError(
        e instanceof Error
          ? e.message
          : "Sandbox unavailable. Reopen the launch link.",
      );
      try {
        await refresh();
      } catch {}
    } finally {
      setBusy("");
    }
  }
  useEffect(() => {
    void work("Connecting to localhost", () => refresh(true));
  }, []);
  useEffect(() => {
    if (quote) dialog.current?.showModal();
    else dialog.current?.close();
  }, [quote]);
  const observing =
    (!!status?.workspace || !!status?.workflow || !!status?.app_run) &&
    !busy &&
    !quote;
  useEffect(() => {
    if (!observing) return;
    let waiting = false;
    const interval = setInterval(
      async () => {
        if (waiting) return;
        waiting = true;
        try {
          await refresh(false, true);
        } catch {
          setLost(true);
        } finally {
          waiting = false;
        }
      },
      agents || status?.app_run || status?.workspace ? 500 : 2500,
    );
    return () => clearInterval(interval);
  }, [observing, agents, !!status?.app_run]);
  function load(
    value: string,
    label = "Unverified source",
    showSource = true,
    id?: string,
  ) {
    setPrevious(
      code ? { source: code, label: sourceLabel, id: current } : undefined,
    );
    setCurrent(id);
    setDraft([]);
    setAutomatic(false);
    setCode(value);
    setFrame(undefined);
    setSource(showSource);
    setSteps([]);
    setConsent(false);
    setSourceLabel(label);
    setError("");
  }
  function revisionAction(op: Operation, id: string, cases: Case[] = []) {
    void work(
      op === "test"
        ? "Running local Docker checks"
        : "Updating revision history",
      async () => {
        const result = await api<Book>({
          action: "revisions",
          query: {
            op,
            id,
            version: book?.version,
            ...(op === "test" ? { cases } : {}),
          },
        });
        setBook(result);
        if (op === "restore") {
          const saved = result.rows.find((r) => r.id === id);
          if (saved) {
            load(saved.source, "V" + saved.number, true, id);
            setNote("");
            setAgent(1);
          }
        } else if (op === "delete") {
          setLast(undefined);
          if (current === id) load("");
          setPrevious(undefined);
        } else if (cases.length) setDraft([]);
      },
    );
  }
  function review() {
    void work("Preparing request", async () => {
      setQuote(
        await api<Quote>(
          agent === 1
            ? {
                action: "preview_build",
                note,
                source: code,
                options: {
                  version: book?.version,
                  parent: current ?? null,
                  automatic,
                  cases: draft,
                },
              }
            : {
                action: "preview",
                role: role[0],
                source: agent === 0 ? "" : code,
                note,
              },
        ),
      );
    });
  }
  function decide(approve: boolean) {
    const id = quote?.id;
    setQuote(undefined);
    void work(
      approve
        ? quote?.local?.automatic
          ? "Waiting for the build and local Docker checks"
          : "Waiting for " + role[2]
        : "Cancelling",
      async () => {
        if (!approve) {
          await api({ action: "cancel", id });
          return;
        }
        setLast(undefined);
        const response = await api<Result>({ action: "approve", id });
        setLast({ ...response, revisions: undefined });
        if (response.result && response.role === "frontend") {
          const saved = response.revisions?.rows.at(-1);
          if (response.revisions) setBook(response.revisions);
          load(
            response.result.next,
            saved ? "V" + saved.number : "Unverified source",
            true,
            saved?.id,
          );
          if (response.persistence === "error")
            setError(
              "Could not confirm that source and checks were saved. Download this source before reloading. Check local storage and history before sending another request.",
            );
        }
        await refresh();
      },
    );
  }
  function run(next: number[], sourceCode = code) {
    if (remote && !consent) return;
    void work("Running isolated check", async () => {
      const result = await api<Frame>({
        action: "run",
        worker: status?.worker,
        cloud_consent: !!remote && consent,
        source: sourceCode,
        steps: next,
      });
      setFrame(result);
      setSteps(next);
      setSource(false);
    });
  }
  function download() {
    const url = URL.createObjectURL(new Blob([code], { type: "text/plain" }));
    const a = document.createElement("a");
    a.href = url;
    a.download = active
      ? "app-v" + active.number + "-" + active.digest.slice(0, 10) + ".mjs"
      : "app.mjs";
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  }
  if (status?.workspace)
    return (
      <Workspace
        w={status.workspace}
        model={status.model}
        balance={status.balance}
        send={async (cmd) => {
          const data = await api<{ archive?: string; digest?: string }>(cmd);
          if (data.archive) {
            const bytes = Uint8Array.from(atob(data.archive), (c) =>
              c.charCodeAt(0),
            );
            const digest = Array.from(
              new Uint8Array(await crypto.subtle.digest("SHA-256", bytes)),
              (x) => x.toString(16).padStart(2, "0"),
            ).join("");
            if (digest !== data.digest)
              throw Error("Archive verification failed.");
            const a = document.createElement("a");
            a.href = URL.createObjectURL(
              new Blob([bytes], { type: "application/zip" }),
            );
            a.download = "local-project-" + digest.slice(0, 10) + ".zip";
            a.click();
            setTimeout(() => URL.revokeObjectURL(a.href), 3000);
          }
          await refresh();
        }}
      />
    );
  const unified = !!status?.app_run;
  const archived = !!status?.personal?.projects.some(
    (p) => p.id === status.personal?.id,
  );
  const building =
    !!status?.app_run &&
    (["running", "awaiting_input", "awaiting_approval"].includes(
      status.app_run.state,
    ) ||
      status.app_run.in_flight);
  if (
    status?.app_run &&
    !status.workflow?.active &&
    !archived &&
    (!lab ||
      building ||
      (status.app_run.lease && status.personal?.state !== "idle"))
  )
    return (
      <AppDecisions
        run={status.app_run}
        note={idea}
        setNote={setIdea}
        oldEntry={oldEntry}
        lab={() => {
          setLab(true);
          setPersonal(false);
          setAgents(false);
        }}
        balance={status.balance}
        model={status.model}
        api={api}
        refresh={refresh}
        lost={lost}
        billingBlocked={!!status.report_error || conflict}
      />
    );
  const runButton = (
    <button
      className="primary"
      disabled={locked || !code || (!!remote && !consent)}
      onClick={() => run([])}
    >
      {remote ? "Run on cloud worker" : "Run locally"}
    </button>
  );
  return (
    <>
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
          <span className="slash">/</span>Developer Sandbox
          <span className="local">Local session</span>
          {unified && (
            <button disabled={locked || archived} onClick={() => setLab(false)}>
              Build an app
            </button>
          )}
        </div>
      </header>
      <main>
        <div className="intro">
          <div>
            <h1>
              {personal ? "Saved apps" : "Developer Lab"}
              <span>.</span>
            </h1>
            <p>
              {personal
                ? "Open an earlier personal project with its saved records."
                : agents
                  ? "Inspect earlier module runs and replay their local checks."
                  : "Test a single idea with a real agent, one approved request at a time."}
            </p>
          </div>
          <div className="budget">
            <span>AI spend · this checkout</span>
            <strong>
              {balance ? usd(balance.spent) : "—"}{" "}
              <small>/ {balance ? usd(balance.limit) : "—"}</small>
            </strong>
            {!!balance?.reported && (
              <small>Includes {usd(balance.reported)} reported from logs</small>
            )}
          </div>
        </div>
        <div role="status" className={busy ? "message" : ""}>
          {busy && busy + "…"}
        </div>
        {error && (
          <div role="alert" className="message warn">
            {error}
          </div>
        )}
        {status?.report_error && (
          <div role="alert" className="message warn">
            Could not process billing-report.json. Check its format and
            permissions.
          </div>
        )}
        {status?.billing && (
          <BillingPanel
            billing={status.billing}
            locked={locked}
            compare={(id, record) =>
              void work("Comparing usage", async () => {
                await api({ action: "reconcile", id, record });
                await refresh();
              })
            }
          />
        )}
        {unified && (
          <p>
            Run with agents and Personal app have moved to Build an app. Start a
            new draft there with a fresh approval. Earlier projects and module
            history stay here.
          </p>
        )}
        {status?.workflow && (
          <div className="actions wf-mode">
            <button
              disabled={locked}
              aria-pressed={!agents && !personal}
              onClick={() => {
                setPersonal(false);
                setAgents(false);
              }}
            >
              Manual
            </button>
            <button
              disabled={locked}
              aria-pressed={agents}
              onClick={() => {
                setPersonal(false);
                setAgents(true);
              }}
            >
              {unified ? "Module history" : "Run with agents"}
            </button>
            {status.personal && !remote && (
              <button
                disabled={locked}
                aria-pressed={personal}
                onClick={() => {
                  setPersonal(true);
                  setAgents(false);
                }}
              >
                Saved apps
              </button>
            )}
          </div>
        )}
        {lost && (
          <div className="message warn" role="alert">
            Connection lost. Showing the last known state. Reconnecting
            automatically. If the server restarted, open the new launch link.
          </div>
        )}
        {!!balance?.held && !status?.workflow?.active && (
          <div className="message warn" role="alert">
            <strong>{usd(balance.held)} held · Paid requests paused</strong>
            {heldAttempt?.problem && (
              <p>
                {explanation[heldAttempt.problem] || "Delivery is uncertain."}
              </p>
            )}
            {heldAttempt && heldAttempt.time > 0 && (
              <p>
                {heldAttempt.model} ·{" "}
                {new Date(heldAttempt.time * 1000).toLocaleString()}
                {heldAttempt.http && " · HTTP " + heldAttempt.http}
              </p>
            )}
            <p>
              Check provider activity before resolving this hold. You can
              connect now. Counting the maximum permanently deducts the full
              hold from your local budget without sending another request.
            </p>
            <button
              disabled={locked}
              onClick={() =>
                work("Updating balance", async () => {
                  await api({
                    action: "count_maximum",
                    hold_id: balance.hold_id,
                  });
                  await refresh();
                })
              }
            >
              Count maximum as spent
            </button>
            {status?.legacy_tariff && (
              <ReportUsage
                key={balance.hold_id}
                rate={status.legacy_tariff}
                locked={locked}
                save={(input, output) =>
                  void work("Recording provider usage", async () => {
                    await api({
                      action: "record_usage",
                      model: status.legacy_tariff?.model,
                      hold_id: balance.hold_id,
                      input,
                      output,
                    });
                    await refresh();
                  })
                }
              />
            )}
          </div>
        )}
        <div className={agents || personal ? "wf-connection" : "columns"}>
          <div className="controls">
            <section>
              <h2>
                <small>01</small>Connection
              </h2>
              {connected ? (
                <div className="inline">
                  <span className="linked">
                    {options.find((o) => o[0] === status?.model)?.[1]}
                  </span>
                  <button
                    disabled={locked}
                    onClick={() =>
                      work("Disconnecting", async () => {
                        await api({ action: "disconnect" });
                        setLast(undefined);
                        await refresh();
                      })
                    }
                  >
                    Disconnect
                  </button>
                </div>
              ) : (
                <form
                  autoComplete="off"
                  onSubmit={(e) => {
                    e.preventDefault();
                    const secret = key.current!.value;
                    key.current!.value = "";
                    void work("Saving for this session", async () => {
                      await api({
                        action: "connect",
                        model,
                        key: secret,
                        limit: Math.round(Number(limit) * 1e6),
                      });
                      await refresh();
                    });
                  }}
                >
                  <div className="settings">
                    <label>
                      Provider & model
                      <select
                        disabled={locked}
                        value={model}
                        onChange={(e) => {
                          setModel(e.target.value);
                          key.current!.value = "";
                        }}
                      >
                        {options.map(([value, label]) => (
                          <option key={value} value={value}>
                            {label}
                          </option>
                        ))}
                      </select>
                    </label>
                    <label>
                      Limit · USD
                      <input
                        type="number"
                        required
                        min="0.01"
                        max="100"
                        step="0.01"
                        disabled={locked || !!balance?.held}
                        value={limit}
                        onChange={(e) => setLimit(e.target.value)}
                      />
                    </label>
                  </div>
                  <label htmlFor="key">API key</label>
                  <div className="row">
                    <input
                      id="key"
                      ref={key}
                      required
                      type="password"
                      placeholder={
                        model === options[0][0] ? "sk-ant-…" : "sk-…"
                      }
                      autoComplete="off"
                    />
                    <button className="ink" disabled={!status || locked}>
                      Connect
                    </button>
                  </div>
                  <p>
                    Key stays in memory until disconnect. Connecting makes no
                    model call.
                  </p>
                </form>
              )}
            </section>
            {!agents && !personal && (
              <section>
                <h2>
                  <small>02</small>Agent task
                </h2>
                <div className="tasks">
                  {roles.map(([id, name], i) => (
                    <button
                      key={id}
                      disabled={locked || (i === 2 && !code)}
                      aria-pressed={agent === i}
                      onClick={() => setAgent(i)}
                    >
                      <i />
                      {name}
                    </button>
                  ))}
                </div>
                <h3>{role[2]}</h3>
                <p>
                  {agent === 1 && code
                    ? "Describe a change to the current module. Its source will be included."
                    : role[3]}
                </p>
                <label>
                  Your request
                  <textarea
                    disabled={locked}
                    maxLength={1500}
                    rows={4}
                    value={note}
                    onChange={(e) => setNote(e.target.value)}
                    placeholder={
                      code
                        ? "Add a button to undo the last action…"
                        : "I want a tiny tracker for my daily habits…"
                    }
                  />
                </label>
                {agent === 1 && book && (
                  <>
                    <p>
                      {book.days
                        ? "Build source and checks are saved locally for up to " +
                          book.days +
                          " days."
                        : "Revision recording is off. Download before reloading."}
                    </p>
                    {!remote && book.days > 0 && (
                      <Checks
                        key={current ?? code}
                        saved={active?.cases ?? []}
                        draft={draft}
                        setDraft={setDraft}
                        automatic={automatic}
                        setAutomatic={setAutomatic}
                        disabled={locked}
                        test={
                          current
                            ? () => revisionAction("test", current, draft)
                            : undefined
                        }
                      />
                    )}
                  </>
                )}
                <div className="inline">
                  <p>
                    {balance?.held
                      ? "Resolve the hold above to review a request."
                      : "Fictional data only. Exclude secrets."}
                  </p>
                  <button
                    className="primary"
                    onClick={review}
                    disabled={
                      locked ||
                      conflict ||
                      !connected ||
                      !note.trim() ||
                      (agent === 1 && !book) ||
                      !!balance?.held
                    }
                  >
                    Review request
                  </button>
                </div>
              </section>
            )}
          </div>
          {!agents && !personal && (
            <div className="output">
              <section className="stage">
                <div className="inline">
                  <h2>
                    <small>03</small>Workspace
                  </h2>
                  {code && (
                    <div className="tabs">
                      <button
                        aria-pressed={!source}
                        onClick={() => setSource(false)}
                      >
                        Preview
                      </button>
                      <button
                        aria-pressed={source}
                        onClick={() => setSource(true)}
                      >
                        Source
                      </button>
                    </div>
                  )}
                </div>
                {!code ? (
                  <div className="empty">
                    <svg viewBox="0 0 220 138" aria-hidden="true">
                      <path
                        d="M30 73h160M110 18v100"
                        stroke="#c1c8d7"
                        strokeDasharray="4 4"
                      />
                      <rect
                        x="30"
                        y="32"
                        width="66"
                        height="66"
                        rx="11"
                        fill="#7641F4"
                      />
                      <circle cx="129" cy="47" r="30" fill="#087DF5" />
                      <path d="M105 82h73v46h-73z" fill="#ff8315" />
                      <circle cx="165" cy="83" r="19" fill="#00b782" />
                      <path
                        d="M48 65h30M63 50v30"
                        stroke="white"
                        strokeWidth="4"
                      />
                    </svg>
                    <h3>Try a water tracker</h3>
                    <p>
                      Explore the workspace with sample code.
                      <br />
                      No API key or model call required.
                    </p>
                    <button
                      disabled={locked || !status}
                      onClick={() => {
                        load(example, "Built-in example", false);
                        setNote("Add a button to set a new daily goal.");
                      }}
                    >
                      Load example
                    </button>
                  </div>
                ) : (
                  <>
                    <div className="inline mini">
                      <span>
                        {sourceLabel}
                        {active && book
                          ? " · " + stateLabel(book, active)
                          : ""}{" "}
                        · app.mjs ·{" "}
                        {new TextEncoder()
                          .encode(code)
                          .length.toLocaleString("en-US")}{" "}
                        of 8,192 bytes
                      </span>
                      <div className="actions">
                        <button onClick={download}>Download source</button>
                        <CopyOutput label="workspace source" text={code} />
                      </div>
                    </div>
                    {source ? (
                      <RevisionSource source={code} />
                    ) : (
                      <div className="screen">
                        {frame ? (
                          <>
                            <h3>{frame.title}</h3>
                            <strong>{frame.body}</strong>
                            <div className="actions">
                              {frame.actions.map((a, i) => (
                                <button
                                  disabled={
                                    locked ||
                                    steps.length >= 32 ||
                                    (!!remote && !consent)
                                  }
                                  key={i}
                                  onClick={() => run([...steps, i])}
                                >
                                  {a}
                                </button>
                              ))}
                            </div>
                            <p>
                              {steps.length} / 32 steps · Run again to reset.
                            </p>
                            <CopyOutput
                              label="preview result"
                              text={JSON.stringify(
                                {
                                  title: frame.title,
                                  body: frame.body,
                                  actions: frame.actions,
                                },
                                null,
                                2,
                              )}
                            />
                          </>
                        ) : (
                          <>
                            <h3>Ready for a test run</h3>
                            <p>
                              Review the source first. Each click replays the
                              steps in a fresh offline container.
                            </p>
                          </>
                        )}
                      </div>
                    )}
                    {remote && (
                      <label className="check">
                        <input
                          type="checkbox"
                          disabled={locked}
                          checked={consent}
                          onChange={(e) => setConsent(e.target.checked)}
                        />
                        Allow this module and button history to go to{" "}
                        {status?.worker} for each test click. Cloud charges may
                        apply.
                      </label>
                    )}
                    <div className="inline">
                      <div className="actions">
                        {previous && (
                          <button
                            disabled={locked}
                            onClick={() =>
                              load(
                                previous.source,
                                previous.label,
                                true,
                                previous.id,
                              )
                            }
                          >
                            Swap version
                          </button>
                        )}
                        <button
                          disabled={locked}
                          onClick={() => {
                            load("");
                            setPrevious(undefined);
                            setAgent(1);
                            setNote("");
                            if (last)
                              void work("Discarding reply", async () => {
                                await api({ action: "discard", id: last.id });
                                setLast(undefined);
                              });
                          }}
                        >
                          Start over
                        </button>
                      </div>
                      {runButton}
                    </div>
                  </>
                )}
                <p className="worker">
                  Docker worker · {remote ? status?.worker : "This Mac"} ·
                  Network off inside container
                </p>
              </section>
              <section className="agent-reply">
                <h2>
                  <small>04</small>Agent response
                </h2>
                {last ? (
                  <Reply
                    key={last.id}
                    last={last}
                    locked={locked}
                    work={work}
                    clear={() => setLast(undefined)}
                  />
                ) : (
                  <p>
                    After approval, the reply and token costs will appear here.
                  </p>
                )}
                <RequestHistory entries={balance?.history ?? []} />
              </section>
              {book && (
                <ManualRevisions
                  key={current ?? "unsaved"}
                  book={book}
                  current={current}
                  locked={locked}
                  remote={!!remote}
                  act={revisionAction}
                  usd={usd}
                />
              )}
            </div>
          )}
        </div>
        {personal && status?.personal && !remote && (
          <>
            <PersonalApp
              app={status.personal}
              locked={locked || lost}
              api={api}
              work={work}
              refresh={refresh}
            />
            <RequestHistory entries={status.balance.history} />
          </>
        )}
        {agents && status?.workflow && (
          <>
            <Workflow
              api={api}
              s={status.workflow}
              historyOnly={unified}
              connected={connected && !conflict}
              lost={lost}
              reload={() => refresh()}
              usd={usd}
              onTry={(src, revision) => {
                load(
                  src,
                  (status.workflow?.fixture ? "Fixture" : "Workflow") +
                    " · revision " +
                    revision +
                    " · local checks passed",
                );
                setAgents(false);
                run([], src);
              }}
            />
            <RequestHistory entries={balance?.history ?? []} />
          </>
        )}
        <footer>
          Developer testing only · No publishing or production approvals.
          {!personal &&
            "Download any source you want to keep before reloading."}
        </footer>
      </main>
      <dialog
        ref={dialog}
        onCancel={(e) => {
          e.preventDefault();
          decide(false);
        }}
      >
        {quote && (
          <>
            <h2>Review one paid request</h2>
            <p>
              {role[2]} · {quote.tariff.model}
            </p>
            <p>{quote.endpoint}</p>
            <h3>Maximum {usd(quote.maximum)}</h3>
            <p>
              Standard USD per million tokens ·{" "}
              {usd(quote.tariff.input_micros_per_million)} input /{" "}
              {usd(quote.tariff.output_micros_per_million)} output. Verify your
              provider pricing.
            </p>
            {quote.local && (
              <>
                <h3>
                  {quote.local.automatic
                    ? "Run automatically in offline Docker"
                    : "No automatic execution"}
                </h3>
                <p>
                  {quote.local.days
                    ? "Save locally for up to " + quote.local.days + " days."
                    : "Recording is disabled."}{" "}
                  Checks stay local.
                </p>
                {quote.local.parent_digest && (
                  <p>Parent SHA-256 · {quote.local.parent_digest}</p>
                )}
                {(quote.local.automatic || quote.local.cases.length > 0) && (
                  <CaseList cases={quote.local.cases} />
                )}
              </>
            )}
            <pre>{JSON.stringify(quote.body, null, 2)}</pre>
            <p>
              Approval sends this body once. Expires in five minutes. No
              automatic retries. Sending replaces the previous reply in memory.
            </p>
            <div className="inline">
              <button onClick={() => decide(false)}>Cancel</button>
              <button className="primary" onClick={() => decide(true)}>
                Approve & send
              </button>
            </div>
          </>
        )}
      </dialog>
    </>
  );
}
createRoot(document.getElementById("root")!).render(<App />);
