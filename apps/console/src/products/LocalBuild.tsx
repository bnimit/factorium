import { useEffect, useState } from "react";

export type BuildRecord = {
  state:
    | "queued"
    | "parallel"
    | "joining"
    | "preview"
    | "expired"
    | "failed"
    | "stopped";
  job: { id: string };
  lanes: Record<string, { passed: boolean }>;
  history: { stage: string; at: number }[];
  until: number;
  owner?: string;
  url?: string | null;
  seal?: string;
};
const messages = {
  queued:
    "Waiting for the local builder. Close any other active preview to free it.",
  parallel:
    "The two teams share one approved plan. Integration waits for both checks.",
  joining: "Both teams passed. Assembling the app and checking its database.",
  preview: "App running locally. Open it in a separate tab.",
  stopped: "Stopped. The previous preview is closed.",
  expired:
    "The build or preview lease expired. Build again for a fresh preview.",
  failed:
    "Build stopped. Check Docker and the offline dependencies before retrying.",
};
const events: Record<string, string> = {
  queued: "Build authorized",
  parallel: "Frontend and backend started",
  frontend: "Frontend tests passed",
  backend: "Service tests passed",
  joining: "Integration started",
  preview: "Database checks passed",
  failed: "Build failed",
  stopped: "Stopped",
  expired: "Expired",
};
export function LocalBuild({
  build: b,
  available,
  digest,
  act,
}: {
  build?: BuildRecord;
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
    b && ["queued", "parallel", "joining", "preview"].includes(b.state);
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
                {ready
                  ? "Passed"
                  : state === "joining"
                    ? "Checking…"
                    : state === "failed"
                      ? "Blocked"
                      : active
                        ? "Waiting for both teams"
                        : "Stopped"}
              </div>
              {state === "failed" && (
                <p role="alert">
                  Check with {b.owner}. No preview was released.
                </p>
              )}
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
                {b.seal && (
                  <p>
                    Assembly <code>{b.seal}</code>
                  </p>
                )}
              </details>
            </>
          )}
          <small>
            Uses offline Docker containers on this computer. No model calls. Use
            fictional entries. Stopping or expiry erases preview data.
          </small>
          {b && active ? (
            <button onClick={() => act("stop_local", { digest: b.job.id })}>
              {ready ? "Close preview" : "Stop build"}
            </button>
          ) : (
            <button
              className="primary"
              onClick={() => act("build_local", { digest })}
            >
              Build local app · $0
            </button>
          )}
        </>
      )}
    </section>
  );
}
