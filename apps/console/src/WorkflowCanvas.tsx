import { useState, useEffect, useId } from "react";
import vivid from "../../../design/vivid.json";
import { labels, ids, icon, geometry, gates } from "./geometry";

export type Handoff = {
  sequence: number;
  stage: string;
  revision: number;
  elapsed_ms: number;
  duration_ms?: number;
  micros?: number;
  correction?: boolean;
  correction_attempt?: number;
  normalized?: boolean;
  unsent?: boolean;
  category?: "format" | "contract" | "source_size" | "context" | "code";
  resize?: boolean;
  validation?: boolean;
  repair_strategy?: string;
  problem?: string;
  guidance?: string;
  inspectable?: boolean;
};
export type Insight = {
  stage: string;
  finding: string;
  recommendation: string;
  decision: string;
};
export type Snapshot = {
  insights?: Insight[];
  discovery?: boolean;
  cursor: number;
  run?: string;
  state: string;
  active: boolean;
  fixture?: boolean;
  transitions: Handoff[];
  versions: number;
  note?: string;
  brief?: { intent: string; assumptions?: string[]; examples: unknown[] };
  model?: string;
  calls: number;
  call_limit: number;
  repair_limit: number;
  corrections: number;
  source_limit: number;
  size_retries: number;
  correction_limit: number;
  checks: number;
  maximum: number;
  run_spent: number;
  held: number;
  available: number;
  seconds_left: number;
  elapsed_ms: number;
  verified?: { revision: number };
};
export const nameOf = (id: string) =>
  id === "worker" ? "Local checks" : labels[ids.indexOf(id)] || id;

export function projection(
  raw: Snapshot,
  previous?: Snapshot,
): Snapshot | undefined {
  if (
    !Number.isSafeInteger(raw.cursor) ||
    raw.cursor <= (previous?.cursor ?? 0)
  )
    return previous;
  const events = new Map<number, Handoff>();
  for (const e of raw.transitions ?? []) {
    if (!Number.isSafeInteger(e.sequence) || e.sequence < 1 || e.sequence > 17)
      return;
    const existing = events.get(e.sequence);
    if (
      existing &&
      (existing.stage !== e.stage ||
        existing.revision !== e.revision ||
        !!existing.resize !== !!e.resize ||
        !!existing.correction !== !!e.correction)
    )
      return;
    events.set(e.sequence, e);
  }
  const transitions = Array.from(events.values()).sort(
    (a, b) => a.sequence - b.sequence,
  );
  if (transitions.some((t, i) => t.sequence !== i + 1)) return;
  if (
    raw.run &&
    raw.run === previous?.run &&
    previous.transitions.some(
      (old, i) =>
        transitions[i]?.stage !== old.stage ||
        transitions[i]?.revision !== old.revision ||
        !!transitions[i]?.resize !== !!old.resize ||
        !!transitions[i]?.correction !== !!old.correction,
    )
  )
    return;
  return { ...raw, transitions };
}
// Share the replay geometry without importing simulated state or checkpoints as evidence.
const layout = geometry(1000, -1, 0);
const worker = { x: layout.pose(0).x, y: 332 };
const paths: Record<string, string> = {
  "intake/market": "M182 83 H188 Q197 83 197 74 V39 Q197 30 206 30 H215",
  "market/research": "M300 52 V61",
  "research/feasibility": "M300 105 V114",
  "feasibility/frontend": "M300 158 V176",
  "intake/frontend":
    "M99 105 V161 Q99 174 112 174 H185 Q198 174 198 187 V190 Q198 198 206 198 H215",
  "frontend/worker":
    "M216 206 H206 Q196 206 196 216 V276 Q196 287 185 287 H111 Q99 287 99 299 V309",
  "worker/frontend":
    "M130 309 V305 Q130 298 137 298 H197 Q206 298 206 289 V222 Q206 215 214 215 H215",
  "worker/automation": "M182 332 H215",
  "automation/review": "M300 354 V369",
  "review/frontend":
    "M383 392 H393 Q405 392 405 380 V210 Q405 198 393 198 H384",
};
const position = (id: string) =>
  id === "worker" ? worker : layout.pose(ids.indexOf(id));
const palette = (id: string) => vivid.teams.find((t) => t.roles.includes(id));
export function WorkflowCanvas({
  events,
  active,
  selected,
  select,
  describe,
  usd,
  stopped,
}: {
  events: Handoff[];
  active: boolean;
  selected: string;
  select: (id: string) => void;
  describe: (role: string, revision: number) => string;
  usd: (n: number) => string;
  stopped: boolean;
}) {
  const [zoom, setZoom] = useState(100);
  const [tip, setTip] = useState<{ id: string; el: HTMLElement }>();
  const tooltip = useId();
  useEffect(() => {
    if (!tip) return;
    const close = () => setTip(undefined);
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") close();
    };
    // Keyboard focus can scroll the map into view after the focus event.
    const scroll = () => {
      const rect = tip.el.getBoundingClientRect();
      if (
        tip.el === document.activeElement &&
        rect.bottom > 0 &&
        rect.top < window.innerHeight &&
        rect.left < window.innerWidth &&
        rect.right > 0
      )
        setTip((current) => current && { ...current });
      else close();
    };
    window.addEventListener("keydown", key);
    window.addEventListener("resize", close);
    window.addEventListener("scroll", scroll, true);
    return () => {
      window.removeEventListener("keydown", key);
      window.removeEventListener("resize", close);
      window.removeEventListener("scroll", scroll, true);
    };
  }, [tip]);
  const last = events.at(-1);
  const current = active ? last?.stage : undefined;
  const edges = new Map<string, { path: string; sequence: number }>();
  events.slice(1).forEach((e, i) => {
    const a = events[i].stage,
      b = e.stage;
    const key = a + "/" + b;
    if (paths[key]) edges.set(key, { path: paths[key], sequence: e.sequence });
  });
  function info(id: string) {
    const turns = events.filter((e) => e.stage === id);
    const e = turns.at(-1);
    const previous = e?.correction || e?.resize ? turns.at(-2) : undefined;
    const guidance = e?.guidance ?? previous?.guidance;
    if (e?.unsent)
      return { turns, e, guidance, state: "Not sent", tone: "error" };
    if (e?.problem === "candidate_size")
      return { turns, e, guidance, state: "Source too large", tone: "error" };
    if (id === current && e?.resize && !e.problem)
      return { turns, e, guidance, state: "Shortening code", tone: "retry" };
    if (e?.validation)
      return { turns, e, guidance, state: "Code rejected", tone: "error" };
    const prior = e && events[e.sequence - 2];
    if (id === current && id === "frontend" && prior?.validation && !e?.problem)
      return {
        turns,
        e,
        guidance: prior.guidance,
        state: "Repairing code",
        tone: "retry",
      };
    if (id === "worker" && turns.some((t) => t.validation)) {
      if (id === current)
        return { turns, e, guidance, state: "Rechecking", tone: "retry" };
      if (e && events[e.sequence]?.stage === "automation")
        return { turns, e, guidance, state: "Revalidated", tone: "recovered" };
    }
    if (id === current)
      return {
        turns,
        e,
        guidance,
        state:
          e?.correction_attempt === 2
            ? "Final correction"
            : e?.correction || e?.guidance
              ? "Correcting reply"
              : "Working",
        tone: e?.correction || e?.guidance ? "retry" : undefined,
      };
    if (e?.problem)
      return {
        turns,
        e,
        guidance,
        state: e.guidance ? "Reply rejected" : "Request issue",
        tone: "error",
      };
    if (stopped && e && e === last)
      return { turns, e, guidance, state: "Stopped", tone: "error" };
    if (e?.correction || e?.resize)
      return { turns, e, guidance, state: "Recovered", tone: "recovered" };
    const state = e?.revision
      ? "Revision " + e.revision
      : e
        ? id === "intake"
          ? "Brief ready"
          : "Findings ready"
        : id === "worker"
          ? "Local tool"
          : "Idle";
    return { turns, e, state, guidance, tone: undefined };
  }
  const item = tip && info(tip.id);
  const box = tip?.el.getBoundingClientRect();
  function node(id: string) {
    const { x, y } = position(id);
    const { state, e, tone } = info(id);
    const gate = ids.indexOf(id) - 20;
    const style = {
      left: (x - layout.w / 2) / 10 + "%",
      top: ((y - 22) / 624) * 100 + "%",
      "--team": palette(id)?.color || "#485776",
    } as React.CSSProperties;
    if (gate >= 0)
      return (
        <div key={id} className="wf-gate" style={style} data-checkpoint={id}>
          {gates[gate][0]}
          <small>Outside sandbox</small>
        </div>
      );
    const show = (e: React.SyntheticEvent<HTMLButtonElement>) =>
      setTip({ id, el: e.currentTarget });
    const hide = () => setTip((t) => (t?.id === id ? undefined : t));
    return (
      <button
        type="button"
        key={id}
        className="wf-node"
        style={style}
        data-agent={id === "worker" ? undefined : id}
        data-stage={id}
        data-current={id === current}
        data-used={!!e}
        data-outcome={tone}
        aria-pressed={selected === id}
        aria-describedby={tip?.id === id ? tooltip : undefined}
        onPointerEnter={(event) => {
          if (event.pointerType !== "touch") show(event);
        }}
        onPointerLeave={hide}
        onFocus={show}
        onBlur={hide}
        onClick={() => {
          select(id);
          hide();
        }}
      >
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <path
            d={
              tone === "error"
                ? "M12 3L22 21H2Z M12 9V14 M12 17V18"
                : tone === "recovered"
                  ? "M4 12L10 18L20 6"
                  : id === "worker"
                    ? "M3 4H21V20H3Z M7 9L10 12L7 15 M12 15H17"
                    : icon(ids.indexOf(id))
            }
          />
        </svg>
        <span>
          {nameOf(id)}
          <small>{state}</small>
        </span>
      </button>
    );
  }
  return (
    <>
      <div className="wf-mapbar">
        <h2>Agent map</h2>
        <div className="wf-teams">
          {vivid.teams.map((t) => (
            <span key={t.key}>
              <i style={{ background: t.color }} />
              {t.label}
            </span>
          ))}
        </div>
        <div className="actions">
          <button
            aria-label="Zoom out"
            disabled={zoom <= 80}
            onClick={() => setZoom(zoom - 10)}
          >
            −
          </button>
          <button aria-label="Reset zoom" onClick={() => setZoom(100)}>
            {zoom}%
          </button>
          <button
            aria-label="Zoom in"
            disabled={zoom >= 150}
            onClick={() => setZoom(zoom + 10)}
          >
            +
          </button>
        </div>
      </div>
      <p className="wf-guide">
        Hover or focus for details. Select a node to inspect it below. Dotted
        paths show the reference workflow. Solid arrows show this run.
      </p>
      <div
        className="wf-scroll"
        role="region"
        aria-label="Agent map"
        tabIndex={0}
      >
        <div
          className="wf-map"
          style={{ width: zoom + "%", minWidth: 9.6 * zoom }}
        >
          <svg className="wf-tracks" viewBox="0 0 1000 624" aria-hidden="true">
            <defs>
              {["#46546b", vivid.colors.handoff, "#9aa8bc"].map((color, i) => (
                <marker
                  key={color}
                  id={"wf-tip" + i}
                  viewBox="0 0 10 10"
                  refX="9"
                  refY="5"
                  markerWidth="5"
                  markerHeight="5"
                  orient="auto"
                >
                  <path d="M0 0L10 5L0 10Z" fill={color} />
                </marker>
              ))}
            </defs>
            {layout.lines.map(({ from, to, d }) => (
              <path
                key={from + to}
                d={d}
                stroke={
                  tip && (tip.id === from || tip.id === to)
                    ? "#64718a"
                    : "#b6c0cf"
                }
                strokeWidth={1.45}
                fill="none"
                strokeDasharray="3 4"
                markerEnd="url(#wf-tip2)"
              />
            ))}
            {[...edges].map(([key, { path, sequence }]) => {
              const recent = active && sequence === events.length;
              return (
                path && (
                  <g key={sequence} data-handoff={key}>
                    <path d={path} fill="none" stroke="white" strokeWidth={7} />
                    <path
                      d={path}
                      fill="none"
                      stroke={recent ? vivid.colors.handoff : "#46546b"}
                      strokeWidth={recent ? 3 : 2.2}
                      markerEnd={"url(#wf-tip" + Number(recent) + ")"}
                    />
                    {recent && (
                      <path
                        className="wf-move"
                        d={path}
                        fill="none"
                        stroke="white"
                        strokeWidth="1.7"
                        strokeDasharray="4 13"
                      />
                    )}
                  </g>
                )
              );
            })}
          </svg>
          {ids.map(node)}
          {node("worker")}
        </div>
      </div>
      {tip && box && item && (
        <div
          role="tooltip"
          className="wf-tip"
          id={tooltip}
          style={{
            left: Math.max(
              10,
              Math.min(window.innerWidth - 310, box.x + box.width / 2 - 150),
            ),
            ...(box.bottom + 210 < window.innerHeight
              ? { top: box.bottom + 8 }
              : { bottom: window.innerHeight - box.top + 8 }),
            borderTopColor: palette(tip.id)?.color || "#485776",
          }}
        >
          <strong>
            {nameOf(tip.id)} · {item.state}
          </strong>
          <p>
            {item.guidance
              ? (item.tone === "recovered" ? "Resolved · " : "") + item.guidance
              : describe(tip.id, item.e?.revision ?? 0)}
          </p>
          {item.e && (
            <small>
              Step {item.e.sequence}
              {item.e.revision ? " · Revision " + item.e.revision : ""} ·{" "}
              {item.turns.length} {item.turns.length === 1 ? "turn" : "turns"}
              {tip.id !== "worker" &&
                item.turns.some((t) => t.micros != null) &&
                " · " +
                  usd(item.turns.reduce((n, t) => n + (t.micros ?? 0), 0)) +
                  " recorded"}
              {tip.id !== "worker" &&
                item.e.micros == null &&
                (current === tip.id
                  ? " · Usage pending"
                  : " · Usage unavailable")}
              {item.e.duration_ms != null
                ? " · " + (item.e.duration_ms / 1000).toFixed(2) + "s"
                : ""}
              {item.e.problem ? " · " + item.e.problem : ""}
            </small>
          )}
        </div>
      )}
    </>
  );
}

// Positions describe dependencies only. Live receipts and host artifacts supply all state.
const buildSteps: [string, number, number][] = [
  ["intake", 0, 0],
  ["market", 1, 0],
  ["research", 2, 0],
  ["feasibility", 3, 0],
  ["product", 4, 0],
  ["design", 4, 1],
  ["contract", 3, 1],
  ["frontend", 2, 1],
  ["backend", 2, 2],
  ["integration", 1, 1],
  ["local_checks", 0, 1],
  ["automation", 0, 2],
  ["review", 0, 3],
  ["host_verdict", 1, 3],
];
const hostLabels: Record<string, string> = {
  integration: "Local join",
  contract: "Build contract",
  local_checks: "Local checks",
  host_verdict: "Host verdict",
};
const inactive = ids
  .slice(0, 20)
  .filter((id) => !buildSteps.some(([k]) => k === id));
export function BuildMap({
  focus,
  state,
  inspect,
  select,
  task,
  repair,
  parallel,
}: {
  focus: string;
  state: (id: string) => string;
  inspect: (id: string) => void;
  select: (id: string) => void;
  task: string;
  repair?: string;
  parallel: boolean;
}) {
  const [zoom, scale] = useState(100);
  const marker = useId().replaceAll(":", "");
  const pos = (id: string) => buildSteps.find(([key]) => key === id)!;
  const edges = buildSteps.slice(1).flatMap(([id], i) =>
    id === "backend"
      ? [["contract", id]]
      : id === "integration"
        ? [
            ["frontend", id],
            ["backend", id],
          ]
        : [[buildSteps[i][0], id]],
  );
  if (repair) edges.push(["host_verdict", repair]);
  function route(from: string, to: string) {
    const [, a, b] = pos(from),
      [, c, d] = pos(to);
    const x = 96 + 200 * a,
      y = 36 + 84 * b,
      X = 96 + 200 * c,
      Y = 36 + 84 * d;
    if (from === "host_verdict")
      return to === "backend"
        ? "M 372 288 H496 V235"
        : "M 372 288 H596 V162 H496 V151";
    if (a === c) return `M` + x + " " + (y + 27) + " V" + (Y - 30);
    const dir = Math.sign(c - a);
    return (
      "M" +
      (x + 76 * dir) +
      " " +
      y +
      " h" +
      20 * dir +
      " V" +
      Y +
      " H" +
      (X - 79 * dir)
    );
  }
  const render = (id: string) => {
    const i = ids.indexOf(id),
      team = vivid.teams.find((t) => t.roles.includes(id));
    const label = hostLabels[id] ?? nameOf(id);
    const status = state(id);
    return (
      <button
        key={id}
        type="button"
        className="build-node"
        data-stage={id}
        data-agent={i >= 0 ? id : undefined}
        data-state={status}
        aria-pressed={focus === id}
        title={label + " · " + status}
        onPointerEnter={(e) => {
          if (e.pointerType !== "touch") inspect(id);
        }}
        onPointerLeave={() => inspect("")}
        onBlur={() => inspect("")}
        onFocus={() => inspect(id)}
        onClick={() => select(id)}
        style={{ "--team": team?.color ?? "#68768f" } as React.CSSProperties}
      >
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <path d={i >= 0 ? icon(i) : "M3 4H21V20H3Z M7 12L10 15L17 8"} />
        </svg>
        <span>
          {label}
          <small>{status}</small>
        </span>
      </button>
    );
  };
  return (
    <div className="build-map">
      <div className="build-controls">
        <h2>Agent map</h2>
        <strong>{task}</strong>
        <button
          disabled={zoom <= 70}
          aria-label="Zoom out"
          onClick={() => scale(zoom - 10)}
        >
          −
        </button>
        <button aria-label="Reset zoom" onClick={() => scale(100)}>
          {zoom}%
        </button>
        <button
          disabled={zoom >= 150}
          aria-label="Zoom in"
          onClick={() => scale(zoom + 10)}
        >
          +
        </button>
      </div>
      <div
        className="build-scroll"
        role="region"
        aria-label="App workflow"
        tabIndex={0}
      >
        <div className="build-track" style={{ zoom: zoom / 100 }}>
          <svg width="992" height="324" aria-hidden="true">
            <defs>
              <marker
                id={marker}
                markerWidth="6"
                markerHeight="6"
                refX="5"
                refY="3"
                orient="auto"
              >
                <path fill="#68768f" d="M0 0L6 3L0 6Z" />
              </marker>
            </defs>
            {edges.map(([a, b]) => {
              const active = [
                "In progress",
                "Preparing",
                "Error",
                "Your decision",
                "Complete",
              ].includes(state(b));
              return (
                <path
                  key={a + b}
                  d={route(a, b)}
                  markerEnd={"url(#" + marker + ")"}
                  className={active ? "traversed" : ""}
                  data-handoff={active ? a + "/" + b : undefined}
                  data-live={
                    active && ["In progress", "Preparing"].includes(state(b))
                  }
                />
              );
            })}
          </svg>
          {buildSteps.map(([id, x, y]) => (
            <div
              className="build-slot"
              key={id}
              style={{ left: 20 + x * 200, top: 9 + y * 84 }}
            >
              {render(id)}
            </div>
          ))}
          <div className="build-caption">
            <strong>
              {hostLabels[focus] ?? nameOf(focus)} · {state(focus)}
            </strong>
            <p>
              {parallel
                ? "Client generation overlaps the backend request."
                : hostLabels[focus] || focus === "integration"
                  ? "Local operation · no model call"
                  : inactive.includes(focus)
                    ? "Outside the local build team."
                    : "Agent task · select to inspect the latest evidence."}
            </p>
          </div>
        </div>
      </div>
      <details open>
        <summary>{inactive.length} idle specialists</summary>
        <div className="idle-roles">{inactive.map(render)}</div>
      </details>
    </div>
  );
}
