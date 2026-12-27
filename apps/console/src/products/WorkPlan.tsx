import {
  TrialFlow,
  TrialPreview,
  TrialChanges,
  type Lease,
  type TrialSnapshot,
} from "./TrialFlow";
import { useState, useEffect } from "react";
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
      <p>Local simulation · {attempts} of 2 repairs used.</p>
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

import { TrialHealth } from "./Health";
import { request } from "./Workspace";
export type TrialWork = {
  state: string;
  worker: boolean;
  digest: string;
  settled: number;
  held: number;
  receipts: { stage: string }[];
  preview?: Lease;
  verdict?: import("./SourceWork").TrialVerdict;
  versions?: import("./SourceWork").TrialVersion[];
  change?: { request: string; example: string };
  accepted?: TrialSnapshot;
  previous?: TrialSnapshot;
  backup?: TrialSnapshot;
  restored?: boolean;
  delivery?: string;
  replay_consent?: boolean;
  graph: {
    stages: [string, string][];
    profile?: string;
    ceiling: number;
    budget: {
      calls: number;
      seconds: number;
      required_seconds: number;
      required_calls: number;
    };
    routes: Record<
      string,
      {
        class: string;
        model: string | null;
        prompt: string;
        reason: string;
        provider?: string;
        maximum: number;
      }
    >;
    nodes: {
      id: string;
      role: string;
      after: string[];
      write: string[];
      checks: string[];
    }[];
  };
};
type Activity = {
  seq: number;
  action: string;
  role: string;
  origin: string;
  at: string;
  decision: string;
  effect?: string;
};
export function TrialPlan({
  sequence,
  local,
  path,
  work,
  act,
  children,
}: {
  path: string;
  work?: TrialWork;
  sequence: number;
  local?: boolean;
  act: import("./Evidence").TrialAction;
  children?: React.ReactNode;
}) {
  const [events, set] = useState<Activity[]>(),
    [error, fail] = useState(false);
  useEffect(() => {
    set(undefined);
    fail(false);
  }, [path, sequence]);
  async function history() {
    try {
      const result = await request<{ events: Activity[]; cursor: number }>(
        path + "/events?after=0",
      );
      if (
        result.cursor !== sequence ||
        result.events.length !== result.cursor ||
        result.events.some((e, i) => e.seq !== i + 1)
      )
        throw Error();
      set(result.events);
      fail(false);
    } catch {
      set(undefined);
      fail(true);
    }
  }
  return (
    <section className="trial-study">
      <h2>Engineering work plan</h2>
      {!work ? (
        <>
          <p>
            See who owns each file, which tasks can run together and the budget
            needed to finish. Planning starts no model calls.
          </p>
          <button
            className="primary"
            onClick={() => act("plan_work", { calls: 24, seconds: 1800 })}
          >
            Plan engineering work
          </button>
          {local && (
            <button
              onClick={() =>
                act("plan_work", {
                  calls: 24,
                  seconds: 1800,
                  profile: "browser-records-v2",
                })
              }
            >
              Plan with related records
            </button>
          )}
        </>
      ) : (
        <>
          <TrialHealth work={work} />
          <TrialPreview work={work} act={act} />
          <TrialChanges work={work} act={act} />
          <TrialFlow work={work} />
          {work.graph.profile === "browser-records-v2" && (
            <strong>Related records · Local</strong>
          )}
          <ol className="trial-graph">
            {work.graph.nodes.map((n) => (
              <li key={n.id}>
                <strong>{n.id}</strong> · {n.role}
                <small>
                  {n.after.length
                    ? "After " + n.after.join(" + ")
                    : "Can start together"}{" "}
                  · {n.checks.length} checks
                </small>
                {n.write.length > 0 && <small>{n.write.join(", ")}</small>}
              </li>
            ))}
          </ol>
          <details>
            <summary>Model recommendations and prompt versions</summary>
            {Object.entries(work.graph.routes).map(([role, r]) => (
              <p key={role}>
                <strong>{role}</strong> · {r.class} · {r.reason}
                <br />
                {r.model
                  ? r.provider +
                    " / " +
                    r.model +
                    " · " +
                    r.maximum +
                    " µUSD maximum"
                  : "No qualified route"}
                <small>{r.prompt}</small>
              </p>
            ))}
            <small>Plan digest · {work.digest}</small>
          </details>
          {work.state === "review" && (
            <button
              className="primary"
              onClick={() =>
                act("review_work", { graph: work.graph, digest: work.digest })
              }
            >
              Confirm plan for local checks
            </button>
          )}
          {work.state === "cancelled" && (
            <button
              onClick={() => act("plan_work", { calls: 24, seconds: 1800 })}
            >
              Replan work
            </button>
          )}
          <button onClick={history}>Review activity</button>
          {error && (
            <p role="alert">History incomplete. Reload before continuing.</p>
          )}
          {events && events.length === sequence && (
            <>
              <p>
                Elapsed between first and latest events ·{" "}
                {Math.round(
                  (Date.parse(events.at(-1)!.at) - Date.parse(events[0].at)) /
                    1000,
                )}{" "}
                s
              </p>
              <Timing events={events} />
              <ol>
                {events.map((e) => (
                  <li key={e.seq}>
                    {e.role} · {e.action} · {e.origin}
                    <small>
                      {new Date(e.at).toLocaleString()} ·{" "}
                      {e.decision.slice(0, 12)}
                    </small>
                  </li>
                ))}
              </ol>
            </>
          )}
          {children}
        </>
      )}
    </section>
  );
}

function Timing({ events }: { events: Activity[] }) {
  const last = (action: string) =>
    [...events].reverse().find((e) => e.action === action);
  const wait = (from: string, to: string) => {
    const start = last(from),
      end = last(to);
    if (!start) return "unavailable";
    const done = end && end.seq > start.seq;
    return (
      Math.max(
        0,
        Math.round(
          ((done ? Date.parse(end.at) : Date.now()) - Date.parse(start.at)) /
            1000,
        ),
      ) +
      " s" +
      (done ? "" : " at refresh")
    );
  };
  return (
    <p>
      Plan review · {wait("plan_work", "review_work")}
      <br />
      Queue to preflight · {wait("review_work", "preflight")}
      <br />
      Worker active time and provider latency · unavailable offline
    </p>
  );
}
