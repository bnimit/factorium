import { SourceWork } from "./SourceWork";
import { Changes } from "./Changes";
import { useEffect, useState } from "react";
import type { Product, request } from "./Workspace";

const labels = {
  ready: "Ready to create a local project",
  queued: "Waiting for the local builder",
  building: "Building and checking the starter",
  created: "Project scaffold created",
  blocked: "Build blocked",
  cancelled: "Build cancelled",
};
type Status = {
  state: keyof typeof labels;
  run?: string;
  attempt?: number;
  deadline?: string;
  manifest?: { result: { tree: string } };
};

export function Build({ doc, call }: { doc: Product; call: typeof request }) {
  const [status, show] = useState<Status>();
  const [busy, lock] = useState(false);
  const [error, fail] = useState(false);
  const [version, refresh] = useState(0);
  const path = "/" + doc.id + "/build";
  const subject = doc.admission!.digest;
  useEffect(() => {
    let stopped = false;
    let timer: ReturnType<typeof setTimeout>;
    async function read() {
      try {
        const current = await call<Status>(path);
        if (stopped) return;
        show(current);
        fail(false);
        if (["building", "queued", "ready"].includes(current.state))
          timer = setTimeout(read, 2500);
      } catch {
        if (!stopped) {
          show(undefined);
          fail(true);
        }
      }
    }
    if (!busy) void read();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [path, busy, version, call]);
  const active = status?.state === "queued" || status?.state === "building";
  async function act() {
    lock(true);
    try {
      await call(path, {
        action: active ? "cancel" : "create_project",
        digest: subject,
        expected_revision: doc.revision,
        command_id: crypto.randomUUID(),
        run: status?.run,
      });
    } catch {
      fail(true);
    } finally {
      show(undefined);
      lock(false);
    }
  }
  return (
    <section>
      <h3>07 / Local project</h3>
      <p>
        The builder will use your approved screen labels, requirements and data
        rules to prepare a private browser starter. It runs two offline builds
        and a storage check. No provider charge or GitHub changes.
      </p>
      {error && (
        <p role="alert">
          Check access and the latest approval.{" "}
          <button onClick={() => refresh((v) => v + 1)}>Refresh status</button>
        </p>
      )}
      <p role="status">
        {status
          ? labels[status.state]
          : busy
            ? "Saving…"
            : !error
              ? "Checking build status…"
              : ""}
      </p>
      {status?.run && (
        <p>
          Run {status.run.slice(0, 8)} · Attempt {status.attempt} of 3 · $0
        </p>
      )}
      {active && status?.deadline && (
        <p>Deadline {new Date(status.deadline).toLocaleTimeString()}</p>
      )}
      {status?.state === "queued" && (
        <p>If the queue stalls, ask the operator to check the local builder.</p>
      )}
      {status?.manifest && (
        <>
          <p>
            Source tree {status.manifest.result.tree.slice(0, 12)} · Product
            features and independent verification are still pending.
          </p>
          <details>
            <summary>Build manifest</summary>
            <pre>{JSON.stringify(status.manifest, null, 2)}</pre>
          </details>
        </>
      )}
      {(active || status?.state === "ready") && (
        <button
          disabled={busy}
          className={active ? "" : "primary"}
          onClick={() => void act()}
        >
          {active ? "Cancel build" : "Create local project"}
        </button>
      )}
      {(status?.state === "blocked" || status?.state === "cancelled") && (
        <p>
          Check the local toolchain and cache with the operator. Save a revised
          design and request fresh approval to try again.
        </p>
      )}
      {status?.state === "created" && doc.source_trial && (
        <SourceWork key={subject + "-source"} doc={doc} call={call} />
      )}
      {status?.state === "created" && doc.definition?.spec.record && (
        <Changes key={subject} doc={doc} call={call} />
      )}
    </section>
  );
}
