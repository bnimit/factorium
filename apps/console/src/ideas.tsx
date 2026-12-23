import { DiscoveryImport } from "./discovery-import";
import { Discovery } from "./discovery";
import { useEffect, useRef, useState } from "react";
import { api, Intake, type Workspace as FactoryWorkspace } from "./factory";
import { matchPreview, billExample, capabilities } from "./idea-match";
import catalog from "../../../config/agents.json";
import vivid from "../../../design/vivid.json";
import "./ideas.css";
import { PackagePanel } from "./package";
import { Preview } from "./preview";
import { Studio, type Task, type Outline } from "./studio";

export type Note = {
  note: string;
  kind: string;
  summary: string;
  answers: Record<string, string>;
  linked?: string;
};
type Report = {
  role: string;
  finding: string;
  claims: {
    id: string;
    source: string;
    date: string;
    excerpt: string;
    status: string;
  }[];
};
type Feature = {
  id: string;
  bucket: string;
  title: string;
  story: string;
  why: string;
  ac: string;
  pass: string;
  fail: string;
  source: string;
};
type Brief = {
  choice: string;
  reason: string;
  audience: string;
  need: string;
  outcome: string;
  current: string;
  constraints: string;
  commercial: string;
  position: string;
  measurement: string;
  options: string;
  confidence: string;
  features: Feature[];
  questions: string[];
};
type Decision = { choice: string; actor: string; reason: string };
type Plan = {
  source?: { path: string; digest: string; contract: string };
  architecture: string;
  flow: string[];
  contract: string;
  privacy: string;
  quality: string;
  operations: string;
  capacity: number;
  delay: number;
  range: number[];
  blockers: string[];
  tasks: {
    id: string;
    title: string;
    owner: string;
    path: string;
    ac: string;
    after: string[];
    days: number[];
    test: Record<string, string>;
  }[];
};
type Idea = {
  id: string;
  version: number;
  author: string;
  state: {
    stage: string;
    input: Note;
    outline?: Outline;
    versions?: Note[];
    reports?: Report[];
    technical?: Plan;
    scope?: string;
    brief?: Brief;
    g1?: Decision;
    security?: Decision;
    g2?: Decision & { expires: number };
    receipt?: string;
    revision_request?: Decision;
    journey?: {
      label: string;
      revision: number;
      status: string;
      script: string;
      rule: string;
    };
    studies?: { revision: number; observation: string; result: string }[];
    waiver?: { risk: string };
    expires?: number;
    run?: string;
  };
  history: {
    version: number;
    actor: string;
    action: string;
    at: string;
    digest: string;
  }[];
};
type Workspace = {
  discovery: boolean;
  actor: string;
  role: string;
  ideas: Idea[];
};
const empty: Note = { note: "", kind: "unsure", summary: "", answers: {} };
const url = (id: string) => "/?page=ideas&idea=" + encodeURIComponent(id);
const id = new URLSearchParams(location.search).get("idea");
const prompts = [
  [
    "audience",
    "Who needs this most?",
    "This focuses the first release on one group.",
  ],
  [
    "pain",
    "What feels difficult today?",
    "A specific problem makes alternatives easier to compare.",
  ],
  [
    "workaround",
    "How do they do it now?",
    "An existing option may already work.",
  ],
  [
    "access",
    "Does anyone else need access?",
    "Sharing changes permissions and privacy requirements.",
  ],
  [
    "constraints",
    "What should we avoid?",
    "Constraints help the team keep the first release small.",
  ],
  [
    "success",
    "How will you know it helped?",
    "This gives the team a result to test.",
  ],
  [
    "business",
    "Who would pay for it, if anyone?",
    "This helps distinguish personal, internal and paid products.",
  ],
];
export async function saveIdea(input: Note, item?: Idea) {
  const saved = await api("/ideas", {
    action: "save",
    key: crypto.randomUUID(),
    version: item?.version ?? 0,
    id: item?.id,
    data: input,
  });
  location.assign(url(saved.id));
}
export function Ideas({ workspace }: { workspace: FactoryWorkspace }) {
  const [ws, set] = useState<Workspace>(),
    [error, say] = useState("");
  useEffect(() => {
    let live = true;
    async function load() {
      try {
        const r = await api("/ideas");
        if (live) {
          set(r);
          say("");
        }
      } catch (e) {
        if (live) {
          say((e as Error).message);
          if (!(e instanceof TypeError)) set(undefined);
        }
      }
    }
    void load();
    const timer = setInterval(load, 5000);
    return () => {
      live = false;
      clearInterval(timer);
    };
  }, []);
  if (!ws) return <p role="status">{error || "Opening your ideas…"}</p>;
  const item = ws.ideas.find((i) => i.id === id);
  if (id && !item)
    return (
      <p>
        This idea is unavailable for this account.{" "}
        <a href="/?page=ideas">View ideas</a>
      </p>
    );
  return (
    <div className="ideas layout">
      <div>
        {error && (
          <p role="alert">
            Offline · Your unsaved answers are still here. Wait for reconnection
            before continuing.
          </p>
        )}
        {item || ws.role === "operator" ? (
          <fieldset disabled={!!error}>
            {!item && ws.role === "operator" && (
              <ImportPreview key={ws.actor} />
            )}
            <Editor key={ws.actor} ws={ws} item={item} workspace={workspace} />
          </fieldset>
        ) : (
          <h2>Shared for review</h2>
        )}
        <section>
          <h3>
            {ws.role === "operator" ? "Your saved ideas" : "Review queue"}
          </h3>
          {ws.ideas.map((i) => (
            <p key={i.id}>
              <a href={url(i.id)}>
                {i.state.input.summary || i.state.input.note}
              </a>{" "}
              · {i.state.stage} · v{i.version}
            </p>
          ))}
          {!ws.ideas.length && <p>No saved ideas yet.</p>}
        </section>
      </div>
      <Team item={item} />
    </div>
  );
}
function Editor({
  ws,
  item,
  workspace,
}: {
  ws: Workspace;
  item?: Idea;
  workspace: FactoryWorkspace;
}) {
  const [base] = useState(item),
    [input, set] = useState(item?.state.input ?? empty),
    [all, expand] = useState(false),
    [error, say] = useState(""),
    [busy, lock] = useState(false);
  const own = ws.role === "operator",
    stale =
      JSON.stringify(base?.state.input) !== JSON.stringify(item?.state.input);
  const duplicates = ws.ideas.filter(
    (i) =>
      i.id !== item?.id &&
      i.state.input.note.trim().toLowerCase() ===
        input.note.trim().toLowerCase(),
  );
  const [planning, prepare] = useState(false);
  const [excluded, exclude] = useState<string[]>([]);
  const [manual, changePath] = useState(false);
  const features = capabilities(item?.state.input.note ?? "");
  const selected = features.filter((f) => !excluded.includes(f.title));
  const general =
    own &&
    item?.state.stage === "draft" &&
    !item.state.outline &&
    (manual ||
      (!matchPreview(item.state.input.note) &&
        !billExample(item.state.input.note)));
  const questions = general
    ? [
        "audience",
        "success",
        "constraints",
        "pain",
        "workaround",
        "access",
        "business",
      ].map((key) => prompts.find(([k]) => key === k)!)
    : prompts;
  const next = questions.find(([key]) => !input.answers[key]?.trim());
  async function act(action: string, data?: object) {
    if (busy) return;
    if (
      item?.state.outline &&
      ["experiment", "funded"].includes(item.state.stage) &&
      ["reconsider", "withdraw", "save"].includes(action) &&
      !confirm(
        "This will clear the working preview and its fictional records. Continue?",
      )
    )
      return;
    lock(true);
    try {
      if (action === "save") await saveIdea(input, item);
      else {
        await api("/ideas", {
          action,
          key: crypto.randomUUID(),
          id: item?.id,
          version: item?.version,
          data: { ...data, subject: item?.history.at(-1)?.digest },
        });
        location.assign(action === "delete" ? "/?page=ideas" : url(item!.id));
      }
    } catch (e) {
      say((e as Error).message);
      lock(false);
    }
  }
  const [question, ask] = useState(next?.[0]);
  const dirty =
    JSON.stringify(input) !== JSON.stringify(base?.state.input ?? empty);
  const clarify = (
    <section>
      <div className="line">
        <h3>Clarify your idea</h3>
        <button onClick={() => expand(!all)}>
          {all ? "One at a time" : "All questions"}
        </button>
      </div>
      {questions
        .filter(([k]) => all || k === question)
        .map(([k, q, why]) => (
          <div key={k}>
            <label>
              {q}
              <input
                id={"idea-" + k}
                value={input.answers[k] ?? ""}
                onChange={(e) =>
                  set({
                    ...input,
                    answers: {
                      ...input.answers,
                      [k]: e.target.value,
                    },
                  })
                }
              />
            </label>
            <details>
              <summary>Why this matters</summary>
              {why}
            </details>
            {!all && (
              <div className="line">
                <button
                  onClick={() => {
                    set({
                      ...input,
                      answers: { ...input.answers, [k]: "Unsure" },
                    });
                    ask(
                      questions.find(
                        ([x]) => x !== k && !input.answers[x]?.trim(),
                      )?.[0],
                    );
                  }}
                >
                  I’m unsure
                </button>
                <button
                  onClick={() => ask(next?.[0])}
                  disabled={!input.answers[k]?.trim()}
                >
                  Next question
                </button>
              </div>
            )}
          </div>
        ))}
      {!all && !question && <p>Review your answers under All questions.</p>}
    </section>
  );
  if (
    planning &&
    general &&
    item &&
    workspace.role === "operator" &&
    ws.actor === item.author &&
    !stale
  ) {
    return (
      <>
        <button onClick={() => prepare(false)}>Return to saved idea</button>
        <Intake
          data={workspace}
          from={input}
          checks={features.length ? selected.map((f) => f.check) : undefined}
        />
      </>
    );
  }
  const studio = item && (
    <Studio
      key={"studio" + item.version}
      note={item.state.input.note}
      answers={item.state.input.answers}
      outline={item.state.outline}
      stage={item.state.stage}
      own={own}
      act={act}
    />
  );
  return (
    <>
      <p>
        <a href="/?page=ideas">All ideas</a> /{" "}
        {item ? "Revision " + item.version : "New draft"} ·{" "}
        {!own
          ? "Reviewer"
          : item && item.state.stage !== "draft"
            ? "Idea shared for review"
            : "Private until submitted"}
      </p>
      <h2>
        {item?.state.input.summary ||
          item?.state.input.note ||
          "Start with a single note"}
      </h2>
      {error && <p role="alert">{error}</p>}
      {item && dirty && (
        <p role="status">
          Save your edits to continue. Changing the note resets research and
          approvals.
        </p>
      )}
      {stale && (
        <p role="alert">
          A newer version is available. Copy any unsaved text before you{" "}
          <a href={url(item!.id)}>open the latest revision</a>.
        </p>
      )}
      {ws.discovery && own && !item && !dirty && (
        <DiscoveryImport copy={(note) => set({ ...empty, note })} />
      )}
      {ws.discovery && ws.role === "operator" && <Discovery source={item} />}
      {general && (
        <fieldset disabled={busy || stale} className="studio">
          <section className="idea-scope">
            <div className="line">
              <small>Product Studio</small>
              <span className="studio-tag">Local planning · $0</span>
            </div>
            <h3>What should your app do?</h3>
            {features.length ? (
              <>
                <p>
                  Choose what belongs in the first version. These suggestions
                  come from words in your note. You can edit each check in the
                  plan.
                </p>
                {features.map((f) => (
                  <label className="scope-choice" key={f.title}>
                    <input
                      type="checkbox"
                      checked={!excluded.includes(f.title)}
                      onChange={(e) =>
                        exclude(
                          e.target.checked
                            ? excluded.filter((v) => v !== f.title)
                            : [...excluded, f.title],
                        )
                      }
                    />
                    <span>
                      <strong>{f.title}</strong>
                      <span>{f.check}</span>
                    </span>
                  </label>
                ))}
              </>
            ) : (
              <p>
                There’s no clear match with a runnable preview. Describe the
                intended user and the result they need before drafting your
                plan.
              </p>
            )}
            {features.length > 0 &&
              /\b(voice|audio|dictation|speech)\b/i.test(input.note) && (
                <p>
                  <b>Privacy question</b> Should recordings stay on the device?
                  <button
                    type="button"
                    onClick={() => {
                      expand(false);
                      ask("constraints");
                      requestAnimationFrame(() =>
                        document.getElementById("idea-constraints")?.focus(),
                      );
                    }}
                  >
                    Set a privacy preference
                  </button>
                </p>
              )}
            <p>
              This path creates a plan. A working preview for this combination
              is unavailable.
            </p>
            <div className="line">
              {dirty ? (
                <button className="primary" onClick={() => act("save")}>
                  Save answers
                </button>
              ) : (
                <button
                  className="primary"
                  onClick={() => {
                    prepare(true);
                    window.scrollTo(0, 0);
                  }}
                >
                  Draft a plan from this idea
                </button>
              )}
            </div>
          </section>
          {clarify}
        </fieldset>
      )}
      {item && (
        <fieldset disabled={busy || dirty || stale}>
          {ws.role === "approver" &&
            item.state.outline &&
            item.state.stage === "funded" && (
              <PackagePanel key={item.version} id={item.id} />
            )}
          {own &&
            item.state.outline &&
            ["experiment", "funded"].includes(item.state.stage) && (
              <Preview
                key={item.version}
                id={item.id}
                task={item.state.outline.task}
                fork={() => {
                  if (confirm("Start a separate draft with fresh approvals?"))
                    void saveIdea(item.state.input).catch((e) =>
                      alert(e.message),
                    );
                }}
              />
            )}

          {(item.state.stage === "draft" || item.state.outline) &&
            (!item.state.outline &&
            (general || !matchPreview(item.state.input.note)) ? (
              <details>
                <summary>Browse optional sample previews</summary>
                {studio}
              </details>
            ) : (
              studio
            ))}
          {own &&
            !general &&
            item.state.stage === "draft" &&
            !item.state.outline && (
              <button onClick={() => changePath(true)}>
                None of these fit · Plan my idea
              </button>
            )}
          {!item.state.outline && (
            <Handoff
              key={"export" + item.version}
              item={item}
              role={ws.role}
              act={act}
            />
          )}
          {item.state.journey && (
            <Technical
              key={"plan" + item.version}
              item={item}
              own={own}
              act={act}
            />
          )}
          {item.state.g1 && !item.state.outline && (
            <Journey
              key={item.version}
              item={item}
              reviewer={ws.role === "approver"}
              act={act}
            />
          )}
          {item.state.brief && (
            <Strategy
              key={item.version}
              item={item}
              reviewer={ws.role === "approver"}
              act={act}
            />
          )}
          {(!item.state.outline || item.state.stage !== "draft") &&
            (general ? (
              <details>
                <summary>Try the checklist discovery simulation</summary>
                <p>
                  This example uses a fixed checklist workflow. It does not
                  analyze your idea.
                </p>
                <Research item={item} own={own} act={act} />
              </details>
            ) : (
              <Research item={item} own={own} act={act} />
            ))}
        </fieldset>
      )}
      {own && (
        <fieldset disabled={busy || stale}>
          <label>
            Idea note
            <textarea
              rows={3}
              value={input.note}
              onChange={(e) => set({ ...input, note: e.target.value })}
            />
          </label>
          <p>
            Local simulation. Use fictional details only. Leave out secrets and
            personal information.
          </p>
          {duplicates.map((i) => (
            <label className="option" key={i.id}>
              <input
                type="checkbox"
                checked={input.linked === i.id}
                onChange={(e) =>
                  set({ ...input, linked: e.target.checked ? i.id : undefined })
                }
              />
              Link matching idea · {i.state.input.summary || i.id.slice(0, 8)}
            </label>
          ))}
          {item && (
            <>
              <label>
                Summary
                <input
                  value={input.summary}
                  placeholder={input.note.slice(0, 80)}
                  onChange={(e) => set({ ...input, summary: e.target.value })}
                />
              </label>
              <div className="line">
                {[
                  ["new", "New product"],
                  ["change", "Improve something"],
                  ["unsure", "Unsure"],
                ].map(([kind, label]) => (
                  <button
                    key={kind}
                    aria-pressed={input.kind === kind}
                    onClick={() => set({ ...input, kind })}
                  >
                    {label}
                  </button>
                ))}
              </div>
              {!general && clarify}
            </>
          )}
          <div className="line">
            <button
              className="primary"
              disabled={!input.note.trim() || !dirty}
              onClick={() => act("save")}
            >
              {item ? "Save changes" : "Save idea"}
            </button>
            {item && (
              <>
                <button
                  onClick={() =>
                    dirty ? act("save") : location.assign("/?page=ideas")
                  }
                >
                  Continue later
                </button>
                <button
                  onClick={() =>
                    confirm(
                      "Permanently delete this idea and its revisions?",
                    ) && act("delete")
                  }
                >
                  Delete
                </button>
              </>
            )}
          </div>
        </fieldset>
      )}
      {item && (
        <>
          <details>
            <summary>Saved answers and revisions</summary>
            {(item.state.versions ?? [item.state.input]).map((v, i) => (
              <div key={i}>
                <b>
                  Draft {i + 1} · {v.kind}
                </b>
                <p>
                  {v.note} {v.summary}
                </p>
                {prompts.map(([k, q]) => (
                  <p key={k}>
                    {q} {v.answers[k] || "Unknown"}
                  </p>
                ))}
              </div>
            ))}
          </details>
          <details>
            <summary>Activity history</summary>
            {item.history.map((e) => (
              <p key={e.version}>
                v{e.version} · {e.actor} · {e.action} ·{" "}
                {new Date(e.at).toLocaleString()}
              </p>
            ))}
          </details>
        </>
      )}
    </>
  );
}
function Team({ item }: { item?: Idea }) {
  const [focus, select] = useState("intake");
  const findings: Record<string, string | undefined> = {
    product: item?.state.brief?.reason,
    design: item?.state.journey?.status,
    lead: item?.state.technical?.architecture,
    qa: item?.state.technical
      ? "Two test cases planned. No tests have run."
      : undefined,
  };
  const agent = catalog.agents.find((a) => a.id === focus)!;
  const s = item?.state;
  const stage = s?.stage ?? "draft";
  const progress: Record<string, string> = {
    draft: "Clarify the note",
    collecting: "Research in progress",
    blocked: "Evidence unavailable",
    paused: "Research paused",
    evidence: "Product review",
    investigate: "More evidence needed",
    closed: "Decision recorded",
    experiment: s?.outline ? "Limited experiment" : "Run an experiment",
    funded: "Definition funded",
    preview: "Try the prototype",
    revise: "Revise the prototype",
    validated: "Plan technical work",
    planned: s?.technical?.blockers.length
      ? "Resolve blockers"
      : "Engineering review",
    reviewed: "Handoff ready",
  };
  const steps = [
    ["Idea", true],
    ["Discovery", !!s?.reports],
    ["Product review", !!s?.g1],
    [s?.outline ? "Working preview" : "Prototype", !!s?.journey],
    ["QA plan", !!s?.technical],
    ["Handoff", !!s?.g2],
  ] as const;
  const next = steps.findIndex(([, done]) => !done);
  const active = (id: string) =>
    stage === "collecting" &&
    ["intake", "market", "research", "feasibility"].includes(id);
  const complete = (id: string) =>
    !!findings[id] || s?.reports?.some((r) => r.role === id);
  return (
    <aside>
      <small>Planning team</small>
      <h2>{item ? progress[stage] : "Awaiting an idea"}</h2>
      {item && (
        <ol className="idea-track" aria-label="Planning progress">
          {steps.map(([label, done], index) => (
            <li
              key={label}
              aria-current={
                index === next && !["closed", "investigate"].includes(stage)
                  ? "step"
                  : undefined
              }
              className={done ? "done" : ""}
            >
              {done ? "✓ " : ""}
              {label}
            </li>
          ))}
        </ol>
      )}
      <p>
        Owner · {item?.author ?? "You"}
        <br />
        Local only · $0 spent
      </p>
      <div className="band">
        {vivid.teams.map((t) => (
          <i key={t.key} style={{ background: t.color }} />
        ))}
      </div>
      <p aria-live="polite">
        <b>{agent.name}</b>
        <br />
        {[
          "intake",
          "market",
          "research",
          "product",
          "feasibility",
          "design",
          "lead",
          "qa",
        ].includes(focus)
          ? (findings[focus] ??
            item?.state.reports?.find((r) => r.role === focus)?.finding ??
            (item?.state.stage === "collecting" &&
            ["intake", "market", "research", "feasibility"].includes(focus)
              ? "Research requested"
              : "Waiting for authorization"))
          : "Outside planning scope"}
      </p>
      {vivid.teams.map((t) => (
        <div className="squad" key={t.key}>
          <b>{t.label}</b>
          <div>
            {catalog.agents
              .filter((a) => a.team === t.key)
              .map((a) => (
                <button
                  key={a.id}
                  aria-pressed={a.id === focus}
                  data-status={
                    complete(a.id)
                      ? "complete"
                      : active(a.id)
                        ? "active"
                        : "waiting"
                  }
                  style={{ borderLeftColor: t.color }}
                  onClick={() => select(a.id)}
                >
                  {complete(a.id) ? "✓ " : ""}
                  {a.name}
                </button>
              ))}
          </div>
        </div>
      ))}
    </aside>
  );
}

type Action = (action: string, data?: object) => Promise<void>;
function Research({
  item,
  own,
  act,
}: {
  item: Idea;
  own: boolean;
  act: Action;
}) {
  const s = item.state;
  const bills = billExample(s.input.note);
  const [choice, choose] = useState("missing"),
    [consent, agree] = useState(false);
  if (s.stage === "draft")
    return (
      <section>
        <h3>Plan only · Explore the evidence</h3>
        <p>
          Local reference library · $0 maximum. No public search or model calls.
          Only the selected example and sharing mode go to the local worker.
        </p>
        {bills && (
          <label>
            Bill tracker simulation
            <select value={choice} onChange={(e) => choose(e.target.value)}>
              <option value="missing">No user evidence</option>
              <option value="supported">Favorable observation</option>
              <option value="existing">Existing option wins</option>
              <option value="disputed">Conflicting observations</option>
              <option value="outage">Search unavailable</option>
            </select>
          </label>
        )}
        <label className="option">
          <input
            type="checkbox"
            checked={consent}
            onChange={(e) => agree(e.target.checked)}
          />
          I used fictional data and agree to share the current idea and answers
          with workspace reviewers.
        </label>
        <button
          className="primary"
          disabled={!consent}
          onClick={() => act("research", { case: choice, consent })}
        >
          Start discovery
        </button>
      </section>
    );
  return (
    <section>
      <small>Intake → Market, users &amp; feasibility → Product</small>
      <h3 role="status">
        {s.reports
          ? "Discovery evidence"
          : s.stage === "paused"
            ? "Discovery paused"
            : s.stage === "blocked"
              ? "Evidence unavailable"
              : "Collecting evidence…"}
      </h3>
      {s.reports?.map((r) => (
        <details key={r.role}>
          <summary>{catalog.agents.find((a) => a.id === r.role)?.name}</summary>
          <p>{r.finding}</p>
          {r.claims.map((c) => (
            <p key={c.id}>
              <b>
                {c.id} · {c.status}
              </b>{" "}
              · {c.date} · {c.source}
              <br />
              {c.excerpt}
            </p>
          ))}
        </details>
      ))}
      {own && (
        <div className="line">
          {s.stage === "collecting" && (
            <button onClick={() => act("pause")}>Pause</button>
          )}
          {s.stage === "paused" && (
            <button onClick={() => act("resume")}>Resume</button>
          )}
          <button onClick={() => act("withdraw")}>
            Withdraw and return to draft
          </button>
        </div>
      )}
    </section>
  );
}

type Props = { item: Idea; reviewer: boolean; act: Action };
function Strategy({ item, reviewer, act }: Props) {
  const s = item.state,
    b = s.brief!;
  const [reason, explain] = useState("");
  const expired = Date.now() > 1000 * (s.expires ?? 0);
  return (
    <section>
      <small>G1 · Product decision</small>
      <h3>
        {
          (
            {
              define: "Test a first release",
              keep: "Keep the existing option",
              investigate: "Gather more evidence",
            } as Record<string, string>
          )[b.choice]
        }
      </h3>
      <p>{b.reason}</p>
      <p>
        <b>{b.audience}</b> · {b.need}
        <br />
        Goal · {b.outcome}
      </p>
      <details>
        <summary>Alternatives, economics and validation</summary>
        {[
          b.current,
          b.position,
          b.constraints,
          b.commercial,
          b.options,
          b.confidence,
          b.measurement,
        ].map((v, i) => (
          <p key={i}>{v}</p>
        ))}
      </details>
      {b.features.map((f) => (
        <details key={f.id}>
          <summary>
            {f.bucket} · {f.title}
          </summary>
          <p>
            {f.story} · {f.source}
          </p>
          <p>{f.why}</p>
          <p>
            {f.ac} · {f.pass} {f.fail}
          </p>
        </details>
      ))}
      <p>Open questions · {b.questions.join(", ") || "None recorded"}</p>
      {s.g1 ? (
        <p>
          <b>
            {s.g1.actor} · {s.g1.choice}
          </b>{" "}
          · {s.g1.reason}
        </p>
      ) : expired ? (
        <p>Review expired. Withdraw and repeat discovery.</p>
      ) : reviewer ? (
        <>
          <label>
            Product decision reason
            <input value={reason} onChange={(e) => explain(e.target.value)} />
          </label>
          <div className="line">
            {[
              ["fund", "Fund definition"],
              ["experiment", "Test the idea"],
              ["investigate", "Request evidence"],
              ["keep", "Use existing option"],
              ["stop", "Stop"],
            ].map(([choice, label]) => (
              <button
                key={choice}
                disabled={
                  !reason.trim() || (choice === "fund" && b.choice !== "define")
                }
                onClick={() => act("g1", { reason, choice })}
              >
                {label}
              </button>
            ))}
          </div>
        </>
      ) : (
        <p>
          Waiting for an independent reviewer to decide whether to fund
          definition, investigate or close.
        </p>
      )}
    </section>
  );
}

function Journey({ item, reviewer, act }: Props) {
  const s = item.state,
    j = s.journey;
  const [phase, move] = useState("empty"),
    [failure, fail] = useState(false),
    [note, write] = useState(""),
    [consent, agree] = useState(false),
    [risk, setRisk] = useState("");
  useEffect(() => {
    if (phase !== "pending") return;
    const timer = setTimeout(() => move(failure ? "error" : "success"), 400);
    return () => clearTimeout(timer);
  }, [phase, failure]);
  const prototype = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (phase !== "empty" && phase !== "pending")
      prototype.current?.querySelector("button")?.focus();
  }, [phase]);
  const revise = s.stage === "revise";
  if (!j)
    return (
      <section>
        {["funded", "experiment"].includes(s.stage) ? (
          reviewer ? (
            <p>Return to the operator to open the preview.</p>
          ) : (
            <button className="primary" onClick={() => act("preview")}>
              Open prototype
            </button>
          )
        ) : (
          <p>
            {s.stage === "closed"
              ? "Decision recorded. No further work scheduled."
              : "Collect more evidence and resubmit the idea."}
          </p>
        )}
      </section>
    );
  return (
    <section>
      <small>
        UX1 · Revision {j.revision} · {j.status}
      </small>
      <h3>Can someone reverse a change?</h3>
      <p>{j.script}</p>
      <p>{j.rule}</p>
      <div className="prototype" ref={prototype}>
        <b>Fictional records · {phase === "empty" ? "AC1" : "AC2"}</b>
        <p role="status">
          {phase === "empty"
            ? "Nothing outstanding"
            : phase === "pending"
              ? "Saving…"
              : phase === "error"
                ? "Save interrupted. Both records are intact."
                : phase === "success"
                  ? "1 remaining · Water"
                  : "2 remaining · Electricity, Water"}
        </p>
        {phase === "empty" ? (
          <button onClick={() => move("added")}>Add two examples</button>
        ) : phase === "success" ? (
          <button onClick={() => move("added")}>Undo</button>
        ) : (
          <>
            <button
              className="primary"
              disabled={phase === "pending"}
              onClick={() => {
                fail(false);
                move("pending");
              }}
            >
              {phase === "error" ? "Retry" : j.label + " · Electricity"}
            </button>
            {phase === "added" && (
              <button
                onClick={() => {
                  fail(true);
                  move("pending");
                }}
              >
                Simulate interruption
              </button>
            )}
          </>
        )}
        {j.revision > 1 && (
          <p>Only Electricity changes. Use Undo to put it back on this list.</p>
        )}
      </div>
      {s.studies?.map((r) => (
        <p key={r.revision}>
          v{r.revision} · {r.result} · {r.observation}
        </p>
      ))}
      {s.waiver && <p>Optional study waived · {s.waiver.risk}</p>}
      {revise &&
        !reviewer &&
        (j.revision < 3 ? (
          <button onClick={() => act("preview")}>Revise and retry</button>
        ) : (
          <p>Revision limit reached. Update the idea and repeat discovery.</p>
        ))}
      {s.stage === "preview" &&
        (!reviewer ? (
          <>
            <label>
              Fictional observation
              <input value={note} onChange={(e) => write(e.target.value)} />
            </label>
            <label className="option">
              <input
                type="checkbox"
                checked={consent}
                onChange={(e) => agree(e.target.checked)}
              />
              Simulation only. No real participant data.
            </label>
            <div className="line">
              {["fail", "pass"].map((result) => (
                <button
                  key={result}
                  disabled={!consent || !note.trim()}
                  onClick={() =>
                    act("study", { result, observation: note, consent })
                  }
                >
                  Record {result}
                </button>
              ))}
            </div>
          </>
        ) : s.g1?.choice === "fund" && s.scope !== "shared" && !s.studies ? (
          <details>
            <summary>Waive optional session</summary>
            <label>
              Rationale
              <input value={note} onChange={(e) => write(e.target.value)} />
            </label>
            <label>
              Remaining risk
              <input value={risk} onChange={(e) => setRisk(e.target.value)} />
            </label>
            <button
              disabled={!note.trim() || !risk.trim()}
              onClick={() => act("waive", { risk, reason: note })}
            >
              Record waiver
            </button>
          </details>
        ) : null)}
      {s.stage === "investigate" && (
        <p>
          Experiment finished. Submit a revised note for a new funding decision.
        </p>
      )}
    </section>
  );
}

function Technical({
  item,
  own,
  act,
}: {
  item: Idea;
  own: boolean;
  act: Action;
}) {
  const s = item.state,
    p = s.technical,
    existing = s.input.kind === "change";
  const [capacity, cap] = useState(p?.capacity ?? 7),
    [delay, wait] = useState(p?.delay ?? 0),
    [fixture, allow] = useState(false);
  if (!p && s.stage !== "validated") return null;
  return (
    <section>
      <small>Technical lead → QA lead</small>
      <h3>Implementation plan</h3>
      {p && (
        <>
          <p>{p.architecture}</p>
          {p.source && (
            <p>
              {p.source.path} · {p.source.contract}
              <br />
              {p.source.digest}
            </p>
          )}
          <div className="prototype">{p.flow.join(" → ")}</div>
          <p>
            <b>{p.range.join("–")} days</b> including {p.delay} days of delay ·{" "}
            {p.capacity} available
          </p>
          {p.blockers.map((b) => (
            <p key={b}>
              <b>{b}</b>
            </p>
          ))}
          {p.tasks.map((t) => (
            <details key={t.id}>
              <summary>
                {t.id} · {t.title} · {t.days.join("–")} days
              </summary>
              <p>
                {t.owner} · {t.path} ·{" "}
                {t.after.length
                  ? "After " + t.after.join(", ")
                  : "First increment"}
              </p>
              <b>QA · {t.ac} · Planned, unexecuted</b>
              {["positive", "negative", "boundary", "abuse", "fixture"].map(
                (k) => (
                  <p key={k}>{t.test[k]}</p>
                ),
              )}
            </details>
          ))}
          <details>
            <summary>Contracts, privacy, quality and rollout</summary>
            {[p.contract, p.privacy, p.quality, p.operations].map((v) => (
              <p key={v}>{v}</p>
            ))}
          </details>
        </>
      )}
      {own && ["validated", "planned"].includes(s.stage) && (
        <>
          <div className="line">
            <label>
              Available days
              <input
                type="number"
                min={0}
                max={365}
                value={capacity}
                onChange={(e) => cap(Number(e.target.value))}
              />
            </label>
            <label>
              Dependency delay in days
              <input
                type="number"
                min={0}
                max={365}
                value={delay}
                onChange={(e) => wait(Number(e.target.value))}
              />
            </label>
          </div>
          {existing && (
            <label className="option">
              <input
                type="checkbox"
                checked={fixture}
                onChange={(e) => allow(e.target.checked)}
              />
              Compare only the synthetic v1 checklist source. No repository
              access.
            </label>
          )}
          <button
            className="primary"
            disabled={existing && !fixture}
            onClick={() =>
              act("plan", { capacity, delay, use_fixture: fixture })
            }
          >
            {p ? "Recalculate plan" : "Prepare technical plan"}
          </button>
        </>
      )}
    </section>
  );
}

function Handoff({
  item,
  role,
  act,
}: {
  item: Idea;
  role: string;
  act: Action;
}) {
  const s = item.state,
    p = s.technical;
  const [reason, explain] = useState(""),
    [checks, check] = useState(false),
    [error, say] = useState("");
  const expired = Date.now() >= 1000 * (s.g2?.expires ?? s.expires ?? Infinity);
  const security = role === "admin" && s.scope === "shared" && !s.security;
  const canReview = role === "approver" || security;
  async function download(md: boolean) {
    try {
      const packet = await api("/ideas/export", {
        id: item.id,
        version: item.version,
      });
      const a = document.createElement("a");
      a.download =
        "idea-" + item.id + "-v" + item.version + (md ? ".md" : ".json");
      a.href = URL.createObjectURL(
        new Blob([md ? packet.markdown : JSON.stringify(packet, null, 2)], {
          type: md ? "text/markdown" : "application/json",
        }),
      );
      a.click();
      setTimeout(() => URL.revokeObjectURL(a.href), 1000);
    } catch (e) {
      say((e as Error).message);
    }
  }
  const status = expired
    ? "Superseded · repeat discovery"
    : s.g2
      ? "Reviewed"
      : s.stage === "closed"
        ? "Closed"
        : s.stage === "planned" && !p?.blockers.length
          ? "Ready for review"
          : s.stage === "investigate" || p?.blockers.length
            ? "Needs evidence"
            : "Draft";
  return (
    <>
      {p && (
        <section>
          <small>G2 · Planning only</small>
          <h3>{status}</h3>
          <p>
            Handoff only. The engineering pilot handles a single function. It
            cannot generate this application.
          </p>
          {s.scope === "shared" && !s.security && (
            <p>
              Shared access requires a separate workspace administrator. Ask the
              administrator to open this idea and review permissions before
              final approval.
            </p>
          )}
          {s.security && (
            <p>
              Security reviewed by {s.security.actor} · {s.security.reason}
            </p>
          )}
          {s.revision_request && (
            <p>Revision requested · {s.revision_request.reason}</p>
          )}
          {s.g2 ? (
            <>
              <p>
                Reviewed by {s.g2.actor} · {s.g2.reason} · expires{" "}
                {new Date(s.g2.expires * 1000).toLocaleString()}
              </p>
              {!expired && (
                <details>
                  <summary>Verification receipt</summary>
                  <code data-receipt>{s.receipt}</code>
                </details>
              )}
            </>
          ) : (
            s.stage === "planned" &&
            !expired &&
            (canReview ? (
              <>
                <label>
                  Readiness review reason
                  <input
                    value={reason}
                    onChange={(e) => explain(e.target.value)}
                  />
                </label>
                <label className="option">
                  <input
                    type="checkbox"
                    checked={checks}
                    onChange={(e) => check(e.target.checked)}
                  />
                  I checked scope, permissions, accessibility, tests, risks and
                  rollback.
                </label>
                <div className="line">
                  <button
                    className="primary"
                    disabled={
                      !checks ||
                      !reason.trim() ||
                      (!security && !!p.blockers.length)
                    }
                    onClick={() =>
                      act(security ? "security" : "g2", {
                        choice: "approve",
                        checks,
                        reason,
                      })
                    }
                  >
                    {security
                      ? "Approve security scope"
                      : "Approve planning handoff"}
                  </button>
                  {!security && (
                    <button
                      disabled={!reason.trim()}
                      onClick={() => act("g2", { choice: "revise", reason })}
                    >
                      Request revision
                    </button>
                  )}
                </div>
              </>
            ) : (
              <p>
                Independent reviewer needed. Review the plan below before
                approval.
              </p>
            ))
          )}
        </section>
      )}
      {role === "operator" && !expired && (
        <details>
          <summary>
            {s.g2 ? "Download reviewed handoff" : "Export draft · Unreviewed"}
          </summary>
          <p>
            Includes summary, planning answers and reviewer reasons when
            available. Check them before sharing. Private note text and
            observation notes are omitted.
          </p>
          <div className="line">
            <button onClick={() => download(false)}>Download JSON</button>
            <button onClick={() => download(true)}>Download Markdown</button>
          </div>
          {error && <p role="alert">{error}</p>}
        </details>
      )}
    </>
  );
}

function ImportPreview() {
  const [copy, set] = useState<{ id: string; file: object; task: Task }>(),
    [error, warn] = useState(""),
    [busy, wait] = useState(false);
  async function open(f: File) {
    wait(true);
    warn("");
    try {
      if (f.size > 96 * 1024) throw Error();
      const file = JSON.parse(await f.text()),
        id = crypto.randomUUID();
      const s = await api("/ideas/replay", {
        file,
        workspace: id,
        actions: [],
      });
      set({ file, id, task: s.definition.task });
    } catch {
      warn(
        "Unable to verify this preview. Check your session and download a fresh compatible Studio JSON file.",
      );
    } finally {
      wait(false);
    }
  }
  return (
    <details>
      <summary>Open a Studio JSON copy</summary>
      <p>
        Unreviewed local replay · Fresh samples · No permissions transfer.
        Closing or reloading discards this copy. Up to 100 actions.
      </p>
      {error && <p role="alert">{error}</p>}
      {copy ? (
        <>
          <button onClick={() => set(undefined)}>Close local copy</button>
          <Preview
            key={copy.id}
            id={copy.id}
            task={copy.task}
            replay={copy.file}
          />
        </>
      ) : (
        <label>
          Preview file
          <input
            disabled={busy}
            type="file"
            accept=".json"
            onChange={(e) => {
              const f = e.target.files?.[0];
              if (f) void open(f);
              e.target.value = "";
            }}
          />
        </label>
      )}
    </details>
  );
}
