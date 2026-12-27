import { useState } from "react";
import vivid from "../../../design/vivid.json";
import { labels, ids, icon } from "./geometry";

export type Handoff = {
  sequence: number;
  stage: string;
  revision: number;
  elapsed_ms: number;
  duration_ms?: number;
  micros?: number;
};
export type Snapshot = {
  cursor: number;
  run?: string;
  state: string;
  active: boolean;
  fixture?: boolean;
  transitions: Handoff[];
  versions: number;
  note?: string;
  brief?: { intent: string; examples: unknown[] };
  model?: string;
  calls: number;
  call_limit: number;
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
  id === "worker" ? "Docker checks" : labels[ids.indexOf(id)] || id;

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
      (existing.stage !== e.stage || existing.revision !== e.revision)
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
        transitions[i]?.revision !== old.revision,
    )
  )
    return;
  return { ...raw, transitions };
}
const paths: Record<string, string> = {
  "intake/frontend":
    "M180 79 H194 Q202 79 202 87 V110 Q202 118 210 118 H492 Q500 118 500 126 V132",
  "frontend/worker":
    "M580 157 H582 Q590 157 590 165 V377 Q590 385 582 385 H580",
  "worker/automation": "M580 393 H598 Q606 393 606 385 V87 Q606 79 614 79 H620",
  "automation/review":
    "M780 79 H792 Q800 79 800 87 V343 Q800 351 792 351 H538 Q530 351 530 343 V338",
  "review/frontend":
    "M420 313 H408 Q400 313 400 305 V165 Q400 157 408 157 H420",
};
export function WorkflowCanvas({
  events,
  active,
  selected,
  select,
}: {
  events: Handoff[];
  active: boolean;
  selected: string;
  select: (id: string) => void;
}) {
  const [zoom, setZoom] = useState(100);
  const current = active ? events.at(-1)?.stage : undefined;
  const edges = new Map<string, number>();
  events
    .slice(1)
    .forEach((e, i) => edges.set(events[i].stage + "/" + e.stage, e.sequence));
  function node(id: string, x: number, y: number, color: string) {
    const history = events.filter((e) => e.stage === id);
    const last = history.at(-1);
    const state =
      id === current
        ? "Working"
        : last
          ? last.revision
            ? "Revision " + last.revision
            : "Intake recorded"
          : id === "worker"
            ? "Local tool"
            : "Idle";
    return (
      <button
        type="button"
        key={id}
        className="wf-node"
        data-agent={id === "worker" ? undefined : id}
        data-stage={id}
        data-current={id === current}
        data-used={!!last}
        aria-pressed={selected === id}
        onClick={() => select(id)}
        style={
          {
            left: x / 10 + "%",
            top: (y / 430) * 100 + "%",
            "--team": color,
          } as React.CSSProperties
        }
      >
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <path
            d={
              id === "worker"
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
        <div className="actions">
          <button
            type="button"
            aria-label="Zoom out"
            disabled={zoom <= 80}
            onClick={() => setZoom(zoom - 10)}
          >
            −
          </button>
          <button
            type="button"
            aria-label="Reset zoom"
            onClick={() => setZoom(100)}
          >
            {zoom}%
          </button>
          <button
            type="button"
            aria-label="Zoom in"
            disabled={zoom >= 150}
            onClick={() => setZoom(zoom + 10)}
          >
            +
          </button>
        </div>
      </div>
      <div
        className="wf-scroll"
        role="region"
        aria-label="Agent map"
        tabIndex={0}
      >
        <div
          className="wf-map"
          style={{ width: zoom + "%", minWidth: 9.4 * zoom }}
        >
          <svg className="wf-tracks" viewBox="0 0 1000 430" aria-hidden="true">
            <defs>
              {["#737f92", vivid.colors.handoff].map((color, i) => (
                <marker
                  key={color}
                  id={"wf-tip" + i}
                  viewBox="0 0 10 10"
                  refX="9"
                  refY="5"
                  markerWidth="6"
                  markerHeight="6"
                  orient="auto"
                >
                  <path d="M0 0L10 5L0 10Z" fill={color} />
                </marker>
              ))}
            </defs>
            {[...edges].map(([edge, sequence]) => {
              const recent = active && sequence === events.length;
              return (
                paths[edge] && (
                  <g key={sequence}>
                    <path
                      d={paths[edge]}
                      fill="none"
                      stroke={recent ? vivid.colors.handoff : "#737f92"}
                      strokeWidth={recent ? 3 : 1.7}
                      markerEnd={"url(#wf-tip" + Number(recent) + ")"}
                    />
                    {recent && (
                      <path
                        className="wf-move"
                        d={paths[edge]}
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
          {vivid.teams.map((team, col) => (
            <div key={team.key}>
              <div
                className="wf-lane"
                style={{ borderColor: team.color, left: 2 + 20 * col + "%" }}
              >
                {team.label}
              </div>
              {team.roles.map((id, i) =>
                node(id, 20 + 200 * col, 54 + 78 * i, team.color),
              )}
            </div>
          ))}
          {node("worker", 420, 364, "#485776")}
        </div>
      </div>
    </>
  );
}
