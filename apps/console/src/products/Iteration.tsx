import { useState } from "react";
import { geometry, ids, labels } from "../geometry";
import vivid from "../../../../design/vivid.json";
import { useIteration } from "../live";
import { type Product, request } from "./Workspace";
import { CreatorPreview, type Trial } from "./Preview";
import { CreatorHistory } from "./Health";
import type { Commit } from "./Conversation";
import { Handoff } from "./Handoff";
import "./iteration.css";

type Task = {
  id: string;
  role: string;
  write: string[];
  tools: string[];
  requirements: string[];
};
type Turn = {
  id: string;
  task: string;
  role: string;
  provider: string;
  model: string;
  origin: string;
  state: string;
  elapsed_ms: number;
  held: number;
  spent: number;
};
type Frame = {
  seq: number;
  role: string;
  status: string;
  task?: string;
  at: number;
};
type Projection = {
  creator?: boolean;
  plan?: string;
  design?: string;
  verification?: string;
  id: string;
  revision: number;
  cursor: number;
  events: Frame[];
  reset: boolean;
  version: string;
  base: string;
  tasks: Task[];
  roles: { id: string; name: string }[];
  steps: {
    agent?: string;
    gate?: string;
    checkpoint?: string;
    after: string[];
  }[];
  turns: Turn[];
  files: string[];
  build?: string;
  batch?: {
    jobs: { task: string; state: string; run: string; attempt: number }[];
    result?: {
      outcome: string;
      verified?: boolean;
      receipt?: string;
      target?: { distribution: string };
      checks?: Record<string, string>;
      pause?: string;
    };
  };
  delivery?: { state?: string; draft?: number };
  preview: {
    state: string;
    until?: number;
    job?: string;
    branch?: string;
    has_main: boolean;
    recovery: boolean;
    screen?: { label: string; value: number };
    decision?: { tree: string; receipt: string };
    delta?: {
      digest: string;
      scope: string;
      files: string[];
      data: string;
      maximum_micros: number;
      checks: string[];
      requirements: string[];
    };
  };
};
const tabs = ["Orchestration", "Conversation", "Preview", "Changes", "Health"];
const money = (v: number) => "$" + (v / 1e6).toFixed(v ? 6 : 0);

function responsibility(d: Projection, key: string) {
  if (d.creator) {
    if (key === "G0") return "Saved";
    if (key === "G1") return d.design ?? "Pending";
    if (key === "G2") return d.plan ?? "Pending";
    if (key === "automation" && d.verification) return d.verification;
    if (key === "uat" && d.preview.state !== "unavailable")
      return d.preview.state;
    if (key === "integration" && d.build) return d.build;
  } else if (["G0", "G1", "G2"].includes(key)) return "Granted";
  if (key === "G3" && d.delivery?.state) return "Local · " + d.delivery.state;
  if (key === "draft_pr_receipt" && d.delivery?.draft)
    return "Local draft #" + d.delivery.draft;
  if (key.startsWith("G")) return "Closed";
  if (key === "draft_pr_receipt") return "No receipt";
  if (key === "uat" && d.preview.decision) return "Accepted";
  if (key === "uat" && d.preview.state === "ready") return "Owner review";
  if (
    ["security", "performance", "automation"].includes(key) &&
    d.batch?.result?.checks
  )
    return (
      d.batch.result.checks[key === "automation" ? "browser" : key] ?? "Pending"
    );
  const recent = d.events
    .slice()
    .reverse()
    .find((e) => e.role === key);
  return (
    recent?.status ??
    (d.turns
      .slice()
      .reverse()
      .find((t) => t.role === key)?.state ||
      "Idle")
  );
}

function transfer(a: { x: number; y: number }, b: { x: number; y: number }) {
  const sign = b.y >= a.y ? 1 : -1;
  return (
    "M" +
    a.x +
    " " +
    (a.y + 22 * sign) +
    " C" +
    a.x +
    " " +
    (a.y + 53 * sign) +
    " " +
    b.x +
    " " +
    (b.y - 53 * sign) +
    " " +
    b.x +
    " " +
    (b.y - 25 * sign)
  );
}
function Canvas({
  d,
  selected,
  pick,
}: {
  d: Projection;
  selected: string;
  pick: (id: string) => void;
}) {
  const [zoom, scale] = useState(1);
  const width = 900;
  const { pose, w, lines } = geometry(width, ids.indexOf(selected), 0);
  const steps = ["G0", ...ids];
  const positions = (key: string) =>
    key === "G0" ? { x: pose(0).x, y: 29 } : pose(ids.indexOf(key));
  const active = d.events
    .slice()
    .reverse()
    .find((e) => ids.includes(e.role));
  const prior =
    d.creator &&
    active &&
    d.events
      .slice()
      .reverse()
      .find((e) => ids.includes(e.role) && e.role !== active.role);
  const links = [
    ...lines,
    {
      from: "G0",
      to: "intake",
      d: "M" + pose(0).x + " 49 V59",
      related: selected === "G0" || selected === "intake",
    },
  ];
  return (
    <div className="handoff-map">
      <div className="map-tools">
        <strong>20 roles · 6 gates</strong>
        <button
          aria-label="Zoom out"
          disabled={zoom <= 0.6}
          onClick={() => scale((z) => z - 0.2)}
        >
          −
        </button>
        <button aria-label="Reset zoom" onClick={() => scale(1)}>
          {Math.round(zoom * 100)}%
        </button>
        <button
          aria-label="Zoom in"
          disabled={zoom >= 1.8}
          onClick={() => scale((z) => z + 0.2)}
        >
          +
        </button>
      </div>
      <div
        className="map-window"
        aria-label="Team handoffs"
        role="group"
        tabIndex={0}
      >
        <div style={{ width: width * zoom, height: 624 * zoom }}>
          <div
            className="map-plane"
            style={{ transform: "scale(" + zoom + ")" }}
          >
            <svg width={width} height="624" aria-hidden="true">
              <defs>
                <marker
                  id="point"
                  viewBox="0 0 8 8"
                  refX="6"
                  refY="4"
                  markerWidth="6"
                  markerHeight="6"
                  orient="auto"
                >
                  <path d="M0 0 L8 4 L0 8 Z" fill="#65758b" />
                </marker>
              </defs>
              {prior && active && (
                <path
                  className={
                    Date.now() / 1000 - active.at < 15
                      ? "moving"
                      : "last-transfer"
                  }
                  key={active.seq}
                  d={transfer(positions(prior.role), positions(active.role))}
                  markerEnd="url(#point)"
                  fill="none"
                />
              )}
              {links.map((l, i) => (
                <path
                  key={i}
                  d={l.d}
                  className={
                    !d.creator &&
                    l.to === active?.role &&
                    [
                      "source.claim",
                      "source.evaluation_claim",
                      "queued",
                      "sending",
                      "ready",
                      "working",
                      "building",
                      "running",
                      "checking",
                      "pending",
                    ].includes(active.status)
                      ? "moving"
                      : ""
                  }
                  markerEnd="url(#point)"
                  fill="none"
                  stroke={l.related ? "#5136cb" : "#bcc6d4"}
                  strokeWidth={l.related ? 2.4 : 1.4}
                />
              ))}
            </svg>
            {steps.map((key) => {
              const i = ids.indexOf(key),
                p = positions(key),
                team = vivid.teams.find((t) => t.roles.includes(key));
              const name =
                labels[i] ||
                (key === "draft_pr_receipt" ? "Draft PR receipt" : key);
              return (
                <button
                  key={key}
                  data-step={key}
                  data-role={team ? key : undefined}
                  aria-pressed={key === selected}
                  className="handoff-node"
                  style={{
                    left: p.x - w / 2,
                    top: p.y - 21,
                    width: w,
                    borderLeftColor: team?.color ?? "#202532",
                  }}
                  onClick={() => pick(key)}
                >
                  <b>{name}</b>
                  <span>{responsibility(d, key)}</span>
                </button>
              );
            })}
          </div>
        </div>
      </div>
    </div>
  );
}

export function Iteration({
  doc,
  call,
}: {
  doc: Product;
  call: typeof request;
}) {
  const {
    data: d,
    stale,
    refresh,
  } = useIteration<Projection>(doc.id, doc.revision, call);
  const [tab, show] = useState(tabs[0]),
    [selected, pick] = useState("backend"),
    [note, write] = useState(""),
    [mode, choose] = useState("preserve"),
    [busy, lock] = useState(false),
    [error, fail] = useState("");
  if (!d)
    return <p role="status">Activity unavailable or stale. Reconnecting…</p>;
  const p = d.preview,
    result = d.batch?.result,
    ready = p.state === "ready";
  const task = d.tasks.find((t) => t.role === selected),
    turn = d.turns
      .slice()
      .reverse()
      .find((t) => t.role === selected);
  const step = d.steps.find(
    (s) => (s.agent || s.gate || s.checkpoint) === selected,
  );
  const spent = d.turns.reduce((a, t) => a + t.spent, 0),
    held = d.turns.reduce((a, t) => a + t.held, 0);
  const next = held
    ? "Spend reviewer"
    : d.turns.some((t) => t.state === "review")
      ? "Turn reviewer"
      : d.batch?.jobs.some((j) => ["interface", "conflict"].includes(j.state))
        ? "Engineering lead"
        : d.batch?.jobs.some((j) => ["queued", "working"].includes(j.state)) ||
            ["queued", "building"].includes(d.build ?? "")
          ? "Builder"
          : p.job || (d.build === "created" && !result)
            ? "Evaluator"
            : "Owner";
  async function act(kind: string) {
    if (!d || stale || busy) return;
    lock(true);
    fail("");
    try {
      await call("/" + doc.id + "/changes", {
        action: "trial_" + kind,
        command_id: crypto.randomUUID(),
        expected_revision: doc.revision,
        version: d.version,
        base: d.base,
        consent: true,
        operation: {
          receipt: result?.receipt,
          ...(kind === "plan" ? { task: task?.id, note, data: mode } : {}),
          ...(["migrate", "restore"].includes(kind)
            ? { delta: p.delta?.digest }
            : {}),
        },
      });
      if (kind === "plan") write("");
    } catch (e) {
      fail((e as Error).message);
    } finally {
      refresh();
      lock(false);
    }
  }
  const button = (action: string, label: string, disabled = false) => (
    <button disabled={disabled} onClick={() => void act(action)}>
      {label}
    </button>
  );
  return (
    <section className="iteration" aria-label="Project activity">
      <div className="iteration-top">
        <h4>Project activity</h4>
        <small role="status">
          {stale ? "Stale · reconnecting" : "Synced · " + d.cursor}
        </small>
      </div>
      <div className="iteration-metrics">
        <span>
          Next · <b>{next}</b>
        </span>
        <span>Spent · {money(spent)}</span>
        <span>Held · {money(held)}</span>
      </div>
      <nav aria-label="Work views">
        {tabs.map((t) => (
          <button key={t} aria-pressed={tab === t} onClick={() => show(t)}>
            {t}
          </button>
        ))}
      </nav>
      <p className="focus-role">
        <strong>
          {d.roles.find((r) => r.id === selected)?.name ?? selected}
        </strong>{" "}
        · {responsibility(d, selected)}
        <br />
        {task && (
          <>
            Task {task.id} · {task.tools.join(" / ")}
            <br />
          </>
        )}
        {turn && (
          <>
            {turn.provider} · {turn.model} · {turn.origin} ·{" "}
            {(turn.elapsed_ms / 1000).toFixed(1)} s
          </>
        )}
      </p>
      {error && <p role="alert">{error}</p>}
      <fieldset disabled={stale || busy}>
        {tab === "Orchestration" && (
          <>
            <Canvas d={d} selected={selected} pick={pick} />
            <p>
              {step?.after.length
                ? "Prerequisites · " + step.after.join(" + ")
                : "Entry gate"}{" "}
              · Select any role to follow its work across views.
            </p>
          </>
        )}
        {tab === "Changes" && (
          <>
            <h4>Changed files</h4>
            {d.files
              .filter((f) => !task || task.write.includes(f))
              .map((f) => (
                <p key={f}>{f}</p>
              ))}
            <p>Candidate · {d.build ?? "No build yet"}</p>
          </>
        )}
        {tab === "Health" && (
          <>
            <h4>Evidence · {result?.outcome ?? "Waiting for checks"}</h4>
            {Object.entries(result?.checks ?? {}).map(([k, v]) => (
              <div key={k} className="signal">
                <span>{k}</span>
                <span>{v}</span>
              </div>
            ))}
            <p>{result?.pause}</p>
            <h4>Latest handoffs</h4>
            {[...d.events]
              .reverse()
              .slice(0, 16)
              .map((e) => (
                <div key={e.seq} className="signal">
                  <span>
                    #{e.seq} · {e.role} · {e.status.replaceAll("_", " ")}
                  </span>
                  <time>{new Date(e.at * 1000).toLocaleTimeString()}</time>
                </div>
              ))}
          </>
        )}
        {tab === "Conversation" && (
          <>
            <h4>Request a change</h4>
            {!ready ? (
              <p>Open a verified private preview first.</p>
            ) : !task ? (
              <p>Select a source task on the orchestration canvas.</p>
            ) : (
              <>
                <label>
                  What should change?
                  <textarea
                    value={note}
                    onChange={(e) => write(e.target.value)}
                    maxLength={320}
                  />
                </label>
                <label>
                  Trial data
                  <select value={mode} onChange={(e) => choose(e.target.value)}>
                    <option value="preserve">Preserve a copy</option>
                    <option value="reset">Reset a copy</option>
                    <option value="irreversible">
                      Irreversible change · recovery branch only
                    </option>
                  </select>
                </label>
                {button(
                  "plan",
                  "Prepare change review",
                  note.trim().length < 8 || p.branch !== "main",
                )}
              </>
            )}
          </>
        )}
        {["Conversation", "Changes", "Preview"].includes(tab) && p.delta && (
          <>
            <h4>Proposed change · {p.delta.scope}</h4>
            <p>
              Scope · {p.delta.requirements.join(", ")}
              <br />
              Affected files · {p.delta.files.join(", ")}
              <br />
              Checks · {p.delta.checks.join(", ")}
              <br />
              Data · {p.delta.data} · Local trial{" "}
              {money(p.delta.maximum_micros)}
            </p>
            <p>Code stays unchanged until a new plan is approved.</p>
            {ready && button("migrate", "Try on a copy")}
            {p.recovery &&
              ["ready", "blocked"].includes(p.state) &&
              button("restore", "Restore backup as a branch")}
            {ready &&
              p.has_main &&
              p.branch !== "main" &&
              button("main", "Return to main data")}
          </>
        )}
        {tab === "Preview" && (
          <>
            <h4>Private preview · {p.state}</h4>
            {p.state === "unavailable" && (
              <p>Requires a verified source receipt and enabled previews.</p>
            )}
            {p.until && (
              <p>
                Expires {new Date(p.until * 1000).toLocaleTimeString()} ·{" "}
                {p.branch === "main" ? "Main data" : "Recovery copy"}
              </p>
            )}
            {p.job && <p>Evaluator job · {p.job}</p>}
            {["closed", "stopped", "expired"].includes(p.state) &&
              button("open", "Open private preview")}
            {ready && p.screen && (
              <div className="source-screen">
                <output>{p.screen.value}</output>
                {button("press", p.screen.label)}
              </div>
            )}
            {ready &&
              p.branch === "main" &&
              !p.decision &&
              button("accept", "Accept this exact build")}
            {p.decision && (
              <>
                <p>Accepted tree · {p.decision.tree}</p>
                {!stale && (
                  <Handoff
                    key={p.decision.tree}
                    doc={doc}
                    call={call}
                    accepted={[
                      p.decision.receipt,
                      p.decision.tree,
                      result?.target?.distribution,
                    ].join(".")}
                  />
                )}
              </>
            )}
            {p.until && (
              <>
                {p.state === "paused"
                  ? button("resume", "Resume preview")
                  : button("pause", "Pause preview")}
                {button("stop", "Stop preview")}
              </>
            )}
            {p.state !== "unavailable" &&
              p.state !== "revoked" &&
              button("revoke", "Revoke preview access")}
          </>
        )}
      </fieldset>
    </section>
  );
}

export function CreatorIteration({
  doc,
  commit,
  disabled,
}: {
  doc: Product;
  commit: Commit;
  disabled: boolean;
}) {
  const {
    data: d,
    stale,
    refresh,
  } = useIteration<Projection & { preview: Trial }>(
    doc.id,
    doc.revision,
    request,
  );
  const [tab, show] = useState("Team"),
    [key, pick] = useState("intake");
  const turns = d?.turns.filter((t) => t.role === key) ?? [];
  const recent = turns.at(-1);
  return (
    <section
      className="iteration creator-activity"
      aria-label="Creator activity"
    >
      <div className="iteration-top">
        <h4>Creator activity</h4>
        <small role="status">
          {stale || !d ? "Reconnecting…" : "Synced · " + d.cursor}
        </small>
      </div>
      <nav aria-label="Creator views">
        {["Team", "Try app", "History"].map((t) => (
          <button key={t} aria-pressed={tab === t} onClick={() => show(t)}>
            {t}
          </button>
        ))}
      </nav>
      {!d ? (
        <p>
          Checking for changes. <a href={location.href}>Reload saved version</a>
        </p>
      ) : (
        <>
          {d.revision !== doc.revision && (
            <p role="status">
              Work advanced to revision {d.revision}.{" "}
              <a href={location.href}>Load latest version</a>
            </p>
          )}
          {tab === "Team" && (
            <>
              <div className="iteration-metrics">
                <span>
                  Simulated · {money(d.turns.reduce((v, t) => v + t.spent, 0))}
                </span>
                <span>
                  Held · {money(d.turns.reduce((v, t) => v + t.held, 0))}
                </span>
                <span>Actual · $0</span>
              </div>
              <Canvas d={d} selected={key} pick={pick} />
              <div className="focus-role" aria-live="polite">
                <strong>
                  {d.roles.find((r) => r.id === key)?.name ?? key}
                </strong>{" "}
                · {responsibility(d, key)}
                {recent && (
                  <p>
                    {recent.model} · {recent.provider} · {turns.length} requests
                    · {money(turns.reduce((v, t) => v + t.spent, 0))} simulated
                  </p>
                )}
                {d.events
                  .filter((e) => e.role === key)
                  .slice(-3)
                  .map((e) => (
                    <div key={e.seq}>
                      #{e.seq} · {e.status} {e.task}
                    </div>
                  ))}
              </div>
            </>
          )}
          {tab === "History" && <CreatorHistory events={d.events} />}
          {tab === "Try app" && (
            <fieldset
              disabled={disabled || stale || d.revision !== doc.revision}
            >
              <CreatorPreview
                doc={doc}
                call={request}
                commit={commit}
                preview={d.preview}
                version={d.version}
                refresh={refresh}
                key={d.version}
              />
            </fieldset>
          )}
        </>
      )}
    </section>
  );
}
