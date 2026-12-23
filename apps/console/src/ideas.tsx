import { useEffect, useState } from "react";
import { api } from "./factory";
import catalog from "../../../config/agents.json";
import vivid from "../../../design/vivid.json";
import "./ideas.css";

type Note = {
  note: string;
  kind: string;
  summary: string;
  answers: Record<string, string>;
  linked?: string;
};
type Idea = {
  id: string;
  version: number;
  author: string;
  state: { stage: string; input: Note; versions: Note[] };
  history: {
    version: number;
    actor: string;
    action: string;
    at: string;
    digest: string;
  }[];
};
type Workspace = { actor: string; role: string; ideas: Idea[] };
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
export function Ideas() {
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
          set(undefined);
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
        {item || ws.role === "operator" ? (
          <Editor ws={ws} item={item} />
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
function Editor({ ws, item }: { ws: Workspace; item?: Idea }) {
  const [base] = useState(item),
    [input, set] = useState(item?.state.input ?? empty),
    [all, expand] = useState(false),
    [error, say] = useState(""),
    [busy, lock] = useState(false);
  const own = ws.role === "operator",
    stale = base?.version !== item?.version;
  const duplicates = ws.ideas.filter(
    (i) =>
      i.id !== item?.id &&
      i.state.input.note.trim().toLowerCase() ===
        input.note.trim().toLowerCase(),
  );
  const next = prompts.find(([key]) => !input.answers[key]?.trim());
  async function act(action: string, data?: object) {
    if (busy) return;
    lock(true);
    try {
      if (action === "save") await saveIdea(input, base);
      else {
        await api("/ideas", {
          action,
          key: crypto.randomUUID(),
          id: item?.id,
          version: item?.version,
          data,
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
  return (
    <>
      <p>
        <a href="/?page=ideas">All ideas</a> /{" "}
        {item ? "Revision " + item.version : "New draft"} ·{" "}
        {own ? "Private until submitted" : "Reviewer"}
      </p>
      <h2>
        {item?.state.input.summary ||
          item?.state.input.note ||
          "Start with a single note"}
      </h2>
      {error && <p role="alert">{error}</p>}
      {stale && (
        <p role="alert">
          A newer version is available. Copy any unsaved text before you{" "}
          <a href={url(item!.id)}>open the latest revision</a>.
        </p>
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
              <section>
                <div className="line">
                  <h3>Clarify your idea</h3>
                  <button onClick={() => expand(!all)}>
                    {all ? "One at a time" : "All questions"}
                  </button>
                </div>
                {prompts
                  .filter(([k]) => all || k === question)
                  .map(([k, q, why]) => (
                    <div key={k}>
                      <label>
                        {q}
                        <input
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
                                prompts.find(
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
                {!all && !question && (
                  <p>Review your answers under All questions.</p>
                )}
              </section>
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
            {item.state.versions.map((v, i) => (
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
  const agent = catalog.agents.find((a) => a.id === focus)!;
  return (
    <aside>
      <small>Planning team</small>
      <h2>{item ? "Clarify the note" : "Awaiting an idea"}</h2>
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
          ? "Waiting for authorization"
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
                  style={{ borderLeftColor: t.color }}
                  onClick={() => select(a.id)}
                >
                  {a.name}
                </button>
              ))}
          </div>
        </div>
      ))}
    </aside>
  );
}
