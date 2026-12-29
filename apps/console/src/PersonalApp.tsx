import React, { useState } from "react";

export type PersonalStatus = {
  state: "idle" | "building" | "ready" | "stopping";
  can_build: boolean;
  stage?: string;
  id?: string;
  url?: string;
  failure?: string;
  projects: { id: string; title: string; description: string }[];
};
type Offer = {
  id: string;
  maximum: number;
  endpoint: string;
  body: { messages: [{ content: string }] };
};
type Props = {
  app: PersonalStatus;
  locked: boolean;

  model: string | null;
  api: <T>(body: object) => Promise<T>;
  work: (title: string, action: () => Promise<void>) => Promise<void>;
  refresh: () => Promise<void>;
  usd: (micros: number) => string;
};
export function PersonalApp({
  app,
  locked,

  model,
  api,
  work,
  refresh,
  usd,
}: Props) {
  const [note, change] = useState("");
  const [offer, review] = useState<Offer>();
  const [issue, report] = useState("");
  const idle = app.state === "idle";
  const ready = app.state === "ready";
  const active = app.projects.find((p) => p.id === app.id);
  const reason =
    model !== "claude-sonnet-4-6"
      ? "Connect Anthropic · Sonnet 4.6 above to create an app."
      : !app.can_build
        ? "Paid builds paused. Check the balance and any pending charges."
        : "";
  function start(
    action: "personal_approve" | "personal_open" | "personal_stop",
    id: string,
  ) {
    review(undefined);
    report("");
    void work(
      action === "personal_approve"
        ? "Asking Claude for an app design"
        : action === "personal_open"
          ? "Opening saved app"
          : "Stopping app",
      async () => {
        const result = await api<{ problem?: string; reason?: string }>({
          action,
          id,
        });
        if (result.problem)
          report(
            result.reason ||
              (result.problem === "personal_format"
                ? "Claude returned an invalid app design. Check request history for the charge."
                : "No usable design. Check request history and the balance before trying again."),
          );
        await refresh();
      },
    );
  }
  return (
    <div className="personal">
      <section>
        <h2>
          <small>02</small>
          {idle ? "Create an app" : active?.title}
        </h2>
        {idle ? (
          <>
            {app.failure && (
              <p className="message warn" role="alert">
                Stopped during {app.failure}. Check Docker and reopen the saved
                app without another charge.
              </p>
            )}
            {issue && (
              <p role="alert" className="message warn">
                {issue}
              </p>
            )}
            {offer ? (
              <div className="personal-review">
                <h3>One request · {usd(offer.maximum)} maximum</h3>
                <p>{offer.body.messages[0].content}</p>
                <ul>
                  <li>
                    Send this idea and the design instructions to Anthropic ·
                    Sonnet 4.6. This approval expires in five minutes.
                  </li>
                  <li>
                    Generate source, test it in Docker and open a private
                    15-minute preview on this computer.
                  </li>
                  <li>
                    Keep the design, source and records on disk, unencrypted.
                    Failed designs can still incur charges. No automatic retry.
                  </li>
                </ul>
                <details>
                  <summary>Exact request</summary>
                  <p>{offer.endpoint}</p>
                  <pre>{JSON.stringify(offer.body, null, 2)}</pre>
                </details>
                <div className="actions">
                  <button
                    disabled={locked || !!reason}
                    className="primary"
                    onClick={() => start("personal_approve", offer.id)}
                  >
                    Approve &amp; build
                  </button>
                  <button
                    disabled={locked}
                    onClick={() => {
                      review(undefined);
                      void work("Cancelling", async () => {
                        await api({ action: "cancel", id: offer.id });
                      });
                    }}
                  >
                    Edit idea
                  </button>
                </div>
              </div>
            ) : (
              <>
                <p>
                  Describe one collection to track. Claude chooses the fields,
                  wording and layout. Factorium builds a React interface, Rust
                  API and PostgreSQL database from local templates.
                </p>
                <label>
                  App idea
                  <textarea
                    rows={4}
                    value={note}
                    onChange={(e) => change(e.target.value)}
                    placeholder="I want a reading journal with a status, page count and short review for each book."
                  />
                </label>
                <p>
                  Use fictional data only. Up to six fields and 100 records. No
                  accounts, uploads or external services.
                </p>
                <div className="actions">
                  <button
                    className="primary"
                    disabled={
                      locked ||
                      !!reason ||
                      !note.trim() ||
                      new TextEncoder().encode(note).length > 1500
                    }
                    onClick={() =>
                      void work(
                        "Checking Docker and preparing request",
                        async () => {
                          report("");
                          review(
                            await api<Offer>({
                              action: "personal_preview",
                              note: note.trim(),
                            }),
                          );
                        },
                      )
                    }
                  >
                    Review app
                  </button>
                  <span>
                    {new TextEncoder().encode(note).length > 1500
                      ? "Shorten your idea to 1,500 bytes."
                      : reason ||
                        "Free preview of the request · $1 cumulative cap"}
                  </span>
                </div>
              </>
            )}
          </>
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
        <h2>
          <small>03</small>Saved apps
        </h2>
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
                disabled={locked || !idle || !!offer}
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
