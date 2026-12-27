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
  observation?: string;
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
  if (work.restored || work.accepted?.tree === tree) return null;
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

export type TrialSnapshot = {
  digest: string;
  revision: number;
  tree: string;
  output: string;
  inputs: string[];
};
export function TrialChanges({
  work,
  act,
}: {
  work: TrialWork;
  act: TrialAction;
}) {
  const a = work.accepted,
    p = work.preview,
    change = work.change;
  const [request, write] = useState(""),
    [example, enter] = useState(""),
    [expected, predict] = useState(""),
    [consent, approve] = useState(false),
    [loss, review] = useState(false);
  const ready =
    p?.observation &&
    Date.now() < p.until * 1000 &&
    !p.pending &&
    p.output &&
    p.tree !== a?.tree &&
    (!change || p.inputs.at(-1) === change.example);
  if (!a && !ready) return null;
  return (
    <section className="trial-source">
      {a && (
        <>
          <h3>
            {work.restored
              ? "Original restored"
              : work.previous
                ? "Accepted revision"
                : "Accepted original"}
          </h3>
          <p>
            Version {a.tree.slice(0, 12)} · Data revision {a.revision}
          </p>
          <p>
            {a.inputs.at(-1)} → <output>{a.output}</output>
          </p>
          {work.previous && !work.restored && (
            <>
              <h4>Before the change</h4>
              <p>
                {work.previous.inputs.at(-1)} →{" "}
                <output>{work.previous.output}</output>
              </p>
            </>
          )}
        </>
      )}
      {ready && (
        <button
          className="primary"
          onClick={() =>
            act("accept_version", {
              lease: p.lease,
              tree: p.tree,
              revision: p.revision,
              observation: p.observation,
            })
          }
        >
          Accept this version
        </button>
      )}
      {a && !p && !change && (
        <>
          <h4>What should change?</h4>
          <label>
            Describe one new rule
            <input
              value={request}
              maxLength={100}
              onChange={(e) => write(e.target.value)}
            />
          </label>
          <label>
            New fictional input
            <input
              value={example}
              maxLength={100}
              onChange={(e) => enter(e.target.value)}
            />
          </label>
          <label>
            Expected result
            <input
              value={expected}
              maxLength={100}
              onChange={(e) => predict(e.target.value)}
            />
          </label>
          <label>
            <input
              type="checkbox"
              checked={consent}
              onChange={(e) => approve(e.target.checked)}
            />{" "}
            I agree to share the request and example for local review and test a
            copy of this snapshot. No new services or device access.
          </label>
          <button
            disabled={
              !consent || !request.trim() || !example.trim() || !expected.trim()
            }
            onClick={() =>
              act("begin_change", {
                parent: a.tree,
                base: a.digest,
                request,
                example,
                expected,
                local_only: true,
                consent,
              })
            }
          >
            Request change
          </button>
        </>
      )}
      {a && change && !work.previous && (
        <p>
          Requested · {change.request}. After verification, try {change.example}{" "}
          and compare the result before accepting.
        </p>
      )}
      {work.restored && (
        <p>The newer result remains in the backup · {work.backup?.output}</p>
      )}
      {a &&
        work.previous &&
        !work.delivery &&
        !work.restored &&
        (!work.backup ? (
          <button onClick={() => act("backup_version", { snapshot: a.digest })}>
            Back up current version
          </button>
        ) : (
          <>
            <label>
              <input
                type="checkbox"
                checked={loss}
                onChange={(e) => review(e.target.checked)}
              />{" "}
              I reviewed the backup. Restoring replaces current data with the
              original snapshot and removes later edits from the active version.
            </label>
            <button
              disabled={!loss}
              onClick={() =>
                act("restore_previous", {
                  backup: work.backup?.digest,
                  revision: a.revision,
                  accept_loss: loss,
                })
              }
            >
              Restore original
            </button>
          </>
        ))}
    </section>
  );
}
