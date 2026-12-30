import React, { useState } from "react";
import { SpecialistMap } from "./SpecialistMap";
import { platformProjection } from "./AdaptiveRun";
import "./Workspace.css";
export type WorkspaceState = {
  digest?: string;
  problem?: string;
  feedback?: {
    stage?: string;
    passed?: boolean;
    rows?: number;
    checks?: { completed: number };
  };
  tree: { files: Record<string, string> };
  phase: string;
  mode: string;
  rev: string;
  fixture: boolean;
  repair: boolean;
  repaired: boolean;
  running: boolean;
  note: string;
  examples: string[];
  answers: string;
  roles: string[];
  quote: number;
  events: { role: string; output: Record<string, unknown>; micros: number }[];
  plan?: {
    title: string;
    scope: string;
    reason: string;
    screens: string[];
    design: string;
    contract: string;
    data: string;
    checks: { id: string; steps: string[][] }[];
  };
};
type Props = {
  w: WorkspaceState;
  model: string | null;
  balance: { limit: number; held: number; spent: number };
  send: (cmd: object) => Promise<void>;
};
export function Workspace({ w, model, balance, send }: Props) {
  const [repair, enableRepair] = useState(false),
    [fault, inject] = useState(false);
  const [note, setNote] = useState(w.note || w.examples[0]),
    [mode, setMode] = useState(w.mode || "Collaborative"),
    [answers, setAnswers] = useState(w.answers),
    [error, setError] = useState(""),
    [busy, setBusy] = useState(false),
    [consent, allow] = useState(false),
    [screen, choose] = useState(0);
  const p = w.plan;
  const left = w.fixture
    ? 0
    : Math.min(1000000, balance.limit) - balance.held - balance.spent;
  const money = (n: number) => "$" + (n / 1000000).toFixed(6);
  async function action(cmd: object) {
    setBusy(true);
    setError("");
    try {
      await send(cmd);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  const op = (op: string, args: object = {}) =>
    action({ action: "workspace", op, rev: w.rev, args });
  const roles = [...w.events.map((e) => e.role), ...w.roles];
  const map = platformProjection(
    roles,
    Object.fromEntries(w.events.map((e) => [e.role, "Complete"])),
    Object.fromEntries(w.events.map((e) => [e.role, e.output])),
  );
  map.label = "Build an app · " + w.phase;
  map.summary = "Select a specialist to see the latest handoff.";
  if (roles.includes("tool.checks")) {
    map.tools.push("tool.checks");
    map.nodes["tool.checks"] = {
      selected: true,
      status: w.roles.includes("tool.checks") ? "Planned" : "Complete",
      reason: "Compile, start and verify this exact version",
      after: ["integration"],
      output: w.feedback,
    };
  }
  for (const [i, id] of roles.entries()) {
    if (map.nodes[id] && roles.indexOf(id) === i)
      map.nodes[id].after = i ? [roles[i - 1]] : [];
  }
  if (w.roles.length && map.nodes[w.roles[0]]) {
    map.current = w.roles[0];
    map.nodes[map.current].status = w.running
      ? "Running"
      : w.phase === "blocked"
        ? "Error"
        : "Waiting";
  }
  return (
    <main className="workspace">
      <header>
        <b>Factorium / Build an app</b>
        <span>
          {w.fixture
            ? "Offline rehearsal · Scripted replies"
            : money(left) + " available · Sonnet 4.6"}
        </span>
      </header>
      <h1>{p?.title || "What would you like to build?"}</h1>
      {!w.fixture &&
        (!model ? (
          <form
            onSubmit={(e) => {
              e.preventDefault();
              const key = new FormData(e.currentTarget).get("key");
              e.currentTarget.reset();
              void action({
                action: "connect",
                key,
                model: "claude-sonnet-4-6",
                limit: balance.limit,
              });
            }}
          >
            <label>
              Anthropic API key
              <input type="password" name="key" required autoComplete="off" />
            </label>
            <button>Connect</button>
          </form>
        ) : (
          <button
            disabled={w.running}
            onClick={() => action({ action: "disconnect" })}
          >
            Disconnect
          </button>
        ))}
      {["draft", "questions"].includes(w.phase) && (
        <section>
          {w.fixture ? (
            <label>
              Choose a fictional note
              <select value={note} onChange={(e) => setNote(e.target.value)}>
                {w.examples.map((n) => (
                  <option key={n}>{n}</option>
                ))}
              </select>
            </label>
          ) : (
            <label>
              Idea note
              <textarea
                maxLength={1200}
                value={note}
                onChange={(e) => setNote(e.target.value)}
              />
            </label>
          )}
          {w.phase === "questions" && (
            <p>{JSON.stringify(w.events.at(-1)?.output.questions)}</p>
          )}
          <label>
            Preferences or answers (optional)
            <textarea
              value={answers}
              onChange={(e) => setAnswers(e.target.value)}
            />
          </label>
          <label>
            Product decisions
            <select value={mode} onChange={(e) => setMode(e.target.value)}>
              {["Collaborative", "Supervised", "Fully autonomous"].map((v) => (
                <option key={v}>{v}</option>
              ))}
            </select>
          </label>
          <label>
            <input
              type="checkbox"
              checked={consent}
              onChange={(e) => allow(e.target.checked)}
            />{" "}
            Use fictional data and local test personas only.
          </label>
          <button
            disabled={!consent || busy}
            onClick={() => op("plan", { note, answers, mode, consent })}
          >
            Review planning cost
          </button>
        </section>
      )}
      {w.phase === "quote" && (
        <section>
          <h2>Review before sending</h2>
          <strong>
            {w.roles.filter((id) => !id.startsWith("tool.")).length +
              (w.repair && !w.repaired ? 2 : 0)}{" "}
            calls at most · {money(w.quote)} maximum
          </strong>
          {w.repair && !w.repaired && (
            <p>
              Includes up to one automatic source repair, integration and repeat
              checks. Supervised mode pauses before the repair.
            </p>
          )}
          <p>{w.note}</p>
          <button disabled={busy} onClick={() => op("requote")}>
            Refresh quote
          </button>
          <p>{w.roles.join(" → ")}</p>
          <p>
            {w.fixture
              ? "No model or network calls."
              : "Anthropic receives the note, answers, previous replies and any relevant project source and test results. Sent calls may be billed. Quote expires in five minutes."}
          </p>
          {left < w.quote && <p>Insufficient balance for this stage.</p>}
          <button
            disabled={busy || left < w.quote || (!w.fixture && !model)}
            onClick={() => op("approve")}
          >
            Approve {w.fixture ? "rehearsal" : "and send"}
          </button>
        </section>
      )}
      {p && (
        <section>
          <h2>{p.scope}</h2>
          <p>{p.reason}</p>
          <div className="mock">
            {p.screens.map((s, i) => (
              <button
                aria-pressed={screen === i}
                key={s}
                onClick={() => choose(i)}
              >
                {s}
              </button>
            ))}
            <h3>{p.screens[screen] ?? p.screens[0]}</h3>
            <p>{p.design}</p>
          </div>
          <details>
            <summary>Architecture and acceptance checks</summary>
            <p>{p.contract}</p>
            <p>{p.data}</p>
            {p.checks.map((c) => (
              <p key={c.id}>
                <b>{c.id}</b> · {c.steps.map((s) => s.join(" ")).join(" → ")}
              </p>
            ))}
          </details>
        </section>
      )}
      {w.phase === "proposal" && (
        <button
          disabled={busy}
          onClick={() => op("source", { digest: w.digest })}
        >
          Review cost to write source
        </button>
      )}
      {w.phase === "repair_decision" && (
        <button onClick={() => op("repair")}>Review repair cost</button>
      )}
      {w.phase === "source" && (
        <section>
          <label>
            <input
              type="checkbox"
              checked={repair}
              onChange={(e) => enableRepair(e.target.checked)}
            />{" "}
            Allow one repair and retest
          </label>
          {w.fixture && (
            <label>
              <input
                type="checkbox"
                checked={fault}
                onChange={(e) => inject(e.target.checked)}
              />{" "}
              Rehearse an inaccessible action
            </label>
          )}
        </section>
      )}
      {w.phase === "source" && (
        <button
          disabled={busy}
          onClick={() => op("verify", { digest: w.digest, repair, fault })}
        >
          Review verification cost
        </button>
      )}
      {w.roles.includes("tool.checks") && (
        <p>
          Builds and runs generated code in isolated local Docker containers.
          Chrome checks the result using fictional records.
        </p>
      )}
      {w.events.length > 0 && (
        <details>
          <summary>Handoff history</summary>
          <ol>
            {w.events.map((e, i) => (
              <li key={i}>
                {e.role} · {money(e.micros)}
                <pre style={{ whiteSpace: "pre-wrap" }}>
                  {JSON.stringify(e.output, null, 2)}
                </pre>
              </li>
            ))}
          </ol>
        </details>
      )}
      {w.feedback && (
        <p>
          {w.feedback.passed
            ? "Local checks passed · " +
              w.feedback.checks?.completed +
              " journeys · " +
              w.feedback.rows +
              " stored rows survived restart"
            : "Local check stopped at " + w.feedback.stage}
        </p>
      )}
      {Object.keys(w.tree.files).length > 0 && (
        <section>
          <h2>Project files</h2>
          {Object.entries(w.tree.files).map(([path, content]) => (
            <details key={path}>
              <summary>{path}</summary>
              <pre style={{ overflow: "auto" }}>{content}</pre>
            </details>
          ))}
        </section>
      )}
      {w.problem && <p role="alert">{w.problem}</p>}
      {error && <p role="alert">{error}</p>}
      <p aria-live="polite">
        {w.phase} · {w.events.length} handoffs ·{" "}
        {money(w.events.reduce((a, e) => a + e.micros, 0))} used
      </p>
      {w.running ? (
        <button onClick={() => op("stop")}>Stop</button>
      ) : (
        w.phase !== "draft" && (
          <button
            onClick={() => {
              if (confirm("Discard this workspace?")) void op("reset");
            }}
          >
            Discard workspace
          </button>
        )
      )}
      {roles.length > 0 && <SpecialistMap view={map} />}
    </main>
  );
}
