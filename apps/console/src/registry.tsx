import { useState, useEffect } from "react";
import type { View } from "./live";
import catalog from "../../../config/agents.json";

type Version = {
  version: number;
  author: string;
  prompt: string;
  evaluation: {
    passed: boolean;
    trials: number;
    error?: string;
    compiled?: string;
    digest?: string;
  };
};
type History = { active: number; generation: number; versions: Version[] };

function changes(previous: string, current: string) {
  const old = previous.split("\n"),
    next = current.split("\n");
  let i = 0;
  while (i < old.length && old[i] === next[i]) i++;
  let end = 0;
  while (
    end < Math.min(old.length, next.length) - i &&
    old.at(-1 - end) === next.at(-1 - end)
  )
    end++;
  return [
    ...old.slice(i, old.length - end).map((s) => "− " + s),
    ...next.slice(i, next.length - end).map((s) => "+ " + s),
  ].join("\n");
}

export function Registry({
  role,
  view,
  frozen,
}: {
  role: (typeof catalog.agents)[number];
  view: View;
  frozen: boolean;
}) {
  const url =
    "/v1/projects/visualizer-import-pilot/agents/" + role.id + "/versions";
  const [data, load] = useState<History>(),
    [chosen, pick] = useState<number>(),
    [draft, edit] = useState<string>(),
    [message, notify] = useState(""),
    [reason, setReason] = useState(""),
    [busy, lock] = useState(false),
    [refresh, reload] = useState(0);
  useEffect(() => {
    const abort = new AbortController();
    fetch(url, { signal: abort.signal, cache: "no-store" })
      .then(async (res) => {
        if (!res.ok) throw Error();
        load(await res.json());
      })
      .catch(() => {
        if (!abort.signal.aborted) {
          load(undefined);
          notify("Version history unavailable");
        }
      });
    return () => abort.abort();
  }, [url, refresh]);
  if (!data) return <p>{message || "Loading versions…"}</p>;
  const active = data.versions.find((v) => v.version === data.active)!;
  const current =
    data.versions.find((v) => v.version === chosen) ?? data.versions[0];
  const candidate = draft ?? current.prompt;
  const diff = changes(active.prompt, candidate);
  const evaluation = current.evaluation;
  async function save(action: "activate" | "draft") {
    lock(true);
    try {
      const res = await fetch(url, {
        method: "POST",
        headers: { "Content-Type": "application/json", "X-Factorium": "local" },
        body: JSON.stringify({
          action,
          key: crypto.randomUUID(),
          reason,
          expected: data!.generation,
          ...(action === "draft"
            ? { prompt: candidate }
            : { version: current.version }),
        }),
      });
      if (!res.ok) {
        notify(
          res.status === 409
            ? "Version changed or blocked. Refresh and review."
            : "Change denied.",
        );
        return;
      }
      const result = await res.json();
      notify(
        action === "draft"
          ? "Saved v" + result.version + " for review"
          : "Activated v" + result.active + " for future runs",
      );
      pick(result.version ?? result.active);
      edit(undefined);
      setReason("");
      reload((n) => n + 1);
    } catch {
      notify("Response lost. Refresh history before retrying.");
    } finally {
      lock(false);
    }
  }
  const editor = view.role === "editor";
  return (
    <div className="versions">
      <div className="row">
        <b>
          Run v{view.pins[role.id]} · Active v{data.active}
        </b>
        <select
          aria-label="Prompt version"
          value={current.version}
          onChange={(e) => {
            pick(Number(e.target.value));
            edit(undefined);
            setReason("");
          }}
        >
          {data.versions.map((v) => (
            <option key={v.version} value={v.version}>
              v{v.version} · {v.author} ·{" "}
              {v.evaluation.passed ? "Passed" : "Blocked"}
            </option>
          ))}
        </select>
        <button onClick={() => reload((n) => n + 1)}>Refresh versions</button>
      </div>
      <p>
        {role.model_profile} · {role.max_calls} calls max ·{" "}
        {role.tools.join(", ")} · Fixed tool and cost limits
      </p>
      <textarea
        aria-label="Versioned system prompt"
        rows={5}
        readOnly={!editor}
        maxLength={12000}
        value={candidate}
        onChange={(e) => edit(e.target.value)}
      />
      <p>
        Text variables · {"{{criterion}}"} and {"{{project}}"}
      </p>
      <pre>{diff || "Matches active prompt"}</pre>
      <details>
        <summary>
          Saved v{current.version} ·{" "}
          {evaluation.passed
            ? evaluation.trials + " fixture checks passed"
            : evaluation.error}
        </summary>
        <pre>{evaluation.compiled}</pre>
        <code>{evaluation.digest}</code>
      </details>
      {(editor || view.role === "approver") && (
        <div className="group">
          <input
            aria-label="Prompt change reason"
            placeholder="Reason for change"
            value={reason}
            onChange={(e) => setReason(e.target.value)}
          />
          <button
            disabled={
              busy ||
              frozen ||
              !reason.trim() ||
              (editor
                ? !diff
                : !evaluation.passed || current.version === data.active)
            }
            onClick={() => save(editor ? "draft" : "activate")}
          >
            {editor ? "Save and evaluate" : "Activate for future runs"}
          </button>
        </div>
      )}
      <p role="status">{message}</p>
    </div>
  );
}
