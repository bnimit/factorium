import { useEffect, useState } from "react";
import type { Product } from "./Workspace";
import type { Command } from "./Evidence";

type Question = {
  field: string;
  question: string;
  why: string;
  recommendation?: string;
  consequence?: string;
};
type Brief = Record<
  "outcome" | "audience" | "constraints" | "exclusions" | "unknowns",
  string
>;
export type ConversationData = {
  intent?: Brief;
  grant?: string;
  round: number;
};
type Proposal = Brief & {
  questions: Question[];
  understanding: string;
  confidence: string;
  quote: string;
  conflicts: string;
};
type Status<T> = {
  simulation?: boolean;
  digest?: string;
  state?: string;
  candidate?: T;
};
type Quote = {
  digest: string;
  maximum: number;
  tariff: { model: string; provider: string };
  scope?: { max_micros: number };
  envelope: object;
  selection: object;
};
export async function discover<T>(command: object): Promise<T> {
  const res = await fetch("/v1/discoveries", {
    method: "POST",
    headers: { "Content-Type": "application/json", "X-Factorium": "pilot" },
    body: JSON.stringify({ action: "book", command }),
    cache: "no-store",
  });
  if (res.status === 401 || res.status === 403)
    window.dispatchEvent(new Event("locked"));
  if (!res.ok)
    throw Error(
      "Check the current revision, permissions and provider settings. You can continue manually.",
    );
  return res.json();
}
const money = (n: number) => "$" + (n / 1000000).toFixed(6);
export function Guidance<T>({
  doc,
  task,
  sessions = false,
  title,
  disclosure,
  instruction,
  disabled,
  update,
}: {
  doc: Product;
  task: string;
  sessions?: boolean;
  title?: string;
  disclosure?: string;
  instruction?: string;
  disabled: boolean;
  update: (s: Status<T>) => void;
}) {
  const [provider, choose] = useState("openai"),
    [session, limit] = useState(false),
    [busy, lock] = useState(false),
    [error, fail] = useState(""),
    [status, set] = useState<Status<T>>({}),
    [preview, show] = useState<{ quote: Quote; args: object }>();
  const intake = task === "intake";
  const ref = { id: doc.id, revision: doc.revision, task };
  useEffect(() => {
    let active = true,
      timer: number;
    async function refresh() {
      try {
        const data = await discover<Status<T>>({ ...ref, op: "suggestion" });
        if (!active) return;
        set(data);
        update(data);
        if (["review", "sending", "queued"].includes(data.state || ""))
          timer = window.setTimeout(refresh, 2200);
      } catch {
        if (active)
          fail("No current suggestion. Check Discovery or continue manually.");
      }
    }
    void refresh();
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [doc.revision, task, status.digest]);
  async function ask() {
    lock(true);
    fail("");
    try {
      if (preview) {
        const sent = await discover<{ digest: string }>({
          ...preview.args,
          op: "send",
          consent: true,
          digest: preview.quote.digest,
        });
        set({ ...sent, state: "review" });
        show(undefined);
      } else {
        const args = {
          ...ref,
          workspace: true,
          instruction,
          provider,
          mode: session ? "session" : "exact",
          grant: session ? doc.grant || "" : "",
          key: crypto.randomUUID(),
          text: intake ? doc.note : doc.goal,
          refs: [],
        };
        const quote = await discover<Quote>({ ...args, op: "preview" });
        show({ quote, args });
      }
    } catch (e) {
      fail((e as Error).message);
    } finally {
      lock(false);
    }
  }
  return (
    <fieldset disabled={busy || disabled} className="guidance">
      {status.state ? (
        <p role="status">
          Discovery · {status.state}{" "}
          {status.state === "review" &&
            "· Waiting for the independent reviewer"}
        </p>
      ) : (
        <>
          <details open={!!preview || undefined}>
            <summary>
              {title ||
                (intake
                  ? "Ask AI about this note"
                  : "Ask for a research question")}
            </summary>
            <p>
              Optional. Nothing is sent to a model until you request review and
              a reviewer authorizes it.{" "}
              {disclosure ||
                (intake
                  ? "Includes your saved note and answers."
                  : "Includes the goal and exclusions only.")}
            </p>
            <label>
              Provider
              <select
                value={provider}
                onChange={(e) => {
                  choose(e.target.value);
                  show(undefined);
                }}
              >
                <option value="openai">OpenAI</option>
                <option value="anthropic">Anthropic</option>
              </select>
            </label>
            {sessions && (!doc.round || doc.grant) && (
              <label>
                <input
                  type="checkbox"
                  checked={session}
                  onChange={(e) => {
                    limit(e.target.checked);
                    show(undefined);
                  }}
                />{" "}
                Simulate one approval for up to three requests about this note
              </label>
            )}
            {preview && (
              <>
                <p>
                  {preview.quote.tariff.provider} · {preview.quote.tariff.model}{" "}
                  · up to {money(preview.quote.maximum)} per request{" "}
                  {preview.quote.scope &&
                    " · session ceiling " +
                      money(preview.quote.scope.max_micros)}
                </p>
                <details>
                  <summary>Exact request and model selection</summary>
                  <pre>
                    {JSON.stringify(
                      [preview.quote.envelope, preview.quote.selection],
                      null,
                      2,
                    )}
                  </pre>
                </details>
                <button onClick={() => show(undefined)}>Cancel preview</button>
              </>
            )}
            <button onClick={() => void ask()}>
              {preview
                ? session && doc.grant
                  ? "Send within approved session"
                  : "Request independent review"
                : "Preview request"}
            </button>
          </details>
        </>
      )}
      {error && <p role="alert">{error}</p>}
    </fieldset>
  );
}

const manual: Question[] = [
  {
    field: "audience",
    question: "Who needs this most?",
    why: "This helps you choose whose needs come first.",
  },
  {
    field: "outcome",
    question: "What would a good first result look like?",
    why: "You can use this to check whether the idea works.",
  },
  {
    field: "privacy",
    question: "What needs to stay private?",
    why: "This affects what the product can store or share.",
  },
  {
    field: "scope",
    question: "What should the first version leave out?",
    why: "A smaller first version is easier to test.",
  },
];
const labels: Brief = {
  outcome: "First outcome",
  audience: "Audience",
  constraints: "Constraints",
  exclusions: "Leave out",
  unknowns: "Still unknown",
};
export function Conversation({
  doc,
  sessions,
  save,
  begin,
  editing,
  disabled,
}: {
  doc: Product;
  sessions: boolean;
  save: Command;
  begin: (s: string) => void;
  editing: string;
  disabled: boolean;
}) {
  const [status, update] = useState<Status<Proposal>>({}),
    [answer, type] = useState(""),
    [brief, set] = useState<Brief>(),
    [error, fail] = useState(""),
    [pause, stop] = useState(false),
    [fixed, fix] = useState<Question>();
  const answers = doc.answers;
  const unsure = (s: string) => s === "Unsure" || s === "Skipped";
  const skipped = Object.values(answers).filter(unsure).length;
  const value = (k: string) => (unsure(answers[k]) ? "" : answers[k] || "");
  const ai = status.candidate;
  const question =
    fixed ||
    (ai
      ? ai.questions[0]
      : manual.find(
          (q) =>
            !answers[q.field] &&
            !(doc.goal && q.field === "outcome") &&
            !(doc.excluded && q.field === "scope"),
        ));
  async function commit(action: string, data: object) {
    try {
      await save(action, data);
    } catch {
      fail(
        "Could not save this version. Compare the saved draft before trying again.",
      );
    }
  }
  function respond(v: string) {
    if (!question) return;
    const guided = ai?.questions[0] === question && doc.round < 2;
    void commit(guided ? "answer" : "clarify", {
      field: question.field,
      value: v,
      ...(guided ? { source: status.digest } : {}),
    });
  }
  function review() {
    begin("conversation");
    const known = (s?: string) => (s && !/^unknown$/i.test(s) ? s : "");
    set(
      doc.intent || {
        outcome: doc.goal || value("outcome") || known(ai?.outcome) || doc.note,
        audience: value("audience") || known(ai?.audience),
        constraints: [value("privacy"), known(ai?.constraints)]
          .filter(Boolean)
          .join(" · "),
        exclusions: doc.excluded || value("scope") || known(ai?.exclusions),
        unknowns: [
          ai?.unknowns,
          ...Object.keys(answers).filter((k) => unsure(answers[k])),
        ]
          .filter(Boolean)
          .join(" · "),
      },
    );
  }
  return (
    <fieldset className="conversation" disabled={disabled}>
      {Object.entries(answers).map(([k, v]) => (
        <p key={k}>
          <strong>{k}</strong> · {v}
        </p>
      ))}
      {pause ? (
        <>
          <p>
            Paused. Your saved note and answers will be here when you return.
          </p>
          <button onClick={() => stop(false)}>Continue</button>
        </>
      ) : brief ? (
        <form
          onSubmit={(e) => {
            e.preventDefault();
            void commit("review_intent", {
              brief,
              confirmed: true,
              accept: true,
            });
          }}
        >
          <h3>Review your brief</h3>
          <p>
            Correct any guesses. Leave uncertain details under Still unknown.
          </p>
          {(Object.keys(labels) as (keyof Brief)[]).map((k) => (
            <label key={k}>
              {labels[k]}
              <textarea
                aria-label={labels[k]}
                value={brief[k]}
                maxLength={k === "outcome" ? 1000 : 800}
                required={k === "outcome"}
                onChange={(e) => set({ ...brief, [k]: e.target.value })}
              />
            </label>
          ))}
          <button
            type="button"
            onClick={() =>
              void commit("review_intent", { brief, confirmed: false })
            }
          >
            Save provisional brief
          </button>
          <label>
            <input type="checkbox" required /> I confirm the outcome and stated
            limits. Open questions remain unresolved.
          </label>
          <button className="primary">Confirm brief</button>
        </form>
      ) : (
        <>
          {doc.intent && (
            <p className="tag">Provisional · {doc.intent.outcome}</p>
          )}
          {ai && (
            <>
              <p className="tag">
                {status.simulation ? "Simulated" : "AI"} interpretation ·{" "}
                {ai.confidence} confidence
              </p>
              <p>{ai.understanding}</p>
              <blockquote>{ai.quote}</blockquote>
              <p>Check assumptions · {ai.conflicts}</p>
              <p>Open questions · {ai.unknowns}</p>
            </>
          )}
          {skipped >= 3 ? (
            <p>
              You can stop here. Save a provisional brief or return when you
              know more.
            </p>
          ) : (
            !doc.intent && (
              <>
                {question &&
                  !["review", "sending", "queued"].includes(
                    status.state || "",
                  ) && (
                    <form
                      onSubmit={(e) => {
                        e.preventDefault();
                        respond(answer.trim());
                      }}
                    >
                      <label>
                        {question.question}
                        <textarea
                          aria-describedby="decision"
                          value={answer}
                          maxLength={350}
                          onChange={(e) => {
                            fix(question);
                            type(e.target.value);
                            begin(e.target.value ? "conversation" : "");
                          }}
                        />
                      </label>
                      <p id="decision">
                        {question.why} {question.consequence}
                      </p>
                      {question.recommendation && (
                        <p>Suggestion · {question.recommendation}</p>
                      )}
                      <button className="primary" disabled={!answer.trim()}>
                        Save answer
                      </button>
                      {!answer && (
                        <>
                          <button
                            type="button"
                            onClick={() => respond("Unsure")}
                          >
                            I’m unsure
                          </button>
                          <button
                            type="button"
                            onClick={() => respond("Skipped")}
                          >
                            Skip
                          </button>
                        </>
                      )}
                    </form>
                  )}
                <Guidance
                  doc={doc}
                  task="intake"
                  sessions={sessions}
                  disabled={!!editing}
                  update={update}
                />
              </>
            )
          )}
          {!answer && (
            <>
              <button onClick={review}>
                {doc.intent ? "Edit provisional brief" : "Review brief"}
              </button>
              <button onClick={() => stop(true)}>Pause</button>
            </>
          )}
        </>
      )}
      {error && <p role="alert">{error}</p>}
    </fieldset>
  );
}
