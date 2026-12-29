import { useState, useEffect } from "react";
import type { request, Product } from "./Workspace";
type Info = {
  digest: string;
  tree: string;
  acceptance?: string;
  bytes: number;
  project: unknown;
  files: Record<string, string>;
  exported: boolean;
  delivery?: { account: string; live: boolean };
};
type Intent = {
  id: string;
  revision: number;
  state: string;
  subject: string;
  until: number;
  action: { kind: string };
  live: boolean;
};
type Packet = { manifest: Info; intent: Intent; archive: string };
export async function save(
  archive: string,
  info: Pick<Info, "bytes" | "digest" | "tree">,
) {
  const bytes = Uint8Array.from(atob(archive), (c) => c.charCodeAt(0));
  const digest = Array.from(
    new Uint8Array(await crypto.subtle.digest("SHA-256", bytes)),
  )
    .map((b) => b.toString(16).padStart(2, "0"))
    .join("");
  if (digest !== info.digest || bytes.length !== info.bytes)
    throw Error("The package changed. Refresh before downloading.");
  const link = document.createElement("a");
  link.href = URL.createObjectURL(
    new Blob([bytes], { type: "application/x-tar" }),
  );
  link.download = "product-" + info.tree.slice(0, 10) + ".tar";
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 3000);
}
function Details({ info }: { info: Info }) {
  return (
    <>
      <p>
        Source, tests, migration, lockfile, private-use license and operating
        guides · {Math.ceil(info.bytes / 1024)} KB
      </p>
      <small>Archive SHA-256</small>
      <code>{info.digest}</code>
      {info.acceptance && (
        <>
          <p>
            Save the acceptance pin separately. It identifies the independent
            check, accepted source and built files.
          </p>
          <code style={{ overflowWrap: "anywhere" }}>{info.acceptance}</code>
          <p>
            Use both values with verify_product.py before unpacking. The app
            runs offline after setup. GitHub delivery is disabled for this
            trial.
          </p>
        </>
      )}
      <details>
        <summary>Included product settings and file digests</summary>
        <pre>
          {JSON.stringify(
            { project: info.project, files: info.files },
            null,
            2,
          )}
        </pre>
      </details>
    </>
  );
}
type Props = { call: typeof request };
export function Handoff({
  doc,
  call,
  accepted,
}: Props & { doc: Product; accepted?: string }) {
  const [info, set] = useState<Info>(),
    [error, fail] = useState(""),
    [busy, lock] = useState(false),
    [ok, agree] = useState(false);
  const path = "/" + doc.id + "/export";
  useEffect(() => {
    let closed = false;
    set(undefined);
    agree(false);
    call<Info>(path)
      .then((x) => {
        if (closed) return;
        if (accepted !== x.acceptance) throw Error();
        set(x);
      })
      .catch(() => {
        if (!closed) fail("Check the current approval and product details.");
      });
    return () => {
      closed = true;
    };
  }, [call, path, accepted]);
  async function download() {
    if (!info) return;
    lock(true);
    fail("");
    try {
      const data = await call<{ archive: string }>(path, {
        command_id: crypto.randomUUID(),
        expected_revision: doc.revision,
        consent: true,
        action: "download",
        digest: info.digest,
      });
      await save(data.archive, info);
      set({ ...info, exported: true });
    } catch (e) {
      fail(String(e));
    } finally {
      lock(false);
    }
  }
  return (
    <section>
      <h3>10 / Portable product</h3>
      {error && <p role="alert">{error}</p>}
      {info && (
        <>
          <Details info={info} />
          <p>
            Review the settings before sharing. Preview data stays separate.
            Keep the archive digest to verify your download. Copies cannot be
            recalled.
          </p>
          <label>
            <input
              type="checkbox"
              checked={ok}
              onChange={(e) => agree(e.target.checked)}
            />
            I checked the contents and have permission to export them.
          </label>
          <button
            className="primary"
            disabled={!ok || busy}
            onClick={() => void download()}
          >
            Download product
          </button>
          {info.exported && info.delivery && (
            <Delivery call={call} doc={doc} info={info} />
          )}
        </>
      )}
    </section>
  );
}
function Delivery({ call, doc, info }: Props & { doc: Product; info: Info }) {
  const path = "/" + doc.id + "/delivery";
  const [kind, pick] = useState(""),
    [data, set] = useState<{ current?: Intent; history?: Intent[] }>(),
    [message, report] = useState(""),
    [busy, lock] = useState(false);
  const target = info.delivery!;
  useEffect(() => {
    let done = false,
      timer: ReturnType<typeof setTimeout>;
    async function read() {
      try {
        const status = await call<typeof data>(path);
        if (done) return;
        set(status);
        if (
          status?.current &&
          (["sending", "uncertain"].includes(status.current.state) ||
            (["pending", "granted"].includes(status.current.state) &&
              status.current.until * 1000 > Date.now()))
        )
          timer = setTimeout(read, 4000);
      } catch {
        if (!done)
          report(
            "Delivery status unavailable. Your archive is still available.",
          );
      }
    }
    if (!busy) void read();
    return () => {
      done = true;
      clearTimeout(timer);
    };
  }, [call, path, busy]);
  const current = data?.current;
  const state =
    current &&
    ["pending", "granted"].includes(current.state) &&
    current.until * 1000 <= Date.now()
      ? "expired"
      : current?.state;
  const awaiting =
    state && ["pending", "granted", "sending", "uncertain"].includes(state);
  return (
    <details>
      <summary>
        Optional GitHub delivery ·{" "}
        {target.live ? "Live destination" : "Local test forge"}
      </summary>
      {message && <p role="status">{message}</p>}
      {current && (
        <>
          <p>
            Latest request · {current.action.kind} · {state}
          </p>
          <p>Maintainer review path</p>
          <code>/products?release-review={doc.id}</code>
          <details>
            <summary>Requests and receipts</summary>
            <pre>{JSON.stringify(data, null, 2)}</pre>
          </details>
        </>
      )}
      <form
        onSubmit={async (e) => {
          e.preventDefault();
          const fields = Object.fromEntries(new FormData(e.currentTarget));
          lock(true);
          report("");
          try {
            await call(path, {
              action: "request",
              command_id: crypto.randomUUID(),
              expected_revision: doc.revision,
              digest: info.digest,
              consent: true,
              target: {
                kind,
                ...fields,
                repository: fields.repository
                  ? Number(fields.repository)
                  : undefined,
              },
            });
            report("Sent for independent review.");
            pick("");
          } catch (e) {
            report(String(e));
          } finally {
            lock(false);
          }
        }}
      >
        {state === "uncertain" && (
          <p role="alert">
            A write may have succeeded. Ask the maintainer to check the remote
            result before any further action.
          </p>
        )}
        <fieldset disabled={busy || !!awaiting || !data}>
          <label>
            Destination account
            <select name="account" required defaultValue="">
              <option disabled value="">
                Choose an organization
              </option>
              <option>{target.account}</option>
            </select>
          </label>
          <label>
            Repository name
            <input required name="name" maxLength={100} />
          </label>
          <label>
            Visibility
            <select name="visibility">
              <option value="private">Private</option>
            </select>
          </label>
          <label>
            One action
            <select
              value={kind}
              required
              onChange={(e) => pick(e.target.value)}
            >
              <option value="">Choose an action</option>
              <option value="create">Create empty repository</option>
              <option value="initial">Initial push to empty repository</option>
              <option value="branch">Create new branch</option>
              <option value="draft">Open draft pull request</option>
            </select>
          </label>
          {kind && kind !== "create" && (
            <>
              <label>
                Repository ID
                <input name="repository" type="number" min="1" required />
              </label>
              <label>
                New or draft branch
                <input name="branch" required />
              </label>
            </>
          )}
          {(kind === "branch" || kind === "draft") && (
            <>
              <label>
                Default branch
                <input required name="base" />
              </label>
              <label>
                Base commit SHA
                <input required name="revision" pattern="[0-9a-f]{40}" />
              </label>
            </>
          )}
          {kind === "draft" && (
            <label>
              Head commit SHA
              <input name="head" required pattern="[0-9a-f]{40}" />
            </label>
          )}
          <p>
            Each action needs a separate maintainer approval. A new branch
            contains the full exported package. Existing branches stay
            unchanged.
          </p>
          <button>Request this action</button>
        </fieldset>
      </form>
    </details>
  );
}
export function ReleaseReview({ call, id }: Props & { id: string }) {
  const [packet, show] = useState<Packet>(),
    [message, report] = useState(""),
    [busy, lock] = useState(false);
  const [inspected, mark] = useState(""),
    [decided, finish] = useState(false);
  const path = "/" + id + "/release-review";
  useEffect(() => {
    if (decided || !/^[0-9a-f-]{36}$/.test(id)) return;
    let done = false,
      subject = "";
    const clear = () => {
      done = true;
      show(undefined);
    };
    window.addEventListener("pagehide", clear);
    const timer = setInterval(() => {
      if (!done) void load();
    }, 15000);
    async function load() {
      try {
        const packet = await call<Packet>(path);
        if (done) return;
        if (subject && packet.intent.subject !== subject) {
          clear();
          report("The request changed. Reload and inspect the new package.");
          return;
        }
        subject = packet.intent.subject;
        show(packet);
      } catch {
        if (done) return;
        clear();
        report("No current release review is available.");
      }
    }
    void load();
    return () => {
      done = true;
      clearInterval(timer);
      window.removeEventListener("pagehide", clear);
    };
  }, [path, id, call, decided]);
  async function decide(action: string) {
    if (!packet) return;
    lock(true);
    try {
      await call(path, {
        command_id: crypto.randomUUID(),
        expected_revision: packet.intent.revision,
        subject: packet.intent.subject,
        consent: true,
        action,
      });
      finish(true);
      show(undefined);
      report("Decision recorded.");
    } catch (e) {
      report(String(e));
    } finally {
      lock(false);
    }
  }
  return (
    <main className="engineering">
      <h1>Delivery review</h1>
      {message && <p role="status">{message}</p>}
      {packet && (
        <fieldset disabled={busy}>
          <h2>
            {packet.intent.live ? "Live GitHub action" : "Local test forge"}
          </h2>
          <pre>{JSON.stringify(packet.intent, null, 2)}</pre>
          <Details info={packet.manifest} />
          <button
            onClick={() =>
              void save(packet.archive, packet.manifest)
                .then(() => mark(packet.intent.subject))
                .catch((e) => report(String(e)))
            }
          >
            Inspect package
          </button>
          <button
            className="primary"
            disabled={inspected !== packet.intent.subject}
            onClick={() => void decide("grant")}
          >
            Approve this exact action
          </button>
          <button onClick={() => void decide("decline")}>Decline</button>
        </fieldset>
      )}
    </main>
  );
}

type CreatorPackage = Pick<Info, "digest" | "tree" | "bytes" | "files"> & {
  independent: "pending" | "attested";
  statement: string;
  acceptance: string;
  key: string;
  version: string;
};

export function CreatorHandoff({
  call,
  doc,
  version,
}: Props & { doc: Product; version: string }) {
  const [info, set] = useState<CreatorPackage>(),
    [source, consent] = useState(false),
    [data, include] = useState(false),
    [busy, lock] = useState(false),
    [error, fail] = useState("");
  const path = "/" + doc.id + "/creator-export";
  async function act(action: "inspect" | "download" | "backup") {
    lock(true);
    fail("");
    try {
      if (action === "inspect") {
        const result = await call<CreatorPackage>(path);
        if (result.version !== version)
          throw Error("The preview changed. Check the current version.");
        set(result);
        return;
      }
      if (!info || info.version !== version) return;
      const payload = {
        action,
        consent: action === "download" ? source : data,
        digest: info.digest,
        version,
        expected_revision: doc.revision,
        command_id: crypto.randomUUID(),
      };
      if (action === "download") {
        const result = await call<{ archive: string }>(path, payload);
        await save(result.archive, info);
        consent(false);
      } else {
        const record = await call<{
          schema: string;
          value: string;
          revision: number;
        }>(path, payload);
        const link = document.createElement("a");
        link.href = URL.createObjectURL(
          new Blob([JSON.stringify(record)], { type: "application/json" }),
        );
        link.download = "private-count.json";
        link.click();
        setTimeout(() => URL.revokeObjectURL(link.href), 3000);
        include(false);
      }
    } catch (e) {
      fail((e as Error).message);
    } finally {
      lock(false);
    }
  }
  return (
    <fieldset disabled={busy} className="creator-handoff">
      <legend>Take your app with you</legend>
      <p>This local version has no publishing or repository access.</p>
      {error && <p role="alert">{error}</p>}
      {!info ? (
        <button onClick={() => void act("inspect")}>
          Review signed package
        </button>
      ) : (
        <>
          <p>
            {info.independent === "attested"
              ? "Independent reproduction attested by the operator and host."
              : "Independent reproduction pending."}
          </p>
          <details>
            <summary>Reproduction statement</summary>
            <code>{info.statement}</code>
          </details>
          <p>
            Source, tests, offline launcher, locked dependencies and guides ·{" "}
            {Math.ceil(info.bytes / 1024)} KB. Keep these details separately.
            Obtain the trusted public key from your operator.
          </p>
          <p>
            Archive SHA-256
            <br />
            <code>{info.digest}</code>
          </p>
          <p>
            Acceptance pin
            <br />
            <code>{info.acceptance}</code>
          </p>
          <p>
            Signing key fingerprint
            <br />
            <code>{info.key}</code>
          </p>
          <details>
            <summary>Files and checksums</summary>
            {Object.entries(info.files).map(([name, hash]) => (
              <p key={name}>
                {name}
                <br />
                <code>{hash}</code>
              </p>
            ))}
          </details>
          <p>
            Verify with verify_product.py before extracting. Follow README.md on
            an isolated machine. Downloaded files cannot be recalled.
          </p>
          <label>
            <input
              type="checkbox"
              checked={source}
              onChange={(e) => consent(e.target.checked)}
            />{" "}
            Download the accepted code without saved data
          </label>
          <button disabled={!source} onClick={() => void act("download")}>
            Download signed app
          </button>
          <p>
            Optional backup · plain text. Keep this file private. Restore by
            entering the saved count in a new profile.
          </p>
          <label>
            <input
              type="checkbox"
              checked={data}
              onChange={(e) => include(e.target.checked)}
            />{" "}
            Save a separate copy of my current count
          </label>
          <button disabled={!data} onClick={() => void act("backup")}>
            Download count
          </button>
        </>
      )}
    </fieldset>
  );
}

export type TrialPackage = {
  digest: string;
  tree: string;
  receipt: string;
  bytes: number;
  independent: string;
  statement: string;
  key: string;
};
export function TrialHandoff({
  info,
  work,
  path,
  act,
}: {
  info: TrialPackage;
  work: import("./WorkPlan").TrialWork;
  path: string;
  act: import("./Evidence").TrialAction;
}) {
  const [error, fail] = useState(false);
  async function download() {
    try {
      const { request } = await import("./Workspace");
      const data = await request<{ archive: string }>(path + "/package");
      await save(data.archive, info);
      fail(false);
    } catch {
      fail(true);
    }
  }
  function replay() {
    const blob = new Blob([JSON.stringify([work.previous, work.accepted])], {
      type: "application/json",
    });
    const link = document.createElement("a");
    link.href = URL.createObjectURL(blob);
    link.download = "private-replay.json";
    link.click();
    setTimeout(() => URL.revokeObjectURL(link.href), 3000);
  }
  return (
    <section className="trial-source">
      <h3>Private handoff</h3>
      <strong>
        {work.receipts.length === 15 && info.independent === "attested"
          ? "Reproduced · Offline exercise"
          : "Independent reproduction pending"}
      </strong>
      <p>
        Accepted source, public tests, dependency lock, licences and guide.
        Review before sharing. No publication or deployment.
      </p>
      <details>
        <summary>Verification details</summary>
        <p>Archive · {info.digest}</p>
        <p>Source · {info.tree}</p>
        <p>Acceptance · {info.receipt}</p>
        <p>Signing key · {info.key}</p>
      </details>
      {!work.delivery ? (
        <button
          onClick={() =>
            act("export_version", { digest: info.digest, consent: true })
          }
        >
          Approve private source export
        </button>
      ) : (
        <>
          <button onClick={download}>Download signed archive</button>
          {error && (
            <p role="alert">
              Download failed. Refresh and verify the accepted version.
            </p>
          )}
          <p>
            Optional replay includes both versions’ fictional inputs and
            results. Keep it separate and private.
          </p>
          {!work.replay_consent ? (
            <button
              onClick={() =>
                act("share_replay", { snapshot: info.receipt, consent: true })
              }
            >
              Allow separate data export
            </button>
          ) : (
            <button onClick={replay}>Download private replay</button>
          )}
          {info.independent === "attested" &&
            work.receipts.length === 14 &&
            work.replay_consent && (
              <button
                onClick={() =>
                  act("confirm_reproduction", {
                    digest: info.digest,
                    statement: info.statement,
                  })
                }
              >
                Record offline reproduction
              </button>
            )}
        </>
      )}
    </section>
  );
}
