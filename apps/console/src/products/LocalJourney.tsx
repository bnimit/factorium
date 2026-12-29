import type { LocalVersion } from "./Changes";
import { LocalBuild, type BuildRecord } from "./LocalBuild";
import { useState } from "react";
import { LocalSketch, type LocalSubject } from "./LocalSketch";
import { ContractReview, type LocalContract } from "./Architecture";
import type { TrialDesign } from "./Walkthrough";

export type LocalPlan = {
  phase: string;
  until: number;
  reason?: string;
  intake?: { question: string; default: number; min: number; max: number };
  guidance?: { pack: { source: string; license: string; id: string } };
  scope?: {
    audience: string;
    digest: string;
    goals: { id: string; action: string; example: string; check: string }[];
    excluded: string[];
    setting: LocalSubject["settings"];
    evidence: {
      market: { alternative: string; tradeoff: string };
      research: { hypothesis: string; test: string };
    };
    feasibility: LocalSubject["objection"];
  };
  quote?: {
    blocked: boolean;
    completed: number;
    calls: number;
    remaining: number;
  };
  turns: {
    subject: { scope: { actor: string; ordinal: number } };
    output: string;
  }[];
  previous?: LocalSubject;
  feedback?: string;
  contract?: LocalContract;
  build?: BuildRecord;
  accepted?: LocalVersion;
  recovery?: LocalVersion;
  delivery?: string;
};
export function LocalJourney({
  local: l,
  path,
  builder,
  reviewer,
  design,
  act,
  note,
  summary,
  paused,
  expired,
}: {
  local: LocalPlan;
  path: string;
  builder: boolean;
  reviewer: boolean;
  design?: TrialDesign;
  act: (name: string, payload?: object) => void;
  note: string;
  summary: string;
  paused: boolean;
  expired: boolean;
}) {
  const { phase, scope: s, contract: c, intake: q } = l;
  const [amount, change] = useState(String(q?.default ?? "")),
    [feedback, write] = useState(""),
    [tried, report] = useState(false),
    [erase, confirm] = useState(false),
    [accepted, accept] = useState(false);
  const inactive = expired || phase === "stale";
  const setting = s?.setting;
  return (
    <section className="local-journey">
      <h2>{paused ? "Discovery paused" : "Local product rehearsal"}</h2>
      <blockquote>{note}</blockquote>
      {inactive ? (
        <p role="alert">
          This plan expired or its settings changed. Withdraw it to start a
          fresh review.
        </p>
      ) : (
        <>
          <p>
            $0 · Signed examples only. No AI requests or external research.{" "}
            {l.guidance?.pack.source} · {l.guidance?.pack.id} ·{" "}
            {l.guidance?.pack.license}
          </p>
          {!reviewer && !l.reason && (
            <p role="status">
              No separate engineering reviewer is configured. You can try a
              sketch but cannot submit it for review.
            </p>
          )}
          {l.reason ? (
            <p role="status">{l.reason} No build is available.</p>
          ) : (
            !paused && (
              <>
                <p>{summary}</p>
                {phase === "clarify" && q && (
                  <>
                    <label>
                      {q.question}
                      <input
                        type="number"
                        min={q.min}
                        max={q.max}
                        value={amount}
                        onChange={(e) => change(e.target.value)}
                      />
                    </label>
                    <p>
                      Choose {q.min}–{q.max} or try the suggested value of{" "}
                      {q.default}.
                    </p>
                    <button
                      className="primary"
                      disabled={
                        !Number.isInteger(+amount) ||
                        +amount < q.min ||
                        +amount > q.max
                      }
                      onClick={() => act("answer", { value: +amount })}
                    >
                      Review scope
                    </button>
                    <button onClick={() => act("answer", { skip: true })}>
                      Skip for now
                    </button>
                  </>
                )}
                {s && setting && (
                  <>
                    <details open={phase === "scope"}>
                      <summary>
                        Scope · {setting.amount} {setting.unit}
                        {setting.skipped ? " · Unconfirmed assumption" : ""}
                      </summary>
                      <p>{s.audience}</p>
                      <ol>
                        {s.goals.map((g) => (
                          <li key={g.id}>
                            <strong>{g.action}</strong>
                            <p>{g.example}</p>
                            <small>Verify · {g.check}</small>
                          </li>
                        ))}
                      </ol>
                      <h3>What we still need to learn</h3>
                      <p>
                        Alternative · {s.evidence.market.alternative}.{" "}
                        {s.evidence.market.tradeoff}
                      </p>
                      <p>
                        Hypothesis · {s.evidence.research.hypothesis} Demand is
                        unverified. {s.evidence.research.test}
                      </p>
                      <p>
                        {s.feasibility.approach} {s.feasibility.objection}{" "}
                        {s.feasibility.mitigation}
                      </p>
                      <p>
                        Excluded · {s.excluded.join(", ")}. Only the tasks
                        listed above will reach the handoff. Edit your original
                        note if something is missing.
                      </p>
                    </details>
                    {phase === "scope" && l.quote?.blocked && (
                      <p role="alert">
                        Including superseded turns this plan needs{" "}
                        {l.quote.calls} calls. The limit is 24. This scope is
                        for inspection only. Withdraw it to start a separate
                        exercise.
                      </p>
                    )}
                    {phase === "scope" && !l.quote?.blocked && (
                      <>
                        <label>
                          <input
                            type="checkbox"
                            checked={accepted}
                            onChange={(e) => accept(e.target.checked)}
                          />{" "}
                          I accept these examples, assumptions and exclusions.
                        </label>
                        <button
                          className="primary"
                          disabled={!accepted}
                          onClick={() =>
                            act("confirm_scope", {
                              digest: s.digest,
                              accept_limits: true,
                            })
                          }
                        >
                          Approve scope
                        </button>
                      </>
                    )}
                    {phase === "admission" && (
                      <button
                        className="primary"
                        onClick={() =>
                          act("admit_design", { digest: s.digest })
                        }
                      >
                        Allow offline design · $0
                      </button>
                    )}
                  </>
                )}
                {design && phase !== "ready" && (
                  <>
                    {l.previous && (
                      <details>
                        <summary>Compare with earlier layout</summary>
                        <p>{l.feedback}</p>
                        <LocalSketch design={{ subject: l.previous }} />
                      </details>
                    )}
                    <LocalSketch design={design} report={report} />
                    {phase === "design" && reviewer && (
                      <>
                        <p>
                          Choose “Simulate save error”, save an entry and retry.
                          Save a second entry. Approval shares this sketch, its
                          examples, limits and design references with the
                          engineering reviewer. The original note stays private.
                        </p>
                        <label>
                          <input
                            type="checkbox"
                            checked={accepted}
                            onChange={(e) => accept(e.target.checked)}
                          />{" "}
                          I checked the task and recovery.
                        </label>
                        <button
                          className="primary"
                          disabled={!tried || !accepted}
                          onClick={() =>
                            act("approve_design", {
                              digest: design.digest,
                              share: true,
                              tested: true,
                            })
                          }
                        >
                          Approve and share design
                        </button>
                      </>
                    )}
                    {phase === "review" && (
                      <p role="status">
                        Waiting for a separate engineering reviewer. A review
                        cannot start a build.
                      </p>
                    )}
                    {phase === "declined" && (
                      <p>Design declined. {design.engineering?.reason}</p>
                    )}
                    {["design", "review", "declined"].includes(phase) &&
                      !l.previous && (
                        <details>
                          <summary>Try another layout</summary>
                          <p>
                            This example can switch the order of the entry and
                            summary once. It records your reason and cancels any
                            pending review.
                          </p>
                          <label>
                            What would you like to see first?
                            <textarea
                              maxLength={300}
                              value={feedback}
                              onChange={(e) => write(e.target.value)}
                            />
                          </label>
                          <button
                            disabled={!feedback.trim()}
                            onClick={() =>
                              act("refine", { feedback, digest: design.digest })
                            }
                          >
                            Reverse layout · $0
                          </button>
                        </details>
                      )}
                    {["design", "review"].includes(phase) && (
                      <button
                        onClick={() =>
                          act("decline", { digest: design.digest })
                        }
                      >
                        Decline design
                      </button>
                    )}
                  </>
                )}
                {c && (
                  <>
                    <ContractReview contract={c} />
                    {phase === "architecture" && (
                      <button
                        className="primary"
                        onClick={() =>
                          act("confirm_plan", { digest: c.digest })
                        }
                      >
                        Approve engineering plan
                      </button>
                    )}
                    {phase === "approved" && (
                      <button
                        className="primary"
                        onClick={() =>
                          act("authorize_handoff", { digest: c.digest })
                        }
                      >
                        Authorize offline handoff · $0
                      </button>
                    )}
                    {phase === "ready" && (
                      <LocalBuild
                        build={l.build}
                        accepted={l.accepted}
                        path={path}
                        recovery={l.recovery}
                        delivery={l.delivery}
                        available={builder}
                        digest={c.digest}
                        act={act}
                      />
                    )}
                  </>
                )}
                <details>
                  <summary>
                    Simulated handoffs · {l.quote?.completed} of{" "}
                    {l.quote?.calls} planned turns
                  </summary>
                  <ol>
                    {l.turns.map((t) => (
                      <li key={t.subject.scope.actor + t.subject.scope.ordinal}>
                        {t.subject.scope.actor} · {t.output.slice(0, 12)}
                      </li>
                    ))}
                  </ol>
                </details>
                {s && !l.accepted && !l.quote?.blocked && (
                  <button
                    onClick={() => {
                      if (
                        window.confirm(
                          "Changing your answer clears approvals. Repeating discovery exceeds the rehearsal budget, so you can inspect the revision but cannot authorize it. Continue?",
                        )
                      )
                        act("revise");
                    }}
                  >
                    Change answer and clear approvals
                  </button>
                )}
              </>
            )
          )}
          {!l.reason && (
            <button onClick={() => act(paused ? "resume" : "pause")}>
              {paused ? "Resume discovery" : "Pause discovery"}
            </button>
          )}
        </>
      )}
      {erase ? (
        <>
          <p>
            Erase all versions of this rehearsal? The original idea will remain.
          </p>
          <button onClick={() => act("withdraw")}>Erase rehearsal</button>
          <button onClick={() => confirm(false)}>Cancel</button>
        </>
      ) : (
        <button onClick={() => confirm(true)}>Withdraw rehearsal</button>
      )}
    </section>
  );
}
