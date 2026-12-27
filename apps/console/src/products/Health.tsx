import type { Snapshot } from "./Preview";
import type { View } from "./Changes";
export function Health({ v, review }: { v: Snapshot; review: View }) {
  return (
    <section>
      <h4>Measured execution</h4>
      <div className="metrics">
        <div>
          <small>Offline build</small>
          {((Date.parse(v.finished) - Date.parse(v.started)) / 1000).toFixed(
            1,
          )}{" "}
          s
        </div>
        <div>
          <small>Checks passed</small>
          {
            review.verdict!.checks.filter((x) => x.state === "pass").length
          } / {review.verdict!.checks.length}
        </div>
        <div>
          <small>Local cost / limit</small>$0 / $0
        </div>
      </div>
      <p>
        No provider calls or held spend for this build.{" "}
        {v.state === "blocked"
          ? "Ask the operator to check the preview worker."
          : "Owner controls the next step."}
      </p>
      {review.verdict!.checks.map((c) => (
        <div className="signal" key={c.id}>
          <span>{c.id}</span>
          <span>
            {c.state} · {c.duration_ms} ms
          </span>
        </div>
      ))}
      <h4>Product history</h4>
      {[...v.events].reverse().map((e, i) => (
        <div className="signal" key={i}>
          <span>
            {e.actor} · {e.action}
          </span>
          <time>{new Date(e.at * 1000).toLocaleTimeString()}</time>
        </div>
      ))}
    </section>
  );
}
export function Flow({ v }: { v: Snapshot }) {
  const delivery =
    v.delivery &&
    ["pending", "granted"].includes(v.delivery) &&
    (v.deadline ?? 0) * 1000 <= Date.now()
      ? "expired"
      : v.delivery;
  const action = delivery
    ? (v.live ? "GitHub · " : "Local test · ") + delivery
    : "Pending";
  function status(id: string, step: Snapshot["steps"][number]) {
    if (step.gate) {
      if (["G0", "G1", "G2"].includes(id)) return "Authorized";
      return id === "G3" ? action : "Pending";
    }
    if (step.checkpoint) {
      if (!v.draft) return "No receipt";
      return v.live ? "Draft confirmed" : "Local test receipt";
    }
    if (id === "docs") return v.exported ? "Guides exported" : "Idle";
    if (id === "marketing") return v.exported ? "Private guide only" : "Idle";
    if (id === "release") return delivery ? action : "Idle";
    if (id === "insights") return "Idle";
    if (id === "uat") return v.decision?.action || "Owner review";
    if (["automation", "security", "performance", "review"].includes(id))
      return "Local checks";
    if (["backend", "frontend", "integration"].includes(id))
      return "Scripted build";
    return "Planning record";
  }
  return (
    <section aria-label="Product handoffs">
      <h4>Team responsibilities</h4>
      <p>
        Arrows show prerequisites. The implementation is scripted and checks run
        in containers. Roles describe responsibility. No models are running.
      </p>
      <div className="role-flow">
        {v.steps.map((step) => {
          const id = (step.agent || step.gate || step.checkpoint)!;
          const role = v.roles.find((r) => r.id === id);
          const state = status(id, step);
          return (
            <div data-team={role?.team} key={id}>
              <small>
                {step.after.join(" + ")} {step.after.length ? "→ " : ""}
                {id}
              </small>
              <strong>{role?.name || step.owner || "Draft PR receipt"}</strong>
              <small>{state}</small>
            </div>
          );
        })}
      </div>
    </section>
  );
}

export function CreatorHistory({
  events,
}: {
  events: {
    seq: number;
    role: string;
    at: number;
    status: string;
    task?: string;
  }[];
}) {
  return (
    <>
      <h4>Latest activity</h4>
      <ol className="creator-events">
        {[...events].reverse().map((e) => (
          <li key={e.seq}>
            <span>
              #{e.seq} · {e.role} · {e.status.replaceAll("_", " ")} {e.task}
            </span>
            <time>{new Date(e.at * 1000).toLocaleTimeString()}</time>
          </li>
        ))}
      </ol>
      {!events.length && <p>No agent activity yet.</p>}
    </>
  );
}

export function TrialHealth({
  work,
}: {
  work: import("./WorkPlan").TrialWork;
}) {
  const { budget, ceiling, routes } = work.graph;
  const dollars = (n: number) =>
    "$" + (n / 1000000).toLocaleString("en-US", { maximumFractionDigits: 6 });
  const missing = Object.values(routes).some((r) => !r.model);
  return (
    <div className="trial-health">
      <strong>Live execution closed</strong>
      <p>
        {work.state === "review"
          ? "Review this plan and the time reserved for verification and changes."
          : work.state === "queued"
            ? "Waiting for the local preflight worker."
            : work.state === "cancelled"
              ? "Review a new plan to resume."
              : work.receipts.length
                ? "Offline test data. Review recorded activity and verification before continuing."
                : "Preflight stopped before execution."}
      </p>
      <p>
        {work.receipts.length ? "Simulated spend" : "Spent"}{" "}
        {dollars(work.settled)} · Held {dollars(work.held)} · Remaining planning
        limit {dollars(ceiling - work.settled - work.held)}
      </p>
      <p>
        Reserved in the plan · {budget.required_calls} of {budget.calls} calls ·{" "}
        {budget.required_seconds} of {budget.seconds} seconds
      </p>
      {missing && (
        <p>
          The operator needs to qualify a model for every role. No model was
          substituted.
        </p>
      )}
      {!work.worker && <p>No trial worker configured. Review stays local.</p>}
      <p>
        {work.receipts.length} signed stages recorded. No authority to send a
        request or spend funds.
      </p>
    </div>
  );
}
