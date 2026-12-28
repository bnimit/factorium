import { Trial } from "./Trial";
import { useEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { DiscoveryImport } from "../discovery-import";
import "./workspace.css";
import { LocalPreview, ModulePreview } from "./Preview";
import { ReleaseReview } from "./Handoff";
import { Design, EngineeringReview, type DesignData } from "./Design";
import { Architecture, type ArchitectureData } from "./Architecture";
import { Definition, type DefinitionData } from "./Definition";
import { Evidence, type Research } from "./Evidence";

import { Conversation, Creator, type ConversationData } from "./Conversation";
type Draft = { note: string; goal: string; excluded: string };
type Row = { id: string; revision: number; saved: string };
export type Product = Draft &
  ConversationData &
  DesignData &
  ArchitectureData &
  DefinitionData &
  Research &
  Row & {
    source_trial?: boolean;
    module_lab?: boolean;
    confirmed: boolean;
    answers: Record<string, string>;
    expires: number;
    expired?: boolean;
    activity?: {
      requests: number;
      charged: number;
      held: number;
      nodes: Array<{ key: string; state: string; next: string }>;
    };
    review?: { decision: string; until: number };
  };
type Index = {
  trials: boolean;
  creator: boolean;
  sessions: boolean;
  build_review: boolean;
  sources: string[];
  project: string;
  generation: number;
  valid_for: number;
  simulation: boolean;
  items: Row[];
  engineering: boolean;
};
type Receipt = { id: string; revision: number };
const empty: Draft = { note: "", goal: "", excluded: "" };
const here = new URLSearchParams(location.search).get("product") || "";
const href = (id: string) => "?product=" + encodeURIComponent(id);
export async function request<T>(path: string, body?: object): Promise<T> {
  const res = await fetch("/v1/products" + path, {
    method: body ? "POST" : "GET",
    headers: { "X-Factorium": "pilot", "Content-Type": "application/json" },
    cache: "no-store",
    credentials: "same-origin",
    body: body && JSON.stringify(body),
  });
  if (!res.ok) {
    if ([401, 403, 404].includes(res.status) || (!body && res.status === 409))
      window.dispatchEvent(new Event("locked"));
    throw Error(
      (
        {
          401: "Sign in again.",
          403: "Access denied.",
          404: "Workspace unavailable.",
          409: "The saved version or permission changed. Compare before retrying.",
          422: "Check the fields, remove sensitive information and shorten long entries.",
          429: "The hourly source limit was reached. Use manual entry or wait until the next UTC hour.",
          507: "Storage limit reached. Export before deleting an older draft.",
        } as Record<number, string>
      )[res.status] || "Request failed. Your edits are still here.",
    );
  }
  return res.json();
}
export function send<T>(d: Product, action: string, fields: object) {
  return request<T>("/" + d.id + "/commands", {
    ...fields,
    action,
    command_id: crypto.randomUUID(),
    expected_revision: d.revision,
  });
}

function Workspace() {
  const [index, setIndex] = useState<Index>(),
    [locked, lock] = useState(false),
    [id, identify] = useState(here),
    [current, setCurrent] = useState<Product>(),
    [form, update] = useState<Draft>(empty),
    [editing, begin] = useState(""),
    [writing, write] = useState(false),
    [resetKey, resetFields] = useState(0),
    [dirty, mark] = useState(false),
    [busy, setBusy] = useState(false),
    [error, fail] = useState(""),
    [changed, conflict] = useState(false),
    [advanced, inspect] = useState(false);
  const pending = useRef<{ body: object; path: string } | undefined>(undefined),
    version = useRef(0);
  function open(d: Product) {
    setCurrent(d);
    identify(d.id);
    version.current = d.revision;
    update({ note: d.note, goal: d.goal, excluded: d.excluded });
    mark(false);
    begin("");
    conflict(false);
    fail("");
    pending.current = undefined;
  }
  useEffect(() => {
    let disposed = false;
    const reset = () => {
      lock(true);
      update(empty);
      setIndex(undefined);
      setCurrent(undefined);
      pending.current = undefined;
    };
    window.addEventListener("locked", reset);
    window.addEventListener("pagehide", reset);
    async function start() {
      try {
        const i = await request<Index>("");
        if (disposed) return;
        setIndex(i);
        if (here) {
          const d = await request<Product>("/" + here);
          if (!disposed) open(d);
        }
      } catch {
        if (!disposed) reset();
      }
    }
    void start();
    return () => {
      disposed = true;
      window.removeEventListener("locked", reset);
      window.removeEventListener("pagehide", reset);
    };
  }, []);
  useEffect(() => {
    if (!index || locked) return;
    const expire = setTimeout(
      () => window.dispatchEvent(new Event("locked")),
      index.valid_for * 1000,
    );
    const poll = setInterval(async () => {
      try {
        const fresh = await request<Index>("");
        if (fresh.generation !== index.generation) throw Error();
        if (id) {
          const e = await request<{ cursor: number }>(
            "/" + id + "/events?after=" + version.current,
          );
          if (e.cursor > version.current && !pending.current) conflict(true);
        }
        setIndex(fresh);
      } catch (e) {
        // Temporary network loss freezes the live view. Authentication
        // failures and the original session deadline still clear the page.
        if (!(e instanceof TypeError && current?.creator))
          window.dispatchEvent(new Event("locked"));
      }
    }, 12000);
    return () => {
      clearInterval(poll);
      clearTimeout(expire);
    };
  }, [index, id, locked, !!current?.creator]);
  useEffect(() => {
    if (!current) return;
    const limits = (current.cards || []).map((c) => c.expires);
    if (current.review && current.review.decision !== "stale")
      limits.push(current.review.until);
    if (
      current.admission &&
      ["pending", "granted"].includes(current.admission.state)
    )
      limits.push(current.admission.subject.until);
    const seconds = Math.min(...limits) - Date.now() / 1000;
    if (!Number.isFinite(seconds)) return;
    const timeout = setTimeout(
      () => {
        conflict(true);
        inspect(false);
      },
      Math.min(2147483647, Math.max(0, seconds * 1000)),
    );
    return () => clearTimeout(timeout);
  }, [current]);
  function edit(p: Partial<Draft>) {
    update({ ...form, ...p });
    mark(true);
    pending.current = undefined;
    fail("");
  }
  async function save(confirmed = false) {
    if (!form.note.trim() || busy || changed) return;
    const attempt = pending.current ?? {
      path: id ? "/" + id + "/commands" : "",
      body: {
        ...form,
        command_id: crypto.randomUUID(),
        action: id ? "edit" : "create",
        expected_revision: version.current,
        confirmed,
      },
    };
    pending.current = attempt;
    setBusy(true);
    try {
      const receipt = await request<Receipt>(attempt.path, attempt.body);
      const saved = await request<Product>("/" + receipt.id);
      history.replaceState(null, "", href(receipt.id));
      if (pending.current !== attempt) {
        identify(receipt.id);
        version.current = receipt.revision;
        setCurrent(saved);
        return;
      }
      if (saved.revision !== receipt.revision) {
        conflict(true);
        identify(receipt.id);
        return;
      }
      open(saved);
    } catch (e) {
      fail((e as Error).message);
      if ((e as Error).message.includes("changed")) conflict(true);
    } finally {
      setBusy(false);
    }
  }
  useEffect(() => {
    if (!dirty || busy || error || changed || !form.note.trim() || locked)
      return;
    const t = setTimeout(() => void save(), 1100);
    return () => clearTimeout(t);
  }, [dirty, busy, error, changed, form, locked]);
  useEffect(() => {
    function warn(e: BeforeUnloadEvent) {
      if (!locked && (dirty || busy || editing || writing)) {
        e.preventDefault();
        e.returnValue = true;
      }
    }
    window.addEventListener("beforeunload", warn);
    return () => window.removeEventListener("beforeunload", warn);
  }, [dirty, busy, editing, writing, locked]);
  if (locked)
    return (
      <main>
        <h1>Workspace locked</h1>
        <p>
          Use a current operator session and check workspace access. Saved work
          stays private.
        </p>
        <a href="/products">Reconnect</a>
      </main>
    );
  if (!index || (here && !current))
    return <main role="status">Opening your private workspace…</main>;
  const ready = current && !dirty && !busy && !changed;
  const change = async (action: string, fields: object) => {
    if (!current || !ready || writing) throw Error();
    write(true);
    try {
      const receipt = await send<Receipt>(current, action, fields);
      const fresh = await request<Product>("/" + current.id);
      if (receipt.revision !== fresh.revision) {
        conflict(true);
        throw Error();
      }
      open(fresh);
    } catch (e) {
      if ((e as Error).message.includes("changed")) conflict(true);
      throw e;
    } finally {
      write(false);
    }
  };
  if (
    current?.creator ||
    (!current &&
      index.creator &&
      new URLSearchParams(location.search).has("create"))
  )
    return (
      <Creator
        trials={index.trials}
        key={current?.id + "-" + current?.revision}
        doc={current}
        save={change}
        disabled={writing || changed}
        changed={changed}
      />
    );
  const discovery = "/discovery" + (id ? href(id) : "");
  const activity = current?.activity;
  return (
    <>
      <header>
        <a href="/products" className="brand">
          <i aria-hidden />
          Factorium
        </a>
        <span>Product workspace</span>
        <span className="tag">
          {index.simulation ? "Simulation" : "Pilot"} · Operator
        </span>
        <a href="/">Pilot home</a>
      </header>
      <main>
        <aside>
          {index.creator && (
            <a className="new" href="/products?create">
              Create a product
            </a>
          )}
          <a className={index.creator ? "" : "new"} href="/products">
            ＋ New idea
          </a>
          <h2>Saved ideas</h2>
          {index.items.length === 0 && <p>No saved ideas yet</p>}
          {[...index.items]
            .sort((a, b) => b.saved.localeCompare(a.saved))
            .map((x) => (
              <a
                key={x.id}
                aria-current={x.id === id ? "page" : undefined}
                href={href(x.id)}
              >
                {new Date(x.saved).toLocaleDateString()} · v{x.revision}
                <small>{x.id.slice(0, 8)}</small>
              </a>
            ))}
          {index.engineering && <a href="/">Change an existing repository ↗</a>}
        </aside>
        <article>
          <div className="line">
            <strong>01 / Your idea</strong>
            <span role="status">
              {changed
                ? "Newer version available"
                : error
                  ? "Save failed"
                  : busy || writing
                    ? "Syncing…"
                    : dirty || editing
                      ? "Unsaved changes"
                      : current
                        ? "Saved · v" + current.revision
                        : "Private draft"}
            </span>
          </div>
          <h1>What would you like to make?</h1>
          {index.creator && ready && !current.expired && (
            <a href={"/products?create&from=" + current.id}>
              Review this note for a new product →
            </a>
          )}
          <p>
            Use fictional details only. This server saves your edits for 30 days
            after each save. Nothing goes to a model while you type.
          </p>
          {current?.expired ? (
            <p>
              Evidence expired. <a href={discovery}>Review in Discovery</a>
            </p>
          ) : (
            <>
              {editing && (
                <p role="status">
                  Save this section before editing another.{" "}
                  <button
                    disabled={writing}
                    onClick={() => {
                      begin("");
                      resetFields((k) => k + 1);
                    }}
                  >
                    Discard section edits
                  </button>
                </p>
              )}
              <fieldset disabled={!!editing || writing}>
                <label>
                  Idea
                  <textarea
                    aria-label="Idea"
                    rows={4}
                    value={form.note}
                    maxLength={4096}
                    onChange={(e) => edit({ note: e.target.value })}
                    placeholder="Describe the problem in your own words."
                  />
                </label>
                <label>
                  What should someone be able to do?
                  <textarea
                    rows={2}
                    value={form.goal}
                    maxLength={1000}
                    onChange={(e) => edit({ goal: e.target.value })}
                  />
                </label>
                <label>
                  What should stay out?
                  <textarea
                    rows={2}
                    value={form.excluded}
                    maxLength={800}
                    onChange={(e) => edit({ excluded: e.target.value })}
                  />
                </label>
                {current?.confirmed && (
                  <p>
                    Editing reopens the idea and retires the assessment and
                    review. Changes to the original note clear answers and
                    evidence.
                  </p>
                )}
                {error && <p role="alert">{error}</p>}
                {changed ? (
                  <p role="alert">
                    Your edits are still here.{" "}
                    <a href={href(id)} target="_blank" rel="noreferrer">
                      Compare saved version ↗
                    </a>{" "}
                    before reloading.
                  </p>
                ) : (
                  <>
                    <button
                      disabled={busy || !form.note.trim() || !dirty}
                      onClick={() => void save()}
                    >
                      {error ? "Retry save" : "Save now"}
                    </button>
                    {ready && !current.confirmed && (
                      <button
                        className="primary"
                        disabled={!form.goal.trim()}
                        onClick={() => void save(true)}
                      >
                        Confirm goal
                      </button>
                    )}
                  </>
                )}
              </fieldset>
              {!id && (
                <DiscoveryImport
                  copy={(goal) => edit({ note: goal })}
                  workspace
                />
              )}
              {index.trials && current && ready && !dirty && (
                <Trial
                  key={current.id + "-" + current.revision}
                  doc={current}
                  disabled={!!editing || writing || changed}
                />
              )}
              {current?.module_lab &&
                current.confirmed &&
                ready &&
                !editing &&
                !changed &&
                !writing && (
                  <ModulePreview
                    key={current.id + current.revision}
                    doc={current}
                    call={request}
                  />
                )}
              {current && (ready || editing || writing) && (
                <>
                  <section>
                    <h2>
                      02 /{" "}
                      {current.confirmed
                        ? "Review evidence"
                        : "Clarify your idea"}
                    </h2>
                    <p>
                      {current.confirmed
                        ? "Your goal is confirmed. Compare evidence and define a first release."
                        : "Continue manually or preview the exact words, model, routing reason and cost before requesting assistance."}
                    </p>
                    {!current.confirmed && (
                      <Conversation
                        key={
                          current.id + "-" + current.revision + "-" + resetKey
                        }
                        doc={current}
                        sessions={index.sessions}
                        save={change}
                        begin={begin}
                        editing={editing}
                        disabled={writing || changed}
                      />
                    )}
                    {current.confirmed && current.intent && (
                      <details>
                        <summary>Confirmed brief</summary>
                        {Object.entries(current.intent).map(([k, v]) => (
                          <p key={k}>
                            {k} · {v || "Unspecified"}
                          </p>
                        ))}
                      </details>
                    )}
                    <a className="primary" href={discovery}>
                      Open discovery ↗
                    </a>
                    <p>
                      Withdraw pending requests in Discovery. Your administrator
                      can stop dispatch in the pilot.
                    </p>
                  </section>
                  {current.confirmed && (
                    <fieldset
                      disabled={
                        writing ||
                        changed ||
                        ["definition", "design"].includes(editing)
                      }
                    >
                      <Evidence
                        editing={editing}
                        begin={begin}
                        stale={changed}
                        key={current.revision + "-" + resetKey}
                        doc={current}
                        sources={index.sources}
                        save={change}
                      />
                    </fieldset>
                  )}
                  {current.confirmed && (
                    <fieldset
                      disabled={
                        writing ||
                        changed ||
                        (!!editing && editing !== "definition")
                      }
                    >
                      <Definition
                        begin={() => begin("definition")}
                        stale={changed}
                        key={"definition-" + current.revision + "-" + resetKey}
                        doc={current}
                        save={change}
                      />
                    </fieldset>
                  )}
                  {current.definition && !changed && (
                    <fieldset disabled={writing || !!editing}>
                      <Architecture
                        key={current.revision + "-arch"}
                        doc={current}
                        save={change}
                      />
                    </fieldset>
                  )}
                  {current.architecture &&
                    current.definition &&
                    (!changed || editing === "design") && (
                      <fieldset
                        disabled={
                          writing ||
                          changed ||
                          (!!editing && editing !== "design")
                        }
                      >
                        <Design
                          key={current.revision + "-design-" + resetKey}
                          doc={current}
                          save={change}
                          enabled={index.build_review}
                          call={request}
                          stale={changed}
                          begin={() => begin("design")}
                        />
                      </fieldset>
                    )}
                </>
              )}
            </>
          )}
        </article>
        <aside>
          <h2>Project status</h2>
          <strong>
            {current?.review?.decision ||
              (ready && current.confirmed ? "Goal confirmed" : "Draft")}
          </strong>
          <p>{index.project}</p>
          <p>{activity?.requests ?? 0} / 8 discovery calls</p>
          <p>
            {((activity?.charged ?? 0) / 1e6).toFixed(6)} USD charged
            <br />
            {((activity?.held ?? 0) / 1e6).toFixed(6)} USD held
          </p>
          {activity?.nodes
            .filter((x) =>
              ["review", "queued", "sending", "uncertain"].includes(x.state),
            )
            .map((x) => (
              <p key={x.key}>
                {x.key} · {x.state} · {x.next}
              </p>
            ))}
          {current && !changed && (
            <>
              <button
                aria-expanded={advanced}
                onClick={() => inspect(!advanced)}
              >
                Inspect history
              </button>
              {advanced && <Inspector doc={current} />}
            </>
          )}
        </aside>
      </main>
    </>
  );
}
function Inspector({ doc }: { doc: Product }) {
  const [rows, setRows] = useState<Product[]>([]),
    [err, fail] = useState(false);
  useEffect(() => {
    fetch("/v1/discoveries", {
      method: "POST",
      headers: { "X-Factorium": "pilot", "Content-Type": "application/json" },
      body: JSON.stringify({
        action: "book",
        command: { op: "history", id: doc.id },
      }),
    })
      .then((r) => {
        if (!r.ok) throw Error();
        return r.json();
      })
      .then(setRows)
      .catch(() => fail(true));
  }, [doc]);
  return (
    <div>
      {err && <p>History unavailable</p>}
      {rows.map((r) => (
        <details key={r.revision}>
          <summary>Revision {r.revision}</summary>
          <p>{r.note}</p>
          {r.definition && (
            <details>
              <summary>Historical definition</summary>
              <pre>{JSON.stringify(r.definition.spec, null, 2)}</pre>
            </details>
          )}
          <p>{r.goal}</p>
          <p>{r.excluded}</p>
          <pre>{JSON.stringify(r.answers, null, 2)}</pre>
        </details>
      ))}
    </div>
  );
}
createRoot(document.getElementById("root")!).render(
  document.documentElement.dataset.demo === "local" ? (
    <LocalPreview />
  ) : new URLSearchParams(location.search).has("release-review") ? (
    <ReleaseReview
      call={request}
      id={new URLSearchParams(location.search).get("release-review")!}
    />
  ) : new URLSearchParams(location.search).has("engineering-review") ? (
    <EngineeringReview />
  ) : (
    <Workspace />
  ),
);
