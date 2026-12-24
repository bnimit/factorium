import { useState } from "react";
import type { Product } from "./Workspace";

import { discover } from "./Conversation";
export type Advice = Record<string, string>;
type Preview = {
  digest: string;
  envelope: unknown;
  comparison?: unknown;
  selection: unknown;
  tariff: { model: string; provider: string };
  maximum: number;
};
export type Job = {
  digest: string;
  simulation: boolean;
  state: string;
  candidate?: Advice;
};
export function Rationale({ reply }: { reply: Job }) {
  return (
    <>
      <p>
        {reply.simulation ? "Simulated" : "AI"} advice · Check against the saved
        requirements and available capabilities.
      </p>
      {Object.entries(reply.candidate || {}).map(([k, v]) => (
        <p key={k}>
          <strong>{k.replaceAll("_", " ")}</strong> · {v}
        </p>
      ))}
    </>
  );
}
export function Advisor({
  doc,
  task,
  instruction = "",
  onSuggestion,
}: {
  doc: Product;
  task: string;
  instruction?: string;
  onSuggestion: (a: Advice, digest: string) => void;
}) {
  const [provider, setProvider] = useState("openai"),
    [busy, lock] = useState(false),
    [error, fail] = useState("");
  const [proposal, preview] = useState<{ input: object; plan: Preview }>();
  const [job, show] = useState<Job>();
  async function act(op: string) {
    lock(true);
    fail("");
    show(undefined);
    try {
      if (op === "preview") {
        preview(undefined);
        const input = {
          workspace: true,
          key: crypto.randomUUID(),
          id: doc.id,
          revision: doc.revision,
          provider,
          mode: "exact",
          grant: "",
          task,
          text: doc.goal,
          instruction,
        };
        preview({ input, plan: await discover<Preview>({ ...input, op }) });
      } else {
        if (op === "send" && proposal) {
          await discover({
            ...proposal.input,
            op,
            consent: true,
            digest: proposal.plan.digest,
          });
          preview(undefined);
        }
        const result = await discover<Job>({
          op: "suggestion",
          id: doc.id,
          revision: doc.revision,
          task,
        });
        if (result.digest) show(result);
        else fail("No request for this version.");
      }
    } catch {
      fail(
        "Check the saved version, model key, permissions and budget. You can continue manually.",
      );
    } finally {
      lock(false);
    }
  }
  return (
    <details>
      <summary>
        Ask the {task === "lead" ? "technical lead" : "designer"} · optional AI
      </summary>
      <p>
        {task === "lead"
          ? "Includes the goal, exclusions, capabilities and eligible technical plans."
          : "Includes the goal, first release actions, chosen profile, saved layout and your request."}{" "}
        Uses your discovery allowance. Review the exact request before sending
        it for independent approval. Withdraw pending requests in Discovery.
      </p>
      <fieldset disabled={busy}>
        <label>
          Provider
          <select
            value={provider}
            onChange={(e) => {
              setProvider(e.target.value);
              preview(undefined);
            }}
          >
            <option value="openai">OpenAI</option>
            <option value="anthropic">Anthropic</option>
          </select>
        </label>
        <button onClick={() => void act("preview")}>
          Preview model request
        </button>
        {proposal && (
          <>
            <p>
              {proposal.plan.tariff.provider} / {proposal.plan.tariff.model} ·
              maximum ${(proposal.plan.maximum / 1e6).toFixed(6)}
            </p>
            {proposal.plan.comparison != null && (
              <details>
                <summary>Local route comparison only</summary>
                <pre>{JSON.stringify(proposal.plan.comparison, null, 2)}</pre>
              </details>
            )}
            <pre>{JSON.stringify(proposal.plan.selection, null, 2)}</pre>
            <pre>{JSON.stringify(proposal.plan.envelope, null, 2)}</pre>
            <button onClick={() => void act("send")}>
              I consent · request review
            </button>
          </>
        )}
        <button onClick={() => void act("refresh")}>Refresh advice</button>
      </fieldset>
      {error && <p role="alert">{error}</p>}
      {job && <p role="status">Request · {job.state}</p>}
      {job?.candidate && (
        <>
          <h3>Unconfirmed suggestion</h3>
          <Rationale reply={job} />
          <button
            disabled={busy}
            onClick={() => onSuggestion(job.candidate!, job.digest)}
          >
            {task === "lead" ? "Use suggested reason" : "Try suggestion"}
          </button>
        </>
      )}
    </details>
  );
}
