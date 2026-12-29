import { Preview } from "./Preview";
import { useEffect, useState } from "react";
import { type Product, request } from "./Workspace";
import { save } from "./Handoff";
import type { BuildRecord } from "./LocalBuild";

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

export type RepairState = {
  state:
    | "diagnosis"
    | "review"
    | "repair"
    | "retry"
    | "retest"
    | "verified"
    | "stopped";
  used: number;
  role?: string;
  path?: string;
  tree?: string;
  decision?: string;
  reason?: string;
  code?: string;
};
const recoveryMessages: Record<string, string> = {
  infrastructure:
    "Checks could not finish. Ask the operator to restore the isolated worker.",
  grader:
    "The evaluator needs attention. Have the operator check the case set before a fresh review.",
  ambiguous: "Clarify the requirement and review a new plan.",
  policy:
    "A safety check blocked work. Ask the operator to review the evidence.",
  repeat:
    "The same failure returned. Review the requirement and the failed version with an engineer.",
  budget:
    "No repair allowance remains. Review the scope and budget before starting new work.",
  uncertain:
    "The charge is unresolved. The maximum remains held. Ask the operator to reconcile it before any new work.",
  rejected:
    "The provider declined the request. Review the route and approval before starting new work.",
};
const issueLabels: Record<string, string> = {
  layout: "The page does not fit the tested screen.",
  controls: "A control failed an accessibility check.",
  persistence: "Saved data did not survive as expected.",
  calculation: "The app returned an incorrect result.",
};
export function TrialRepair({
  recovery: r,
  last,
  act,
}: {
  recovery?: RepairState;
  last?: { tree: string };
  act: import("./Evidence").TrialAction;
}) {
  if (!r || (r.state === "verified" && !r.used)) return null;
  return (
    <section className="trial-health" aria-label="Repair status">
      <h4>
        {r.state === "review"
          ? "Repair review"
          : r.state === "stopped"
            ? "Repairs paused"
            : "Repair status"}
      </h4>
      <p>{r.used} of 2 repairs used</p>
      {last && <p>Last verified tree · {last.tree.slice(0, 12)}</p>}
      {r.code && <p>{issueLabels[r.code]}</p>}
      {r.path && (
        <p>
          {r.role} · <strong>{r.path}</strong>
        </p>
      )}
      {r.state === "diagnosis" && <p>Waiting for a signed diagnosis.</p>}
      {r.state === "review" && (
        <>
          <p>
            Only the listed file can change. Tests stay protected. This approval
            cannot send a request or spend funds.
          </p>
          <button
            onClick={() =>
              act("approve_repair", { tree: r.tree, decision: r.decision })
            }
          >
            Approve one-file repair
          </button>
        </>
      )}
      {r.state === "repair" && <p>Waiting for a separately signed patch.</p>}
      {r.state === "retry" && (
        <>
          <p>
            A worker interruption prevented verification. You can request one
            more check of these same files.
          </p>
          <button onClick={() => act("retry_checks", { tree: r.tree })}>
            Request another check
          </button>
        </>
      )}
      {r.state === "retest" && (
        <p>Waiting for independent checks of the full app.</p>
      )}
      {r.state === "stopped" && (
        <p>
          {recoveryMessages[r.reason ?? ""] ??
            "Ask the operator to review this run."}
        </p>
      )}
      {r.state === "verified" && (
        <p>The repaired version passed independent checks.</p>
      )}
    </section>
  );
}

export type LocalVersion = {
  version: string;
  seal: string;
  count: number;
  source: { recipe: { kind: string; tags?: boolean } };
};

export function LocalChanges({
  accepted: a,
  recovery,
  delivery,
  build,
  path,
  ready,
  act,
}: {
  accepted: LocalVersion;
  recovery?: LocalVersion;
  delivery?: string;
  build: BuildRecord;
  path: string;
  ready: boolean;
  act: (name: string, payload: object) => void;
}) {
  const [error, fail] = useState("");
  const [proof, setProof] = useState<{
    archive: string;
    seal: string;
    digest: string;
  }>();
  const tagged = a.source.recipe.tags;
  async function download(receiptOnly = false) {
    fail("");
    try {
      const packet = await request<{
        archive: string;
        receipt: {
          archive: string;
          seal: string;
          tree: string;
          bytes: number;
          profile: string;
        };
        receipt_digest: string;
        bytes: number;
        digest: string;
        tree: string;
        seal: string;
      }>(path + "/package");
      if (packet.digest !== delivery || packet.seal !== a.seal)
        throw Error("Refresh to check the current version.");
      if (!receiptOnly) return await save(packet.archive, packet);
      const receipt = packet.receipt;
      if (
        receipt.archive !== delivery ||
        receipt.seal !== a.seal ||
        receipt.tree !== packet.tree ||
        receipt.bytes !== packet.bytes ||
        receipt.profile !== "offline"
      )
        throw Error("The receipt changed. Refresh before downloading.");
      const text = JSON.stringify(receipt);
      const digest = Array.from(
        new Uint8Array(
          await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text)),
        ),
        (b) => b.toString(16).padStart(2, "0"),
      ).join("");
      if (digest !== packet.receipt_digest)
        throw Error("The receipt could not be verified.");
      const link = document.createElement("a");
      link.href = URL.createObjectURL(
        new Blob([text], { type: "application/json" }),
      );
      link.download = "product-" + receipt.tree.slice(0, 10) + ".receipt.json";
      link.click();
      setTimeout(() => URL.revokeObjectURL(link.href), 3000);
      setProof({ archive: receipt.archive, seal: receipt.seal, digest });
    } catch (e) {
      fail((e as Error).message);
    }
  }
  const draft = ready && !build.bound && build.job.operation === "request_tags";
  return (
    <div className="local-changes">
      {draft && (
        <>
          <p>
            Try tagging a day and filtering your history. The original version
            stays available for recovery.
          </p>
          <button
            className="primary"
            onClick={() =>
              act("accept_tags", {
                digest: build.seal,
                parent: a.version,
                data: build.data,
              })
            }
          >
            Accept tagged version
          </button>
        </>
      )}
      {!ready && (
        <button onClick={() => act("reopen_local", { digest: a.version })}>
          Reopen accepted app
        </button>
      )}
      {!draft &&
        !recovery &&
        build.state !== "blocked" &&
        build.state !== "repair" &&
        a.source.recipe.kind === "journal" && (
          <details>
            <summary>Change this journal</summary>
            <p>Let me tag days and filter by tag.</p>
            <p>
              This offline change adds an optional tag to each day and filter
              buttons to recent days. It closes the current preview, migrates a
              copy of your {a.count} records and reruns all checks. Older days
              start without a tag.
            </p>
            <button onClick={() => act("request_tags", { digest: a.version })}>
              Build with tags and filters · $0
            </button>
          </details>
        )}
      {recovery && (
        <details>
          <summary>Review recovery</summary>
          <p>
            Switch to the {tagged ? "original" : "tagged"} version with{" "}
            {recovery.count} records. The current preview will close. Keep all{" "}
            {a.count} current records with this version so you can switch back.
            These copies do not merge.
          </p>
          <button
            onClick={() =>
              act("restore_local", {
                digest: a.version,
                restore: recovery.version,
                keep_newer: true,
              })
            }
          >
            {tagged
              ? "Restore original and keep tagged copy"
              : "Restore tags and keep original copy"}
          </button>
        </details>
      )}
      {delivery ? (
        <>
          <p>
            Accepted source · SHA-256 <code>{delivery}</code>
          </p>
          <button onClick={() => download()}>Download project</button>
          <button onClick={() => download(true)}>Download receipt</button>
          {proof && proof.archive === delivery && proof.seal === a.seal && (
            <p role="status">
              Receipt SHA-256 <code>{proof.digest}</code>
              Send this value separately so a reviewer can verify the offline
              project. The receipt contains no journal entries or billing
              details.
            </p>
          )}
        </>
      ) : (
        <details>
          <summary>Take your project</summary>
          <p>
            Export the accepted {tagged ? "tagged " : ""}app, tests,
            instructions and fictional seed. Your records stay here. You’ll need
            Docker and prepared dependencies. Downloaded copies cannot be
            recalled.
          </p>
          <button
            onClick={() =>
              act("export_local", { digest: a.seal, consent: true })
            }
          >
            Authorize source download
          </button>
        </details>
      )}
      {error && <p role="alert">{error}</p>}
    </div>
  );
}
