import { useState } from "react";
import { api } from "./factory";
import type { Task } from "./studio";

type Inspection = {
  ready: boolean;
  pending: boolean;
  reviewed: boolean;
  receipt?: string;
  subject: string;
  request: string | null;
  reason?: string;
  expires?: number;
  material: {
    source: { definition: { task: Task }; revision: string };
    g1: string;
    criteria: {
      requirement: { id: string; title: string; expect: string };
      status: string;
      test: string;
    }[];
    tasks: {
      id: string;
      owner: string;
      hours: number;
      target: string;
      after: string | null;
    }[];
    estimated_hours: number;
    capacity_hours: number;
    blockers: string[];
    limitations: string;
    privacy: string;
    rollback: string;
    owner: string;
  };
};
export function PackagePanel({
  id,
  revision,
}: {
  id: string;
  revision?: string;
}) {
  const [info, set] = useState<Inspection>(),
    [busy, wait] = useState(false),
    [notice, say] = useState(""),
    [reason, why] = useState(""),
    [confirm, agree] = useState(false);
  const reviewer = !revision;
  const path = "/ideas/" + encodeURIComponent(id) + "/package";
  async function act(action: string, md = false) {
    wait(true);
    say("");
    try {
      if (action !== "inspect") {
        const value = await api(path, {
          action,
          key: crypto.randomUUID(),
          subject: info?.subject,
          request: info?.request,
          confirmed: confirm,
          reason: reason || undefined,
        });
        if (action === "draft" || action === "download") {
          const link = document.createElement("a");
          link.download =
            "studio-" + value.digest.slice(0, 10) + (md ? ".md" : ".json");
          link.href = URL.createObjectURL(
            new Blob([md ? value.markdown : JSON.stringify(value, null, 2)], {
              type: md ? "text/markdown" : "application/json",
            }),
          );
          link.click();
          setTimeout(() => URL.revokeObjectURL(link.href), 1000);
          say("Receipt · " + value.digest);
          return;
        }
        agree(false);
        why("");
        if (reviewer) {
          set(undefined);
          say("Decision recorded. Return to the operator.");
          return;
        }
      }
      const fresh: Inspection = await api(path, { action: "inspect" });
      if (revision && revision !== fresh.material.source.revision)
        throw Error();
      set(fresh);
      agree(false);
    } catch {
      set(undefined);
      say(
        reviewer
          ? "No current submission available. Check access and refresh."
          : "The review or connection changed. Refresh the preview and inspect again.",
      );
    } finally {
      wait(false);
    }
  }
  const m = info?.material;
  return (
    <details className="package-panel">
      <summary>
        {reviewer ? "Review Studio handoff" : "Preview handoff & downloads"}
      </summary>
      <fieldset disabled={busy}>
        <p>
          Offline files contain the confirmed task and fictional seeds. They
          cannot detect withdrawal. Keep copies private.
        </p>
        <button onClick={() => void act("inspect")}>Inspect handoff</button>
        <p role="status">{notice}</p>
        {info && m && (
          <>
            <h4>
              {info.pending
                ? "Waiting for independent review"
                : info.reviewed
                  ? "Reviewed at last check"
                  : "Unreviewed draft"}
            </h4>
            <p>
              Demand ·{" "}
              {m.g1 === "fund" ? "Funded fictional study" : "Experiment only"} ·{" "}
              {m.owner}
            </p>
            <p>
              {m.estimated_hours} estimated hours of {m.capacity_hours} sample
              hours. {m.privacy} {m.rollback} {m.limitations}
            </p>
            {m.blockers.map((b, i) => (
              <p key={i}>{b}</p>
            ))}
            {info.reason && <p>Reviewer · {info.reason}</p>}
            {info.reviewed && <p>Current receipt · {info.receipt}</p>}
            {info.reviewed && info.expires && (
              <p>
                Valid until {new Date(info.expires * 1000).toLocaleString()}{" "}
                subject to access and withdrawal.
              </p>
            )}
            <details open={reviewer}>
              <summary>Requirements, results and delivery tasks</summary>
              <p>
                {m.source.definition.task.outcome} ·{" "}
                {m.source.definition.task.audience}
              </p>
              {m.criteria.map((c) => (
                <div key={c.requirement.id} className="criteria-row">
                  <strong>
                    {c.requirement.id} · {c.requirement.title}
                  </strong>{" "}
                  <span>{c.status}</span>
                  <p>{c.requirement.expect}</p>
                  <p>{c.test}</p>
                </div>
              ))}
              {m.tasks.length > 0 && (
                <ol>
                  {m.tasks.map((t) => (
                    <li key={t.id}>
                      <strong>
                        {t.id} · {t.target}
                      </strong>
                      <br />
                      {t.owner} · {t.hours} h {t.after && " · after " + t.after}
                    </li>
                  ))}
                </ol>
              )}
              <details>
                <summary>Inspect exact data</summary>
                <pre>{JSON.stringify(m, null, 2)}</pre>
              </details>
            </details>
            {!reviewer && (
              <>
                <button onClick={() => void act("draft")}>Draft JSON</button>
                <button onClick={() => void act("draft", true)}>
                  Draft Markdown
                </button>
                {info.reviewed && (
                  <>
                    <button onClick={() => void act("download")}>
                      Reviewed JSON
                    </button>
                    <button onClick={() => void act("download", true)}>
                      Reviewed Markdown
                    </button>
                  </>
                )}
              </>
            )}
            {info.ready && (reviewer || (!info.pending && !info.reviewed)) && (
              <>
                {reviewer && (
                  <label>
                    Handoff reason
                    <input
                      maxLength={240}
                      value={reason}
                      onChange={(e) => why(e.target.value)}
                    />
                  </label>
                )}
                <label>
                  <input
                    type="checkbox"
                    checked={confirm}
                    onChange={(e) => agree(e.target.checked)}
                  />{" "}
                  I checked this scope, owner, tests, capacity, privacy and
                  recovery.
                </label>
                {reviewer ? (
                  <>
                    <button
                      disabled={!confirm || !reason.trim()}
                      onClick={() => void act("approve")}
                    >
                      Approve handoff
                    </button>
                    <button
                      disabled={!confirm || !reason.trim()}
                      onClick={() => void act("revise")}
                    >
                      Request changes
                    </button>
                  </>
                ) : (
                  <button
                    disabled={!confirm}
                    onClick={() => void act("submit")}
                  >
                    Submit for handoff review
                  </button>
                )}
              </>
            )}
          </>
        )}
      </fieldset>
    </details>
  );
}
