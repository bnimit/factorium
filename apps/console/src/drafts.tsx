import { useState, useEffect } from "react";
import { github } from "./github-api";

type Draft = {
  id: string;
  digest: string;
  status: "pending" | "rejected" | "confirmed" | "sending" | "uncertain";
  expires: string;
  expired: boolean;
  receipt?: { number: number; url: string };
  subject: {
    creator: number;
    issue: number;
    title: string;
    body: string;
    head: string;
    uat: string;
    cost_micros: number;
    evidence: {
      name: string;
      base: string;
      head_sha: string;
      base_sha: string;
      issue_revision: number;
      policy: { check: string; check_app: number };
      check: number;
      rules: string;
      installation: number;
    };
  };
};
type Queue = { rows: Draft[]; propose: boolean; review: boolean };
export function Drafts({ repo }: { repo: number }) {
  const path = "/repositories/" + repo + "/drafts";
  const [data, set] = useState<Queue>(),
    [busy, lock] = useState(false),
    [note, say] = useState("");
  async function refresh() {
    lock(true);
    try {
      set(await github(path));
      say("");
    } catch (e) {
      set(undefined);
      say((e as Error).message);
    } finally {
      lock(false);
    }
  }
  useEffect(() => {
    void refresh();
  }, [path]);
  async function send(action: string, values: FormData, row?: Draft) {
    lock(true);
    say("");
    try {
      if (row) {
        await github(path + "/" + row.id, {
          action,
          digest: row.digest,
          reason: values.get("reason"),
        });
      } else {
        await github(path, {
          ...Object.fromEntries(values),
          key: crypto.randomUUID(),
          issue: Number(values.get("issue")),
          cost_micros: Number(values.get("cost_micros")),
        });
      }
      await refresh();
      return true;
    } catch (e) {
      say((e as Error).message + " Refresh drafts to verify the outcome.");
      return false;
    } finally {
      lock(false);
    }
  }
  return (
    <div className="gh-inbox drafts">
      <div className="account-links">
        <strong>Draft pull requests</strong>
        <button disabled={busy} onClick={() => void refresh()}>
          Refresh drafts
        </button>
      </div>
      <p role="status">{busy ? "Checking GitHub…" : note}</p>
      {data?.propose ? (
        <form
          className="account-form proposal"
          onSubmit={async (event) => {
            event.preventDefault();
            const form = event.currentTarget;
            if (await send("propose", new FormData(form))) form.reset();
          }}
        >
          <label>
            Open issue number
            <input required name="issue" type="number" min="1" />
          </label>
          <label>
            Existing head branch
            <input required name="head" maxLength={180} />
          </label>
          <label className="wide">
            PR title
            <input required name="title" maxLength={180} />
          </label>
          <label className="wide">
            PR description
            <textarea required name="body" rows={4} maxLength={8000} />
          </label>
          <label>
            UAT evidence
            <input required name="uat" maxLength={512} />
          </label>
          <label>
            Cost in micros
            <input required name="cost_micros" type="number" min="0" />
          </label>
          <div className="wide account-links">
            <small>
              A separate reviewer must approve before GitHub receives a draft.
            </small>
            <button className="primary" disabled={busy}>
              Request review
            </button>
          </div>
        </form>
      ) : data && !data.review ? (
        <p>
          Sign in through GitHub as the operator or designated editor to take
          action.
        </p>
      ) : null}
      {data && data.rows.length === 0 && <p>No review requests yet.</p>}
      {data?.rows.map((row) => {
        const s = row.subject,
          e = s.evidence;
        const repoUrl = "https://github.com/" + e.name;
        const pending = row.status === "pending";
        const unknown = row.status === "uncertain" || row.status === "sending";
        return (
          <details key={row.id}>
            <summary>
              <strong>{s.title}</strong>{" "}
              <span data-state={row.status}>
                {pending && row.expired ? "expired" : row.status}
              </span>
            </summary>
            <p>
              GitHub user {s.creator} ·{" "}
              <a
                href={repoUrl + "/issues/" + s.issue}
                target="_blank"
                rel="noreferrer"
              >
                Issue #{s.issue}
              </a>{" "}
              · revision {e.issue_revision}
            </p>
            <pre>{s.body}</pre>
            <p>
              <strong>
                {s.head} → {e.base}
              </strong>{" "}
              ·{" "}
              <a
                href={repoUrl + "/compare/" + e.base_sha + "..." + e.head_sha}
                target="_blank"
                rel="noreferrer"
              >
                Compare commits
              </a>
            </p>
            <p>
              Head <code>{e.head_sha}</code>
              <br />
              Base <code>{e.base_sha}</code>
            </p>
            <p>
              Passed {e.policy.check} · run {e.check} · app {e.policy.check_app}
            </p>
            <p>
              Reported cost {s.cost_micros} micros · UAT {s.uat}
            </p>
            <p>
              Policy <code>{e.rules}</code>
              <br />
              Request <code>{row.digest}</code>
            </p>
            {pending && (
              <p>Review expires {new Date(row.expires).toLocaleString()}</p>
            )}
            {unknown && (
              <p role="alert">
                Submission unconfirmed. Check GitHub before taking further
                action. Reconciliation only reads the matching draft.
              </p>
            )}
            {row.receipt && (
              <a href={row.receipt.url} target="_blank" rel="noreferrer">
                View draft #{row.receipt.number}
              </a>
            )}
            {data.review && (pending || unknown) && (
              <form
                className="account-form"
                onSubmit={(event) => {
                  event.preventDefault();
                  const button = (event.nativeEvent as SubmitEvent).submitter;
                  if (button instanceof HTMLButtonElement)
                    void send(
                      button.value,
                      new FormData(event.currentTarget),
                      row,
                    );
                }}
              >
                <label>
                  Decision reason
                  <textarea name="reason" rows={2} maxLength={512} required />
                </label>
                <div className="account-links">
                  {pending ? (
                    <>
                      <button disabled={busy} value="reject">
                        Reject
                      </button>
                      {!row.expired && (
                        <button
                          className="primary"
                          disabled={busy}
                          value="approve"
                        >
                          Approve and create draft PR
                        </button>
                      )}
                    </>
                  ) : (
                    <button disabled={busy} value="reconcile">
                      Reconcile with GitHub
                    </button>
                  )}
                </div>
              </form>
            )}
          </details>
        );
      })}
    </div>
  );
}
