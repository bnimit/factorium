import React from "react";

export type PersonalStatus = {
  state: "idle" | "building" | "ready" | "stopping";
  can_build: boolean;
  stage?: string;
  id?: string;
  url?: string;
  failure?: string;
  projects: { id: string; title: string; description: string }[];
};
type Props = {
  app: PersonalStatus;
  locked: boolean;
  api: <T>(body: object) => Promise<T>;
  work: (title: string, action: () => Promise<void>) => Promise<void>;
  refresh: () => Promise<void>;
};
export function PersonalApp({ app, locked, api, work, refresh }: Props) {
  const idle = app.state === "idle";
  const ready = app.state === "ready";
  function start(action: "personal_open" | "personal_stop", id: string) {
    void work(
      action === "personal_open" ? "Opening saved project" : "Closing preview",
      async () => {
        await api({ action, id });
        await refresh();
      },
    );
  }
  return (
    <div className="personal">
      <section>
        <h2>Earlier personal projects</h2>
        {app.failure && (
          <p role="alert">Preview failed during {app.failure}.</p>
        )}
        {idle ? (
          <p>
            New apps start in Build an app. Your original records stay in each
            project folder.
          </p>
        ) : (
          <>
            <p role="status">
              {ready
                ? "Ready · Private link expires after 15 minutes"
                : app.state === "stopping"
                  ? "Stopping app…"
                  : app.stage + "…"}
            </p>
            <div className="actions">
              {ready && !locked && app.url && (
                <a href={app.url} target="_blank" rel="noreferrer">
                  Open app ↗
                </a>
              )}
              <button
                disabled={locked || app.state === "stopping"}
                onClick={() => start("personal_stop", app.id!)}
              >
                Stop app
              </button>
            </div>
            <p>
              Closing this tab leaves the app running. Stop or disconnect to
              close the preview.
            </p>
          </>
        )}
      </section>
      <section>
        <h2>Saved apps</h2>
        <p>
          Reopen locally for free, even when disconnected. Identical designs
          share data. Records and source stay on this computer after stopping.
        </p>
        {app.projects.map((p) => (
          <article key={p.id}>
            <h3>{p.title}</h3>
            <p>{p.description}</p>
            <details>
              <summary>Project folder</summary>
              <code>.factorium/developer-sandbox/apps/{p.id}/</code>
              <p>
                Source in <code>source/</code> · Records in <code>.data/</code>
              </p>
            </details>
            {p.id !== app.id && (
              <button
                disabled={locked || !idle}
                onClick={() => start("personal_open", p.id)}
              >
                Reopen
              </button>
            )}
          </article>
        ))}
      </section>
    </div>
  );
}
