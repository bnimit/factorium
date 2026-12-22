import { useState } from "react";
import { url, type View } from "./live";
export type Props = { view: View; frozen: boolean };
export async function api(path: string, body?: object) {
  const r = await fetch(url + "/" + path, {
    method: body ? "POST" : "GET",
    body: JSON.stringify(body),
    headers: { "X-Factorium": "local", "Content-Type": "application/json" },
    cache: "no-store",
  });
  if (!r.ok)
    throw Error(
      r.status === 403
        ? "Access denied or expired."
        : r.status === 409
          ? "Evidence or limits changed. Refresh and check the run."
          : "Request failed. Check access and inputs.",
    );
  return r.json();
}
export function useReview<T extends { version: number }>(path: string) {
  const [data, set] = useState<T>(),
    [busy, lock] = useState(false),
    [note, say] = useState("");
  async function send(action?: string, fields = {}) {
    lock(true);
    say("");
    try {
      const result = await api(
        path,
        action
          ? {
              key: crypto.randomUUID(),
              version: data?.version ?? 0,
              action,
              ...fields,
            }
          : undefined,
      );
      set(result);
    } catch (e) {
      set(undefined);
      say((e as Error).message);
    } finally {
      lock(false);
    }
  }
  return { data, busy, note, send };
}
type Report = {
  version: number;
  state: string;
  spent: number;
  samples: unknown[];
  choice: string;
  reason: string;
  plan: { hypothesis: string; owner: string };
  variants: Record<
    string,
    { median: number; wins: number; reason: string; variance: number }
  >;
};
export function Comparison({ view, frozen }: Props) {
  const { data: r, busy, note, send } = useReview<Report>("experiment");
  return (
    <details
      className="control lab"
      onToggle={(e) => {
        if (e.currentTarget.open) void send();
      }}
    >
      <summary>Experiment comparison</summary>
      <p role="status">{busy ? "Loading…" : note}</p>
      {r && (
        <>
          <p>
            {r.plan?.hypothesis ??
              "Test whether indexing reduces simulated import work. Five batches, 100 requests per arm. Fixed budget of $3."}
          </p>
          {r.plan && (
            <p>
              {r.state} · {r.samples.length}/5 batches · $
              {((3000000 - r.spent) / 1e6).toFixed(2)} remaining ·{" "}
              {r.plan.owner}
            </p>
          )}
          {r.choice && (
            <strong>
              {r.choice === "baseline"
                ? "Keep baseline"
                : "Recommend " + r.choice}{" "}
              · {r.reason}
            </strong>
          )}
          {r.variants && <p>Median p95 · simulated work units</p>}
          {Object.entries(r.variants ?? {}).map(([arm, v]) => (
            <div key={arm} className="measure">
              <b>
                {arm} · {v.median}
              </b>
              <i
                style={{
                  width: v.median / 1.2 + "%",
                  background:
                    arm === "baseline"
                      ? "#355bff"
                      : v.reason === "Qualified"
                        ? "#00b786"
                        : "#ff5226",
                }}
              />
              {v.reason} · {v.wins} wins · variance {v.variance.toFixed(2)}
            </div>
          ))}
        </>
      )}
      <fieldset disabled={busy || frozen}>
        <button onClick={() => void send()}>Refresh trials</button>
        {view.role === "operator" &&
          r?.state === "disabled" &&
          view.phase === "waiting" && (
            <button onClick={() => void send("propose")}>Propose trial</button>
          )}
        {view.role === "approver" && r?.state === "proposed" && (
          <button onClick={() => void send("approve")}>Approve $3 limit</button>
        )}
        {view.role === "operator" && r?.state === "running" && (
          <button onClick={() => void send("advance")}>Run next batch</button>
        )}
        {view.role === "operator" &&
          ["running", "proposed"].includes(r?.state ?? "") && (
            <button onClick={() => void send("stop")}>Stop trial</button>
          )}
      </fieldset>
    </details>
  );
}
