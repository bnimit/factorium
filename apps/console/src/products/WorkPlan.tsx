import { useState } from "react";
import { ReviewedTurn, type Commit } from "./Conversation";
import type { Product } from "./Workspace";

export type Work = {
  state: string;
  digest: string;
  changed?: boolean;
  completed?: Record<string, { paths: string[] }>;
  inventory?: {
    digest: string;
    tree: string;
    files: Record<string, string>;
    origins: Record<string, { kind: string; agent?: string }>;
  };
  build?: { state: string; distribution?: string; until?: number };
  evaluation?: {
    state: string;
    verified: boolean;
    path?: string;
    checks?: Record<string, string>;
    until?: number;
    issue?: { pause: string };
    receipt?: string;
    critique: { finding: string; reason: string };
  };
  attempts?: unknown[];
  blocked: string[];
  skipped: string[];
  subject: {
    change?: {
      parent: string;
      tree: string;
      note: string;
      requirement: string;
    };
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
      {w?.subject.change ? (
        <p>
          Requested change · {w.subject.change.note}
          <br />
          {w.subject.change.requirement}
          <br />
          Parent tree · {w.subject.change.tree}
        </p>
      ) : !c.simulation ? (
        <p>Blocked · This workspace has no simulated agent worker.</p>
      ) : (
        <>
          <ReviewedTurn doc={doc} agent="lead" commit={commit} />
          {w && (
            <small>
              Adding a new plan clears any drafted files, build and approval.
            </small>
          )}
        </>
      )}
      {w && (
        <>
          <h3>Planned · {w.subject.nodes.length} tasks</h3>
          <p>
            {w.subject.origin === "manual"
              ? "Manual plan"
              : w.subject.change
                ? "Reused approved assignments · frontend revision"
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
          {w.state === "approved" && (
            <AuthorWork
              key={w.inventory?.digest ?? w.digest}
              doc={doc}
              work={w}
              commit={commit}
            />
          )}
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

function AuthorWork({
  doc,
  work,
  commit,
}: {
  doc: Product;
  work: Work;
  commit: Commit;
}) {
  const [ready, set] = useState(false);
  if (!doc.creator?.local_builder)
    return <p>Local generation requires a configured offline build worker.</p>;
  const next = work.subject.nodes.find(
    (n) => !work.completed?.[n.task.id],
  )?.task;
  const inv = work.inventory,
    b = work.build;
  return (
    <section>
      <h3>Local source · simulated authors</h3>
      <p>
        {Object.keys(work.completed || {}).length} of{" "}
        {work.subject.nodes.length} tasks integrated
      </p>
      {next && (
        <>
          <p>Next · {next.objective}</p>
          <ReviewedTurn
            task={next.id}
            agent={next.role}
            doc={doc}
            commit={commit}
          />
          <p>
            Review each proposed file before adding it. For a conflict, request
            a fresh plan against the current design.
          </p>
        </>
      )}
      {inv && (
        <details>
          <summary>
            Source inventory · {Object.keys(inv.files).length} files
          </summary>
          <p>Tree · {inv.tree}</p>
          {Object.entries(inv.files).map(([path, hash]) => (
            <p key={path}>
              <strong>{path}</strong> · {inv.origins[path].kind}
              <br />
              {hash}
            </p>
          ))}
        </details>
      )}
      {work.subject.change && !work.changed ? (
        <>
          <h4>Revise the view</h4>
          <ReviewedTurn
            task=":change"
            agent="frontend"
            doc={doc}
            commit={commit}
          />
        </>
      ) : (
        !next &&
        inv &&
        !b && (
          <>
            <label>
              <input
                type="checkbox"
                checked={ready}
                onChange={(e) => set(e.target.checked)}
              />{" "}
              Run the locked type check, build and author tests in disposable
              local workers for $0.
            </label>
            <button
              className="primary"
              disabled={!ready}
              onClick={() =>
                commit("build_work", { digest: inv.digest, confirmed: true })
              }
            >
              Request local build
            </button>
          </>
        )
      )}
      {b && (
        <>
          <p role="status">
            Local build ·{" "}
            {work.evaluation?.verified ? "verified locally" : b.state}
          </p>
          {b.state === "unverified" ? (
            <IndependentChecks doc={doc} work={work} commit={commit} />
          ) : b.state === "failed" ||
            (b.until && b.until * 1000 <= Date.now()) ? (
            <p>Review a fresh work plan before trying again.</p>
          ) : (
            <p>
              Reload to check progress. If the worker stops, check its
              configuration before requesting a new plan.
            </p>
          )}
        </>
      )}
    </section>
  );
}

function IndependentChecks({
  doc,
  work,
  commit,
}: {
  doc: Product;
  work: Work;
  commit: Commit;
}) {
  const ev = work.evaluation;
  const attempts = work.attempts?.length ?? 0;
  const agent = ev?.path && work.inventory?.origins[ev.path]?.agent;
  if (!doc.creator?.local_evaluator)
    return (
      <p>
        Author checks passed. Configure a separate evaluator to verify the app.
        Preview and export are unavailable.
      </p>
    );
  return (
    <section>
      <h3>Independent verification</h3>
      <p role="status">
        Independent checks · {ev?.state ?? "awaiting critique"}
      </p>
      <p>
        Local simulation · {attempts} of 2 repairs used. Export is unavailable.
      </p>
      {!ev && (
        <>
          <p>
            Review the source separately. A critical finding stops the build.
            Otherwise, adding the critique queues an offline rebuild and browser
            checks.
          </p>
          <ReviewedTurn
            doc={doc}
            commit={commit}
            task={":critique" + attempts}
            agent="review"
          />
        </>
      )}
      {ev && (
        <p>
          Source critique · {ev.critique.finding} — {ev.critique.reason}
        </p>
      )}
      {ev?.checks && (
        <details>
          <summary>
            Check results · {work.subject.change ? "AC1 + AC2" : "AC1"}
          </summary>
          {Object.entries(ev.checks).map(([name, state]) => (
            <p key={name}>
              {name} · {state}
            </p>
          ))}
          <p>Receipt · {ev.receipt}</p>
        </details>
      )}
      {ev?.state === "repair" && agent && (
        <>
          <p>
            Review a replacement for {ev.path}. A new build, critique and full
            check are required.
          </p>
          <ReviewedTurn
            doc={doc}
            commit={commit}
            task={":repair" + (attempts + 1)}
            agent={agent}
          />
        </>
      )}
      {ev?.state === "escalated" && (
        <p role="alert">
          Stopped · {ev.issue?.pause}. Review the findings before proposing a
          new plan.
        </p>
      )}
      {(ev?.state === "queued" || ev?.state === "checking") && (
        <p>
          {ev.until && ev.until * 1000 <= Date.now()
            ? "The evaluator lease expired. Check the worker and request a fresh plan."
            : "Waiting for the independent evaluator. Reload to check progress."}
        </p>
      )}
      {ev?.verified && (
        <p>
          This version passed the approved local record checks. Open Try app in
          Creator activity if previews are enabled.
        </p>
      )}
    </section>
  );
}
