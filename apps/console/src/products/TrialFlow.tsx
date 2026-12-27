import { useState, useEffect } from "react";
import catalog from "../../../../config/agents.json";
import vivid from "../../../../design/vivid.json";
import type { TrialWork } from "./WorkPlan";
import type { TrialAction } from "./Evidence";

export type Lease = {
  lease: string;
  tree: string;
  until: number;
  revision: number;
  inputs: string[];
  pending: boolean;
  output?: string;
};

export function TrialPreview({
  work,
  act,
}: {
  work: TrialWork;
  act: TrialAction;
}) {
  const p = work.preview;
  const [value, set] = useState("");
  const [expired, expire] = useState("");
  useEffect(() => {
    if (!p) return;
    const timer = setTimeout(
      () => expire(p.lease),
      Math.max(0, p.until * 1000 - Date.now()),
    );
    return () => clearTimeout(timer);
  }, [p]);
  if (
    work.verdict?.outcome !== "pass" ||
    (work.change && work.versions?.length !== 2)
  )
    return null;
  const tree = work.verdict.target.tree;
  if (!p)
    return (
      <button onClick={() => act("open_preview", { tree })}>
        Open private preview
      </button>
    );
  if (expired === p.lease || Date.now() >= p.until * 1000)
    return <p role="alert">Preview expired. Refresh before opening another.</p>;
  return (
    <section className="trial-source">
      <h3>Verified preview</h3>
      <p>Offline exercise · Private · Never deployed</p>
      <small>
        Version {tree.slice(0, 12)} · Data revision {p.revision} · Expires{" "}
        {new Date(p.until * 1000).toLocaleTimeString()}
      </small>
      {p.output && (
        <p>
          {p.inputs.at(-1)} → <output>{p.output}</output>
        </p>
      )}
      {p.pending ? (
        <p role="status">
          Waiting for the isolated preview worker. Close to cancel.
        </p>
      ) : (
        p.inputs.length < 8 && (
          <>
            <label>
              Try a fictional input
              <input
                maxLength={256}
                value={value}
                onChange={(e) => set(e.target.value)}
              />
            </label>
            <button
              disabled={!value.trim()}
              onClick={() => act("try_input", { lease: p.lease, value })}
            >
              Try input
            </button>
          </>
        )
      )}
      <button onClick={() => act("close_preview", { lease: p.lease })}>
        Close preview
      </button>
    </section>
  );
}

export function TrialFlow({ work }: { work: TrialWork }) {
  const [zoom, scale] = useState(100),
    [selected, pick] = useState("intake");
  const roles = catalog.agents;
  const stages = work.graph.stages;
  const completed = work.receipts.map(({ stage }) => stage);
  const recorded = stages.filter(([name]) => completed.includes(name));
  const next = stages[recorded.length];
  const progress = (id: string) =>
    recorded
      .filter(([, role]) => role === id)
      .map(([name]) => name)
      .concat(
        id === "backend" || id === "frontend"
          ? recorded
              .filter(([name]) => name === "code" || name === "change")
              .map(([name]) => name + " patch")
          : [],
      );
  const current = roles.find((r) => r.id === selected)!;
  return (
    <section aria-label="Trial agents">
      <h3>Agent handoffs</h3>
      <p>
        {recorded.length} / {stages.length} recorded ·{" "}
        {next
          ? "Next stage · " + next[0].replaceAll("_", " ")
          : "Stages recorded"}
      </p>
      <div>
        <button
          aria-label="Zoom out"
          disabled={zoom === 75}
          onClick={() => scale(zoom - 25)}
        >
          −
        </button>{" "}
        {zoom}%{" "}
        <button
          aria-label="Zoom in"
          disabled={zoom === 175}
          onClick={() => scale(zoom + 25)}
        >
          +
        </button>
      </div>
      <div className="trial-scroll">
        <div
          className="trial-teams"
          style={{ width: zoom + "%", fontSize: zoom + "%" }}
        >
          {vivid.teams.map((team) => (
            <div
              key={team.key}
              style={{ borderTop: "5px solid " + team.color }}
            >
              <strong>{team.label}</strong>
              {team.roles.map((id) => (
                <button
                  key={id}
                  aria-pressed={selected === id}
                  onClick={() => pick(id)}
                >
                  {roles.find((r) => r.id === id)?.name}
                  <small>{progress(id).length + " recorded"}</small>
                </button>
              ))}
            </div>
          ))}
        </div>
      </div>
      <p role="status">
        {current.name} · {progress(selected).join(" · ") || "No work recorded"}
      </p>
      {recorded.length > 0 && (
        <p className="trial-chain">
          {recorded
            .map(([stage, id]) =>
              stage === "code" || stage === "change"
                ? "backend + frontend → " + id
                : id,
            )
            .join(" → ")}
        </p>
      )}
    </section>
  );
}
