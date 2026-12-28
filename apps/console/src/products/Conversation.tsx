import { Trial } from "./Trial";
import { useEffect, useState } from "react";
import { request, send, type Product } from "./Workspace";
import type { Command, CreatorEvidence } from "./Evidence";
import { CreatorIteration } from "./Iteration";
import type { CreatorDesignData } from "./Walkthrough";
import { ReleaseChoice, type ReleasePlan } from "./Definition";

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
  creator?: Plan;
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

const fields = {
  audience: "Who is this for?",
  job: "What do they need to do?",
  outcome: "What should change for them?",
  devices: "Which devices will they use?",
  data: "What information will they keep?",
  platform: "Where must it run?",
  exclusions: "What must it leave out?",
  uncertainties: "What is still uncertain?",
};
const needs = {
  native: "Native app or device integration",
  microphone: "Microphone capture",
  transcription: "Automatic transcription or audio classification",
  shared: "Shared records or accounts",
  external: "External services",
  offline: "Work offline",
};
type Intent = Record<keyof typeof fields, string> & {
  needs: Record<keyof typeof needs, boolean>;
};
type Suggestion = {
  summary: string;
  question: string;
  why: string;
  conflict: string;
  quotes: { text: string }[];
};
export type Plan = ReleasePlan &
  CreatorDesignData & {
    evidence?: CreatorEvidence;
    expired_evidence?: boolean;
    stale_advice?: boolean;
    runs?: Record<string, string>;
    phase: string;
    intent: Intent;
    answers: (Suggestion & { answer: string })[];
    suggestion?: Suggestion;
    conflict?: string;
    origin: string;
    simulation: boolean;
    fit?: {
      rejected: { reasons: string[] }[];
      eligible: { planning_only?: string }[];
    };
  };
export type Commit = (op: string, fields?: object) => void;

function StartProduct() {
  const from = new URLSearchParams(location.search).get("from");
  const [source, show] = useState<Product>(),
    [note, edit] = useState(""),
    [permission, allow] = useState(false),
    [error, fail] = useState(""),
    [busy, lock] = useState(false);
  const [key, rekey] = useState(() => crypto.randomUUID());
  useEffect(() => {
    if (!from) return;
    if (!/^[a-f0-9-]{36}$/.test(from)) {
      fail("Invalid note reference.");
      return;
    }
    request<Product>("/" + from)
      .then((d) => {
        if (d.creator || d.expired)
          throw Error("Choose a current workspace note.");
        show(d);
        edit(d.note);
      })
      .catch((e) => fail(e.message));
  }, [from]);
  async function start() {
    lock(true);
    try {
      const receipt = await request<{ id: string }>("", {
        action: "start_product",
        command_id: key,
        expected_revision: 0,
        note,
        ...(source
          ? { source: { id: source.id, revision: source.revision, permission } }
          : {}),
      });
      location.assign("/products?product=" + receipt.id);
    } catch (e) {
      fail((e as Error).message);
      lock(false);
    }
  }
  return (
    <>
      <h1>What would you like to make?</h1>
      <p>
        Start with one sentence. Use fictional details only. You can write the
        brief yourself without an API key. Simulated suggestions use fictional
        replies. Live product creation is closed.
      </p>
      <fieldset disabled={busy}>
        {from ? (
          <>
            <blockquote>{note}</blockquote>
            <label>
              <input
                type="checkbox"
                checked={permission}
                onChange={(e) => allow(e.target.checked)}
              />{" "}
              Copy just this note into a separate private draft
            </label>
          </>
        ) : (
          <label>
            Your idea
            <textarea
              rows={5}
              maxLength={4096}
              value={note}
              onChange={(e) => {
                edit(e.target.value);
                rekey(crypto.randomUUID());
              }}
            />
          </label>
        )}
        <button
          className="primary"
          disabled={!note.trim() || (!!from && !permission)}
          onClick={start}
        >
          {from ? "Import note" : "Save my idea"}
        </button>
        {from && <a href="/products">Cancel import</a>}
      </fieldset>
      {error && <p role="alert">{error}</p>}
    </>
  );
}

type Turn = {
  state: string;
  run: string;
  sequence: number;
  subject: string;
  proposal?: object;
};
export function ReviewedTurn({
  doc,
  agent,
  commit,
  task,
}: {
  doc: Product;
  agent: string;
  commit: Commit;
  task?: string;
}) {
  const [preview, show] = useState<{
      body: object;
      quote: string;
      model: string;
      estimate: number;
      maximum: number;
    }>(),
    [run, set] = useState<Turn>(),
    [error, fail] = useState(""),
    [busy, lock] = useState(false);
  const base = "/" + doc.id,
    route = {
      agent,
      source_task: task,
      provider: task
        ? doc.creator?.work?.subject.routes[agent]?.provider
        : doc.creator?.walkthrough?.state === "approved"
          ? doc.creator.work_provider || "openai"
          : "openai",
      expected_revision: doc.revision,
    },
    path = base + "/agent-runs";
  const pending = doc.creator?.runs?.[agent];
  useEffect(() => {
    if (!pending) return;
    let current = true;
    request<Turn>(path + "/" + pending)
      .then((r) => {
        if (current) set(r);
      })
      .catch(() => {
        if (current) fail("Check the saved request before continuing.");
      });
    return () => {
      current = false;
    };
  }, [pending, path]);
  async function perform(op: string) {
    lock(true);
    fail("");
    try {
      if (op === "preview") {
        const p = await request<NonNullable<typeof preview>>(
          base + "/agent-route",
          route,
        );
        if (!p.body)
          throw Error("No eligible simulated route. Continue manually.");
        show(p);
      } else if (op === "request" && preview) {
        set(
          await request<Turn>(path, {
            ...route,
            consent: true,
            command_id: crypto.randomUUID(),
            quote: preview.quote,
          }),
        );
        show(undefined);
      } else if (run) {
        if (op === "refresh") set(await request<Turn>(path + "/" + run.run));
        else if (op === "use") commit("use_turn", { run: run.run });
        else
          set(
            await request<Turn>(path + "/" + run.run + "/commands", {
              action: op,
              command_id: crypto.randomUUID(),
              expected_revision: doc.revision,
              sequence: run.sequence,
              subject: run.subject,
            }),
          );
      }
    } catch (e) {
      fail((e as Error).message);
    } finally {
      lock(false);
    }
  }
  return (
    <details>
      <summary>Simulate a reviewed {agent} request</summary>
      <fieldset disabled={busy}>
        <p>
          Local test provider · $0 actual spend. An independent reviewer must
          approve this exact request before a worker can respond.
        </p>
        {!run && !preview && (
          <button onClick={() => perform("preview")}>Preview disclosure</button>
        )}
        {preview && (
          <>
            <p>
              {preview.model} · simulated estimate {money(preview.estimate)} ·
              maximum {money(preview.maximum)}
            </p>
            <pre>{JSON.stringify(preview.body, null, 2)}</pre>
            <button onClick={() => show(undefined)}>Keep private</button>
            <button onClick={() => perform("request")}>Request review</button>
          </>
        )}
        {run && (
          <>
            <p role="status">
              {run.state} · {run.run}
            </p>
            <button onClick={() => perform("refresh")}>Refresh request</button>
            {run.proposal && <pre>{JSON.stringify(run.proposal, null, 2)}</pre>}
            {run.state === "complete" && run.proposal && (
              <button onClick={() => perform("accept")}>
                Accept suggestion
              </button>
            )}
            {run.state === "accepted" && (
              <button onClick={() => perform("use")}>Add to draft</button>
            )}
            {["accepted", "cancelled", "declined", "blocked", "stale"].includes(
              run.state,
            ) && <button onClick={() => set(undefined)}>Set aside</button>}
            {["review", "ready", "complete"].includes(run.state) && (
              <button onClick={() => perform("cancel")}>Cancel request</button>
            )}
          </>
        )}
        {error && <p role="alert">{error}</p>}
      </fieldset>
    </details>
  );
}
function Clarify({
  doc,
  commit,
  mark,
}: {
  doc: Product;
  commit: Commit;
  mark: (v: boolean) => void;
}) {
  const c = doc.creator!,
    q = c.suggestion;
  const [intent, edit] = useState(c.intent),
    [answer, type] = useState(""),
    [resolve, ack] = useState(false);
  const dirty = JSON.stringify(intent) !== JSON.stringify(c.intent);
  useEffect(() => mark(dirty || !!answer), [mark, dirty, answer]);
  const ready = Object.keys(fields)
    .slice(0, 6)
    .every((k) => intent[k as keyof typeof fields].trim());
  const respond = (answer: string) => commit("respond", { answer });
  const submit = (confirm: boolean) =>
    commit("intent", { intent, confirm, resolve });
  return (
    <>
      {c.answers.map((a) => (
        <p key={a.question}>
          {a.question} <strong>{a.answer}</strong>
        </p>
      ))}
      {c.phase === "provisional" && (
        <p role="status">
          Provisional brief · Fill in the essential decisions when you’re ready.
        </p>
      )}
      {c.conflict && (
        <p role="alert">Conflicting requirements · {c.conflict}</p>
      )}
      {q ? (
        <section>
          <span className="tag">Simulated intake</span>
          <p>{q.summary}</p>
          {q.quotes.map((s, i) => (
            <blockquote key={i}>{s.text}</blockquote>
          ))}
          <label>
            {q.question}
            <textarea value={answer} onChange={(e) => type(e.target.value)} />
          </label>
          <p>{q.why}</p>
          <button
            className="primary"
            disabled={!answer.trim()}
            onClick={() => respond(answer)}
          >
            Save answer
          </button>
          <button onClick={() => respond("unsure")}>I’m unsure</button>
          <button onClick={() => respond("skip")}>Skip</button>
        </section>
      ) : (
        <>
          {c.simulation && c.phase === "draft" && !dirty && (
            <ReviewedTurn doc={doc} agent="intake" commit={commit} />
          )}
          <h2>Describe the first outcome</h2>
          <p>
            Manual brief · Your words stay editable. Save partial answers or
            complete the first six fields to check what can run.
          </p>
          {(Object.keys(fields) as (keyof typeof fields)[]).map((k) => (
            <label key={k}>
              {fields[k]}
              <input
                value={intent[k]}
                maxLength={512}
                placeholder={
                  k === "platform"
                    ? "For example, Browser or Android"
                    : undefined
                }
                onChange={(e) => edit({ ...intent, [k]: e.target.value })}
              />
            </label>
          ))}
          <fieldset>
            <legend>Which capabilities are essential?</legend>
            {(Object.keys(needs) as (keyof typeof needs)[]).map((k) => (
              <label key={k}>
                <input
                  type="checkbox"
                  checked={intent.needs[k]}
                  onChange={(e) =>
                    edit({
                      ...intent,
                      needs: { ...intent.needs, [k]: e.target.checked },
                    })
                  }
                />
                {needs[k]}
              </label>
            ))}
          </fieldset>
          {c.conflict && (
            <label>
              <input
                type="checkbox"
                checked={resolve}
                onChange={(e) => ack(e.target.checked)}
              />{" "}
              I resolved the conflict in this brief
            </label>
          )}
          <button onClick={() => submit(false)}>Save brief</button>
          <button
            className="primary"
            disabled={!ready || (!!c.conflict && !resolve)}
            onClick={() => submit(true)}
          >
            Confirm brief
          </button>
        </>
      )}
    </>
  );
}
export function Creator({
  trials,
  doc,
  save,
  disabled,
  changed,
}: {
  doc?: Product;
  trials: boolean;
  save: (a: string, f: object) => Promise<void>;
  disabled: boolean;
  changed: boolean;
}) {
  const [error, fail] = useState(""),
    [busy, lock] = useState(false);
  const c = doc?.creator;
  const [revising, revise] = useState(false);
  const [dirty, mark] = useState(false);
  const expiry = c?.evidence?.expires;
  const [expired, expire] = useState(
    !!c?.expired_evidence || (!!expiry && expiry * 1000 <= Date.now()),
  );
  useEffect(() => {
    if (!expiry) return;
    let timer: number;
    function checkExpiry() {
      clearTimeout(timer);
      const left = expiry! * 1000 - Date.now();
      if (left <= 0) expire(true);
      else timer = window.setTimeout(checkExpiry, Math.min(2147483647, left));
    }
    checkExpiry();
    document.addEventListener("visibilitychange", checkExpiry);
    return () => {
      clearTimeout(timer);
      document.removeEventListener("visibilitychange", checkExpiry);
    };
  }, [expiry]);
  useEffect(() => {
    if (!dirty) return;
    const warn = (e: BeforeUnloadEvent) => {
      e.preventDefault();
      e.returnValue = true;
    };
    window.addEventListener("beforeunload", warn);
    return () => window.removeEventListener("beforeunload", warn);
  }, [dirty]);
  const commit: Commit = async (op, fields = {}) => {
    if (!doc || disabled || busy) return;
    lock(true);
    fail("");
    try {
      if (op === "delete") {
        if (
          window.confirm("Delete this product draft and its saved answers?")
        ) {
          await send(doc, "creator", { payload: { op } });
          mark(false);
          location.assign("/products");
        }
      } else await save("creator", { payload: { op, ...fields } });
    } catch (e) {
      fail((e as Error).message || "Compare the latest draft before saving.");
    } finally {
      lock(false);
    }
  };
  const blocked = c?.phase === "planning_only";
  return (
    <>
      <header>
        <a href="/products" className="brand">
          <i aria-hidden />
          Factorium
        </a>
        <span>Start with an idea</span>
        <span className="tag">Local · $0</span>
        <a href="/products">Saved ideas</a>
      </header>
      <main>
        <aside>
          <a className="new" href="/products?create">
            New product
          </a>
          <a href="/products">Product workspace</a>
          <a href="/">Pilot home</a>
        </aside>
        <article>
          {!c || !doc ? (
            <StartProduct />
          ) : (
            <>
              <div className="line">
                <strong>
                  {c.origin === "import" ? "Imported note" : "Your note"}
                </strong>
                <span role="status">
                  {dirty ? "Unsaved changes" : "Saved · v" + doc.revision}
                </span>
              </div>
              <blockquote>{doc.note}</blockquote>
              {trials && !expired && c.phase !== "paused" && (
                <Trial doc={doc} disabled={disabled || busy || dirty} />
              )}
              {c.simulation && !expired && c.phase !== "paused" && (
                <CreatorIteration
                  doc={doc}
                  commit={commit}
                  disabled={disabled || busy || dirty}
                />
              )}
              {changed && (
                <p role="alert">
                  Newer version available.{" "}
                  <a href={location.href} target="_blank" rel="noreferrer">
                    Compare saved version
                  </a>
                </p>
              )}
              {error && <p role="alert">{error}</p>}
              <fieldset disabled={busy || disabled}>
                {expired ? (
                  <>
                    <p role="alert">
                      Evidence permission expired. Clear the source and
                      dependent advice before continuing.
                    </p>
                    <button onClick={() => commit("withdraw")}>
                      Clear expired evidence
                    </button>
                  </>
                ) : c.phase === "paused" ? (
                  <>
                    <h2>Draft paused</h2>
                    <button onClick={() => commit("resume")}>
                      Resume draft
                    </button>
                  </>
                ) : (
                  <>
                    {blocked && (
                      <section>
                        <h2>Planning only</h2>
                        <p>
                          Your requirements are saved. No build has started.
                        </p>
                        {[
                          ...new Set([
                            ...(c.fit?.rejected.flatMap((p) => p.reasons) ||
                              []),
                            ...(c.fit?.eligible.map((p) => p.planning_only) ||
                              []),
                          ]),
                        ].map((r) => r && <p key={r}>{r}</p>)}
                      </section>
                    )}
                    {c.stale_advice && (
                      <p role="alert">
                        Agent settings changed. Reconfirm the brief before
                        requesting new suggestions or choosing a release.
                      </p>
                    )}
                    {c.phase === "confirmed" && !revising && !c.stale_advice ? (
                      <ReleaseChoice
                        doc={doc}
                        commit={commit}
                        mark={mark}
                        revise={() => revise(true)}
                      />
                    ) : (
                      <>
                        {revising && (
                          <>
                            <p>
                              Saving the brief clears prior suggestions and
                              release decisions.
                            </p>
                            <button
                              onClick={() => {
                                revise(false);
                                mark(false);
                              }}
                            >
                              Cancel revision
                            </button>
                          </>
                        )}
                        <Clarify doc={doc} commit={commit} mark={mark} />
                      </>
                    )}
                  </>
                )}
                <section>
                  {!expired &&
                    c.evidence &&
                    (c.phase !== "confirmed" || revising || c.stale_advice) && (
                      <button onClick={() => commit("withdraw")}>
                        Withdraw evidence
                      </button>
                    )}
                  {c.phase !== "paused" && !expired && (
                    <button disabled={dirty} onClick={() => commit("pause")}>
                      Pause saved draft
                    </button>
                  )}
                  <button onClick={() => commit("delete")}>Delete draft</button>
                </section>
              </fieldset>
            </>
          )}
        </article>
        <aside>
          <strong>Draft privacy</strong>
          <p>
            Saved for 30 days after each save. This local workspace uses
            fictional data only.
          </p>
          <p>
            {c?.simulation
              ? "Optional reviewed simulations are available."
              : "Manual entry · No model requests."}
          </p>
          <p>
            {c?.local_builder
              ? "Local builds only. No publication."
              : "No build or publication."}
          </p>
        </aside>
      </main>
    </>
  );
}
