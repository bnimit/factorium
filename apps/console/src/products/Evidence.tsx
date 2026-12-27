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

const kinds = {
  observation: "Observation",
  participant: "Participant feedback",
  reference: "Reference",
};
type Snapshot = {
  id: string;
  source: string;
  kind: keyof typeof kinds;
  purpose: string;
  excerpt: string;
  retrieved: number;
  expires: number;
};
type Statement = { claim: string; uncertainty: string };
export type Study = {
  gap: boolean;
  conflict: boolean;
  sources: Snapshot[];
  hypotheses: Statement[];
  claims: (Statement & {
    source_id: string;
    position: string;
    quote: { text: string };
  })[];
};
export type TrialAction = (action: string, payload: object) => Promise<void>;

function SnapshotForm({ act }: { act: TrialAction }) {
  const [source, name] = useState(""),
    [excerpt, write] = useState(""),
    [purpose, select] = useState("discovery"),
    [kind, choose] = useState("observation"),
    [permission, allow] = useState(false),
    [consent, agree] = useState(false),
    [date, stamp] = useState(() =>
      new Date(Date.now() - new Date().getTimezoneOffset() * 60000)
        .toISOString()
        .slice(0, 16),
    ),
    [days, duration] = useState(1);
  const retrieved = Math.floor(new Date(date).getTime() / 1000),
    expires = retrieved + days * 86400;
  const valid = retrieved <= Date.now() / 1000 && expires > Date.now() / 1000;
  return (
    <div
      onChangeCapture={(e) => {
        if ((e.target as HTMLInputElement).type !== "checkbox") {
          allow(false);
          agree(false);
        }
      }}
    >
      <p>
        Use only a short excerpt you can share. Remove names, links and other
        identifying details. No web search runs.
      </p>
      <label>
        Source name
        <input
          maxLength={100}
          value={source}
          onChange={(e) => name(e.target.value)}
        />
      </label>
      <label>
        Source type
        <select value={kind} onChange={(e) => choose(e.target.value)}>
          {Object.entries(kinds).map(([k, label]) => (
            <option key={k} value={k}>
              {label}
            </option>
          ))}
        </select>
      </label>
      <label>
        Permitted excerpt
        <textarea
          rows={3}
          value={excerpt}
          maxLength={600}
          onChange={(e) => write(e.target.value)}
        />
      </label>
      <label>
        Permitted purpose
        <select value={purpose} onChange={(e) => select(e.target.value)}>
          <option value="discovery">Discovery only</option>
          <option value="feasibility">Feasibility review</option>
        </select>
      </label>
      <label>
        Retrieved at (local time)
        <input
          type="datetime-local"
          value={date}
          onChange={(e) => stamp(e.target.value)}
        />
      </label>
      <label>
        Permission from retrieval
        <select value={days} onChange={(e) => duration(Number(e.target.value))}>
          <option value={1}>24 hours</option>
          <option value={7}>7 days</option>
        </select>
      </label>
      {!valid && (
        <p role="alert">
          Choose a past retrieval time with permission still in effect.
        </p>
      )}
      {kind === "participant" && (
        <label>
          <input
            type="checkbox"
            checked={consent}
            onChange={(e) => agree(e.target.checked)}
          />{" "}
          The participant agreed to this use
        </label>
      )}
      <label>
        <input
          type="checkbox"
          checked={permission}
          onChange={(e) => allow(e.target.checked)}
        />{" "}
        I have permission for this purpose and period
      </label>
      <button
        className="primary"
        disabled={
          !source.trim() ||
          !excerpt.trim() ||
          !valid ||
          !permission ||
          (kind === "participant" && !consent)
        }
        onClick={() =>
          act("approve_snapshot", {
            source,
            excerpt,
            kind,
            purpose,
            retrieved,
            expires,
            permission,
            participant_consent: consent,
          })
        }
      >
        Approve snapshot
      </button>
    </div>
  );
}

function FindingForm({ item, act }: { item?: Snapshot; act: TrialAction }) {
  const [quote, edit] = useState(""),
    [claim, write] = useState(""),
    [uncertainty, explain] = useState(""),
    [position, pick] = useState("support");
  const excerpt = item?.excerpt ?? "",
    offset = excerpt.indexOf(quote);
  const unique =
    !!quote.trim() && offset >= 0 && excerpt.lastIndexOf(quote) === offset;
  const start = Array.from(excerpt.slice(0, offset)).length;
  return (
    <>
      {item && (
        <>
          <label>
            Exact quote
            <textarea value={quote} onChange={(e) => edit(e.target.value)} />
          </label>
          {quote && !unique && (
            <p>Copy a unique, exact passage from this excerpt.</p>
          )}
          <label>
            Effect on the idea
            <select value={position} onChange={(e) => pick(e.target.value)}>
              <option value="support">Supports it</option>
              <option value="contrary">Challenges it</option>
            </select>
          </label>
        </>
      )}
      <label>
        {item ? "Finding" : "Assumption"}
        <textarea
          maxLength={350}
          value={claim}
          onChange={(e) => write(e.target.value)}
        />
      </label>
      <label>
        What remains uncertain?
        <input
          value={uncertainty}
          maxLength={300}
          onChange={(e) => explain(e.target.value)}
        />
      </label>
      <button
        className="primary"
        disabled={!claim.trim() || !uncertainty.trim() || (!!item && !unique)}
        onClick={() =>
          item
            ? act("cite", {
                source_id: item.id,
                quote: {
                  start,
                  end: start + Array.from(quote).length,
                  text: quote,
                },
                position,
                claim,
                uncertainty,
              })
            : act("hypothesis", { claim, uncertainty })
        }
      >
        {item ? "Save citation" : "Save hypothesis"}
      </button>
    </>
  );
}

export function TrialEvidence({
  study,
  act,
  paused,
}: {
  study: Study;
  act: TrialAction;
  paused: boolean;
}) {
  const [form, show] = useState("");
  const cancel = <button onClick={() => show("")}>Cancel</button>;
  return (
    <section className="trial-study">
      <h2>Research and evidence</h2>
      {study.gap && (
        <p role="status">
          <strong>No cited evidence yet</strong>
          <br />
          Record an assumption or cite a permitted snapshot. An assumption
          cannot verify a claim.
        </p>
      )}
      {study.conflict && (
        <p className="trial-limit">
          Sources disagree. Compare their quotes and limitations before relying
          on either.
        </p>
      )}
      {study.hypotheses.map((h, i) => (
        <p key={i}>
          Hypothesis · <strong>{h.claim}</strong>
          <br />
          {h.uncertainty}
        </p>
      ))}
      {study.sources.map((item) => (
        <section key={item.id} className="trial-source">
          <small>
            {kinds[item.kind]} · {item.purpose} only
          </small>
          <strong>{item.source}</strong>
          <blockquote>{item.excerpt}</blockquote>
          <small>
            Retrieved {new Date(item.retrieved * 1000).toLocaleString()}
            <br />
            Expires {new Date(item.expires * 1000).toLocaleString()}
          </small>
          {study.claims
            .filter((c) => c.source_id === item.id)
            .map((c, i) => (
              <p key={i}>
                {c.position === "support" ? "Supports" : "Challenges"} ·{" "}
                <strong>{c.claim}</strong>
                <br />“{c.quote.text}”<br />
                {c.uncertainty}
              </p>
            ))}
          {form === item.id ? (
            <>
              <FindingForm item={item} act={act} />
              {cancel}
            </>
          ) : (
            !form &&
            !paused && (
              <button onClick={() => show(item.id)}>Cite this source</button>
            )
          )}
          {form === "withdraw-" + item.id ? (
            <>
              <p>
                Erase this excerpt and its citations? You’ll need to check
                feasibility again.
              </p>
              <button
                onClick={() => act("withdraw_source", { source_id: item.id })}
              >
                Confirm withdrawal
              </button>
              {cancel}
            </>
          ) : (
            <button onClick={() => show("withdraw-" + item.id)}>
              Withdraw source
            </button>
          )}
        </section>
      ))}
      {!paused &&
        (!form ? (
          <>
            <button onClick={() => show("snapshot")}>Add snapshot</button>
            <button onClick={() => show("hypothesis")}>Add hypothesis</button>
          </>
        ) : form === "snapshot" ? (
          <>
            <SnapshotForm act={act} />
            {cancel}
          </>
        ) : form === "hypothesis" ? (
          <>
            <FindingForm act={act} />
            {cancel}
          </>
        ) : null)}
    </section>
  );
}
