import { LocalJourney, type LocalPlan } from "./LocalJourney";
import { TrialHandoff, type TrialPackage } from "./Handoff";
import { TrialRepair, type RepairState } from "./Changes";
import {
  TrialSource,
  type TrialVersion,
  type TrialVerdict,
} from "./SourceWork";
import { TrialPlan, type TrialWork } from "./WorkPlan";
import { TrialWalkthrough, type TrialDesign } from "./Walkthrough";
import { useEffect, useState } from "react";
import { TrialScope, type TrialContract, type Terms } from "./Definition";
import { request, type Product } from "./Workspace";

import { TrialEvidence, type Study } from "./Evidence";
import { TrialFeasibility, type Assessment } from "./Architecture";

type Draft = {
  local?: LocalPlan;
  can_build_local?: boolean;
  handoff?: TrialPackage;
  design?: TrialDesign;
  tasks?: TrialWork & {
    recovery?: RepairState;
    last_verified?: { tree: string };
    verdict?: TrialVerdict;
    versions?: TrialVersion[];
  };
  source_work?: Record<string, unknown>;
  can_sketch?: boolean;
  has_reviewer?: boolean;
  terms?: Terms;
  contract?: TrialContract;
  research?: Study;
  assessment?: Assessment;
  needs?: string[];
  run: string;
  seq: number;
  subject_digest: string;
  summary: string;
  note: string;
  quotes: { text: string }[];
  questions: string[];
  answers: (string | null)[];
  blocked: boolean;
  planning_only: boolean;
  origin: string;
  confidence: string;
  unknowns: string[];
  question: string | null;
  state: string;
  paused: boolean;
  suggestion?: { why: string; conflict: string };
};
export function Trial({ doc, disabled }: { doc: Product; disabled: boolean }) {
  const root = "/" + doc.id + "/trials";
  const [draft, set] = useState<Draft | null>(),
    [busy, lock] = useState(false),
    [error, fail] = useState(""),
    [value, write] = useState(""),
    [edit, mode] = useState(""),
    [source, choose] = useState("manual");
  const deadline = Math.min(
    (draft?.local?.until ?? Infinity) * 1000,
    (draft?.design?.subject.until ?? Infinity) * 1000,
    ...(draft?.research?.sources.map((s) => s.expires * 1000) ?? []),
  );
  const [expired, hide] = useState<number>();
  useEffect(() => {
    if (!Number.isFinite(deadline)) return;
    const timer = setTimeout(
      () => hide(deadline),
      Math.max(0, deadline - Date.now()),
    );
    return () => clearTimeout(timer);
  }, [deadline]);
  useEffect(() => {
    let closed = false;
    request<{ current: Draft | null }>(root)
      .then((v) => {
        if (!closed) set(v.current);
      })
      .catch((e) => {
        if (!closed) fail(e.message);
      });
    return () => {
      closed = true;
    };
  }, [root]);
  useEffect(() => {
    if (!draft || busy) return;
    let closed = false;
    const timer = setInterval(
      async () => {
        try {
          const { current } = await request<{ current: Draft | null }>(root);
          if (closed || current?.subject_digest === draft.subject_digest)
            return;
          if (!current || current.run !== draft.run) {
            set(current);
            mode("");
            write("");
            fail("The previous plan was withdrawn or replaced.");
          } else if (value || edit)
            fail("The saved plan changed. Compare before retrying.");
          else set(current);
        } catch {
          if (!closed)
            fail(
              "Cannot refresh this plan. Check the connection before saving.",
            );
        }
      },
      draft.local?.build ? 1500 : 12000,
    );
    return () => {
      closed = true;
      clearInterval(timer);
    };
  }, [draft, busy, root, edit, value]);
  async function act(action: string, payload: object = {}) {
    lock(true);
    fail("");
    try {
      const command_id = crypto.randomUUID();
      await request(
        draft ? root + "/" + draft.run + "/commands" : root,
        draft
          ? {
              command_id,
              expected_seq: draft.seq,
              subject_digest: draft.subject_digest,
              action,
              payload,
            }
          : {
              command_id,
              note_ref: doc.id,
              expected_revision: doc.revision,
              mode: source,
              confirmed: true,
            },
      );
      const current = (await request<{ current: Draft | null }>(root)).current;
      set(current);
      write("");
      mode("");
    } catch (e) {
      fail((e as Error).message);
    } finally {
      lock(false);
    }
  }
  const d = draft;
  const resolve = d?.state === "provisional";
  const next =
    d && (resolve && edit === "resolve" ? d.unknowns[0] : d.question);
  return (
    <section className="trial" aria-label="Guided discovery">
      <div className="line">
        <strong>Guided discovery</strong>
        <span role="status">
          {busy
            ? "Saving…"
            : d
              ? (d.origin === "simulated" ? "Simulated" : "Manual") +
                " · v" +
                d.seq
              : "Private · $0"}
        </span>
      </div>
      {error && (
        <p role="alert">
          {error} <a href={location.href}>Reload saved plan</a>
        </p>
      )}
      <fieldset disabled={disabled || busy}>
        {d === undefined ? null : !d ? (
          <>
            <p>
              Work through one question at a time. This plan belongs to the
              saved note above. Editing the source draft starts a new revision.
            </p>
            <label>
              Planning mode
              <select value={source} onChange={(e) => choose(e.target.value)}>
                {doc.creator && (
                  <option value="local_web">
                    Offline product rehearsal · $0
                  </option>
                )}
                <option value="manual">Manual · no API key</option>
                {doc.creator?.suggestion && (
                  <option value="simulated">
                    Use reviewed simulated suggestion
                  </option>
                )}
                <option value="live">
                  Live unavailable · continue manually
                </option>
              </select>
            </label>
            {source === "local_web" && (
              <p>
                Use this saved note for a fictional mood journal or shared
                expense exercise. Only the built-in Factorium design rubric and
                signed examples are used. No model calls. Generating files
                requires a separate local build decision. You decide whether to
                share a sketch later. Start with “Mood journal” or “Split a
                bill” as your note. Additional requirements need manual
                discovery.
              </p>
            )}
            <button className="primary" onClick={() => act("start")}>
              Confirm note and start
            </button>
          </>
        ) : d.local ? (
          <LocalJourney
            key={d.run + d.seq}
            local={d.local}
            path={root + "/" + d.run}
            builder={!!d.can_build_local}
            reviewer={!!d.has_reviewer}
            design={d.design}
            act={act}
            note={d.note}
            summary={d.summary}
            paused={d.paused}
            expired={expired === deadline || Date.now() >= deadline}
          />
        ) : (
          <>
            {d.blocked && (
              <p>
                Live intake is closed. The trial operator must approve a funded
                route. You can continue manually without a key.
              </p>
            )}
            <h2>
              {d.paused
                ? "Discovery paused"
                : resolve
                  ? "Provisional summary"
                  : d.state === "confirmed"
                    ? "Confirmed summary"
                    : "Your current understanding"}
            </h2>
            <p className="trial-summary">{d.summary}</p>
            {d.planning_only && (
              <p className="trial-limit">
                Planning only. Device features and automatic inference need a
                separate feasibility review. No files will be generated.
              </p>
            )}
            <details>
              <summary>Source and answers · {d.unknowns.length} open</summary>
              {d.quotes.map((s, i) => (
                <blockquote key={i}>{s.text}</blockquote>
              ))}
              <p>
                {d.confidence === "owner_confirmed"
                  ? "Confirmed by you"
                  : "Unconfirmed interpretation"}
              </p>
              {d.questions.map((q, i) => (
                <p key={i}>
                  {q} <strong>{d.answers[i] ?? "Open"}</strong>
                </p>
              ))}
            </details>
            {d.state === "confirmed" &&
              d.research &&
              !edit &&
              (expired === deadline || deadline <= Date.now() ? (
                <p role="status">
                  A permission expired. Waiting for current evidence.
                </p>
              ) : (
                <>
                  <TrialEvidence
                    key={"evidence" + d.subject_digest}
                    study={d.research}
                    act={act}
                    paused={d.paused}
                  />
                  {!d.paused && (
                    <TrialFeasibility
                      key={"fit" + d.subject_digest}
                      review={d.assessment}
                      saved={d.needs}
                      act={act}
                    >
                      {d.terms && (
                        <TrialScope
                          terms={d.terms}
                          contract={d.contract}
                          act={act}
                        >
                          {d.contract?.confirmed && (
                            <>
                              <TrialWalkthrough
                                design={d.design}
                                digest={d.contract.digest}
                                act={act}
                                available={!!d.can_sketch}
                                reviewer={!!d.has_reviewer}
                              />
                              {d.design?.state === "reviewed" && (
                                <TrialPlan
                                  key={d.run}
                                  sequence={d.seq}
                                  local={d.contract.data.storage === "local"}
                                  path={root + "/" + d.run}
                                  work={d.tasks}
                                  act={act}
                                >
                                  {d.handoff && d.tasks && (
                                    <TrialHandoff
                                      key={d.handoff.digest}
                                      info={d.handoff}
                                      path={root + "/" + d.run}
                                      work={d.tasks}
                                      act={act}
                                    />
                                  )}
                                  <TrialRepair
                                    recovery={d.tasks?.recovery}
                                    last={d.tasks?.last_verified}
                                    act={act}
                                  />
                                  <TrialSource
                                    versions={d.tasks?.versions}
                                    verdict={d.tasks?.verdict}
                                    ready={Object.keys(d.source_work ?? {})}
                                  />
                                </TrialPlan>
                              )}
                            </>
                          )}
                        </TrialScope>
                      )}
                    </TrialFeasibility>
                  )}
                </>
              ))}
            {edit === "erase" ? (
              <>
                <p>
                  Erase all discovery answers and revisions? The source note
                  stays in your workspace.
                </p>
                <button onClick={() => act("withdraw")}>Confirm erasure</button>
                <button onClick={() => mode("")}>Cancel</button>
              </>
            ) : edit === "correct" ? (
              <>
                <label>
                  Revised summary
                  <textarea
                    value={value}
                    maxLength={512}
                    onChange={(e) => write(e.target.value)}
                  />
                </label>
                <p>
                  This restarts the questions and clears attached research and
                  feasibility decisions. The original note stays saved.
                </p>
                <button
                  disabled={!value.trim()}
                  onClick={() => act("correct", { text: value })}
                >
                  Save correction
                </button>
                <button
                  onClick={() => {
                    write("");
                    mode("");
                  }}
                >
                  Cancel
                </button>
              </>
            ) : (
              <>
                {!d.paused && (
                  <>
                    {resolve && !next && (
                      <button onClick={() => mode("resolve")}>
                        Resolve open questions
                      </button>
                    )}
                    {next && (
                      <div className="trial-question">
                        <h3 aria-live="polite">{next}</h3>
                        {d.suggestion && d.answers.length === 0 && (
                          <p>
                            {d.suggestion.why} {d.suggestion.conflict}
                          </p>
                        )}
                        <label>
                          Your answer
                          <textarea
                            rows={2}
                            maxLength={512}
                            value={value}
                            onChange={(e) => write(e.target.value)}
                          />
                        </label>
                        <button
                          className="primary"
                          disabled={!value.trim()}
                          onClick={() =>
                            act(resolve ? "resolve" : "answer", { text: value })
                          }
                        >
                          Save answer
                        </button>
                        {!resolve && (
                          <button
                            disabled={!!value}
                            onClick={() => act("skip")}
                          >
                            Skip for now
                          </button>
                        )}
                      </div>
                    )}
                    {d.state === "review" && (
                      <button
                        className="primary"
                        onClick={() => act("confirm")}
                      >
                        Confirm summary
                      </button>
                    )}
                    <button
                      disabled={!!value}
                      onClick={() => {
                        mode("correct");
                        write(d.summary);
                      }}
                    >
                      Correct summary
                    </button>
                  </>
                )}
                <button
                  disabled={!!value}
                  onClick={() => act(d.paused ? "resume" : "pause")}
                >
                  {d.paused ? "Resume discovery" : "Pause discovery"}
                </button>
                <button onClick={() => mode("erase")}>
                  Withdraw and erase
                </button>
              </>
            )}
          </>
        )}
      </fieldset>
    </section>
  );
}
