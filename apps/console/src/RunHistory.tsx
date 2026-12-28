import { useEffect, useRef, useState, type ComponentType } from "react";
import { CopyOutput } from "./CopyOutput";
import { RevisionSource } from "./RevisionSource";
import { nameOf, type Handoff, type Insight } from "./WorkflowCanvas";
type Issue = {
  sequence: number;
  stage: string;
  revision: number;
  rule: string;
  repeated: boolean;
  guidance?: string;
};
type Row = {
  run: string;
  started_ms: number;
  expires: number;
  state: string;
  active: boolean;
  run_spent: number;
  versions: number;
  calls: number;
  elapsed_ms: number;
  model: string;
  diagnosis: {
    advice: string;
    stage?: string;
    issues: Issue[];
    repairs: { from: number; to: number; outcome: string }[];
  };
};
type Revision = {
  revision: number;
  source: string;
  source_bytes: number;
  validation?: { rule: string; guidance: string };
  checks?: { failed: string[] };
  automation?: { verdict: string };
  review?: { verdict: string };
};
type RecordView = Row & {
  insights: Insight[];
  brief: unknown;
  transitions: (Handoff & {
    late?: boolean;
    result?: string;
    failed?: string[];
  })[];
  revisions: Revision[];
};
type Props = {
  api: <T>(body: object) => Promise<T>;
  usd: (n: number) => string;
  busy: boolean;
  live?: string;
  reload: () => Promise<void>;
  diff: ComponentType<{ a: string; b: string; revision: number }>;
};
const seconds = (n: number) => (n / 1000).toFixed(1) + "s";
const pretty = (state: string) => state.replaceAll("_", " ");
export function RunHistory({
  api,
  usd,
  busy,
  live,
  reload,
  diff: Diff,
}: Props) {
  const [runs, setRuns] = useState<Row[]>(),
    [opened, setOpened] = useState(false),
    [selected, setSelected] = useState<RecordView>(),
    [revision, setRevision] = useState(0),
    [comparing, compare] = useState(false),
    [pending, setPending] = useState(false),
    [error, setError] = useState(""),
    [replay, setReplay] = useState<{
      state: string;
      runner_changed: boolean;
    }>(),
    [confirm, setConfirm] = useState<string>();
  const request = useRef(0);
  const query = <T,>(q: object) => api<T>({ action: "history", query: q });
  const act = async (task: (id: number) => Promise<void>) => {
    const id = ++request.current;
    setPending(true);
    setError("");
    try {
      await task(id);
    } catch (e) {
      if (id === request.current)
        setError(e instanceof Error ? e.message : "History unavailable.");
    } finally {
      if (id === request.current) setPending(false);
    }
  };
  function refresh() {
    setSelected(undefined);
    setConfirm(undefined);
    setReplay(undefined);
    void act(async (id) => {
      const data = await query<{ runs: Row[] }>({ kind: "list" });
      if (id === request.current) setRuns(data.runs);
    });
  }
  useEffect(() => {
    if (opened) refresh();
    else {
      request.current++;
      setSelected(undefined);
      setRuns(undefined);
      setConfirm(undefined);
      setReplay(undefined);
    }
  }, [opened, live, busy]);
  useEffect(() => {
    if (!selected) return;
    const timer = setTimeout(
      refresh,
      Math.min(2147483647, Math.max(0, selected.expires * 1000 - Date.now())),
    );
    return () => clearTimeout(timer);
  }, [selected]);
  const v = selected?.revisions[revision],
    previous = selected?.revisions[revision - 1];
  return (
    <section className="wf-archive">
      <div className="inline">
        <div>
          <h2>Run history</h2>
          <p>Encrypted on this computer · Up to 30 runs</p>
        </div>
        <button aria-expanded={opened} onClick={() => setOpened(!opened)}>
          {opened ? "Close history" : "Browse runs"}
        </button>
      </div>
      {opened && (
        <>
          <p>
            Includes generated code and agent findings. Clearing the live view
            leaves saved history intact. Deleting history keeps the spending
            ledger.
          </p>
          {error && <p role="alert">{error}</p>}
          {pending && (
            <p role="status">Reading history or running local checks…</p>
          )}
          {selected ? (
            <article>
              <div className="inline">
                <button onClick={refresh}>All runs</button>
                <CopyOutput label="run ID" text={selected.run} />
              </div>
              <h3>
                {new Date(selected.started_ms).toLocaleString()} ·{" "}
                {pretty(selected.state)}
              </h3>
              <p>
                {selected.model} · {seconds(selected.elapsed_ms)} ·{" "}
                {selected.calls} calls · {usd(selected.run_spent)} recorded
              </p>
              <p>
                Expires {new Date(selected.expires * 1000).toLocaleString()}
              </p>
              <div className="wf-request">
                <strong>
                  {selected.diagnosis.stage
                    ? nameOf(selected.diagnosis.stage) + " · "
                    : ""}
                  {selected.diagnosis.advice}
                </strong>
                {selected.diagnosis.issues.map((i) => (
                  <p key={i.sequence}>
                    #{i.sequence} · {nameOf(i.stage)} · <b>{i.rule}</b>
                    {i.repeated ? " · Repeated rule" : ""} {i.guidance}
                  </p>
                ))}
                {selected.diagnosis.repairs.map((r) => (
                  <p key={r.to}>
                    Revision {r.from} → {r.to} · {r.outcome}
                  </p>
                ))}
                <CopyOutput
                  label="diagnosis"
                  text={JSON.stringify(selected.diagnosis, null, 2)}
                />
              </div>
              <details>
                <summary>Intake and discovery</summary>
                <pre>
                  {JSON.stringify(
                    { brief: selected.brief, insights: selected.insights },
                    null,
                    2,
                  )}
                </pre>
              </details>
              <h3>Execution timeline</h3>
              <ol className="archive-steps">
                {selected.transitions.map((t, i) => (
                  <li key={t.sequence}>
                    <strong>{nameOf(t.stage)}</strong>
                    {t.revision ? " · v" + t.revision : ""}
                    {t.unsent
                      ? " · Not sent"
                      : t.correction_attempt === 2
                        ? " · Final correction"
                        : t.correction
                          ? " · Response correction"
                          : t.resize
                            ? " · Size retry"
                            : t.stage === "frontend" && t.revision > 1
                              ? " · Repair"
                              : ""}
                    {t.normalized ? " · Text cleaned locally" : ""}
                    {t.late ? " · Usage settled after stop" : ""}
                    {t.result ? " · " + t.result : ""}
                    {t.failed?.length ? " · " + t.failed.join(", ") : ""}
                    <small>
                      +{seconds(t.elapsed_ms)}{" "}
                      {t.duration_ms != null
                        ? " · " + seconds(t.duration_ms)
                        : ""}{" "}
                      {t.micros != null ? " · " + usd(t.micros) : ""}
                    </small>
                    {t.repair_strategy && <p>{t.repair_strategy}</p>}
                    {t.problem && (
                      <p>
                        {t.problem} · {t.guidance}
                      </p>
                    )}
                    {t.validation &&
                      selected.transitions[i + 1]?.stage === "frontend" &&
                      !selected.transitions[i + 1]?.unsent && (
                        <p>Sent to Frontend for repair.</p>
                      )}
                  </li>
                ))}
              </ol>
              {v && (
                <>
                  <div className="inline">
                    <label>
                      Saved revision{" "}
                      <select
                        value={revision}
                        disabled={pending}
                        onChange={(e) => {
                          setRevision(Number(e.target.value));
                          compare(false);
                          setReplay(undefined);
                        }}
                      >
                        {selected.revisions.map((r, i) => (
                          <option key={r.revision} value={i}>
                            Revision {r.revision} · {r.source_bytes} bytes
                          </option>
                        ))}
                      </select>
                    </label>
                    {previous && (
                      <button
                        aria-pressed={comparing}
                        onClick={() => compare(!comparing)}
                      >
                        {comparing
                          ? "Hide comparison"
                          : "Compare saved revisions"}
                      </button>
                    )}
                  </div>
                  {v.validation && (
                    <p>
                      <strong>Rejected before Docker</strong> ·{" "}
                      {v.validation.guidance}
                    </p>
                  )}
                  {v.checks && (
                    <p>
                      Checks · {v.checks.failed.join(", ") || "Passed"} · QA ·{" "}
                      {v.automation?.verdict || "No verdict"} · Review ·{" "}
                      {v.review?.verdict || "No verdict"}
                    </p>
                  )}
                  {comparing && previous ? (
                    <Diff
                      a={previous.source}
                      b={v.source}
                      revision={v.revision}
                    />
                  ) : (
                    <RevisionSource
                      key={v.revision}
                      revision={v.revision}
                      source={v.source}
                    />
                  )}
                  <details>
                    <summary>Saved test cases, evidence and findings</summary>
                    <pre>
                      {JSON.stringify({ ...v, source: undefined }, null, 2)}
                    </pre>
                  </details>
                  <p>
                    Replay runs this exact revision and saved tests in local
                    offline Docker with the current validator. No AI calls or
                    changes to the original result.
                  </p>
                  <button
                    disabled={busy || pending || selected.active}
                    onClick={() =>
                      void act(async (id) => {
                        setReplay(undefined);
                        const data = await query<{
                          state: string;
                          runner_changed: boolean;
                        }>({
                          kind: "replay",
                          run: selected.run,
                          revision: v.revision,
                        });
                        if (id === request.current) setReplay(data);
                      })
                    }
                  >
                    Replay offline
                  </button>
                  {replay && (
                    <div role="status">
                      <strong>Replay · {replay.state}</strong>
                      {replay.runner_changed && (
                        <p>Worker version changed since this run.</p>
                      )}
                      <pre>{JSON.stringify(replay, null, 2)}</pre>
                    </div>
                  )}
                </>
              )}
            </article>
          ) : (
            <>
              <button disabled={pending} onClick={refresh}>
                Refresh history
              </button>
              {runs?.length === 0 && <p>No saved runs yet.</p>}
              {runs?.map((row) => (
                <div className="archive-row inline" key={row.run}>
                  <div>
                    <strong>
                      {row.started_ms
                        ? new Date(row.started_ms).toLocaleString()
                        : row.run.slice(0, 10)}{" "}
                      · {pretty(row.state)}
                    </strong>
                    {row.diagnosis && (
                      <p>
                        {row.diagnosis.stage
                          ? nameOf(row.diagnosis.stage) + " · "
                          : ""}
                        {row.versions} revisions · {usd(row.run_spent)} ·{" "}
                        {seconds(row.elapsed_ms)}
                      </p>
                    )}
                  </div>
                  {confirm === row.run ? (
                    <>
                      <p>Delete this saved run and its live view?</p>
                      <button
                        disabled={pending || busy}
                        onClick={() =>
                          void act(async () => {
                            await query({ kind: "delete", run: row.run });
                            setConfirm(undefined);
                            setRuns(runs.filter((r) => r.run !== row.run));
                            await reload();
                          })
                        }
                      >
                        Confirm deletion
                      </button>
                      <button onClick={() => setConfirm(undefined)}>
                        Keep
                      </button>
                    </>
                  ) : (
                    <>
                      <button
                        disabled={pending || row.state === "unreadable"}
                        onClick={() =>
                          void act(async (id) => {
                            const data = await query<RecordView>({
                              kind: "show",
                              run: row.run,
                            });
                            if (id === request.current) {
                              setSelected(data);
                              setRevision(
                                Math.max(0, data.revisions.length - 1),
                              );
                              compare(false);
                              setReplay(undefined);
                            }
                          })
                        }
                      >
                        Inspect run
                      </button>
                      <button
                        disabled={busy || pending || row.active}
                        onClick={() => setConfirm(row.run)}
                      >
                        Delete
                      </button>
                    </>
                  )}
                </div>
              ))}
            </>
          )}
        </>
      )}
    </section>
  );
}
