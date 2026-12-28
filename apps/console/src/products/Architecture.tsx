import { useState } from "react";
import type { Product } from "./Workspace";
import type { Command } from "./Evidence";
import { Advisor, Rationale, type Job } from "./Advisor";

type Profile = {
  planning_only?: string;
  id: string;
  name: string;
  features: string;
  limits: string;
  resources: string[];
  effort: string;
  cost: string;
  checks: string[];
  risks: string[];
};
export type ArchitectureData = {
  fit?: {
    state: string;
    eligible: Profile[];
    rejected: { id: string; reasons: string[] }[];
  };
  architecture?: {
    advice?: Job;
    profile: Profile;
    digest: string;
    reason: string;
  };
};
export function Architecture({ doc, save }: { doc: Product; save: Command }) {
  const [reason, edit] = useState(""),
    [proposal, suggest] = useState<{ profile: string; digest: string }>(),
    [error, fail] = useState(false);
  const { definition, fit, architecture } = doc;
  if (!definition || !fit) return null;
  return (
    <section>
      <h2>04 / Where should it run?</h2>
      {fit.state === "unavailable" ? (
        <p role="status">
          No compatible runtime. Update the definition or keep this plan. A
          browser version needs a separate decision and review. A native version
          needs a device toolchain and testing. Its effort and cost remain
          unestimated.
        </p>
      ) : !definition.approval ? (
        <p>Approve this definition to choose an architecture.</p>
      ) : (
        <>
          {architecture && (
            <p role="status">
              Selected · {architecture.profile.name} · {architecture.reason}
            </p>
          )}
          {architecture?.advice && (
            <details>
              <summary>Advice saved with this choice</summary>
              <Rationale reply={architecture.advice} />
            </details>
          )}
          <Advisor
            doc={doc}
            task="lead"
            onSuggestion={(a, digest) => {
              edit(a.comparison);
              suggest({ profile: a.profile, digest });
            }}
          />
          {proposal && (
            <p role="status">
              Review the reason and choose{" "}
              {fit.eligible.find((p) => p.id === proposal.profile)?.name} to
              save this advice. Other choices use only your reason.
            </p>
          )}
          <p>
            Compare operating needs. No infrastructure or dependencies will be
            installed.
          </p>
          <label>
            Why is this the right choice?
            <input
              value={reason}
              maxLength={350}
              onChange={(e) => edit(e.target.value)}
            />
          </label>
          {fit.eligible.map((p) => (
            <div key={p.id} className="requirement">
              <h3>{p.name}</h3>
              {p.planning_only && (
                <p>
                  <strong>{p.planning_only}</strong>
                </p>
              )}
              <p>
                {p.features} {p.limits}
              </p>
              <p>
                {p.effort} · {p.cost}
              </p>
              <p>Resources · {p.resources.join(", ")}</p>
              <details>
                <summary>Technical plan and checks</summary>
                <pre>{JSON.stringify(p, null, 2)}</pre>
              </details>
              <button
                disabled={!reason.trim() || architecture?.profile.id === p.id}
                onClick={() => {
                  fail(false);
                  void save("select_profile", {
                    definition: definition.digest,
                    profile: p.id,
                    proposal:
                      proposal?.profile === p.id ? proposal.digest : undefined,
                    consent: true,
                    reason,
                  }).catch(() => fail(true));
                }}
              >
                Choose {p.name}
              </button>
            </div>
          ))}
          {error && (
            <p role="alert">
              Could not select this option. Check the current definition and
              approval.
            </p>
          )}
        </>
      )}
      {fit.rejected.length > 0 && (
        <details open={fit.state === "unavailable"}>
          <summary>Unavailable options</summary>
          {fit.rejected.map((v) => (
            <p key={v.id}>
              {v.id} · {v.reasons.join(" · ")}
            </p>
          ))}
        </details>
      )}
    </section>
  );
}

export type WalkthroughPlan = {
  sketch: {
    navigation: string;
    title: string;
    field: string;
    action: string;
    records: string;
    empty: string;
    error: string;
  };
  model: {
    entity: string;
    property: string;
    format: string;
    storage: string;
    write: string;
    read: string;
  };
  criteria: {
    id: string;
    requirement: string;
    method: string;
    severity: string;
    owner: string;
    input: string;
    expected: string;
    boundary: string;
    negative: string;
    error: string;
  }[];
};
export type Contract = {
  plan: WalkthroughPlan;
  digest: string;
  state: string;
  subject: {
    profile: string;
    runtime: string;
    until: number;
    requirement: { text: string };
    starter: string;
    release: string;
  };
  controls?: { cases: string[] };
  review?: string;
  reason?: string;
};
export function Acceptance({ w }: { w: Contract }) {
  const {
    model,
    criteria: [test],
  } = w.plan;
  return (
    <>
      <h3>How we’ll check success</h3>
      <p>
        Save “{test.input}”. Reload and look for “{test.expected}”. Repeat with
        “{test.boundary}”. Reject {test.negative || "an empty entry"} with “
        {test.error}” and keep the saved record.
      </p>
      <p>
        One{" "}
        {model.format === "count" ? "whole number (0–999999)" : "text value"} in
        this browser on this device. Clearing site data erases it. Review costs
        $0. Building needs a separate decision.
      </p>
      {w.controls && (
        <p>
          Independent controls · Blank starter lacks a form. The faulty example
          loses data on reload. The reference passes. These checks test the
          evaluator only.
        </p>
      )}
      <details>
        <summary>
          Technical contract · {test.requirement} → {test.id}
        </summary>
        <p>
          {w.subject.profile} · {w.subject.runtime} · IndexedDB
        </p>
        <p>
          {model.entity}.{model.property} · {model.format} · {model.write} /{" "}
          {model.read}
        </p>
        <p>
          {test.severity} · {test.method} · {test.owner.toUpperCase()}
        </p>
        <p>Release · {w.subject.release}</p>
        <p>Starter · {w.subject.starter}</p>
        <p>Design · {w.digest}</p>
        {w.review && (
          <p>
            Review · {w.review} · {w.controls?.cases.length} protected cases
            committed
          </p>
        )}
      </details>
      <p>Valid until {new Date(w.subject.until * 1000).toLocaleString()}</p>
    </>
  );
}

const assessments = {
  planning_only: [
    "Device or service review required",
    "Keep the original requirements. A browser experiment would need a separate project and your approval.",
  ],
  unverified: [
    "Feasibility unverified",
    "No current citation permits a feasibility review. Record a test or an observation first.",
  ],
  conflict: [
    "Contrary evidence",
    "Resolve the challenge before treating this as a candidate.",
  ],
  candidate: [
    "Browser candidate",
    "Check storage limits, data loss and device compatibility in a real test before relying on this proposal.",
  ],
};
export type Assessment = {
  state: keyof typeof assessments;
  needs: string[];
  sources: string[];
};
const capabilities = {
  native: "Native app",
  microphone: "Microphone",
  device: "Other device features",
  sync: "Shared access or cloud sync",
  inference: "Automatic model inference",
  service: "Server backend",
};
export function TrialFeasibility({
  review,
  saved,
  children,
  act,
}: {
  review?: Assessment;
  saved?: string[];
  children?: React.ReactNode;
  act: import("./Evidence").TrialAction;
}) {
  const [needs, choose] = useState(saved ?? []);
  const current =
    review && JSON.stringify(review.needs) === JSON.stringify(needs);
  return (
    <>
      <section className="trial-study">
        <h2>Feasibility</h2>
        <p>
          The browser option supports one person on one device. Select any
          requirements outside those limits. Only sources approved for
          feasibility count.
        </p>
        {Object.entries(capabilities).map(([id, title]) => (
          <label key={id}>
            <input
              type="checkbox"
              checked={needs.includes(id)}
              onChange={(e) =>
                choose(
                  e.target.checked
                    ? [...needs, id]
                    : needs.filter((x) => x !== id),
                )
              }
            />{" "}
            {title}
          </label>
        ))}
        <button disabled={!!current} onClick={() => act("assess", { needs })}>
          Check feasibility
        </button>
        {current && (
          <div className="brief" role="status">
            <strong>{assessments[review.state][0]}</strong>
            <p>{assessments[review.state][1]}</p>
            <small>
              Manual review · {review.sources.length} cited sources · No build
              authorized
            </small>
          </div>
        )}
      </section>
      {current && children}
    </>
  );
}

export type LocalContract = {
  digest: string;
  api: {
    operations: string[];
    path: string;
    request: string;
    response: string;
    rule: string;
    error: string;
  };
  storage: {
    table: string;
    engine: string;
    columns: string[];
    constraint: string;
    migration: string;
  };
  engineering: { actor: string; reason: string };
  owners: Record<string, string[]>;
};
export function ContractReview({ contract: c }: { contract: LocalContract }) {
  return (
    <section aria-label="Engineering contract">
      <h3>How the app would work</h3>
      <p>
        Reviewed by {c.engineering.actor} · {c.engineering.reason}
      </p>
      <p>
        {c.api.rule} {c.storage.constraint}
      </p>
      <details>
        <summary>API, storage and file ownership</summary>
        <p>
          {c.api.operations.join(" / ")} {c.api.path} · {c.api.request} →{" "}
          {c.api.response} · {c.api.error}
        </p>
        <p>
          {c.storage.engine} · {c.storage.table} ({c.storage.columns.join(", ")}
          ). {c.storage.migration}
        </p>
        {Object.entries(c.owners).map(([role, files]) => (
          <p key={role}>
            <strong>{role}</strong> · {files.join(", ")}
          </p>
        ))}
        <code>{c.digest}</code>
      </details>
    </section>
  );
}
