import { Iteration } from "./Iteration";
import { useState, useEffect } from "react";
import type { Product, request } from "./Workspace";

type Node = {
  id: string;
  role: string;
  requirements: string[];
  write: string[];
};
type Work = {
  base: string;
  version: string;
  graph: { version: number; nodes: Node[] };
  ready: Record<string, Record<string, string>>;
  generated: Record<string, { attempt: string; files: Record<string, string> }>;
  candidate?: { state: string; source?: unknown };
  rollbacks: number;
  parallel?: {
    jobs: Array<{ run: string; task: string; state: string; attempt: number }>;
    remaining: number;
    protection?: {
      approved: boolean;
      contract: {
        digest: string;
        qa: string;
        suite: string;
        required: string[];
        max_ms: number;
        widths: number[];
        profile: string;
      };
    };
    history: Array<{ path: string; run: string; tree?: string; cause: string }>;
    result?: {
      outcome: string;
      verified?: boolean;
      checks?: Record<string, string>;
      receipt?: string;
      action_ms?: number;
      tree?: string;
      class: string;
      can_repair: boolean;
      task?: string;
      pause: string;
      reproducer: string;
    };
  };
};
type Turn = {
  run: string;
  state: string;
  sequence: number;
  subject: string;
  current: boolean;
  proposal?: { next: string };
  grant: { selection: { source_task: string } };
};
type Quote = {
  quote: string;
  provider: string;
  model: string;
  maximum: number;
  blocked?: string;
};

export function SourceWork({
  doc,
  call,
}: {
  doc: Product;
  call: typeof request;
}) {
  const [work, set] = useState<Work>(),
    [busy, lock] = useState(false),
    [error, fail] = useState(""),
    [ref, identify] = useState(""),
    [turn, show] = useState<Turn>(),
    [quote, offer] = useState<{ plan: Quote; node: Node }>(),
    [provider, choose] = useState("openai");
  const [path, pick] = useState("");
  const [hypothesis, explain] = useState("");
  const result = work?.parallel?.result;
  const protection = work?.parallel?.protection;
  const options =
    work?.graph.nodes
      .filter((n) => !result?.task || n.id === result.task)
      .flatMap((n) =>
        n.write
          .filter((k) => !k.endsWith(".test.mjs"))
          .map((k) => ({ task: n.id, path: k })),
      ) ?? [];
  const target = options.find((item) => item.path === path);
  const base = "/" + doc.id;
  const changes = base + "/changes";
  const runs = base + "/agent-runs";
  useEffect(() => {
    let active = true;
    void call<Work>(changes)
      .then((w) => {
        if (active) set(w);
      })
      .catch(() => {
        if (active) fail("Reload to check the current project.");
      });
    return () => {
      active = false;
    };
  }, [changes, call]);
  const route = (n: Node) => ({
    agent: n.role,
    source_task: n.id,
    provider,
    expected_revision: doc.revision,
  });
  async function act(action: string, node?: Node) {
    if (!work) return;
    lock(true);
    fail("");
    try {
      if (action === "preview" && node) {
        offer(undefined);
        const plan = await call<Quote>(base + "/agent-route", route(node));
        if (!plan.quote)
          throw Error(
            "No eligible route. Check the agent settings and budget.",
          );
        offer({ plan, node });
        return;
      }
      if (action === "request" && quote) {
        const id = crypto.randomUUID();
        identify(id);
        show(undefined);
        offer(undefined);
        await call(runs, {
          ...route(quote.node),
          quote: quote.plan.quote,
          command_id: id,
          consent: true,
        });
        show(await call<Turn>(runs + "/" + id));
        return;
      }
      if (action === "refresh") {
        if (ref) {
          if (!/^[0-9a-f-]{36}$/.test(ref))
            throw Error("Use the full turn reference.");
          show(await call<Turn>(runs + "/" + ref));
        }
      } else {
        const key = turn?.grant.selection.source_task;
        if (action === "adopt_source" && turn?.state === "complete") {
          await call(runs + "/" + turn.run + "/commands", {
            action: "accept",
            sequence: turn.sequence,
            subject: turn.subject,
            expected_revision: doc.revision,
            command_id: crypto.randomUUID(),
          });
        }
        await call(changes, {
          action:
            action === "adopt_source" && work.parallel
              ? "queue_source"
              : action,
          command_id: crypto.randomUUID(),
          expected_revision: doc.revision,
          base: work.base,
          version: work.version,
          consent: true,
          operation:
            action === "approve_checks"
              ? protection?.contract.digest
              : action === "repair_source"
                ? { ...target, hypothesis, reproducer: result?.reproducer }
                : action === "adopt_source" && key
                  ? { task: key, run: turn?.run, preimages: work.ready[key] }
                  : undefined,
        });
        pick("");
        explain("");
        identify("");
        show(undefined);
        offer(undefined);
      }
      set(await call<Work>(changes));
    } catch (e) {
      fail((e as Error).message + " Refresh before trying again.");
    } finally {
      lock(false);
    }
  }
  const active =
    work?.candidate && ["queued", "building"].includes(work.candidate.state);
  const count = Object.keys(work?.generated || {}).length;
  const task = turn?.grant.selection.source_task;
  return (
    <section>
      <h3>08 / Offline source trial</h3>
      <p>
        Simulated provider · no live spending. Only fictional projects.
        Independent checks apply only to the exact build. Publishing is
        disabled.
      </p>
      <Iteration doc={doc} call={call} />
      {error && <p role="alert">{error}</p>}
      {work && (
        <fieldset disabled={busy}>
          <p role="status">
            {count} of {work.graph.nodes.length} tasks staged ·{" "}
            {work.candidate?.state || "Preparing changes"}
          </p>
          {work.parallel && (
            <div>
              {protection && (
                <div className="brief">
                  <h4>
                    {result?.verified
                      ? "Independent checks passed"
                      : protection.approved
                        ? "Acceptance conditions locked"
                        : "Review acceptance conditions"}
                  </h4>
                  <p>
                    One numeric action · {protection.contract.profile} ·
                    keyboard interaction within {protection.contract.max_ms} ms
                    at {protection.contract.widths.join(" and ")} px. Invalid
                    saved values must reset to zero. Local only · $0.
                  </p>
                  <details>
                    <summary>Check requirements and evidence</summary>
                    <p>Approved QA plan · {protection.contract.qa}</p>
                    <p>Private suite · {protection.contract.suite}</p>
                    {protection.contract.required.map((k) => (
                      <p key={k}>
                        {k} · {result?.checks?.[k] ?? "required"}
                      </p>
                    ))}
                    {result?.receipt && (
                      <>
                        <p>Tree · {result.tree}</p>
                        <p>Receipt · {result.receipt}</p>
                        <p>Slowest action · {result.action_ms} ms</p>
                      </>
                    )}
                  </details>
                  {!protection.approved && (
                    <button onClick={() => void act("approve_checks")}>
                      Approve conditions before generation
                    </button>
                  )}
                </div>
              )}
              <h4>Isolated task checks</h4>
              {work.parallel.jobs.map((job) => (
                <p key={job.run}>
                  {work.graph.nodes.find((n) => n.id === job.task)?.role} ·{" "}
                  {job.state} · attempt {job.attempt} · {job.run}
                  {["conflict", "interface"].includes(job.state) &&
                    " · Ask the engineering lead to review and return this task."}
                </p>
              ))}
              <p>
                Independent checks ·{" "}
                {work.parallel.result?.outcome ??
                  "Awaiting a candidate and evaluator"}
              </p>
              {result && result.outcome !== "pass" && (
                <div role="status">
                  <h4>
                    {result.class === "application"
                      ? "Reproduced failure"
                      : "Checks paused"}
                  </h4>
                  <p>
                    {result.class} · {result.outcome} ·{" "}
                    {work.parallel.remaining} repairs remaining
                  </p>
                  {result.pause && (
                    <p>
                      Stopped for {result.pause}. Review the last attempt before
                      restoring the starter.
                    </p>
                  )}
                  {result.can_repair && (
                    <>
                      <p>
                        Choose one file. A new reviewed turn will receive the
                        prior file and your hypothesis. Tests and private cases
                        stay fixed.
                      </p>
                      <label>
                        File to repair
                        <select
                          value={path}
                          onChange={(e) => pick(e.target.value)}
                        >
                          <option value="">Select a file</option>
                          {options.map((item) => (
                            <option key={item.path}>{item.path}</option>
                          ))}
                        </select>
                      </label>
                      <label>
                        Repair hypothesis
                        <textarea
                          value={hypothesis}
                          minLength={12}
                          maxLength={200}
                          placeholder="Why did this fail? Use fictional details only."
                          onChange={(e) => explain(e.target.value)}
                        />
                      </label>
                      <button
                        disabled={!target || hypothesis.trim().length < 12}
                        onClick={() => void act("repair_source")}
                      >
                        Start scoped repair
                      </button>
                    </>
                  )}
                </div>
              )}
              {work.parallel.history.map((h) => (
                <details key={h.run}>
                  <summary>
                    Prior failure · {h.cause} · {h.path}
                  </summary>
                  <p>Run · {h.run}</p>
                  {h.tree && <p>Tree · {h.tree}</p>}
                </details>
              ))}
            </div>
          )}
          <label>
            Simulated provider
            <select
              value={provider}
              onChange={(e) => {
                choose(e.target.value);
                offer(undefined);
              }}
            >
              <option value="openai">OpenAI</option>
              <option value="anthropic">Anthropic</option>
            </select>
          </label>
          {work.graph.nodes.map((n) => (
            <div key={n.id} className="requirement">
              <h4>
                {n.role} · {n.requirements.join(", ")}
              </h4>
              {work.generated[n.id] ? (
                <details>
                  <summary>Review {n.role} files</summary>
                  <p>Attempt · {work.generated[n.id].attempt}</p>
                  {Object.entries(work.generated[n.id].files).map(([k, v]) => (
                    <div key={k}>
                      <strong>{k}</strong>
                      <pre>{v}</pre>
                    </div>
                  ))}
                </details>
              ) : work.ready[n.id] ? (
                <button onClick={() => void act("preview", n)}>
                  Preview {n.role} request
                </button>
              ) : (
                <p>Waiting for dependencies or a fresh plan.</p>
              )}
            </div>
          ))}
          {quote && (
            <div className="brief">
              <p>
                {quote.node.role} · {quote.plan.model} · simulated maximum $
                {quote.plan.maximum / 1e6}
              </p>
              <p>
                Includes the goal, exclusions, business rules, assigned stories
                and file boundaries. The reviewer can inspect the exact request.
              </p>
              <button onClick={() => void act("request")}>
                Submit for independent review
              </button>
            </div>
          )}
          <label>
            Turn reference
            <input
              value={ref}
              onChange={(e) => {
                identify(e.target.value);
                show(undefined);
              }}
            />
          </label>
          <button onClick={() => void act("refresh")}>Refresh work</button>
          {turn && (
            <div>
              <p>Turn · {turn.current ? turn.state : "superseded"}</p>
              {turn.state === "review" && (
                <p>
                  Waiting for the independent reviewer and local turn worker.
                  Keep the reference to resume.
                </p>
              )}
              {turn.current && turn.proposal && task && work.ready[task] && (
                <>
                  <pre>{turn.proposal.next}</pre>
                  <button onClick={() => void act("adopt_source")}>
                    {work.parallel
                      ? "Accept and queue checks"
                      : "Accept and stage files"}
                  </button>
                </>
              )}
            </div>
          )}
          {count === work.graph.nodes.length && !work.candidate && (
            <button onClick={() => void act("build_source")}>
              Build staged source offline
            </button>
          )}
          {work.candidate?.source != null && (
            <details>
              <summary>Candidate inventory</summary>
              <pre>{JSON.stringify(work.candidate.source, null, 2)}</pre>
            </details>
          )}
          {(count > 0 || work.parallel) && !active && (
            <details>
              <summary>Discard staged source</summary>
              <p>
                Returns to the original starter. {3 - work.rollbacks} resets
                remaining.
              </p>
              <button onClick={() => void act("rollback_source")}>
                Restore starter
              </button>
            </details>
          )}
        </fieldset>
      )}
    </section>
  );
}

export type TrialVersion = {
  inventory: {
    parent: string;
    tree: string;
    digest: string;
    counts: Record<"supplied" | "generated" | "repaired" | "human", number>;
    origins: Record<
      string,
      {
        kind: string;
        role?: string;
        generation?: number;
        model?: string;
        prompt?: string;
        effect?: string;
        origin?: string;
      }
    >;
  };
};

export type TrialVerdict = {
  outcome: string;
  target: { tree: string };
  proof: { report: { checks: Record<string, string> } };
};
export function TrialSource({
  verdict,
  versions = [],
  ready,
}: {
  versions?: TrialVersion[];
  verdict?: TrialVerdict;
  ready: string[];
}) {
  const current =
    verdict?.target.tree === versions[versions.length - 1]?.inventory.tree
      ? verdict
      : undefined;
  return (
    <section className="trial-lineage" aria-label="Source history">
      <h3>Source history</h3>
      {ready.length > 0 ? (
        <p>Awaiting signed files from {ready.join(" and ")}.</p>
      ) : !versions.length ? (
        <p>
          The starter is blank. Signed planning results are required before
          authoring.
        </p>
      ) : current ? (
        <div>
          <h4>Independent verification</h4>
          <strong>
            {current.outcome === "pass"
              ? "All required checks passed"
              : "Verification stopped · " + current.outcome}
          </strong>
          <ul>
            {Object.entries(current.proof.report.checks).map(
              ([name, status]) => (
                <li key={name}>
                  {name} · {status}
                </li>
              ),
            )}
          </ul>
        </div>
      ) : (
        <p>Source recorded. Independent verification is still required.</p>
      )}
      {versions.map(({ inventory: v }, i) => (
        <article key={v.digest}>
          <h4>{i === 0 ? "Original" : "Change"}</h4>
          <small>
            Parent {v.parent.slice(0, 12)} → Tree {v.tree.slice(0, 12)}
          </small>
          <p>
            {v.counts.generated} generated · {v.counts.supplied} supplied ·{" "}
            {v.counts.repaired} repaired · {v.counts.human} human
          </p>
          {Object.values(v.origins).some(
            (o) => o.origin === "offline_control",
          ) && <strong>Offline test data</strong>}
          <details>
            <summary>File history</summary>
            {Object.entries(v.origins).map(([path, o]) => (
              <p key={path}>
                <strong>{path}</strong>
                <small>
                  {o.role
                    ? [
                        o.role,
                        o.kind,
                        o.generation === 1 ? "Original" : "Change",
                        o.model,
                      ].join(" · ")
                    : "Supplied starter"}
                </small>
                {o.prompt && (
                  <small>
                    Prompt {o.prompt.slice(0, 12)} · Effect{" "}
                    {o.effect?.slice(0, 12)}
                  </small>
                )}
              </p>
            ))}
            <small>Inventory {v.digest}</small>
          </details>
        </article>
      ))}
    </section>
  );
}
