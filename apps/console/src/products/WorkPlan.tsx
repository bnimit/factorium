import { useState } from "react";
import { ReviewedTurn, type Commit } from "./Conversation";
import type { Product } from "./Workspace";

export type Work = {
  state: string;
  digest: string;
  blocked: string[];
  skipped: string[];
  subject: {
    origin: string;
    cost?: {
      initial: number;
      revision: number;
      maximum: number;
      calls: number;
    };
    routes: Record<
      string,
      { provider: string; model: string; reason: string; maximum: number }
    >;
    nodes: {
      task: {
        id: string;
        role: string;
        objective: string;
        after: string[];
        checks: string[];
        write: string[];
        complexity: string;
      };
      maximum: number;
    }[];
  };
};
const price = (n: number) => "$" + (n / 1e6).toFixed(6);
export function WorkPlan({ doc, commit }: { doc: Product; commit: Commit }) {
  const c = doc.creator!,
    w = c.work,
    cost = w?.subject.cost;
  const [ok, confirm] = useState(false);
  return (
    <section>
      <h2>Engineering work</h2>
      <p>
        Simulation · $0 charged. Approving a plan allows separately reviewed
        local work only.
      </p>
      {!c.simulation ? (
        <p>Blocked · This workspace has no simulated agent worker.</p>
      ) : (
        <ReviewedTurn doc={doc} agent="lead" commit={commit} />
      )}
      {w && (
        <>
          <h3>Planned · {w.subject.nodes.length} tasks</h3>
          <p>
            {w.subject.origin === "manual"
              ? "Manual plan"
              : "Simulated lead proposal"}
          </p>
          <ol>
            {w.subject.nodes.map(({ task: t, maximum }) => (
              <li key={t.id}>
                <strong>
                  {t.id} · {t.role}
                </strong>{" "}
                — {t.objective}
                <p>
                  {t.after.length
                    ? "After " + t.after.join(", ")
                    : "Starts first"}{" "}
                  · {t.checks.join(", ")} ·{" "}
                  {maximum ? price(maximum) : "Unpriced"}
                </p>
                <details>
                  <summary>Files and complexity</summary>
                  <p>{t.complexity}</p>
                  <p>{t.write.join(" · ")}</p>
                </details>
              </li>
            ))}
          </ol>
          <p>Skipped · {w.skipped.join(" ")}</p>
          <p>Blocked · {w.blocked.join(" ") || "None"}</p>
          {cost && (
            <>
              <h3>Maximum simulated cost</h3>
              <p>
                Build {price(cost.initial)} + revision {price(cost.revision)} ={" "}
                {price(cost.maximum)} across up to {cost.calls} calls. Includes
                review, repairs and documentation.
              </p>
            </>
          )}
          <details>
            <summary>Models and approval reference</summary>
            {Object.entries(w.subject.routes).map(([role, r]) => (
              <p key={role}>
                {role} · {r.model} · {r.reason} · {price(r.maximum)} per request
              </p>
            ))}
            <p>{w.digest}</p>
          </details>
          <p role="status">Work plan · {w.state}</p>
          {w.state === "planned" && (
            <>
              <label>
                <input
                  type="checkbox"
                  checked={ok}
                  onChange={(e) => confirm(e.target.checked)}
                />{" "}
                I reviewed the tasks, cost and required revision.
              </label>
              <button
                className="primary"
                disabled={!ok}
                onClick={() =>
                  commit("approve_work", { digest: w.digest, confirmed: true })
                }
              >
                Approve work plan
              </button>
            </>
          )}
        </>
      )}
    </section>
  );
}
