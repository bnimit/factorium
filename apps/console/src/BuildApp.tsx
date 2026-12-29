import { SpecialistMap } from "./SpecialistMap";
import { localProjection } from "./AdaptiveRun";
import React, { useState } from "react";
import type { AppRun } from "./AppDecisions";
import { BuildMap } from "./WorkflowCanvas";
import "./BuildApp.css";

const dollars = (n: number) => "$" + (n / 1e6).toFixed(6);
const time = (n = 0) => Math.floor(n / 60) + "m " + (n % 60) + "s";
export function BuildApp({ run: r, held }: { run: AppRun; held: number }) {
  const [selected, select] = useState("");
  const [hover, inspect] = useState("");
  const checks = r.checks,
    work = r.engineering;
  const turns = r.turns ?? [];
  const last = turns.at(-1);
  const failure =
    r.reason === "local_checks_failed"
      ? "local_checks"
      : r.reason === "migration_conflict"
        ? "host_verdict"
        : r.reason === "contract_conflict"
          ? "contract"
          : [
                "assessment_conflict",
                "repeat_defect",
                "repair_unfunded",
              ].includes(r.reason)
            ? "host_verdict"
            : r.state === "failed" && last && !last.valid
              ? last.role
              : undefined;
  const evidence: Record<string, unknown> = {
    ...r.prior,
    product: r.brief,
    design: r.sketch,
    contract: work?.contract,
    frontend: work?.frontend,
    backend: work?.backend,
    integration: work?.source_digest,
    ...r.route?.outputs,
    "tool.assemble": work?.source_digest,
    "tool.checks": checks?.measurements,
    "tool.verdict": checks?.assessments,
    local_checks: checks?.measurements.length ? checks.measurements : null,
    automation: checks?.assessments[0],
    review: checks?.assessments[1],
    host_verdict:
      r.gate === "release" || ["ready", "accepted"].includes(r.state)
        ? "Verified"
        : undefined,
  };
  const waiting: Record<string, string> = {
    requirements: "product",
    clarification: "product",
    sketch: "design",
    proposal: "design",
    architecture: "contract",
    repair: "host_verdict",
    release: "host_verdict",
    acceptance: "host_verdict",
  };
  const gate = waiting[r.gate ?? ""];
  const focus =
    hover || selected || failure || r.role || gate || last?.role || "intake";
  const terminal = [
    "accepted",
    "failed",
    "stopped",
    "blocked",
    "ready",
  ].includes(r.state);
  const atLimit =
    r.proposal_build && r.proposal_build.capacity < r.proposal_build.calls;
  const task = r.proposal_build
    ? atLimit
      ? "Call limit reached"
      : "Review engineering cost"
    : r.state === "ready"
      ? r.preview?.url
        ? "Try the app before accepting"
        : r.preview?.state === "building"
          ? "Preparing preview"
          : "Ready to preview"
      : r.gate
        ? "Your decision · " + r.gate.replaceAll("_", " ")
        : r.state === "running"
          ? "Working · " + (r.role ?? "preparing").replaceAll("_", " ")
          : r.state === "paused"
            ? "Waiting for you to resume"
            : (r.reason ?? r.state).replaceAll("_", " ");
  const state = (id: string) =>
    id === failure
      ? "Error"
      : id === r.role
        ? r.in_flight
          ? "In progress"
          : "Preparing"
        : id === gate && r.state !== "ready"
          ? "Your decision"
          : checks?.repair?.role === id && !evidence[id]
            ? "Repair requested"
            : evidence[id]
              ? "Complete"
              : "Idle";
  const item = evidence[focus];
  return (
    <div className="build-board">
      <div className="build-numbers">
        <span>
          Run spend<b>{dollars(r.spent)}</b>
        </span>
        <span>
          Checkout hold<b>{dollars(held)}</b>
        </span>
        <span>
          Model calls
          <b>
            {r.proposal_build && r.route ? (
              <>
                {r.calls} used · {r.proposal_build.capacity} next stage slots
              </>
            ) : r.proposal_build ? (
              <>
                {r.calls} of {r.calls + r.proposal_build.capacity} used
              </>
            ) : (
              <>
                {r.calls} used · {r.calls_left ?? 0} left
              </>
            )}
          </b>
        </span>
        <span>
          Repairs left<b>{r.repairs_left ?? 0}</b>
        </span>
        <span>
          Elapsed<b>{time(r.elapsed)}</b>
        </span>
        <span>
          {r.proposal_build ? (
            <>
              Engineering<b>{atLimit ? "Call limit" : "Needs approval"}</b>
            </>
          ) : (
            <>
              Run time left<b>{terminal ? "Closed" : time(r.seconds_left)}</b>
            </>
          )}
        </span>
      </div>
      {r.route ? (
        <>
          <strong>
            {task}
            {r.local_client
              ? " · Local rendering overlaps the service request"
              : ""}
          </strong>
          {r.route.admission && (
            <details>
              <summary>G0 · Local admission and plan</summary>
              <p>
                {r.route.admission.data_class} · revision{" "}
                {r.route.admission.version.slice(0, 12)}
              </p>
              <p>
                Approved plan {r.route.authorized?.slice(0, 12)} · current{" "}
                {r.route.plan.digest.slice(0, 12)}.{" "}
                {r.route.outputs.lead?.decision === "frontend_first" &&
                  "The lead ordered frontend before backend. Scope, price and reviewers are unchanged."}
              </p>
            </details>
          )}
          <SpecialistMap view={localProjection(r, r.route, evidence)} />
        </>
      ) : (
        <>
          <BuildMap
            {...{ state, select, inspect, focus }}
            task={task}
            repair={checks?.repair?.role}
            parallel={!!r.local_client}
          />
          <details
            key={focus + selected}
            className="build-proof"
            open={!!selected}
          >
            <summary>
              {focus.replaceAll("_", " ")} · {state(focus)} ·{" "}
              {item ? "Inspect output" : "Details"}
            </summary>
            {failure === focus && (
              <p role="alert">
                {last?.issue
                  ? last.issue.field + " · " + last.issue.reason
                  : (r.reason ?? r.state).replaceAll("_", " ")}
              </p>
            )}
            {item ? (
              <pre>{JSON.stringify(item, null, 2)}</pre>
            ) : (
              <p>No validated output for this step.</p>
            )}
            {selected && (
              <button onClick={() => select("")}>Follow current step</button>
            )}
          </details>
        </>
      )}
      <details>
        <summary>Agent turns · {turns.length}</summary>
        {turns.map((t, i) => (
          <p key={i}>
            {i + 1}. {t.role} · {new Date(t.time * 1000).toLocaleTimeString()} ·{" "}
            {t.valid ? "Reply validated" : "No usable reply"} ·{" "}
            {t.micros == null ? "Unconfirmed" : dollars(t.micros)}
            {t.issue && (
              <>
                {" "}
                · {t.issue.field} · {t.issue.reason}
              </>
            )}
          </p>
        ))}
      </details>
    </div>
  );
}
