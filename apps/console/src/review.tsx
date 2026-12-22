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
      className="lab"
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

type Revision = {
  state: string;
  version: number;
  source: string;
  pin: string;
  lesson: string;
  owner: string;
  expires: string;
  expired: boolean;
  sample?: { id: string; phase: string; cost: number };
  evaluation?: { trials: number; baseline_failures: number; failures: number };
  affected?: string[];
};
export function Improvement({ view, frozen }: Props) {
  const { data: r, busy, note, send } = useReview<Revision>("improvement");
  const [error, say] = useState("");
  async function trial() {
    try {
      const response = await fetch(url.slice(0, url.lastIndexOf("/")), {
        method: "POST",
        headers: { "Content-Type": "application/json", "X-Factorium": "local" },
        body: JSON.stringify({
          key: crypto.randomUUID(),
          expected: 1,
          reason: "Reviewed AC3 cohort",
          cohort: r?.pin,
        }),
      });
      if (!response.ok) throw Error();
      location.assign(
        "/?run=" + encodeURIComponent((await response.json()).id),
      );
    } catch {
      say("Canary unavailable. Refresh the review.");
    }
  }
  const transitions: Record<string, string[]> = {
    review: ["shadow", "reject"],
    shadow: ["canary", "reject"],
    canary: ["promote", "safety"],
    active: ["restore", "safety"],
    restored: ["safety"],
  };
  const labels: Record<string, string> = {
    shadow: "Approve shadow test",
    reject: "Reject lesson",
    canary: "Authorize one canary",
    promote: "Approve for future runs",
    restore: "Restore baseline",
    safety: "Report safety failure and revoke",
  };
  return (
    <details
      className="lab"
      onToggle={(e) => {
        if (e.currentTarget.open) void send();
      }}
    >
      <summary>Improvement review</summary>
      <p role="status">{busy ? "Checking…" : note || error}</p>
      {r && (
        <>
          <p>Project lesson · AC3 · {r.expired ? "expired" : r.state}</p>
          {r.evaluation && (
            <>
              <p>{r.lesson}</p>
              <p>
                {r.evaluation.trials} blind trials · failures{" "}
                {r.evaluation.baseline_failures} → {r.evaluation.failures} ·{" "}
                {r.owner}
              </p>
              <a href={"/?run=" + r.source}>Source run</a> · Restore target is
              baseline. Expires {new Date(r.expires).toLocaleString()}
              {r.sample && (
                <p>
                  <a href={"/?run=" + r.sample.id}>Canary run</a> ·{" "}
                  {r.sample.phase} · {r.sample.cost} micros. One sample requires
                  human judgment.
                </p>
              )}
              {r.affected?.map((id) => (
                <p key={id}>
                  <a href={"/?run=" + id}>Parked run {id}</a>
                </p>
              ))}
            </>
          )}
        </>
      )}
      <fieldset disabled={frozen || busy}>
        <button
          onClick={() => {
            say("");
            void send();
          }}
        >
          Refresh review
        </button>
        {r &&
          view.role === "editor" &&
          ["baseline", "restored", "rejected", "revoked"].includes(r.state) && (
            <button onClick={() => void send("propose")}>
              Propose AC3 lesson
            </button>
          )}
        {r &&
          view.role === "approver" &&
          transitions[r.state]?.map((action) => (
            <button
              key={action}
              disabled={action === "promote" && r.sample?.phase !== "waiting"}
              onClick={() => void send(action)}
            >
              {labels[action]}
            </button>
          ))}
        {r?.state === "canary" && !r.sample && view.role === "operator" && (
          <button onClick={() => void trial()}>Start canary run</button>
        )}
      </fieldset>
    </details>
  );
}

type Bundle = {
  state: string;
  version: number;
  digest: string;
  reviewer?: string;
  manifest: {
    revision: number;
    release: string;
    patch: string;
    locale: string;
    pages: { path: string; text: string; audience: string }[];
  };
  published?: { revision: number };
  correction?: string;
  history: { state: string; at: string; version: number; candidate: number }[];
};
export function Documents({ view, frozen }: Props) {
  const { data: r, busy, note, send } = useReview<Bundle>("documents");
  const proof = {
    release: r?.manifest.release,
    digest: r?.digest,
    candidate: r?.manifest.patch,
  };
  return (
    <details
      className="lab"
      onToggle={(e) => {
        if (e.currentTarget.open) void send();
      }}
    >
      <summary>Product documentation</summary>
      <p role="status">{busy ? "Checking examples…" : note}</p>
      {r && (
        <>
          <p>
            <b>
              {r.manifest.release} · {r.manifest.locale} · v
              {r.manifest.revision} · {r.state}
            </b>
            <br />
            Reviewer · {r.reviewer ?? "Pending"}
            <br />
            Simulated publication ·{" "}
            {r.published ? "v" + r.published.revision : "None"}
          </p>
          {r.correction && (
            <p role="alert">
              Correction required after rollback · {r.correction}
            </p>
          )}
          {r.manifest.pages.map((p) => (
            <p key={p.path}>
              <b>
                {p.path} · {p.audience}
              </b>
              <br />
              {p.text}
            </p>
          ))}
          <ol>
            {r.history.map((v) => (
              <li key={v.version}>
                Candidate {v.candidate} · {v.state} ·{" "}
                {new Date(v.at).toLocaleString()}
              </li>
            ))}
          </ol>
        </>
      )}
      <fieldset disabled={frozen || busy}>
        <button onClick={() => void send()}>Refresh pages</button>
        {r?.version === 2 &&
          view.phase === "waiting" &&
          view.role === "editor" && (
            <button onClick={() => void send("revise")}>
              Add recovery instructions
            </button>
          )}
        {r?.version === 3 && view.role === "approver" && (
          <button onClick={() => void send("verify")}>
            Retest and review examples
          </button>
        )}
        {view.phase === "completed" &&
          view.role === "operator" &&
          r?.state === "verified" && (
            <button onClick={() => void send("deploy", proof)}>
              Simulate deployment
            </button>
          )}
        {view.role === "admin" && r?.state === "deployed" && (
          <button onClick={() => void send("publish", proof)}>
            Simulate preview publication
          </button>
        )}
        {view.role === "operator" &&
          ["deployed", "published"].includes(r?.state ?? "") && (
            <button onClick={() => void send("rollback", proof)}>
              Simulate rollback
            </button>
          )}
      </fieldset>
    </details>
  );
}
