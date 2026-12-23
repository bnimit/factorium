import { useState } from "react";
import type { Product } from "./Workspace";

const prompts = {
  question: "Which alternative could already meet this goal?",
  disprove: "What would disprove the need?",
  buy: "Buy an existing solution",
  adapt: "Adapt a tool",
  wait: "Do nothing",
  build: "Build from scratch",
};
type Plan = Record<keyof typeof prompts, string> & { personal: boolean };
type Source = {
  id: string;
  source: string;
  excerpt: string;
  kind: string;
  branch: string;
  expires: number;
  provenance?: {
    url?: string;
    classification: string;
    position: string;
    captured: number;
    digest: string;
    claim: string;
    opposition: string;
    uncertainty: string;
    owner: string;
  };
};
export type Research = {
  research?: { plan: Plan; outcome: string };
  cards?: Source[];
};
export type Command = (action: string, fields: object) => Promise<void>;
export function Evidence({
  doc,
  sources,
  save,
  editing,
  begin,
  stale,
}: {
  doc: Product;
  sources: string[];
  save: Command;
  editing: string;
  begin: (s: string) => void;
  stale: boolean;
}) {
  const [url, choose] = useState(""),
    [busy, lock] = useState(false),
    [error, fail] = useState("");
  async function act(action: string, fields: object) {
    lock(true);
    fail("");
    try {
      await save(action, fields);
    } catch {
      fail(
        "Could not save. Check the current version and excerpt rights. If the source is unavailable or unsafe, use a manual entry.",
      );
    } finally {
      lock(false);
    }
  }
  return (
    <section>
      <h2>Compare your options</h2>
      <p>
        For “{doc.goal}”, what can you learn before building? Changing evidence
        reopens assessments and review. Withdrawal clears old content.
      </p>
      {doc.research && <p role="status">Next step · {doc.research.outcome}</p>}
      <details>
        <summary>Research plan</summary>
        <fieldset
          disabled={editing === "source"}
          onChange={() => begin("plan")}
        >
          <form
            onSubmit={(e) => {
              e.preventDefault();
              const data = new FormData(e.currentTarget);
              void act("research_plan", {
                plan: {
                  ...Object.fromEntries(data),
                  personal: data.has("personal"),
                },
              });
            }}
          >
            {Object.entries(prompts).map(([k, label]) => (
              <label key={k}>
                {label}
                <textarea
                  name={k}
                  required
                  maxLength={350}
                  defaultValue={doc.research?.plan[k as keyof typeof prompts]}
                />
              </label>
            ))}
            <label>
              <input
                name="personal"
                type="checkbox"
                defaultChecked={doc.research?.plan.personal}
              />{" "}
              Personal use only
            </label>
            <button disabled={busy}>Save research plan</button>
          </form>
        </fieldset>
      </details>
      {!stale &&
        doc.cards?.map((c) => (
          <details key={c.id}>
            <summary>
              {c.branch} · {c.provenance?.classification || c.kind} · {c.source}
            </summary>
            <blockquote>{c.excerpt}</blockquote>
            <p>Expires {new Date(c.expires * 1000).toLocaleString()}</p>
            {c.provenance && (
              <>
                <p>
                  {c.provenance.url} · {c.provenance.owner} ·{" "}
                  {new Date(c.provenance.captured * 1000).toLocaleString()}
                </p>
                <p>
                  {c.provenance.position} · {c.provenance.claim}
                </p>
                <p>Opposition · {c.provenance.opposition}</p>
                <p>Uncertainty · {c.provenance.uncertainty}</p>
                <code>{c.provenance.digest}</code>
              </>
            )}
          </details>
        ))}
      {!!doc.cards?.length && (
        <button
          disabled={busy || !!editing}
          onClick={() => {
            if (confirm("Withdraw all sources and clear dependent work?"))
              void act("withdraw_sources", {});
          }}
        >
          Withdraw all sources
        </button>
      )}
      <details>
        <summary>Add evidence</summary>
        <fieldset
          disabled={editing === "plan"}
          onChange={() => begin("source")}
        >
          <form
            onSubmit={(e) => {
              e.preventDefault();
              const data = new FormData(e.currentTarget);
              void act(url ? "collect" : "record", {
                ...Object.fromEntries(data),
                url,
                consent: data.has("consent"),
                expires: Math.floor(Date.now() / 1000) + 86400,
                classification: url ? "reported" : data.get("classification"),
              });
            }}
          >
            <label>
              Destination
              <select value={url} onChange={(e) => choose(e.target.value)}>
                <option value="">Manual entry · no network</option>
                {sources.map((s) => (
                  <option key={s}>{s}</option>
                ))}
              </select>
            </label>
            {url ? (
              <p>
                Public GET · {url} · No query terms or idea text. One reported
                excerpt up to 600 characters, expires within 24 hours.
              </p>
            ) : (
              <>
                <label>
                  Source name
                  <input name="source" required maxLength={100} />
                </label>
                <label>
                  Exact excerpt
                  <textarea required name="excerpt" maxLength={600} />
                </label>
                <label>
                  Evidence type
                  <select name="classification">
                    <option>reported</option>
                    <option>observed</option>
                    <option>measured</option>
                    <option>synthetic</option>
                  </select>
                </label>
              </>
            )}
            <label>
              Permitted assessment
              <select name="branch">
                <option>market</option>
                <option>research</option>
                <option>feasibility</option>
              </select>
            </label>
            <label>
              Relationship to need
              <select name="position">
                <option>support</option>
                <option>alternative</option>
                <option>contrary</option>
              </select>
            </label>
            {["claim", "opposition", "uncertainty"].map((k) => (
              <label key={k}>
                {k}
                <textarea name={k} required maxLength={350} />
              </label>
            ))}
            <p>
              Fictional or permitted public data · $0 · one day maximum. A
              separate approval is needed to send this to a model.
            </p>
            <label key={url}>
              <input required type="checkbox" name="consent" /> I authorize this{" "}
              {url ? "retrieval and " : ""}use of the excerpt.
            </label>
            <button disabled={busy}>
              {url ? "Retrieve and save" : "Save manual evidence"}
            </button>
          </form>
        </fieldset>
      </details>
      {error && <p role="alert">{error}</p>}
    </section>
  );
}
