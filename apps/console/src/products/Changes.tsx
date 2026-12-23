import { Preview } from "./Preview";
import { useEffect, useState } from "react";
import type { Product, request } from "./Workspace";

type Task = {
  role: string;
  id: string;
  paths: string[];
  checks: string;
  risk: string;
  after: string[];
  api: string;
  stop: string;
};
export type View = {
  preview: boolean;
  base: string;
  version: string;
  round: number;
  enabled: boolean;
  verdict?: {
    state: string;
    receipt: string;
    checks: {
      id: string;
      state: string;
      expected: string;
      observed: string;
      duration_ms: number;
      artifact: string;
    }[];
  };
  repair?: {
    role: string;
    failed: string;
    files: Record<string, string>;
    before: Record<string, string>;
    digest: string;
  };
  tasks: Task[];
  before: Record<string, string>;
  conflicts: string[];
  selection: string[];
  proposals: { role: string; digest: string; files: Record<string, string> }[];
  candidate?: { state: string; tree?: string; run: string };
};

function diff(before: string, after: string) {
  return [
    [before, "-"],
    [after, "+"],
  ]
    .map(([value, prefix]) =>
      value
        ? value
            .trimEnd()
            .split("\n")
            .map((line) => prefix + " " + line)
            .join("\n")
        : "",
    )
    .filter(Boolean)
    .join("\n");
}

export function Changes({ doc, call }: { doc: Product; call: typeof request }) {
  const path = "/" + doc.id + "/changes";
  const [v, show] = useState<View>(),
    [chosen, pick] = useState<Record<string, string>>({}),
    [busy, lock] = useState(false),
    [error, fail] = useState(false),
    [tick, reload] = useState(0);
  useEffect(() => {
    let stopped = false,
      timer: ReturnType<typeof setTimeout>;
    async function read() {
      try {
        const next = await call<View>(path);
        if (stopped) return;
        show(next);
        if (
          ["queued", "building"].includes(next.candidate?.state || "") ||
          (next.enabled && next.candidate?.state === "created" && !next.verdict)
        )
          timer = setTimeout(read, 2500);
      } catch {
        if (!stopped) {
          fail(true);
          show(undefined);
        }
      }
    }
    if (!busy) void read();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [path, call, busy, tick]);
  const selection = v?.tasks.map((t) => chosen[t.role]);
  async function act(action: string) {
    if (!v) return;
    lock(true);
    fail(false);
    try {
      await call(path, {
        expected_revision: doc.revision,
        command_id: crypto.randomUUID(),
        action,
        base: v.base,
        version: v.version,
        ...(action === "integrate" ? { selection, consent: true } : {}),
        ...(action === "repair"
          ? { selection: [v.repair?.digest], consent: true }
          : {}),
      });
    } catch {
      fail(true);
    } finally {
      pick({});
      show(undefined);
      lock(false);
    }
  }
  return (
    <section>
      <h3>08 / Review changes</h3>
      <p>
        One private record task · Local rules · $0. The other roles wait for a
        candidate or a separate review. No external services.
      </p>
      {error && (
        <p role="alert">
          Check the latest changes and approval.{" "}
          <button
            onClick={() => {
              fail(false);
              reload(tick + 1);
            }}
          >
            Refresh changes
          </button>
        </p>
      )}
      {v && (
        <Preview doc={doc} call={call} review={v}>
          {v.tasks.map((t) => (
            <fieldset key={t.id} disabled={busy || !!v.candidate}>
              <legend>
                {t.id} ·{" "}
                {t.after.length
                  ? "After " + t.after.join(" and ")
                  : "Independent"}
              </legend>
              <p>
                {t.checks} · Risk of {t.risk.toLowerCase()}
              </p>
              <details>
                <summary>Scope and limits</summary>
                <p>
                  {t.paths.join(", ")} · {t.api} · {t.stop}
                </p>
              </details>
              {v.conflicts.includes(t.role) && (
                <p>Conflicting changes. Choose one version.</p>
              )}
              {v.proposals
                .filter((p) => p.role === t.role)
                .map((p) => (
                  <div key={p.digest}>
                    {Object.entries(p.files).map(([name, content]) => (
                      <details key={name}>
                        <summary>
                          {v.before[name] ? "Replace" : "Add"} {name}
                        </summary>
                        <pre>{diff(v.before[name], content)}</pre>
                      </details>
                    ))}
                    <label>
                      <input
                        type="radio"
                        name={t.role}
                        checked={
                          v.candidate
                            ? v.selection.includes(p.digest)
                            : chosen[t.role] === p.digest
                        }
                        onChange={() => pick({ ...chosen, [t.role]: p.digest })}
                      />
                      Approve {t.role} {p.digest.slice(0, 8)}
                    </label>
                  </div>
                ))}
            </fieldset>
          ))}
          {!v.candidate ? (
            v.tasks.some((t) => !v.proposals.some((p) => p.role === t.role)) ? (
              <button disabled={busy} onClick={() => void act("prepare")}>
                Prepare changes
              </button>
            ) : (
              <button
                disabled={busy || !selection?.every(Boolean)}
                onClick={() => void act("integrate")}
              >
                Integrate approved changes
              </button>
            )
          ) : (
            <>
              <p role="status">
                Candidate {v.candidate.state} ·{" "}
                {v.candidate.tree?.slice(0, 12) || v.candidate.run.slice(0, 8)}
              </p>
              {v.candidate.state === "created" && (
                <section>
                  <h3>09 / Independent checks</h3>
                  <p>Repair rounds used · {v.round} of 2</p>
                  {v.verdict ? (
                    <>
                      <p role="status">
                        Independent checks · {v.verdict.state}
                      </p>
                      <p>
                        Receipt {v.verdict.receipt.slice(0, 12)} · Local
                        evaluation only. Human acceptance is separate.
                      </p>
                      {v.verdict.checks.map((c) => (
                        <details key={c.id}>
                          <summary>
                            {c.id} · {c.state} · {c.duration_ms} ms
                          </summary>
                          <p>
                            {c.expected} · {c.observed} · Evidence{" "}
                            {c.artifact.slice(0, 12)}
                          </p>
                        </details>
                      ))}
                      <details>
                        <summary>Evaluation record</summary>
                        <pre>{JSON.stringify(v.verdict, null, 2)}</pre>
                      </details>
                      {v.repair ? (
                        <>
                          <p>
                            Review the {v.repair.role} repair for{" "}
                            {v.repair.failed}. Approval rebuilds the candidate
                            and requires new checks.
                          </p>
                          {Object.entries(v.repair.files).map(([path, src]) => (
                            <details key={path}>
                              <summary>{path}</summary>
                              <pre>{diff(v.repair!.before[path], src)}</pre>
                            </details>
                          ))}
                          <button
                            disabled={busy}
                            onClick={() => void act("repair")}
                          >
                            Approve repair and rebuild
                          </button>
                        </>
                      ) : (
                        v.verdict.state !== "pass" && (
                          <p>
                            Stopped. Review the evidence with the operator
                            before requesting a new build.
                          </p>
                        )
                      )}
                    </>
                  ) : (
                    <p>
                      {v.enabled
                        ? "Waiting for an independent evaluator"
                        : "Independent evaluator unavailable"}{" "}
                      · Product {doc.id}
                    </p>
                  )}
                </section>
              )}
              {["queued", "building"].includes(v.candidate.state) && (
                <button disabled={busy} onClick={() => void act("cancel")}>
                  Cancel candidate
                </button>
              )}
            </>
          )}
        </Preview>
      )}
    </section>
  );
}
