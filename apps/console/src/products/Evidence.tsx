import { Guidance } from "./Conversation";
import { useState } from "react";
import type { Product } from "./Workspace";

const prompts = {
  question: "Which alternative could already meet this goal?",
  disprove: "What would disprove the need?",
  buy: "Buy an existing solution",
  adapt: "Adapt a tool",
  wait: "Do nothing",
  build: "Build from scratch",
  competitors: "Competing products or manual alternatives",
  monetization: "Pricing or revenue assumptions",
  integrations: "Services and integrations needed",
  operating_cost: "Expected running costs and assumptions",
  privacy: "Data and privacy risks",
  experiment: "Smallest test that could disprove the idea",
  stop: "What result would make you stop?",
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
    as_of: number;
    confidence?: string;
    permitted_use?: string;
    digest: string;
    claim: string;
    opposition: string;
    uncertainty: string;
    owner: string;
  };
};
export type Research = {
  research?: { plan: Plan; outcome: string; demand?: string };
  cards?: Source[];
};
export type Command = (action: string, fields: object) => Promise<void>;
const branches = {
  market: "Market analyst",
  research: "User researcher",
  feasibility: "Feasibility engineer",
};
type Suggestion = Record<string, string>;
function Questions({
  doc,
  disabled,
  choose,
}: {
  doc: Product;
  disabled: boolean;
  choose: (text: string) => void;
}) {
  const [branch, select] = useState("market"),
    [proposal, show] = useState<{
      candidate?: Suggestion;
      simulation?: boolean;
    }>({});
  const candidate = proposal.candidate;
  return (
    <details>
      <summary>Plan a research question with AI</summary>
      <p>
        Ask one specialist at a time. Suggestions are unverified. No query runs
        automatically and no interview is implied.
      </p>
      <label>
        Specialist
        <select
          disabled={disabled}
          value={branch}
          onChange={(e) => {
            select(e.target.value);
            show({});
          }}
        >
          {Object.entries(branches).map(([id, name]) => (
            <option key={id} value={id}>
              {name}
            </option>
          ))}
        </select>
      </label>
      <Guidance<Suggestion>
        key={branch}
        task={branch}
        doc={doc}
        disabled={disabled}
        update={show}
      />
      {candidate && (
        <>
          <p className="tag">
            {proposal.simulation ? "Simulation" : "Model proposal"} ·{" "}
            {candidate.confidence} confidence
          </p>
          <h3>{candidate.query}</h3>
          {[
            "workaround",
            "competitors",
            "monetization",
            "experiment",
            "assumptions",
            "integrations",
            "operating_cost",
            "privacy",
            "risks",
            "opposition",
            "limitation",
            "method",
          ].map(
            (k) =>
              candidate[k] && (
                <p key={k}>
                  <strong>{k.replace("_", " ")}</strong> · {candidate[k]}
                </p>
              ),
          )}
          <button disabled={disabled} onClick={() => choose(candidate.query)}>
            Use question in my plan
          </button>
        </>
      )}
    </details>
  );
}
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
  const [question, setQuestion] = useState(doc.research?.plan.question || "");
  const [url, choose] = useState(""),
    [busy, lock] = useState(false),
    [error, fail] = useState("");
  async function act(action: string, fields: object) {
    lock(true);
    fail("");
    try {
      await save(action, fields);
    } catch (e) {
      fail(
        (e as Error).message.includes("hourly")
          ? (e as Error).message
          : "Could not save. Check the current version and excerpt rights. If the source is unavailable or unsafe, use a manual entry.",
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
      <p>
        Competitor listings alone cannot establish demand.{" "}
        {doc.research?.demand}
      </p>
      {doc.research && <p role="status">Next step · {doc.research.outcome}</p>}
      {!stale && (
        <Questions
          doc={doc}
          disabled={!!editing || busy}
          choose={(q) => {
            setQuestion(q);
            begin("plan");
          }}
        />
      )}
      <details open={editing === "plan" || undefined}>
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
                  {...(k === "question"
                    ? {
                        value: question,
                        onChange: (e) => setQuestion(e.target.value),
                      }
                    : {
                        defaultValue:
                          doc.research?.plan[k as keyof typeof prompts],
                      })}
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
                  {c.provenance.url} · {c.provenance.owner} · Saved{" "}
                  {new Date(c.provenance.captured * 1000).toLocaleString()}
                </p>
                <p>
                  {c.provenance.position} · {c.provenance.claim}
                </p>
                <p>
                  Source date ·{" "}
                  {new Date(c.provenance.as_of * 1000).toLocaleString()} · For{" "}
                  {c.provenance.permitted_use || c.branch} only · Confidence{" "}
                  {c.provenance.confidence || "unknown"}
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
                excerpt up to 600 bytes, expires within 24 hours. The project
                can attempt 12 reads per UTC hour, including failed reads.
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
            <label>
              Confidence in the claim
              <select name="confidence">
                <option>unknown</option>
                <option>low</option>
                <option>medium</option>
                <option>high</option>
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

export type CreatorEvidence = {
  source: string;
  excerpt: string;
  quote: { start: number; end: number; text: string };
  uncertainty: string;
  permission: boolean;
  retrieved: number;
  expires: number;
};
export function SuppliedExcerpt({
  evidence,
  commit,
  open,
  close,
}: {
  evidence?: CreatorEvidence;
  commit: import("./Conversation").Commit;
  open: boolean;
  close: () => void;
}) {
  const [source, name] = useState(""),
    [excerpt, write] = useState(""),
    [quote, select] = useState(""),
    [uncertainty, edit] = useState(""),
    [permission, allow] = useState(false);
  if (evidence)
    return (
      <section>
        <h2>Supplied evidence</h2>
        <blockquote>{evidence.quote.text}</blockquote>
        <p>
          {evidence.source} · Supplied{" "}
          {new Date(evidence.retrieved * 1000).toLocaleDateString()} ·
          Permission until{" "}
          {new Date(evidence.expires * 1000).toLocaleDateString()}
        </p>
        <p>Uncertainty · {evidence.uncertainty}</p>
        <details>
          <summary>Check against original excerpt</summary>
          <p>{evidence.excerpt}</p>
        </details>
        <button
          onClick={() => {
            if (
              window.confirm(
                "Remove this excerpt, related suggestions and the current release decision?",
              )
            )
              commit("withdraw");
          }}
        >
          Withdraw evidence
        </button>
      </section>
    );
  if (!open)
    return <p className="tag">Unvalidated hypothesis · No evidence supplied</p>;
  const offset = excerpt.indexOf(quote);
  const start = Array.from(excerpt.slice(0, offset)).length;
  const unique =
    offset >= 0 && excerpt.lastIndexOf(quote) === offset && !!quote.trim();
  return (
    <section>
      <h2>Add a source</h2>
      <p>
        Use a fictional excerpt you may share. Saving it replaces any release
        decision. No public search runs here.
      </p>
      <label>
        Source name
        <input
          maxLength={120}
          value={source}
          onChange={(e) => name(e.target.value)}
        />
      </label>
      <label>
        Supplied excerpt
        <textarea
          maxLength={600}
          value={excerpt}
          onChange={(e) => write(e.target.value)}
        />
      </label>
      <label>
        Exact supporting words
        <input value={quote} onChange={(e) => select(e.target.value)} />
      </label>
      {quote && !unique && (
        <p role="alert">
          Copy a passage that occurs exactly once in the excerpt.
        </p>
      )}
      <label>
        What remains uncertain?
        <input
          value={uncertainty}
          maxLength={300}
          onChange={(e) => edit(e.target.value)}
        />
      </label>
      <label>
        <input
          type="checkbox"
          checked={permission}
          onChange={(e) => allow(e.target.checked)}
        />{" "}
        I have permission to use this excerpt for 30 days in this workspace and
        to include the selected words in reviewed simulations.
      </label>
      <button
        className="primary"
        disabled={
          !permission || !source.trim() || !uncertainty.trim() || !unique
        }
        onClick={() =>
          commit("supply", {
            evidence: {
              source,
              excerpt,
              quote: {
                text: quote,
                start,
                end: start + Array.from(quote).length,
              },
              uncertainty,
              permission,
            },
          })
        }
      >
        Save evidence
      </button>
      <button onClick={close}>Cancel</button>
    </section>
  );
}
