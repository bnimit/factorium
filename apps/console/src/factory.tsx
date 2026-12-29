import { SpecialistMap } from "./SpecialistMap";
import { platformProjection } from "./AdaptiveRun";
import { useEffect, useState } from "react";
import { github } from "./github-api";
import checklist from "../../../config/onboarding.json";
import catalog from "../../../config/agents.json";
import vivid from "../../../design/vivid.json";
import graph from "../../../config/visualizer-pilot.json";
import "./factory.css";
import { Ideas, saveIdea, type Note } from "./ideas";
import { proposeChecks } from "./idea-match";

export type Brief = {
  title: string;
  repository: string;
  problem: string;
  criteria: string;
  constraints: string;
  notes: string;
  profile: string;
  cap: number;
  synthetic: boolean;
  onboarding: Record<string, string>;
  source?: { repo: number; number: number; revision: number };
};
type Item = { id: string; digest: string; brief: Brief; created: string };
type Run = {
  id: string;
  brief: string;
  phase: string;
  gate?: string;
  changed: string;
  settled: number;
};
type Entry = {
  id: number;
  at: string;
  actor: string;
  action: string;
  gate?: string;
  run?: string;
  outcome?: string;
  issue?: string;
};
export type Workspace = {
  ideas: boolean;
  products?: boolean;
  engineering: boolean;
  role: string;
  open: boolean;
  generation: number;
  projects: Item[];
  runs: Run[];
  audit: Entry[];
  cap: number;
};
const page = new URLSearchParams(location.search).get("page") || "new";
const fields = checklist.flatMap((g) => g.fields);
const bytes = (s: string) => new TextEncoder().encode(s).length;
const href = (id: string) => "/?run=" + encodeURIComponent(id);
const money = (cost: number) => "$" + (cost / 1e6).toFixed(2);
export async function api(path: string, body?: object) {
  const r = await fetch("/v1/factory" + path, {
    method: body ? "POST" : "GET",
    body: JSON.stringify(body),
    cache: "no-store",
    headers: { "Content-Type": "application/json", "X-Factorium": "local" },
  });
  if (!r.ok)
    throw Error(
      r.status === 401
        ? "Sign in to open the workspace."
        : r.status === 403
          ? "This action needs an authorized workspace role."
          : r.status === 409
            ? "The project or review changed. Reload Projects to check the latest run and access."
            : r.status === 422
              ? "Check the repository, budget, field lengths and possible credential markers."
              : "Workspace unavailable. Check the server and retry.",
    );
  return r.json();
}
export function LocalRole({ role }: { role?: string }) {
  const [enabled, set] = useState(false),
    [message, say] = useState("");
  useEffect(() => {
    void api("/demo")
      .then((v) => set(v.enabled))
      .catch(() => set(false));
  }, []);
  if (!enabled) return null;
  const operator = role === "operator";
  return (
    <>
      <button
        className="role-switch"
        onClick={async () => {
          try {
            await api("/demo", { actor: operator ? "maintainer" : "operator" });
            location.reload();
          } catch (e) {
            say((e as Error).message);
          }
        }}
      >
        {!role
          ? "Start local session"
          : operator
            ? "Switch to demo reviewer"
            : "Switch to demo operator"}
      </button>
      {message && <span role="alert">{message}</span>}
    </>
  );
}
const nav = [
  ["new", "New project"],
  ["ideas", "Ideas"],
  ["projects", "Projects"],
  ["approvals", "Approvals"],
  ["audit", "Audit log"],
];
export function Factory() {
  const [data, set] = useState<Workspace>(),
    [error, say] = useState("");
  useEffect(() => {
    let active = true;
    async function load() {
      try {
        const v = await api("");
        if (active) {
          set(v);
          say("");
        }
      } catch (e) {
        if (active) {
          if (page !== "ideas" || !(e instanceof TypeError)) set(undefined);
          say((e as Error).message);
        }
      }
    }
    void load();
    const timer = page === "new" ? undefined : setInterval(load, 6000);
    return () => {
      active = false;
      clearInterval(timer);
    };
  }, []);
  return (
    <>
      <header>
        <a href="/" className="mark">
          <svg
            width="24"
            height="24"
            viewBox="0 0 24 24"
            aria-hidden
            fill="currentColor"
          >
            <path d="M2 4H21L17 9H2ZM2 11H16L12 16H2ZM2 18H11L7 23H2Z" />
          </svg>
          Factorium
        </a>
        <nav>
          {nav
            .filter(([key]) => key !== "ideas" || data?.ideas)
            .map(([id, label]) => (
              <a
                aria-current={page === id ? "page" : undefined}
                key={id}
                href={"/?page=" + id}
              >
                {label}
              </a>
            ))}
        </nav>
        {data?.products && (
          <a href="/products?create" target="_blank" rel="noreferrer">
            Start with an idea ↗
          </a>
        )}
        <a href="/?demo=1">Replay</a>
        <a href="/settings" target="_blank" rel="noreferrer">
          AI settings ↗
        </a>
        <a href="/?account=home">{data?.role ?? "Account / Sign in"}</a>
      </header>
      <div className="desk">
        <div className="mast">
          <div>
            <small>Local workspace &nbsp; / &nbsp; Simulation</small>
            <h1>{nav.find(([id]) => page === id)?.[1] ?? "Projects"}</h1>
          </div>
          {data && <LocalRole role={data.role} />}
        </div>
        {!data ? (
          error ? (
            <section className="welcome">
              <h2>Start with an idea.</h2>
              <p>
                {error} Use fictional data only. Try a local app in Product
                Studio or prepare a plan for review.
              </p>
              <div className="line">
                <LocalRole />
                <a href="/?account=login">Sign in</a>
                <a href="/?account=signup">Create account</a>
                <a href="/?demo=1">Explore replay →</a>
              </div>
            </section>
          ) : (
            <p role="status">Opening workspace…</p>
          )
        ) : (
          <>
            {error && (
              <p role="alert">
                Connection lost. Showing the last confirmed workspace.
              </p>
            )}
            {!data.open && (
              <p role="alert">
                Workspace stopped. New runs and approvals are disabled.
              </p>
            )}
            {page === "ideas" && data.ideas ? (
              <Ideas workspace={data} />
            ) : page === "new" ? (
              data.role === "operator" ? (
                <Intake data={data} />
              ) : (
                <p>
                  Only an operator can submit a project.{" "}
                  <a href="/?page=approvals">View pending reviews →</a>
                </p>
              )
            ) : (
              <History data={data} />
            )}
          </>
        )}
      </div>
    </>
  );
}
function History({ data }: { data: Workspace }) {
  const [error, say] = useState(""),
    [busy, lock] = useState(false);
  const title = (id?: string) =>
    data.projects.find((p) => p.id === id)?.brief.title ?? id;
  async function launch(item: Item) {
    lock(true);
    try {
      await start(item, data, crypto.randomUUID());
    } catch (e) {
      say((e as Error).message);
      lock(false);
    }
  }
  const waiting = data.runs.filter((r) => r.phase === "waiting");
  return (
    <>
      <p>
        Latest 100 {page === "audit" ? "events" : "projects and runs"} ·{" "}
        {waiting.length} awaiting review · Updates every 6 seconds
      </p>
      {error && <p role="alert">{error}</p>}
      {page === "audit" ? (
        data.audit.map((e) => (
          <div className="entry" key={e.id}>
            <span>{new Date(e.at).toLocaleString()}</span>
            <b>
              {e.action} {e.gate} {e.outcome}
            </b>
            <span>{e.actor}</span>
            {e.run ? (
              <a href={href(e.run)}>Run {e.run.slice(-6)} ↗</a>
            ) : (
              <span>{title(e.issue)}</span>
            )}
          </div>
        ))
      ) : page === "approvals" ? (
        waiting.length ? (
          waiting.map((r) => (
            <div className="entry" key={r.id}>
              <b>{title(r.brief)}</b>
              <span>{r.gate} · Review required</span>
              <a href={href(r.id)}>Review package →</a>
            </div>
          ))
        ) : (
          <p>No pending decisions.</p>
        )
      ) : (
        data.projects.map((p) => {
          const runs = data.runs.filter((r) => r.brief === p.id);
          return (
            <section className="item" key={p.id}>
              <div className="line">
                <h2>{p.brief.title}</h2>
                {data.role === "operator" &&
                  runs.every((r) =>
                    ["completed", "cancelled", "blocked"].includes(r.phase),
                  ) && (
                    <button
                      disabled={busy || !data.open}
                      onClick={() => void launch(p)}
                    >
                      Start factory →
                    </button>
                  )}
              </div>
              <p>
                {p.brief.repository} · {p.brief.profile} · {money(p.brief.cap)}{" "}
                cap · {new Date(p.created).toLocaleString()}
              </p>
              <details>
                <summary>Project brief</summary>
                <pre>{JSON.stringify(p.brief, null, 2)}</pre>
              </details>
              {runs.map((r) => (
                <div className="entry" key={r.id}>
                  <span>{new Date(r.changed).toLocaleString()}</span>
                  <b>
                    {r.phase} {r.gate}
                  </b>
                  <span>{money(r.settled)} simulated</span>
                  <a href={href(r.id)}>Open run {r.id.slice(-6)} →</a>
                </div>
              ))}
            </section>
          );
        })
      )}
      {page === "projects" && !data.projects.length && (
        <a href="/">Create your first project →</a>
      )}
    </>
  );
}
async function start(
  item: Pick<Item, "id" | "digest">,
  data: Workspace,
  key: string,
) {
  const run = await api("/runs", {
    key,
    brief: item.id,
    digest: item.digest,
    generation: data.generation,
  });
  location.assign(href(run.id));
}
type Repo = { id: number; name: string; active: boolean };
type Issue = { number: number; title: string; state: string; revision: number };
const initial: Brief = {
  title: "",
  repository: "",
  problem: "",
  criteria: "",
  constraints: "",
  notes: "",
  profile: "feature",
  cap: 9500000,
  synthetic: false,
  onboarding: {},
};
function quickDraft(note: Note, checks?: string[]) {
  const answer = (k: string) =>
    note.answers[k]?.trim().toLowerCase() === "unsure"
      ? ""
      : note.answers[k]?.trim();
  const success = answer("success");
  return {
    ...initial,
    problem: note.note,
    repository: "example/idea",
    title:
      Array.from(note.summary || note.note.trim().split(/[.!?\n]/)[0])
        .slice(0, 34)
        .join("") || "New idea",
    criteria: [
      success,
      checks
        ? checks.join("\n")
        : success
          ? undefined
          : proposeChecks(note.note),
    ]
      .filter(Boolean)
      .join("\n"),
    constraints: answer("constraints") || "",
    onboarding: Object.fromEntries(
      fields.map((f) => [
        f.id,
        (f.id === "users"
          ? answer("audience")
          : f.id === "success"
            ? success
            : "") || f.example,
      ]),
    ),
  };
}
export function Intake({
  data,
  from,
  checks,
}: {
  data: Workspace;
  from?: Note;
  checks?: string[];
}) {
  const [guided, guide] = useState(true),
    [ready, review] = useState(!!from);
  const [b, set] = useState(() => (from ? quickDraft(from, checks) : initial));
  const [suggested, remember] = useState({
    title: from?.summary ? "" : b.title,
    criteria: from ? "" : b.criteria,
  });
  const [step, go] = useState(0),
    [error, say] = useState(""),
    [busy, lock] = useState(false);
  const [repos, list] = useState<Repo[]>([]),
    [repo, choose] = useState(0),
    [issues, show] = useState<Issue[]>([]),
    [connected, connect] = useState(false);
  const [key, rotate] = useState(() => crypto.randomUUID());
  const update = (v: Partial<Brief>) => {
    set((old) => ({ ...old, ...v }));
    rotate(crypto.randomUUID());
    say("");
  };
  useEffect(() => {
    if (!connected) return;
    let active = true;
    void github("/repositories")
      .then((v) => {
        if (active) list(v.repositories.filter((r: Repo) => r.active));
      })
      .catch(() => {
        if (active)
          say(
            "No accessible GitHub installation. Use a repository reference or check GitHub workspace.",
          );
      });
    return () => {
      active = false;
    };
  }, [connected]);
  useEffect(() => {
    if (!repo) return;
    let active = true;
    void github("/repositories/" + repo + "/issues")
      .then((items: Issue[]) => {
        if (active) show(items.filter((i) => i.state === "open"));
      })
      .catch(() => {
        if (active) say("Issue list unavailable. Check GitHub workspace.");
      });
    return () => {
      active = false;
    };
  }, [repo]);
  const discovery = b.profile === "discovery",
    count = discovery ? 5 : 19,
    minimum = count * 500000;
  const roles = graph.steps
    .flatMap((s) => (s.agent ? [s.agent] : []))
    .slice(0, count);
  const filled = fields.filter((f) => b.onboarding[f.id]?.trim()).length;
  useEffect(() => {
    if (error) document.querySelector<HTMLElement>("#intake-error")?.focus();
  }, [error]);
  function valid(n: number) {
    if (n === 0) {
      if (connected && !b.source)
        return "Select a connected repository and open issue.";
      if (
        !/^(?:https:\/\/github\.com\/)?[\w.-]{1,39}\/[\w.-]{1,104}\/?$/.test(
          b.repository.trim(),
        )
      )
        return "Use owner/repository or a GitHub HTTPS URL without credentials.";
      if (!b.title.trim() || !b.problem.trim() || !b.criteria.trim())
        return "Enter a project name, a problem and acceptance criteria.";
      if (b.criteria.split("\n").filter((c) => c.trim()).length > 32)
        return "Use up to 32 acceptance checks.";
      if (
        bytes(b.problem) > 4096 ||
        bytes(b.criteria) > 4096 ||
        bytes(b.title) > 140 ||
        bytes(b.constraints) > 2048 ||
        bytes(b.notes) > 16384
      )
        return "Shorten the project text. Limits apply in UTF-8 bytes.";
    }
    if (n === 1) {
      const missing = fields.find(
        (f) => !b.onboarding[f.id]?.trim() || bytes(b.onboarding[f.id]) > 1200,
      );
      if (missing) return "Complete “" + missing.label + "” in 1–1,200 bytes.";
    }
    if (n === 2 && (!b.synthetic || b.cap < minimum || b.cap > data.cap))
      return "Check the spending cap and confirm synthetic data.";
  }
  function next(index: number) {
    for (let n = 0; n < index; n++) {
      const msg = valid(n);
      if (msg) {
        say(msg);
        go(n);
        return;
      }
    }
    say("");
    go(index);
    window.scrollTo(0, 0);
  }
  async function submit(run: boolean) {
    for (let n = 0; n < 3; n++) {
      const msg = valid(n);
      if (msg) {
        say(msg);
        go(n);
        return;
      }
    }
    lock(true);
    try {
      const saved = await api("", { ...b, key });
      if (run) await start(saved, data, "launch-" + key);
      else location.assign("/?page=projects");
    } catch (e) {
      say((e as Error).message + " Check Projects before resubmitting.");
      lock(false);
    }
  }
  async function attach(file?: File) {
    if (!file) return;
    if (file.size > 16384 || !/[.](md|txt)$/i.test(file.name))
      return say("Choose a .txt or .md file up to 16 KiB.");
    lock(true);
    try {
      const notes = await file.text();
      if (notes.includes("\0")) throw Error();
      update({ notes });
    } catch {
      say("Choose a readable UTF-8 text file.");
    } finally {
      lock(false);
    }
  }
  const example = () =>
    update({
      onboarding: Object.fromEntries(
        fields.map((f) => [
          f.id,
          b.onboarding[f.id]?.trim() ? b.onboarding[f.id] : f.example,
        ]),
      ),
    });
  function draftIdea() {
    if (!b.problem.trim() || bytes(b.problem) > 4096) {
      say("Describe one idea in a few sentences.");
      return;
    }
    const title =
      Array.from(b.problem.trim().split(/[.!?\n]/)[0])
        .slice(0, 34)
        .join("") || "New idea";
    const criteria = proposeChecks(b.problem);
    remember({ title, criteria });
    update({
      title: b.title && b.title !== suggested.title ? b.title : title,
      repository: b.repository || "example/idea",
      criteria:
        b.criteria && b.criteria !== suggested.criteria ? b.criteria : criteria,
      synthetic: false,
      onboarding: Object.fromEntries(
        fields.map((f) => [
          f.id,
          b.onboarding[f.id]?.trim() ? b.onboarding[f.id] : f.example,
        ]),
      ),
    });
    review(true);
  }
  return (
    <div className="layout">
      <div>
        {guided ? (
          <fieldset disabled={busy} className="guided">
            {!ready ? (
              <>
                <h2>What would you like to build?</h2>
                <p>
                  Start with a sentence. Tell us who it helps and what they
                  should be able to do.
                </p>
                <label className="idea">
                  Your idea
                  <textarea
                    rows={5}
                    value={b.problem}
                    placeholder="I want a shared shopping list where my family can add items and find them quickly."
                    onChange={(e) => update({ problem: e.target.value })}
                  />
                </label>
                <div className="line">
                  <button
                    onClick={() => {
                      guide(false);
                      go(0);
                    }}
                  >
                    Detailed setup
                  </button>
                  <button
                    className={data.ideas ? "" : "primary"}
                    onClick={draftIdea}
                  >
                    Draft my plan →
                  </button>
                  {data.ideas && (
                    <button
                      className="primary"
                      disabled={!b.problem.trim()}
                      onClick={async () => {
                        lock(true);
                        try {
                          await saveIdea({
                            note: b.problem,
                            kind: "unsure",
                            summary: "",
                            answers: {},
                          });
                        } catch (e) {
                          say((e as Error).message);
                          lock(false);
                        }
                      }}
                    >
                      Save idea
                    </button>
                  )}
                </div>
                <p>
                  {data.ideas && (
                    <>
                      Choose <b>Save idea</b> for discovery and a reviewed
                      handoff, or <b>Draft my plan</b> for the quick planning
                      walkthrough.{" "}
                    </>
                  )}
                  Local examples only. Use made-up data and leave out passwords
                  and private information.
                </p>
                <section className="journey">
                  <h3>From idea to handoff</h3>
                  <ol>
                    {[
                      "Describe your idea",
                      "Review what success looks like",
                      "Watch the teams work",
                      "Download your plan",
                    ].map((label, i) => (
                      <li
                        key={label}
                        style={{
                          borderColor: vivid.teams[i === 3 ? 4 : i].color,
                        }}
                      >
                        {label}
                      </li>
                    ))}
                  </ol>
                </section>
              </>
            ) : (
              <>
                <h2>Does this capture your idea?</h2>
                <p>
                  Review these local checks before starting. Refresh suggestions
                  replaces the checks with defaults based on the current note.
                </p>
                <label>
                  Project name
                  <input
                    value={b.title}
                    onChange={(e) => update({ title: e.target.value })}
                  />
                </label>
                <label>
                  Your idea
                  <textarea
                    rows={3}
                    value={b.problem}
                    onChange={(e) => update({ problem: e.target.value })}
                  />
                </label>
                <label>
                  What should work when it’s done?
                  <textarea
                    rows={6}
                    value={b.criteria}
                    onChange={(e) => update({ criteria: e.target.value })}
                  />
                  <span>
                    One check per line.{" "}
                    <button
                      type="button"
                      onClick={() => {
                        const criteria = proposeChecks(b.problem);
                        remember({ ...suggested, criteria });
                        update({ criteria });
                      }}
                    >
                      Refresh suggestions
                    </button>
                  </span>
                </label>
                <label>
                  Who is this for? · optional
                  <input
                    placeholder="For example, families planning weekly meals"
                    value={
                      b.onboarding.users ===
                      fields.find((f) => f.id === "users")?.example
                        ? ""
                        : b.onboarding.users
                    }
                    onChange={(e) =>
                      update({
                        onboarding: {
                          ...b.onboarding,
                          users:
                            e.target.value ||
                            fields.find((f) => f.id === "users")!.example,
                        },
                      })
                    }
                  />
                </label>
                <label>
                  Anything to leave out? · optional
                  <input
                    placeholder="For example, no online payments yet"
                    value={b.constraints}
                    onChange={(e) => update({ constraints: e.target.value })}
                  />
                </label>
                <details>
                  <summary>
                    Project settings · {b.repository} · {money(b.cap)} simulated
                  </summary>
                  <p>
                    {b.repository === "example/idea"
                      ? "We’ll use a sample repository reference. "
                      : ""}
                    The workspace has filled in example technical answers. You
                    can review or change them in detailed setup.
                  </p>
                  <button
                    onClick={() => {
                      guide(false);
                      go(0);
                    }}
                  >
                    Detailed setup
                  </button>
                </details>
                <label className="option">
                  <input
                    type="checkbox"
                    checked={b.synthetic}
                    onChange={(e) => update({ synthetic: e.target.checked })}
                  />
                  I used only made-up data and included no secrets.
                </label>
                <div className="actions">
                  <button onClick={() => review(false)}>Back</button>
                  <button
                    disabled={!data.open}
                    onClick={() => void submit(false)}
                  >
                    Save project
                  </button>
                  <button
                    className="primary"
                    disabled={!data.open || !b.synthetic}
                    onClick={() => void submit(true)}
                  >
                    Start factory →
                  </button>
                </div>
              </>
            )}
          </fieldset>
        ) : (
          <>
            <button
              className="back-idea"
              onClick={() => {
                guide(true);
                review(false);
                say("");
              }}
            >
              ← Start with an idea
            </button>
            <div className="steps">
              {["Source & scope", "Onboarding", "Execution"].map((name, i) => (
                <button
                  key={name}
                  disabled={busy}
                  aria-current={i === step ? "step" : undefined}
                  onClick={() => next(i)}
                >
                  0{i + 1} &nbsp; {name}
                </button>
              ))}
            </div>
            <fieldset disabled={busy}>
              {!step ? (
                <>
                  <h2>What should the factory work on?</h2>
                  <p>
                    Use synthetic examples only. Leave out secrets, personal
                    data and private code.
                  </p>
                  <div className="line source">
                    {["Repository reference", "Synced GitHub issue"].map(
                      (s, i) => (
                        <button
                          key={s}
                          aria-pressed={connected === !!i}
                          onClick={() => {
                            connect(!!i);
                            choose(0);
                            show([]);
                            update({ source: undefined, repository: "" });
                          }}
                        >
                          {s}
                        </button>
                      ),
                    )}
                  </div>
                  {connected ? (
                    <>
                      <a
                        target="_blank"
                        rel="noreferrer"
                        href="/?account=github"
                      >
                        Manage repositories and sync issues ↗
                      </a>
                      <label>
                        Connected repository
                        <select
                          value={repo}
                          onChange={(e) => {
                            const id = Number(e.target.value);
                            choose(id);
                            show([]);
                            update({
                              repository:
                                repos.find((r) => r.id === id)?.name ?? "",
                              source: undefined,
                            });
                          }}
                        >
                          <option value="0">Select a repository</option>
                          {repos.map((r) => (
                            <option value={r.id} key={r.id}>
                              {r.name}
                            </option>
                          ))}
                        </select>
                      </label>
                      <label>
                        Open issue
                        <select
                          value={b.source?.number ?? 0}
                          onChange={(e) => {
                            const issue = issues.find(
                              (i) => i.number === Number(e.target.value),
                            );
                            update(
                              issue
                                ? {
                                    title: issue.title,
                                    source: {
                                      repo,
                                      number: issue.number,
                                      revision: issue.revision,
                                    },
                                  }
                                : { source: undefined },
                            );
                          }}
                        >
                          <option value="0">Select a synced issue</option>
                          {issues.map((i) => (
                            <option key={i.number} value={i.number}>
                              #{i.number} {i.title}
                            </option>
                          ))}
                        </select>
                      </label>
                    </>
                  ) : (
                    <label>
                      GitHub repository
                      <input
                        placeholder="owner/repository or https://github.com/owner/repository"
                        value={b.repository}
                        onChange={(e) => update({ repository: e.target.value })}
                      />
                      <span>
                        Reference only. No repository access or changes.
                      </span>
                    </label>
                  )}
                  <label>
                    Project name
                    <input
                      placeholder="Faster catalogue search"
                      value={b.title}
                      maxLength={140}
                      onChange={(e) => update({ title: e.target.value })}
                    />
                  </label>
                  {(
                    [
                      [
                        "problem",
                        "Problem statement",
                        "Who is affected, what happens today and what should change?",
                      ],
                      [
                        "criteria",
                        "Acceptance criteria",
                        "One testable outcome per line, up to 32",
                      ],
                      [
                        "constraints",
                        "Constraints · optional",
                        "Scope limits, deadlines or technical decisions",
                      ],
                      [
                        "notes",
                        "Supporting notes · optional",
                        "Paste text or load a short document below",
                      ],
                    ] as const
                  ).map(([id, name, hint]) => (
                    <label key={id}>
                      {name}
                      <textarea
                        rows={id === "problem" ? 4 : 3}
                        placeholder={hint}
                        value={b[id]}
                        onChange={(e) => update({ [id]: e.target.value })}
                      />
                    </label>
                  ))}
                  <label>
                    Replace notes from .txt or .md · 16 KiB max
                    <input
                      type="file"
                      accept=".md,.txt"
                      onChange={(e) => void attach(e.target.files?.[0])}
                    />
                  </label>
                </>
              ) : step === 1 ? (
                <>
                  <h2>Project readiness</h2>
                  <p>
                    Record expectations for review. These answers do not prove
                    compliance. Supply a reason for anything inapplicable.
                  </p>
                  <div className="line">
                    <button onClick={example}>
                      Fill empty fields with local examples
                    </button>
                    <b>
                      {filled} / {fields.length} recorded
                    </b>
                  </div>
                  {checklist.map((group) => (
                    <section key={group.title}>
                      <h3>{group.title}</h3>
                      {group.fields.map((f) => (
                        <label key={f.id}>
                          {f.label}
                          <textarea
                            rows={2}
                            placeholder={f.example}
                            value={b.onboarding[f.id] ?? ""}
                            onChange={(e) =>
                              update({
                                onboarding: {
                                  ...b.onboarding,
                                  [f.id]: e.target.value,
                                },
                              })
                            }
                          />
                        </label>
                      ))}
                    </section>
                  ))}
                </>
              ) : (
                <>
                  <h2>Choose a planning workflow</h2>
                  <p>
                    Each role prepares a local report for human review. No paid
                    model calls, code changes, pull requests or deployments.
                  </p>
                  {["discovery", "feature"].map((profile, i) => (
                    <label className="option" key={profile}>
                      <input
                        type="radio"
                        name="profile"
                        checked={b.profile === profile}
                        onChange={() =>
                          update({ profile, cap: i ? 9500000 : 2500000 })
                        }
                      />
                      {i
                        ? "Feature plan · 19 roles · G1 through G3"
                        : "Discovery brief · 5 roles · G1"}
                    </label>
                  ))}
                  <label>
                    Simulated spending limit (USD)
                    <input
                      type="number"
                      min={minimum / 1e6}
                      max={data.cap / 1e6}
                      step="0.01"
                      value={b.cap / 1e6 || ""}
                      onChange={(e) =>
                        update({
                          cap: Math.round(Number(e.target.value) * 1e6),
                        })
                      }
                    />
                    <span>
                      Minimum {money(minimum)} · Workspace ceiling{" "}
                      {money(data.cap)}
                    </span>
                  </label>
                  <details>
                    <summary>Review project and onboarding answers</summary>
                    <pre>{JSON.stringify(b, null, 2)}</pre>
                  </details>
                  <label className="option">
                    <input
                      type="checkbox"
                      checked={b.synthetic}
                      onChange={(e) => update({ synthetic: e.target.checked })}
                    />
                    I confirm this brief uses synthetic data only and contains
                    no secrets.
                  </label>
                </>
              )}
              <div className="actions">
                {step > 0 && (
                  <button onClick={() => next(step - 1)}>Back</button>
                )}
                {step === 2 ? (
                  <>
                    <button
                      disabled={!data.open}
                      onClick={() => void submit(false)}
                    >
                      Save project
                    </button>
                    <button
                      className="primary"
                      disabled={!data.open}
                      onClick={() => void submit(true)}
                    >
                      Start factory →
                    </button>
                  </>
                ) : (
                  <button className="primary" onClick={() => next(step + 1)}>
                    Continue →
                  </button>
                )}
              </div>
            </fieldset>
          </>
        )}
        {error && (
          <p role="alert" id="intake-error" tabIndex={-1}>
            {error}
          </p>
        )}
      </div>
      <aside>
        <small>{guided ? "Your team" : "Execution preview"}</small>
        <h2>{b.title || "Feature plan"}</h2>
        <p>
          {b.repository ||
            (guided
              ? "No repository needed for a local plan"
              : "Repository pending")}
        </p>
        <div className="band">
          {vivid.teams.map((t) => (
            <i key={t.key} style={{ background: t.color }} />
          ))}
        </div>
        <div className="stats">
          <b>
            {count}
            <span>Roles</span>
          </b>
          <b>
            {discovery ? 1 : 3}
            <span>Reviews</span>
          </b>
          <b>
            {money(b.cap)}
            <span>Local cap</span>
          </b>
        </div>
        {vivid.teams.map((t) => {
          const members = catalog.agents.filter(
            (a) => a.team === t.key && roles.includes(a.id),
          );
          return (
            <details key={t.key}>
              <summary>
                <i style={{ background: t.color }} />
                {t.label} · {members.length}
              </summary>
              {members.map((a) => (
                <p key={a.id}>
                  {a.name} · {a.model_profile}
                </p>
              ))}
            </details>
          );
        })}
        <p>
          {guided
            ? "Watch each handoff on one map. You decide whether to continue at each review."
            : "Templates use the brief and pinned role configuration."}
        </p>
        <b>Output · {discovery ? "Discovery brief" : "Planning package"}</b>
        <p>
          This walkthrough creates a plan. No money is spent or code changed.
        </p>
        {data.engineering && (
          <a href="/engineering" target="_blank" rel="noreferrer">
            Open engineering pilot ↗
          </a>
        )}
      </aside>
      <details style={{ gridColumn: "1 / -1", minWidth: 0 }}>
        <summary>Inspect specialist plan</summary>
        <SpecialistMap view={platformProjection(roles)} />
      </details>
    </div>
  );
}
