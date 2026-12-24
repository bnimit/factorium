import { useEffect, useState, type ReactNode } from "react";
import { useProductStream } from "../live";
import { Handoff } from "./Handoff";
import { Health, Flow } from "./Health";
import type { View } from "./Changes";
import type { Product, request } from "./Workspace";
type Item = { id: string; raw: string; date: string; category?: string };
export type Snapshot = {
  version: string;
  revision: number;
  lease?: string;
  until?: number;
  tree: string;
  state: string;
  started: string;
  finished: string;
  accepted: boolean;
  exported: boolean;
  delivery: string | null;
  live: boolean | null;
  draft: boolean;
  deadline: number | null;
  can_undo: boolean;
  decision?: { action: string };
  screen?: {
    image: string;
    items: Item[];
    visible: string[];
    message: string;
    summary: string;
  };
  delta?: {
    category: boolean;
    requirement: string;
    screen: string;
    files: string[];
    tests: string[];
    migration: string;
    digest: string;
  };
  roles: { name: string; team: string; id: string }[];
  steps: {
    agent?: string;
    gate?: string;
    checkpoint?: string;
    owner?: string;
    after: string[];
  }[];
  events: { actor: string; action: string; at: number }[];
};
type Props = {
  children: ReactNode;
  doc: Product;
  call: typeof request;
  review: View;
};
export function Preview(props: Props) {
  return props.review.preview && props.review.verdict?.state === "pass" ? (
    <Session {...props} />
  ) : (
    <>{props.children}</>
  );
}
function Session({ children, call, doc, review }: Props) {
  const [tab, select] = useState("Changes");
  const path = "/" + doc.id + "/preview";
  const { data: v, failed, refresh } = useProductStream<Snapshot>(path, call);
  const [busy, lock] = useState(false),
    [message, report] = useState(""),
    [note, say] = useState("");
  const [raw, edit] = useState(""),
    [date, day] = useState(new Date().toISOString().slice(0, 10)),
    [month, monthOf] = useState(date.slice(0, 7)),
    [category, tag] = useState(""),
    [item, choose] = useState<string>();
  const record = doc.definition!.spec.record!;
  const act = async (action: string, fields: object = {}) => {
    if (!v || busy) return;
    lock(true);
    report("");
    try {
      const result = await call(
        action === "apply_change" ? "/" + doc.id + "/commands" : path,
        {
          action,
          command_id: crypto.randomUUID(),
          expected_revision: v.revision,
          version: v.version,
          lease: v.lease,
          consent: true,
          ...fields,
        },
      );
      if (action === "backup") {
        const link = document.createElement("a");
        link.href = URL.createObjectURL(
          new Blob([JSON.stringify(result)], { type: "application/json" }),
        );
        link.download = "private-records.json";
        link.click();
        setTimeout(() => URL.revokeObjectURL(link.href), 2000);
      }
      if (action === "apply_change") {
        location.assign("?product=" + doc.id);
        return;
      }
      if (["stop", "save", "remove", "rotate"].includes(action)) {
        edit("");
        choose(undefined);
        tag("");
      }
    } catch (e) {
      report(e instanceof Error ? e.message : "Refresh and try again.");
    } finally {
      refresh();
      lock(false);
    }
  };
  if (!v)
    return (
      <p role="status">
        {failed
          ? "Preview unavailable. Reconnecting…"
          : "Checking verified version…"}
      </p>
    );
  const live = v.state === "running",
    delta = v.delta,
    screen = v.screen;
  return (
    <div className="product-session">
      <div className="line">
        <b>
          Verified · v{v.revision} · {v.tree.slice(0, 10)}
        </b>
        <span role="status">
          {v.state} {v.accepted ? "· Accepted" : v.decision ? "· Rejected" : ""}
        </span>
      </div>
      <nav aria-label="Product views">
        {[
          "Conversation",
          "Preview",
          "Orchestration",
          "Changes",
          "Health",
          ...(v.accepted ? ["Export"] : []),
        ].map((t) => (
          <button key={t} aria-pressed={t === tab} onClick={() => select(t)}>
            {t}
          </button>
        ))}
      </nav>
      {v.until && (
        <div>
          <p>
            Expires at {new Date(v.until * 1000).toLocaleTimeString()}. Stop or
            expiry erases preview data. Download a backup first.
          </p>
          <button disabled={busy} onClick={() => void act("stop")}>
            Stop preview
          </button>
          {["paused", "blocked"].includes(v.state) ? (
            <button disabled={busy} onClick={() => void act("resume")}>
              Resume preview
            </button>
          ) : (
            <button disabled={busy} onClick={() => void act("pause")}>
              Pause preview
            </button>
          )}
          {live && (
            <button disabled={busy} onClick={() => void act("rotate")}>
              Renew lease
            </button>
          )}
        </div>
      )}
      {message && <p role="alert">{message}</p>}
      {tab === "Changes" && children}
      {tab === "Export" && v.accepted && <Handoff doc={doc} call={call} />}
      {tab === "Health" && <Health v={v} review={review} />}
      {tab === "Orchestration" && <Flow v={v} />}
      {tab === "Conversation" && (
        <fieldset disabled={busy}>
          <label>
            What should change?
            <input
              value={note}
              placeholder={
                record.category
                  ? "Remove category filter"
                  : "Add a category filter"
              }
              maxLength={120}
              onChange={(e) => say(e.target.value)}
            />
          </label>
          <p>
            Local suggestions support adding or removing a category filter.
            Other changes need a revised definition.
          </p>
          <button onClick={() => void act("propose", { note })}>
            Propose change
          </button>
          {delta && (
            <>
              <h4>{delta.category ? "Add" : "Remove"} category filter · $0</h4>
              <p>
                {delta.requirement} · {delta.screen}
              </p>
              <p>{delta.files.join(", ")}</p>
              <p>{delta.tests.join(" · ")}</p>
              <p>
                {delta.migration}. Back up data and stop the preview first. This
                creates a linked revision requiring new definition, design,
                engineering and build approvals.
              </p>
              <button
                disabled={!!v.lease}
                onClick={() =>
                  void act("apply_change", { digest: delta.digest })
                }
              >
                Start revised definition
              </button>
              <button onClick={() => void act("dismiss")}>Undo proposal</button>
            </>
          )}
        </fieldset>
      )}
      {tab === "Preview" && (
        <fieldset disabled={busy}>
          <p>
            Isolated Chromium · fictional records only · $0. Each action runs in
            a disposable browser. The owner and the local evaluation service can
            access these records.
          </p>
          {!v.lease && (
            <button className="primary" onClick={() => void act("open")}>
              Start private preview
            </button>
          )}
          {v.state === "rendering" && (
            <p role="status">
              Running the app offline. Waiting for the preview worker…
            </p>
          )}
          {v.state === "blocked" && (
            <p role="alert">
              Rendering failed. Check the worker before resuming.
            </p>
          )}
          {screen && live && (
            <>
              <img
                alt="Current app screen in the isolated browser"
                src={"data:image/jpeg;base64," + screen.image}
              />
              <p role="status">
                {screen.message} · {screen.summary}
              </p>
              <label>
                Entry
                <input
                  value={raw}
                  maxLength={500}
                  onChange={(e) => edit(e.target.value)}
                />
              </label>
              {record.kind === "decimal" && (
                <>
                  <label>
                    Entry date
                    <input
                      type="date"
                      value={date}
                      onChange={(e) => day(e.target.value)}
                    />
                  </label>
                  <label>
                    Summary month
                    <input
                      type="month"
                      value={month}
                      onChange={(e) => monthOf(e.target.value)}
                    />
                  </label>
                </>
              )}
              {record.category && (
                <label>
                  Category
                  <input
                    maxLength={32}
                    value={category}
                    onChange={(e) => tag(e.target.value)}
                  />
                </label>
              )}
              <button
                disabled={!raw.trim()}
                onClick={() =>
                  void act("save", { raw, date, month, category, item })
                }
              >
                {item ? "Update entry" : "Save entry"}
              </button>
              {(record.category || record.kind === "decimal") && (
                <button onClick={() => void act("filter", { category, month })}>
                  Apply filter
                </button>
              )}
              {screen.visible.map((line, i) => (
                <p key={i}>{line}</p>
              ))}
              <details>
                <summary>
                  Manage all entries ({screen.items.length} of 20)
                </summary>
                {screen.items.map((r) => (
                  <div key={r.id}>
                    {r.raw}{" "}
                    <button
                      onClick={() => {
                        edit(r.raw);
                        choose(r.id);
                        day(r.date);
                        tag(r.category || "");
                      }}
                    >
                      Edit
                    </button>
                    <button onClick={() => void act("remove", { item: r.id })}>
                      Delete
                    </button>
                  </div>
                ))}
              </details>
              {v.can_undo && (
                <button onClick={() => void act("undo")}>
                  Restore previous data
                </button>
              )}
              <button onClick={() => void act("backup")}>
                Download encrypted backup
              </button>
              {!screen.items.length && (
                <label>
                  Restore a backup for this product
                  <input
                    type="file"
                    accept=".json"
                    onChange={async (e) => {
                      try {
                        const f = e.target.files?.[0];
                        if (!f || f.size > 64000) throw Error();
                        await act("restore", {
                          backup: JSON.parse(await f.text()),
                        });
                      } catch {
                        report("Choose a valid private record backup.");
                      }
                    }}
                  />
                </label>
              )}
              {!v.decision && (
                <div>
                  <p>
                    Review the exact version before deciding. The decision is
                    final for this tree.
                  </p>
                  <button
                    className="primary"
                    onClick={() => void act("accept", { tree: v.tree })}
                  >
                    Accept this version
                  </button>
                  <button onClick={() => void act("reject", { tree: v.tree })}>
                    Reject this version
                  </button>
                </div>
              )}
            </>
          )}
        </fieldset>
      )}
    </div>
  );
}

type ModuleState = {
  state: string;
  revision: number;
  digest: string;
  fence: string;
  base: string;
  screen?: { title: string; body: string; actions: string[] };
  job?: { deadline: number };
  results?: { interact?: { ok: boolean } };
};

// The pilot renders plain labels and status text. Executable bytes only go
// to the isolated worker or an explicit application/json download.
export function ModulePreview({
  doc,
  call,
}: {
  doc: Product;
  call: typeof request;
}) {
  const path = "/" + doc.id + "/lab";
  const [snapshot, set] = useState<ModuleState>();
  const [error, report] = useState("");
  const [busy, lock] = useState(false);
  const [epoch, refresh] = useState(0);
  useEffect(() => {
    let disposed = false,
      timer: ReturnType<typeof setTimeout>;
    if (busy) return;
    async function sync() {
      try {
        const v = await call<ModuleState>(path + "?screen");
        if (disposed) return;
        if (v.revision !== doc.revision || v.state !== "sealed") {
          set(undefined);
          return;
        }
        set(v);
        timer = setTimeout(sync, v.job ? 700 : 5000);
      } catch {
        if (!disposed) {
          set(undefined);
          report("Preview unavailable. Refresh the workspace.");
        }
      }
    }
    void sync();
    return () => {
      disposed = true;
      clearTimeout(timer);
    };
  }, [path, doc.revision, call, epoch, busy]);
  async function act(action: string, button?: number) {
    if (busy || !snapshot) return;
    lock(true);
    report("");
    try {
      const data = await call<object>(path, {
        command_id: crypto.randomUUID(),
        base: snapshot.base,
        fence: snapshot.fence,
        action,
        button,
      });
      if (action === "download") {
        const url = URL.createObjectURL(
          new Blob([JSON.stringify(data)], { type: "application/json" }),
        );
        const a = document.createElement("a");
        a.download = "module.json";
        a.href = url;
        a.click();
        setTimeout(() => URL.revokeObjectURL(url), 5000);
      }
      set(await call<ModuleState>(path + "?screen"));
    } catch {
      report(
        "Action unavailable. Check the current revision and worker status.",
      );
    } finally {
      lock(false);
      refresh((n) => n + 1);
    }
  }
  if (!snapshot?.screen || snapshot.state !== "sealed")
    return error ? <p role="alert">{error}</p> : null;
  const pending = !!snapshot.job;
  const expired = !!snapshot.job && snapshot.job.deadline * 1000 <= Date.now();
  return (
    <section className="module-preview" aria-label="Offline module preview">
      <small>Offline preview · Simulated model · Verified build</small>
      <h2>{snapshot.screen.title}</h2>
      <output aria-live="polite">{snapshot.screen.body}</output>
      <div>
        {snapshot.screen.actions.map((name, i) => (
          <button
            type="button"
            key={i}
            disabled={busy || pending}
            onClick={() => act("interact", i)}
          >
            {name}
          </button>
        ))}
      </div>
      {expired ? (
        <button type="button" disabled={busy} onClick={() => act("recover")}>
          Clear expired request
        </button>
      ) : pending ? (
        <p role="status">Waiting for the isolated browser worker…</p>
      ) : snapshot.results?.interact?.ok === false ? (
        <p role="alert">The action failed. Your saved state is unchanged.</p>
      ) : null}
      {error && <p role="alert">{error}</p>}
      <details>
        <summary>Source and verification</summary>
        <p>
          Save this SHA-256 receipt separately. This bundle contains the
          application source without your saved data.
        </p>
        <code>{snapshot.digest}</code>
        <button
          type="button"
          disabled={busy || pending}
          onClick={() => act("download")}
        >
          Download module
        </button>
      </details>
    </section>
  );
}
