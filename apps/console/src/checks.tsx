import { useRef, useState } from "react";
export type Evidence = {
  version: number;
  repeat: boolean;
  checks: { id: string; status: string; steps: string }[];
  practice: null | { success: boolean; assisted: boolean; issue: string };
};
export function Checks({
  evidence: e,
  commit,
  mode,
}: {
  evidence: Evidence;
  commit: (a: { type: string; [key: string]: unknown }) => void;
  mode: string;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [help, assist] = useState(false),
    [consent, agree] = useState(false);
  const status = !e.checks.length
    ? "Untested"
    : e.checks.every((c) => c.status === "passed")
      ? "Passed"
      : "Failed";
  const p = e.practice;
  const reserve = mode === "reserve",
    loan = mode === "loan";
  const close = reserve
    ? "Cancel booking"
    : loan
      ? "Record return"
      : "Complete";
  function finish(success: boolean) {
    dialog.current?.close();
    agree(false);
    commit({
      type: "practice",
      evidence: e.version,
      consent,
      success,
      assisted: help,
      issue: success ? (help ? "wording" : "none") : "navigation",
    });
  }
  return (
    <details>
      <summary>Behavior checks · {status}</summary>
      <p>QA · Isolated sample · $0. User validation remains unverified.</p>
      {e.checks.map((c) => (
        <p key={c.id}>
          <strong>
            {c.id} · {c.status}
          </strong>{" "}
          {c.steps}
        </p>
      ))}
      {status === "Failed" && (
        <p role="alert">
          Handoff blocked. Review the failing example, edit and retest.
        </p>
      )}
      <button onClick={() => commit({ type: "check", evidence: e.version })}>
        Run behavior checks
      </button>
      <h4>Practice task · Simulation</h4>
      {e.repeat && (
        <p>
          Practice needs another attempt. Review the layout and retry before
          handoff.
        </p>
      )}
      {p ? (
        <>
          <p>
            Simulation ·{" "}
            {p.success
              ? p.assisted
                ? "Completed with help"
                : "Completed unaided"
              : "Failed"}{" "}
            · Issue category {p.issue}
          </p>
          <button
            onClick={() => commit({ type: "withdraw", evidence: e.version })}
          >
            Withdraw simulation
          </button>
        </>
      ) : (
        <>
          <p>
            Owner rehearsal only. Keep control of this signed-in device. No
            participants, recordings or outreach.
          </p>
          <label>
            <input
              type="checkbox"
              checked={consent}
              onChange={(ev) => agree(ev.target.checked)}
            />{" "}
            Save my simulated outcome and help used
          </label>
          <button
            disabled={!consent}
            onClick={() => {
              assist(false);
              dialog.current?.showModal();
            }}
          >
            Start practice
          </button>
          <dialog ref={dialog} aria-label="Practice simulation">
            <h3>Fictional task · Simulation</h3>
            <p>
              {reserve
                ? "Ari no longer needs the room. Free this slot."
                : loan
                  ? "Ari brought the drill back. Make it available."
                  : "You finished the first chapter. Update its status."}
            </p>
            <div className="trial-row">
              <strong>
                {reserve
                  ? "Room A · 10–11 UTC"
                  : loan
                    ? "Drill · On loan"
                    : "Chapter 1 · Open"}
              </strong>
              <button onClick={() => finish(true)}>{close}</button>
              <button onClick={() => finish(false)}>Add another</button>
            </div>
            {help ? (
              <p>Choose “{close}” on the existing entry.</p>
            ) : (
              <button onClick={() => assist(true)}>Show a hint</button>
            )}
            <button onClick={() => dialog.current?.close()}>
              Leave without saving
            </button>
          </dialog>
        </>
      )}
    </details>
  );
}
