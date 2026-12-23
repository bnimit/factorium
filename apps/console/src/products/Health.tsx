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
      <h4>Preview history</h4>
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
          const state = step.gate
            ? ["G0", "G1", "G2"].includes(id)
              ? "Authorized"
              : "Pending"
            : step.checkpoint
              ? "No receipt"
              : ["docs", "marketing", "release", "insights"].includes(id)
                ? "Idle"
                : id === "uat"
                  ? v.decision?.action || "Owner review"
                  : [
                        "automation",
                        "security",
                        "performance",
                        "review",
                      ].includes(id)
                    ? "Local checks"
                    : ["backend", "frontend", "integration"].includes(id)
                      ? "Scripted build"
                      : "Planning record";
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
