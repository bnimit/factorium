import { useState, useEffect } from "react";
import { url, type View } from "./live";

type Intent = {
  path: string;
  body: {
    key: string;
    expected: number;
    reason: string;
    subject?: string;
    documents?: string;
    action?: string;
    open?: boolean;
  };
};
const project = "/v1/projects/visualizer-import-pilot";

export function Controls({ view: v, frozen }: { view: View; frozen: boolean }) {
  const [reason, setReason] = useState("");
  const [status, setStatus] = useState("");
  const [sending, setSending] = useState(false);
  const [pendingVersion, setPendingVersion] = useState(0);
  const [uncertain, reconcile] = useState<Intent>();

  const operator = ["operator", "admin"].includes(v.role),
    approver = v.role === "approver";
  const waiting = v.phase === "waiting";
  const paused = v.control === "paused";
  const reviewing = waiting && (paused || v.control === "running");
  const ready = v.open && v.eligible && !frozen;
  useEffect(() => {
    setReason("");
  }, [v.version, v.subject, v.generation, v.role]);

  async function submit(intent: Intent) {
    if (sending) return;
    setSending(true);
    setStatus("Submitting · " + intent.body.key);
    try {
      const response = await fetch(intent.path, {
        method: "POST",
        headers: { "Content-Type": "application/json", "X-Factorium": "local" },
        body: JSON.stringify(intent.body),
      });
      if (response.status >= 500) throw Error();
      reconcile(undefined);
      if (!response.ok) {
        setStatus(
          response.status === 409
            ? "The review changed. Check the latest version before trying again."
            : "Action denied. Check your role and session.",
        );
        setReason("");
        return;
      }
      const saved = await response.json();
      if (intent.body.action) setPendingVersion(saved.version);
      setStatus(
        (response.status === 202
          ? "Decision saved · Awaiting worker"
          : "Confirmed") +
          " · " +
          intent.body.key,
      );
      setReason("");
    } catch {
      reconcile(intent);
      setStatus("Response lost. Retry the same command to check its result.");
    } finally {
      setSending(false);
    }
  }
  function send(action: string) {
    const common = { key: crypto.randomUUID(), reason };
    if (action === "switch")
      return submit({
        path: project,
        body: { ...common, expected: v.generation, open: !v.open },
      });
    const path = ["approve", "reject"].includes(action)
      ? project + "/gates/" + v.id + "/decisions"
      : url + "/commands";
    return submit({
      path,
      body: {
        ...common,
        action,
        expected: v.version,
        subject: v.subject,
        documents: v.documents,
      },
    });
  }
  const disabled =
    sending || !!uncertain || !reason.trim() || pendingVersion > v.version;
  return (
    <section className="control">
      <div className="row">
        <strong>
          {!v.open
            ? "Project stopped"
            : paused
              ? "Run paused"
              : reviewing && !v.eligible
                ? "Review unavailable"
                : waiting
                  ? "Manifest review"
                  : "Run controls"}{" "}
          · v{v.version}
        </strong>
        <span>Owner · {v.owner}</span>
      </div>
      {v.reason && (
        <p>
          Last action · {v.acted_by} · {v.control} · {v.reason}
        </p>
      )}
      {waiting && (
        <>
          <p>
            AC3 · One simulated draft receipt ·{" "}
            {v.expires &&
              "Review expires " + new Date(v.expires).toLocaleString()}
          </p>
          {v.patches?.map((p) => (
            <p key={p.role}>
              {p.file} · {p.check}
            </p>
          ))}
          <p>
            Subject · <code>{v.subject}</code>
            <br />
            Document manifest · <code>{v.documents}</code>
          </p>
          {!v.eligible && (
            <p>
              Check the deadline, input revision and budget. An operator can
              cancel this run.
            </p>
          )}
          {!reviewing && (
            <p>
              Decision submitted. Waiting for the worker to confirm the outcome.
            </p>
          )}
        </>
      )}
      {(operator || (approver && reviewing)) && (
        <div className="group">
          <label>
            Reason for action{" "}
            <input
              value={reason}
              maxLength={512}
              onChange={(e) => setReason(e.target.value)}
            />
          </label>
          {operator && reviewing && (
            <>
              <button
                disabled={disabled || frozen || (paused && !ready)}
                onClick={() => send(paused ? "resume" : "pause")}
              >
                {paused ? "Resume run" : "Pause run"}
              </button>
              <button
                disabled={disabled || frozen}
                onClick={() => send("cancel")}
              >
                Cancel run
              </button>
            </>
          )}
          {approver && reviewing && (
            <>
              <button
                className="approve"
                disabled={disabled || paused || !ready}
                onClick={() => send("approve")}
              >
                Approve simulated receipt
              </button>
              <button
                disabled={disabled || paused || !ready}
                onClick={() => send("reject")}
              >
                Reject
              </button>
            </>
          )}
          {operator && (
            <button
              className="danger"
              disabled={sending || !reason.trim() || (frozen && !v.open)}
              onClick={() => send("switch")}
            >
              {v.open ? "Stop project" : "Reopen project"}
            </button>
          )}
        </div>
      )}
      {uncertain && (
        <button disabled={sending || frozen} onClick={() => submit(uncertain)}>
          Check command
        </button>
      )}
      <p role="status">
        {["completed", "cancelled", "blocked"].includes(v.phase)
          ? "Worker confirmed · " + v.phase
          : status}
      </p>
    </section>
  );
}
