import { useState } from "react";
import type { Product } from "./Workspace";
import type { Command } from "./Evidence";
import { Advisor } from "./Advisor";

type Profile = {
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
  architecture?: { profile: Profile; digest: string; reason: string };
};
export function Architecture({ doc, save }: { doc: Product; save: Command }) {
  const [reason, edit] = useState(""),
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
          <Advisor doc={doc} task="lead" />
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
