import React, { useState } from "react";
import { SpecialistMap } from "./SpecialistMap";
import { platformProjection } from "./AdaptiveRun";
import "./Workspace.css";
export type WorkspaceState = {
  tree_id: string;
  opened: boolean;
  parent: boolean;
  written: boolean;
  lease: { url?: string; until: number; active: boolean };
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
  paid: number;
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
  const [change, requestChange] = useState(
    w.fixture ? "Can I see when each borrowed tool is due?" : "",
  );
  const version = { tree: w.tree_id };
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
      {["requirements", "design_review"].includes(w.phase) && (
        <section>
          <h2>
            {w.phase === "requirements"
              ? "Review requirements"
              : "Review design"}
          </h2>
          <pre style={{ whiteSpace: "pre-wrap" }}>
            {JSON.stringify(w.events.at(-1)?.output, null, 2)}
          </pre>
          <button disabled={busy} onClick={() => op("continue")}>
            Confirm and review remaining cost
          </button>
        </section>
      )}
      {w.phase === "questions" && (
        <section>
          <h2>Clarify your idea</h2>
          <p>{w.note}</p>
          <p>{JSON.stringify(w.events.at(-1)?.output.questions)}</p>
          <textarea
            aria-label="Answers"
            maxLength={800}
            value={answers}
            onChange={(e) => setAnswers(e.target.value)}
          />
          <button
            disabled={busy || !answers.trim()}
            onClick={() => op("answer", { answers })}
          >
            Review remaining cost
          </button>
        </section>
      )}
      {w.phase === "draft" && (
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
          {w.fixture ? (
            <p>
              {note === w.examples[0]
                ? "This rehearsal uses owner approval. The lending scenarios and answers are fixed."
                : "This rehearsal combines only matching units. Its scenarios and answers are fixed."}
            </p>
          ) : (
            <label>
              Preferences (optional)
              <textarea
                value={answers}
                onChange={(e) => setAnswers(e.target.value)}
              />
            </label>
          )}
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
            onClick={() =>
              op("plan", {
                note,
                answers: w.fixture ? "" : answers,
                mode,
                consent,
              })
            }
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
      {["verified", "accepted"].includes(w.phase) && (
        <section>
          <small>LOCAL PROJECT · {w.tree_id.slice(0, 10)}</small>
          <h2>
            {w.phase === "accepted" ? "Accepted version" : "Ready to try"}
          </h2>
          {w.lease.active ? (
            <>
              {w.lease.url ? (
                <p>
                  <a
                    href={w.lease.url}
                    target="_blank"
                    rel="noopener noreferrer"
                  >
                    Open app ↗
                  </a>{" "}
                  · until {new Date(w.lease.until * 1000).toLocaleTimeString()}
                </p>
              ) : (
                <p role="status">Preparing local app…</p>
              )}
              <button onClick={() => op("close")}>Close preview</button>
            </>
          ) : (
            <>
              <button disabled={busy} onClick={() => op("preview", version)}>
                Start preview
              </button>
              {w.opened && w.phase === "verified" && (
                <button disabled={busy} onClick={() => op("accept", version)}>
                  Accept this version
                </button>
              )}
              {w.phase === "accepted" && (
                <>
                  <button
                    disabled={busy}
                    onClick={() => op("download", version)}
                  >
                    Download project ZIP
                  </button>
                  {(!w.fixture || (!w.parent && w.note === w.examples[0])) && (
                    <>
                      <label>
                        Request a change
                        <textarea
                          maxLength={400}
                          value={change}
                          readOnly={w.fixture}
                          onChange={(e) => requestChange(e.target.value)}
                        />
                      </label>
                      <button
                        disabled={busy || !change.trim()}
                        onClick={() => op("change", { ...version, change })}
                      >
                        Review change cost
                      </button>
                    </>
                  )}
                </>
              )}
            </>
          )}
          <p>
            Fictional records stay local. Close the preview after testing to
            accept or download. Downloads exclude records.
          </p>
          {w.events.slice(-2).map((e) => (
            <details key={e.role}>
              <summary>
                {e.role === "docs" ? "User guide" : "Walkthrough"}
              </summary>
              <p>{String(e.output.summary)}</p>
              {Array.isArray(e.output.steps) && (
                <ol>
                  {e.output.steps.map((v, i) => (
                    <li key={i}>{String(v)}</li>
                  ))}
                </ol>
              )}
            </details>
          ))}
        </section>
      )}
      {w.parent && !w.running && !w.lease.active && (
        <button disabled={w.written} onClick={() => op("restore")}>
          {w.written
            ? "Restore blocked by new records"
            : "Restore prior version"}
        </button>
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
        {w.phase} · {w.events.length} handoffs · {money(w.paid)} used
      </p>
      {w.running ? (
        <button onClick={() => op("stop")}>Stop</button>
      ) : (
        !w.lease.active &&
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
