import { useState } from "react";
import type { Product } from "./Workspace";

type Advice = Record<string, string>;
type Preview = {
  digest: string;
  envelope: unknown;
  comparison?: unknown;
  selection: unknown;
  tariff: { model: string; provider: string };
  maximum: number;
};
type Job = {
  tariff: Preview["tariff"];
  book: string;
  revision: number;
  agent: string;
  state: string;
  candidate?: Advice;
};
async function discovery<T>(command?: object): Promise<T> {
  const r = await fetch("/v1/discoveries", {
    method: "POST",
    cache: "no-store",
    headers: { "Content-Type": "application/json", "X-Factorium": "pilot" },
    body: JSON.stringify(
      command ? { action: "book", command } : { action: "list" },
    ),
  });
  if (!r.ok) {
    if ([401, 403].includes(r.status))
      window.dispatchEvent(new Event("locked"));
    throw Error(
      "Request unavailable. Check the saved version, model key, permissions and remaining budget. You can continue manually.",
    );
  }
  return r.json();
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
  onSuggestion?: (a: Advice) => void;
}) {
  const [provider, setProvider] = useState("openai"),
    [busy, lock] = useState(false),
    [error, fail] = useState("");
  const [proposal, preview] = useState<{ input: object; plan: Preview }>();
  const [job, show] = useState<Job>();
  async function act(op: string) {
    lock(true);
    fail("");
    try {
      if (op === "preview") {
        preview(undefined);
        const input = {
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
        preview({ input, plan: await discovery<Preview>({ ...input, op }) });
      } else {
        if (op === "send" && proposal) {
          await discovery({
            ...proposal.input,
            op,
            consent: true,
            digest: proposal.plan.digest,
          });
          preview(undefined);
        }
        const list = await discovery<{ items: Job[] }>();
        const result = list.items.find(
          (x) =>
            x.agent === task &&
            x.book === doc.id &&
            x.revision === doc.revision,
        );
        show(result);
        if (!result) fail("No request for this version.");
      }
    } catch (e) {
      fail((e as Error).message);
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
      {job && (
        <p role="status">
          Request · {job.state} · {job.tariff.provider} / {job.tariff.model}
        </p>
      )}
      {job?.candidate && (
        <>
          <h3>Unconfirmed suggestion</h3>
          {Object.entries(job.candidate).map(([k, v]) => (
            <p key={k}>
              <b>{k}</b> · {v}
            </p>
          ))}
          {onSuggestion && (
            <button onClick={() => onSuggestion(job.candidate!)}>
              Try suggestion
            </button>
          )}
        </>
      )}
    </details>
  );
}
