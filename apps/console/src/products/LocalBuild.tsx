import { useEffect, useState } from "react";

import { LocalChanges, type LocalVersion } from "./Changes";
type Finding = {
  digest: string;
  file: string;
  owner: string;
  cause: string;
  steps: string;
  goal: string;
  at: [number, string] | [];
  before?: string;
  after?: string;
};
export type BuildRecord = {
  state:
    | "queued"
    | "parallel"
    | "joining"
    | "checking"
    | "reviewing"
    | "repair"
    | "blocked"
    | "verified"
    | "preview"
    | "expired"
    | "failed"
    | "stopped";
  bound?: boolean;
  count?: number;
  data?: string;
  job: {
    operation?: string;
    id: string;
    quality: { limits: Record<string, number> };
  };
  lanes: Record<string, { passed: boolean }>;
  history: { stage: string; at: number }[];
  until: number;
  owner?: string;
  finding?: Finding;
  repairs: Finding[];
  qa?: { metrics: Record<string, number>; frames: unknown[]; failure: string };
  critique?: { checks: Record<string, [boolean, string]> };
  url?: string | null;
  seal?: string;
};
const messages = {
  queued:
    "Waiting for the local builder. Close any other active preview to free it.",
  parallel:
    "The two teams share one approved plan. Integration waits for both checks.",
  joining: "Both teams passed. Assembling the app and checking its database.",
  checking:
    "QA is testing saves, errors, keyboard controls and screen sizes in Chrome.",
  reviewing:
    "QA passed. The independent offline reviewer is comparing the app with the approved design and code.",
  verified: "Review passed. Preparing a private preview.",
  repair:
    "A correction is ready for your approval. The affected version stays private.",
  blocked: "Review stopped. Resolve the finding before trying another version.",
  preview: "Verified local preview. Try it before accepting this version.",
  stopped: "Stopped. The previous preview is closed.",
  expired:
    "The build or preview lease expired. Build again for a fresh preview.",
  failed:
    "Build stopped. Check Docker and the offline dependencies before retrying.",
};
function describeFinding(f: Finding) {
  const causes: Record<string, string> = {
    clip: f.after
      ? "The save button is clipped"
      : "Part of the screen is cut off",
    focus: "Keyboard focus is missing",
    aggregate: "The displayed total is incorrect",
    save: "Saving failed",
    storage: "The saved data did not match the entry",
    budget: "The app exceeded a performance limit",
    review: "The reviewer could not confirm the result",
    render: "The screen did not match the approved design",
    motion: "The app ignored reduced motion",
    contrast: "The screen failed the contrast check",
  };
  return causes[f.cause] ?? "A check failed";
}
const events: Record<string, string> = {
  queued: "Build authorized",
  parallel: "Frontend and backend started",
  frontend: "Frontend tests passed",
  backend: "Service tests passed",
  joining: "Integration started",
  checking: "Database checks passed · QA started",
  reviewing: "QA passed · review started",
  verified: "Independent offline review passed",
  repair: "Finding sent to the file owner",
  correction: "Correction approved · rerunning the build",
  blocked: "Review blocked",
  preview: "Verified preview opened",
  failed: "Build failed",
  stopped: "Stopped",
  expired: "Expired",
};
export function LocalBuild({
  build: b,
  accepted,
  recovery,
  delivery,
  path,
  available,
  digest,
  act,
}: {
  build?: BuildRecord;
  accepted?: LocalVersion;
  recovery?: LocalVersion;
  delivery?: string;
  path: string;
  available: boolean;
  digest: string;
  act: (name: string, payload: object) => void;
}) {
  const [now, tick] = useState(Date.now);
  useEffect(() => {
    if (!b) return;
    const t = setInterval(() => tick(Date.now()), 1000);
    return () => clearInterval(t);
  }, [b]);
  const remaining = Math.max(0, Math.ceil((b?.until ?? 0) - now / 1000));
  const leased =
    b &&
    [
      "queued",
      "parallel",
      "joining",
      "checking",
      "reviewing",
      "verified",
      "preview",
    ].includes(b.state);
  const state = leased && !remaining ? "expired" : b?.state;
  const active = leased && remaining > 0;
  const ready = state === "preview";
  return (
    <section className="local-build" aria-label="Local app build">
      <h3>{b ? "Local app build" : "Handoff ready"}</h3>
      {!available ? (
        <p>
          Start the local creator demo with{" "}
          <code>./tools/local-app studio</code> to enable builds. Use a fresh
          note in that demo.
        </p>
      ) : (
        <>
          <p>
            <b>Offline rehearsal · $0</b> · {b?.repairs.length ?? 0} of 2
            corrections used
          </p>
          {accepted && (
            <p role="status">
              Accepted version · {accepted.seal.slice(0, 12)} · Saved for this
              studio session.
            </p>
          )}
          <p role="status">
            {state
              ? messages[state]
              : "Build the approved layout, API and database from signed offline examples."}
          </p>
          {b && (
            <>
              <div className="build-fork">
                {["frontend", "backend"].map((role) => (
                  <div key={role}>
                    <b>
                      {role === "frontend" ? "Frontend" : "Backend + database"}
                    </b>
                    <span>
                      {state === "failed" && role === b.owner
                        ? "Failed"
                        : b.lanes[role]?.passed
                          ? "Passed"
                          : state === "parallel"
                            ? "Checking…"
                            : state === "queued"
                              ? "Queued"
                              : "Stopped"}
                    </span>
                  </div>
                ))}
              </div>
              <div className="build-join">
                <b>Integration</b> ·{" "}
                {b.seal
                  ? "Passed"
                  : state === "joining"
                    ? "Checking…"
                    : state === "failed"
                      ? "Blocked"
                      : active
                        ? "Waiting for both teams"
                        : "Stopped"}
              </div>
              {b.qa && (
                <details>
                  <summary>
                    QA and review · {b.qa.frames.length} of 21 screen
                    comparisons
                  </summary>
                  <ul>
                    {Object.entries(b.qa.metrics).map(([key, value]) => (
                      <li key={key}>
                        {key.replaceAll("_", " ")} · {value.toLocaleString()} /{" "}
                        {b.job.quality.limits[key].toLocaleString()}
                        {value > b.job.quality.limits[key] && (
                          <b> · Over limit</b>
                        )}
                      </li>
                    ))}
                  </ul>
                  {b.critique && (
                    <ul>
                      {Object.entries(b.critique.checks).map(
                        ([key, result]) => (
                          <li key={key}>
                            {key} · {result[0] ? "Passed" : "Needs review"}
                          </li>
                        ),
                      )}
                    </ul>
                  )}
                </details>
              )}
              {b.finding && (
                <aside role="alert" className="local-finding">
                  <b>{describeFinding(b.finding)}</b>
                  <p>{b.finding.steps}</p>
                  <p>
                    {b.finding.owner === "frontend"
                      ? "Frontend"
                      : b.finding.owner === "backend"
                        ? "Backend"
                        : "Review"}{" "}
                    · {b.finding.goal}
                    {b.finding.file && (
                      <>
                        {" "}
                        · <code>{b.finding.file}</code>
                      </>
                    )}
                  </p>
                  {!!b.finding.at.length && (
                    <p>
                      {b.finding.at[0]} px · {b.finding.at[1]}
                    </p>
                  )}
                  {state === "repair" ? (
                    <>
                      <p>
                        Restore the affected file from the signed example and
                        repeat both builds, QA and review.
                      </p>
                      <button
                        className="primary"
                        onClick={() =>
                          act("approve_correction", {
                            digest: b.finding!.digest,
                          })
                        }
                      >
                        Approve correction · $0
                      </button>
                    </>
                  ) : (
                    <p>
                      {b.repairs.length >= 2
                        ? "Both corrections have been used."
                        : "No approved correction matches this result."}{" "}
                      Keep the earlier version and request a new review.
                    </p>
                  )}
                </aside>
              )}
              {state === "failed" && (
                <p role="alert">
                  Check with {b.owner}. No preview was released.
                </p>
              )}
              {ready && <p>{b.count} saved records</p>}
              {ready && b.url && (
                <>
                  <a
                    className="open-local"
                    target="_blank"
                    rel="noreferrer"
                    href={b.url}
                  >
                    Open app ↗
                  </a>
                  {!accepted && b.seal && (
                    <button
                      onClick={() => act("accept_local", { digest: b.seal })}
                    >
                      Accept this version
                    </button>
                  )}
                  <span>
                    {" "}
                    {Math.floor(remaining / 60)}m {remaining % 60}s left
                  </span>
                </>
              )}
              <details>
                <summary>Build history</summary>
                <ol>
                  {b.history.map((item, i) => (
                    <li key={i}>
                      {new Date(item.at * 1000).toLocaleTimeString()} ·{" "}
                      {events[item.stage]}
                    </li>
                  ))}
                </ol>
                {b.repairs.map((f) => (
                  <p key={f.digest}>
                    {describeFinding(f)} · {f.file} · {f.before?.slice(0, 10)} →{" "}
                    {f.after?.slice(0, 10)}
                  </p>
                ))}
                {b.seal && (
                  <p>
                    Assembly <code>{b.seal}</code>
                  </p>
                )}
              </details>
            </>
          )}
          {accepted && b && (!active || ready) && (
            <LocalChanges
              accepted={accepted}
              recovery={recovery}
              delivery={delivery}
              path={path}
              build={b}
              ready={ready}
              act={act}
            />
          )}
          <small>
            Uses offline Docker containers on this computer. No model calls. Use
            fictional entries. Accepted records last only in this demo. Closing
            a draft discards its edits.
          </small>
          {b && active ? (
            <button onClick={() => act("stop_local", { digest: b.job.id })}>
              {ready ? "Close preview" : "Stop build"}
            </button>
          ) : accepted || state === "repair" || state === "blocked" ? null : (
            <>
              <button
                className="primary"
                onClick={() => act("build_local", { digest })}
              >
                Build local app · $0
              </button>
              {(!b || b.repairs.length < 2) && (
                <details>
                  <summary>Try a repair exercise</summary>
                  <p>
                    Build a sample with a deliberately clipped button. QA will
                    stop the preview so you can review the proposed correction.
                  </p>
                  <button
                    onClick={() =>
                      act("build_local", { digest, exercise: "clip" })
                    }
                  >
                    Build with a clipped button · $0
                  </button>
                </details>
              )}
            </>
          )}
        </>
      )}
    </section>
  );
}
