import { useState } from "react";
import reference from "../../../config/idea-studio.json";
import "./studio.css";

const modes = {
  loan: {
    title: "Lend & return",
    example: "Tools, books or equipment",
    record: "Tool",
    rule: "one",
    limit: "One active loan per item",
    outcome: "Find overdue items and record returns",
  },
  reserve: {
    title: "Book a time",
    example: "Rooms, desks or appointments",
    record: "Room",
    rule: "overlap",
    limit: "Prevent overlapping bookings",
    outcome: "Know which time slots are taken",
  },
  track: {
    title: "Track progress",
    example: "Tasks, forms or supplies",
    record: "Task",
    rule: "unique",
    limit: "One item per name",
    outcome: "See overdue items and mark them complete",
  },
};
type Mode = keyof typeof modes;
export type Task = {
  mode: Mode;
  record: string;
  audience: string;
  outcome: string;
  rule: string;
};
export type Outline = {
  task: Task;
  checks: { id: string; title: string; expect: string }[];
  relation: string;
  exclusions: string;
  sample: boolean;
};
type Props = {
  note: string;
  answers: Record<string, string>;
  outline?: Outline;
  stage: string;
  own: boolean;
  act: (action: string, data?: object) => Promise<void>;
};
function suggest(note: string): Mode | undefined {
  if (/\b(lend\w*|loan\w*|borrow\w*|check out|rent\w*)\b/i.test(note))
    return "loan";
  if (
    /\b(book\w*|reserv\w*|appointments?|schedul\w*|time slots?)\b/i.test(note)
  )
    return "reserve";
  if (/\b(track\w*|lists?|record\w*|tasks?|complete\w*|items?)\b/i.test(note))
    return "track";
}
function needsAlternative(note: string) {
  return /\b(pay\w*|charg\w*|emails?|remind\w*|notifications?|send\w*|text messages?|accounts?|logins?|share\w*|sms|invit\w*)\b/i.test(
    note,
  );
}
export function Studio({ note, answers, outline: o, stage, own, act }: Props) {
  const suggested = suggest(note);
  const sample =
    note === reference.sample.note && Object.keys(answers).length === 0;
  const [step, go] = useState(o ? 2 : 0);
  const [mode, choose] = useState<Mode | undefined>(o?.task.mode ?? suggested);
  const [record, name] = useState(
    o?.task.record ?? (mode ? modes[mode].record : ""),
  );
  const [rule, limit] = useState(o?.task.rule ?? "");
  const [audience, who] = useState(
    o?.task.audience ??
      answers.audience ??
      (sample ? reference.sample.task.audience : "Just me"),
  );
  const [outcome, goal] = useState(
    o?.task.outcome ??
      answers.success ??
      (sample
        ? reference.sample.task.outcome
        : mode
          ? modes[mode].outcome
          : ""),
  );
  const [consent, confirm] = useState(false),
    [study, useStudy] = useState(false);
  const choices = Object.keys(modes) as Mode[];
  const ready = (x: string) =>
    !!x.trim() && x.trim().toLowerCase() !== "unsure";
  const draft = stage === "draft";
  return (
    <section className="studio">
      <div className="line">
        <small>Product Studio</small>
        <span className="studio-tag">Local · $0</span>
      </div>
      {draft && step === 0 ? (
        <>
          <h3>What should your app do?</h3>
          <p>
            {suggested
              ? "A starting point based on your note. Change any suggestion."
              : "Choose the closest task. You can change the names and goal."}
          </p>
          {needsAlternative(note) && (
            <p className="studio-warning">
              Real reminders, payments, integrations and shared accounts are
              unavailable. Try a private list or calendar with fictional data
              instead. Confirm this narrower task before discovery.
            </p>
          )}
          <div className="studio-modes">
            {choices.map((k, i) => (
              <button
                key={k}
                type="button"
                aria-pressed={mode === k}
                onClick={() => {
                  if (mode !== k) {
                    choose(k);
                    name(modes[k].record);
                    limit("");
                    goal(modes[k].outcome);
                  }
                }}
              >
                <small>0{i + 1}</small>
                {modes[k].title}
                <span>{modes[k].example}</span>
              </button>
            ))}
          </div>
          {mode && (
            <>
              <label>
                What do you call one record?
                <input
                  value={record}
                  maxLength={48}
                  onChange={(e) => name(e.target.value)}
                />
              </label>
              <label>
                Which rule should apply?
                <select value={rule} onChange={(e) => limit(e.target.value)}>
                  <option value="">Choose a rule</option>
                  <option value={modes[mode].rule}>{modes[mode].limit}</option>
                  <option value="unsure">Unsure</option>
                </select>
              </label>
              {rule === "unsure" && (
                <p role="status">
                  Decide how to prevent conflicts, or choose a different task.
                  Nothing has been submitted.
                </p>
              )}
              <button
                className="primary"
                disabled={!ready(record) || rule !== modes[mode].rule}
                onClick={() => go(1)}
              >
                Continue with this task
              </button>
            </>
          )}
        </>
      ) : draft && step === 1 ? (
        <>
          <h3>What would success look like?</h3>
          <label>
            Who will use this preview?
            <input
              maxLength={160}
              value={audience}
              onChange={(e) => who(e.target.value)}
            />
          </label>
          <label>
            What should they accomplish?
            <input
              maxLength={240}
              value={outcome}
              onChange={(e) => goal(e.target.value)}
            />
          </label>
          <p>
            Private until you share it. Use fictional details and plain text.
          </p>
          <div className="line">
            <button onClick={() => go(0)}>Back</button>
            <button
              className="primary"
              disabled={!ready(audience) || !ready(outcome)}
              onClick={() =>
                act("outline", {
                  task: {
                    mode,
                    rule,
                    record: record.trim(),
                    audience: audience.trim(),
                    outcome: outcome.trim(),
                  },
                })
              }
            >
              Review task
            </button>
          </div>
        </>
      ) : (
        o && (
          <>
            <h3>
              {o.task.record} · {modes[o.task.mode].title}
            </h3>
            <p>
              {o.task.audience} · {o.task.outcome}
            </p>
            <p>{o.relation}</p>
            <ol className="studio-checks">
              {o.checks.map((c) => (
                <li key={c.id}>
                  <b>
                    {c.id} · {c.title}
                  </b>
                  <br />
                  {c.expect}
                </li>
              ))}
            </ol>
            <p>{o.exclusions}</p>
            {draft && own && (
              <>
                {o.sample && (
                  <label className="option">
                    <input
                      type="checkbox"
                      checked={study}
                      onChange={(e) => {
                        useStudy(e.target.checked);
                        confirm(false);
                      }}
                    />
                    Use the fictional tool lending study for a simulated funding
                    decision
                  </label>
                )}
                <p>
                  {study
                    ? "Fictional evidence only. This does not establish demand."
                    : "No user evidence. An independent reviewer can authorize a limited experiment."}
                </p>
                <label className="option">
                  <input
                    type="checkbox"
                    checked={consent}
                    onChange={(e) => confirm(e.target.checked)}
                  />
                  I confirm the rules and expected results, used fictional
                  details and agree to share this idea and its answers with
                  reviewers.
                </label>
                <div className="line">
                  <button
                    onClick={() => {
                      go(0);
                      confirm(false);
                    }}
                  >
                    Edit task
                  </button>
                  <button
                    className="primary"
                    disabled={!consent}
                    onClick={() =>
                      act("research", {
                        case: study ? "studio-loan" : "studio-missing",
                        confirmed: true,
                        consent,
                      })
                    }
                  >
                    Start discovery
                  </button>
                </div>
              </>
            )}
            {["experiment", "funded", "investigate"].includes(stage) && (
              <>
                <p role="status">
                  {stage === "experiment"
                    ? "Limited experiment approved · Demand unverified"
                    : stage === "funded"
                      ? "Definition funded in simulation"
                      : "More evidence required"}
                </p>
                {own ? (
                  <button onClick={() => act("reconsider")}>
                    Reopen discovery
                  </button>
                ) : (
                  <p>Return to the operator to continue.</p>
                )}
              </>
            )}
          </>
        )
      )}
    </section>
  );
}
