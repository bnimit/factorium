import { useState, useEffect } from "react";
import type { Props } from "./review";
import { url } from "./live";

type Entry = {
  id: number;
  seq?: number;
  actor: string;
  action: string;
  at: string;
  candidate?: number;
  outcome?: string;
  receipt?: string;
  evidence?: string;
  version?: number;
  subject?: string;
};
type RecordSet = {
  scope: { expires: string; export: boolean };
  events: Entry[];
  gaps: string[];
  archive: { pending: number; oldest?: string };
};

export function Cases({
  view,
  frozen,
  inspect,
}: Props & { inspect: (id: string) => void }) {
  const [source, choose] = useState(view.id),
    [ticket, identify] = useState(""),
    [canExport, allow] = useState(false),
    [query, filter] = useState("");
  const [result, set] = useState<RecordSet>(),
    [busy, lock] = useState(false),
    [note, say] = useState("");
  useEffect(() => {
    if (!result) return;
    const timeout = setTimeout(
      () => {
        set(undefined);
        say("Case expired.");
      },
      Math.max(0, Date.parse(result.scope.expires) - Date.now()),
    );
    return () => clearTimeout(timeout);
  }, [result]);
  if (!["admin", "operator"].includes(view.role)) return null;
  async function execute(action: string) {
    lock(true);
    set(undefined);
    say("");
    try {
      const path =
        url.slice(0, url.lastIndexOf("/") + 1) +
        encodeURIComponent(source) +
        "/investigation";
      const response = await fetch(path, {
        method: "POST",
        headers: { "X-Factorium": "local", "Content-Type": "application/json" },
        body: JSON.stringify(
          action === "open"
            ? { action, purpose: "retry", export: canExport }
            : { action, case: ticket, query },
        ),
        cache: "no-store",
      });
      if (!response.ok) throw Error();
      const r = await response.json();
      if (action === "open") {
        identify(r.case);
        say(
          "Give the case ID to the designated operator. Access expires " +
            new Date(r.expires).toLocaleTimeString(),
        );
      } else if (action === "hold" || action === "release") {
        say(r.hold ? "Evidence hold recorded." : "Evidence hold released.");
      } else {
        set(r);
        if (action === "export") {
          const link = document.createElement("a");
          link.href = URL.createObjectURL(
            new Blob([JSON.stringify(r, null, 2)], {
              type: "application/json",
            }),
          );
          link.download = "factorium-case-" + r.case + ".json";
          link.click();
          setTimeout(() => URL.revokeObjectURL(link.href), 1000);
        }
      }
    } catch {
      say(
        "Case unavailable. Check the selected run, case ID, permissions and expiry.",
      );
    } finally {
      lock(false);
    }
  }
  return (
    <details
      className="lab cases"
      onToggle={(e) => {
        if (!e.currentTarget.open) set(undefined);
      }}
    >
      <summary>Investigate</summary>
      <p>Local simulation · retry incident · 30-minute access</p>
      <fieldset disabled={busy || frozen}>
        <label>
          Evidence source
          <select
            value={source}
            onChange={(e) => {
              choose(e.target.value);
              identify("");
              set(undefined);
              say("");
            }}
          >
            <option value={view.id}>This run</option>
            <option value="r42">r42 · AC3 training case</option>
          </select>
        </label>
        <label>
          Case ID
          <input
            value={ticket}
            onChange={(e) => {
              identify(e.target.value);
              set(undefined);
            }}
          />
        </label>
        {view.role === "admin" ? (
          <>
            <label>
              <input
                type="checkbox"
                checked={canExport}
                onChange={(e) => allow(e.target.checked)}
              />{" "}
              Allow redacted export
            </label>
            <button onClick={() => void execute("open")}>
              Open case for operator
            </button>
            <button disabled={!ticket} onClick={() => void execute("hold")}>
              Hold evidence
            </button>
            <button disabled={!ticket} onClick={() => void execute("release")}>
              Release hold
            </button>
          </>
        ) : (
          <>
            <label>
              Filter by time, actor, action, gate or version
              <input
                value={query}
                maxLength={128}
                onChange={(e) => {
                  filter(e.target.value);
                  set(undefined);
                }}
              />
            </label>
            <button disabled={!ticket} onClick={() => void execute("search")}>
              Search case
            </button>
            {result?.scope.export && (
              <button onClick={() => void execute("export")}>
                Export redacted JSON
              </button>
            )}
          </>
        )}
      </fieldset>
      <p role="status">{busy ? "Checking access…" : note}</p>
      {result && (
        <>
          <p>
            <b>Customer impact unknown</b>
            <br />
            {result.events.length} records · {result.archive.pending} awaiting
            archive
            {result.archive.oldest && (
              <>
                {" "}
                · Oldest pending{" "}
                {new Date(result.archive.oldest).toLocaleString()}
              </>
            )}
          </p>
          {result.gaps.map((g) => (
            <p role="alert" key={g}>
              {g}
            </p>
          ))}
          <ol>
            {result.events.map((e) => (
              <li key={e.id}>
                <b>
                  {e.seq ? "#" + e.seq + " · " : ""}
                  {e.action}
                </b>{" "}
                ·{" "}
                {source === view.id &&
                Object.prototype.hasOwnProperty.call(view.pins, e.actor) ? (
                  <button onClick={() => inspect(e.actor)}>
                    Inspect {e.actor}
                  </button>
                ) : (
                  e.actor
                )}
                <br />
                {new Date(e.at).toLocaleString()}{" "}
                {e.candidate && "· Candidate " + e.candidate} {e.outcome}{" "}
                {e.evidence} {e.receipt}
                {e.subject && (
                  <p>
                    <code>{e.subject}</code>
                  </p>
                )}
              </li>
            ))}
          </ol>
        </>
      )}
    </details>
  );
}
