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
type View = {
  base: string;
  version: string;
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
        if (["queued", "building"].includes(next.candidate?.state || ""))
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
        <>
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
              {["queued", "building"].includes(v.candidate.state) && (
                <button disabled={busy} onClick={() => void act("cancel")}>
                  Cancel candidate
                </button>
              )}
            </>
          )}
        </>
      )}
    </section>
  );
}
