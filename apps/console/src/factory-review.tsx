import { useState } from "react";
import { api, LocalRole } from "./factory";
import type { View } from "./live";
import catalog from "../../../config/agents.json";

const titles: Record<string, string> = {
  G1: "Scope and discovery",
  G2: "Design and test plan",
  G3: "Planning handoff",
};
export function FactoryReview({
  view: v,
  frozen,
}: {
  view: View;
  frozen: boolean;
}) {
  const [reason, write] = useState(""),
    [message, say] = useState(""),
    [busy, lock] = useState(false);
  const waiting = v.phase === "waiting",
    decision = v.reviews?.find((d) => d.subject === v.subject);
  const approved =
    v.phase === "completed" &&
    v.receipt &&
    v.receipt.subject === v.subject &&
    !!v.packet &&
    decision?.action === "approve";
  const reviewer = v.role === "approver",
    operator = ["operator", "admin"].includes(v.role);
  const expired = !!v.expires && Date.parse(v.expires) <= Date.now();
  const names = (id: string) =>
    catalog.agents.find((a) => a.id === id)?.name ?? id;
  async function decide(action: string) {
    lock(true);
    say("");
    try {
      await api("/decision", {
        key: crypto.randomUUID(),
        run: v.id,
        expected: v.version,
        subject: v.subject,
        reason,
        action,
      });
      say("Decision recorded. Waiting for the worker.");
    } catch (e) {
      say((e as Error).message);
      lock(false);
    }
  }
  function download() {
    const data = {
      run: v.id,
      plan: v.plan,
      package: v.packet,
      receipt: v.receipt,
      reviews: v.reviews,
      events: v.events,
      cost: v.cost,
      contexts: v.contexts,
    };
    const link = document.createElement("a");
    const url = URL.createObjectURL(
      new Blob([JSON.stringify(data, null, 2)], { type: "application/json" }),
    );
    link.download = v.id + ".json";
    link.href = url;
    link.click();
    setTimeout(() => URL.revokeObjectURL(url), 10000);
  }
  return (
    <section className="planning">
      <div className="row">
        <div>
          <strong>
            {v.brief?.repository} · {v.brief?.profile} ·{" "}
            {v.reports?.length ?? 0}/{v.plan?.roles.length} reports
          </strong>
          <p>
            Local planning only · Product tests outstanding · No repository
            changes
          </p>
        </div>
        <div className="group">
          <a href="/?page=projects">Projects</a>
          <LocalRole role={v.role} />
        </div>
      </div>
      <details>
        <summary>Brief, criteria and execution plan</summary>
        <p>{v.brief?.problem}</p>
        <pre className="artifact">{v.brief?.criteria}</pre>
        <p>Plan {v.plan?.digest}</p>
        <p>
          {v.plan?.roles.map((r) => names(r) + " v" + v.pins[r]).join(" → ")}
        </p>
        <pre className="artifact">{JSON.stringify(v.brief, null, 2)}</pre>
      </details>
      {v.reviews?.map((d) => (
        <details key={d.subject}>
          <summary>
            {d.gate} · {d.action} · {d.actor}
          </summary>
          <p>
            {new Date(d.created).toLocaleString()} · {d.reason}
          </p>
          <code>{d.subject}</code>
        </details>
      ))}
      {(waiting || approved) && (
        <div className="review-content">
          <div className="row">
            <h3>
              {waiting
                ? v.gate + " · " + titles[v.gate!] + " review"
                : "Handoff ready"}
            </h3>
            {approved ? (
              <button className="confirm" onClick={download}>
                Download handoff
              </button>
            ) : (
              <span>
                {expired
                  ? "Expired · Reject or cancel to restart"
                  : "Review by " + new Date(v.expires!).toLocaleTimeString()}
              </span>
            )}
          </div>
          <details>
            <summary>Inspect {v.reports?.length} reports and subject</summary>
            <code>{v.subject}</code>
            {v.reports?.map((r) => (
              <details key={r.role}>
                <summary>
                  {names(r.role)} · {r.summary}
                </summary>
                <pre className="artifact">{JSON.stringify(r, null, 2)}</pre>
              </details>
            ))}
          </details>
          {waiting && !decision && (reviewer || operator) && (
            <>
              <p>
                {reviewer
                  ? "Inspect the brief and reports before deciding on this exact package."
                  : "Waiting for an independent approver. Operators can cancel this run."}
              </p>
              <label>
                {reviewer ? "Review reason" : "Cancellation reason"}
                <textarea
                  rows={2}
                  maxLength={512}
                  disabled={busy || frozen}
                  value={reason}
                  onChange={(e) => write(e.target.value)}
                />
              </label>
              <div className="group">
                {(reviewer ? ["approve", "reject"] : ["cancel"]).map(
                  (action) => (
                    <button
                      key={action}
                      className={action === "approve" ? "confirm" : ""}
                      disabled={
                        busy ||
                        frozen ||
                        !reason.trim() ||
                        (action === "approve" && (expired || !v.open))
                      }
                      onClick={() => void decide(action)}
                    >
                      {action === "approve"
                        ? "Approve " + v.gate
                        : action === "reject"
                          ? "Reject package"
                          : "Cancel run"}
                    </button>
                  ),
                )}
              </div>
            </>
          )}
          {message && <p role="status">{message}</p>}
        </div>
      )}
    </section>
  );
}
