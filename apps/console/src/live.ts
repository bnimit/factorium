import { useEffect, useState } from "react";
export const run = new URLSearchParams(location.search).get("run");
export const url =
  "/v1/projects/visualizer-import-pilot/runs/" + encodeURIComponent(run ?? "");
export type View = {
  brief?: import("./factory").Brief;
  gate?: string;
  packet?: unknown;
  reviews?: {
    actor: string;
    action: string;
    gate: string;
    reason: string;
    created: string;
    subject: string;
  }[];
  id: string;
  role: string;
  plan?: {
    profile: string;
    roles: string[];
    digest: string;
    termination: string;
    omitted: Record<string, string>;
  };
  contexts?: { role: string; input: number; cap: number; id: string }[];
  checks?: { producer: string; verdict: string; check: string }[];
  policy?: { revision: number };
  skill?: { revision: number };
  failures?: { candidate: number; trace: string; owner: string }[];
  reports?: { role: string; summary: string; payload: unknown }[];
  manifest?: {
    verdict: string;
    digest: string;
    patch: string;
    log: string;
    egress: string;
    files: { path: string; sha256: string; bytes: number }[];
  };
  discovery?: {
    role: string;
    status: string;
    summary: string;
    owner?: string;
    citations: { id: string; text: string; digest: string }[];
  }[];
  cost: { settled: number; reserved: number; cap: number };
  pins: Record<string, number>;
  reason: string;
  owner: string;
  acted_by?: string;
  eligible: boolean;
  open: boolean;
  control: string;
  generation: number;
  version: number;
  expires?: string;
  seq: number;
  changed: string;
  fresh: boolean;
  phase: string;
  subject?: string;
  documents?: string;
  receipt?: { id: string; subject: string };
  budget_usd_micros?: number;
  documentation_impact?: string;
  events: {
    kind: string;
    detail: string;
    actor: string;
    seq: number;
    run: string;
  }[];
  patches?: { role: string; check: string; file: string }[];
};

export function useLive() {
  const [view, setView] = useState<View>();
  const [connection, setConnection] = useState("Loading");
  useEffect(() => {
    if (run === null) return;
    let source: EventSource | undefined,
      stopped = false,
      retry: number | undefined,
      contact = Date.now(),
      last = 0;
    function deny() {
      stopped = true;
      source?.close();
      setView(undefined);
      setConnection("Access denied. Sign in again.");
    }
    function freeze() {
      if (stopped) return;
      source?.close();
      setConnection("Frozen");
      if (retry === undefined) retry = window.setTimeout(connect, 1200);
    }
    async function connect() {
      retry = undefined;
      contact = Date.now();
      try {
        if (location.hash.length > 1) {
          const assertion = location.hash.slice(1);
          history.replaceState(null, "", location.pathname + location.search);
          const login = await fetch("/v1/session", {
            method: "POST",
            headers: {
              "Content-Type": "application/json",
              "X-Factorium": "local",
            },
            body: JSON.stringify({ assertion }),
          });
          if (!login.ok) return deny();
        }
        const response = await fetch(url, { cache: "no-store" });
        if ([401, 403, 404].includes(response.status)) return deny();
        if (!response.ok) throw Error();
        const next: View = await response.json();
        if (stopped) return;
        if (!valid(next) || next.seq < last) throw Error();
        setView(next);
        let cursor = (last = next.seq);
        source = new EventSource(url + "/events?after=" + cursor);
        source.onmessage = (event) => {
          try {
            const e = JSON.parse(event.data);
            if (
              e.run !== run ||
              e.seq !== cursor + 1 ||
              Number(event.lastEventId) !== e.seq ||
              !known.has(e.kind)
            )
              return freeze();
            cursor = e.seq;
          } catch {
            freeze();
          }
        };
        source.addEventListener("sync", (event) => {
          try {
            const v: View = JSON.parse(event.data);
            if (!valid(v) || cursor !== v.seq) return freeze();
            contact = Date.now();
            last = cursor;
            setView(v);
            setConnection(v.fresh ? "Live" : "Frozen");
          } catch {
            freeze();
          }
        });
        source.addEventListener("revoked", deny);
        source.onerror = freeze;
      } catch {
        freeze();
      }
    }
    const signIn = () => {
      if (location.hash.length > 100) location.reload();
    };
    window.addEventListener("hashchange", signIn);
    window.addEventListener("offline", freeze);
    void connect();
    const timer = setInterval(() => {
      if (Date.now() - contact > 30000) freeze();
    }, 1000);
    return () => {
      stopped = true;
      window.removeEventListener("hashchange", signIn);
      window.removeEventListener("offline", freeze);
      clearInterval(timer);
      clearTimeout(retry);
      source?.close();
    };
  }, []);
  return { view, connection };
}
const known = new Set([
  "admitted",
  "discovery",
  "assignment",
  "verification",
  "building",
  "checked",
  "missing_check",
  "activity_failed",
  "blocked",
  "waiting",
  "recording",
  "completed",
  "denied",
  "cancelled",
]);
function valid(v: View) {
  return (
    v.id === run &&
    v.seq === v.events.length &&
    v.events.every(
      (e, i) => e.seq === i + 1 && e.run === run && known.has(e.kind),
    )
  );
}

// Reconnect by replacing the entire authorized snapshot. A late read cannot
// reinstate a stopped lease or overwrite a newer selection.
export function useProductStream<T extends { version: string; until?: number }>(
  path: string,
  call: typeof import("./products/Workspace").request,
) {
  const [data, set] = useState<T>(),
    [tick, update] = useState(0),
    [failed, fail] = useState(false);
  useEffect(() => {
    let closed = false,
      timer: ReturnType<typeof setTimeout>;
    async function read() {
      try {
        const value = await call<T>(path);
        if (closed) return;
        set((old) => (old?.version === value.version ? old : value));
        fail(false);
      } catch {
        if (closed) return;
        set(undefined);
        fail(true);
      }
      timer = setTimeout(read, 2000);
    }
    void read();
    return () => {
      closed = true;
      clearTimeout(timer);
    };
  }, [path, tick, call]);
  useEffect(() => {
    if (!data?.until) return;
    const timer = setTimeout(
      () => {
        set(undefined);
        update((n) => n + 1);
      },
      Math.max(0, data.until * 1000 - Date.now()),
    );
    return () => clearTimeout(timer);
  }, [data]);
  return { data, failed, refresh: () => update((n) => n + 1) };
}

type Frame = {
  seq: number;
  role: string;
  at: number;
  status: string;
  task?: string;
};
type Cursor = {
  creator?: boolean;
  id: string;
  revision: number;
  cursor: number;
  reset: boolean;
  events: Frame[];
  preview: { until?: number };
};

// Snapshots are authoritative. Only append a contiguous suffix. On a gap,
// discard the local cursor and explicitly request a fresh history window.
export function useIteration<T extends Cursor>(
  id: string,
  revision: number,
  call: typeof import("./products/Workspace").request,
) {
  const [data, set] = useState<T>(),
    [stale, freeze] = useState(true),
    [tick, bump] = useState(0);
  useEffect(() => {
    let closed = false,
      cursor = 0,
      events: Frame[] = [];
    let timer: ReturnType<typeof setTimeout>,
      expire: ReturnType<typeof setTimeout>;
    let epoch = 0;
    const offline = () => {
      epoch++;
      freeze(true);
      set(undefined);
    };
    const resume = () => {
      if (document.visibilityState === "visible") bump((n) => n + 1);
    };
    window.addEventListener("offline", offline);
    document.addEventListener("visibilitychange", resume);
    async function poll() {
      const timeout = setTimeout(() => {
        if (!closed) {
          offline();
          bump((n) => n + 1);
        }
      }, 5000);
      let received = false;
      try {
        const started = epoch;
        const next = await call<T>("/" + id + "/iteration?after=" + cursor);
        if (closed) return;
        if (started !== epoch || !navigator.onLine) throw Error();
        received = true;
        if (
          next.id !== id ||
          (next.creator
            ? next.revision < revision
            : next.revision !== revision) ||
          next.cursor < cursor ||
          (!cursor && !next.reset)
        )
          throw Error();
        let expected = next.reset ? Math.max(0, next.cursor - 64) : cursor;
        const history = next.reset ? [] : [...events];
        for (const e of next.events) {
          if (e.seq <= expected) {
            const previous = history.find((old) => old.seq === e.seq);
            if (!previous || JSON.stringify(previous) !== JSON.stringify(e))
              throw Error();
            continue;
          }
          if (e.seq !== ++expected) throw Error();
          history.push(e);
        }
        if (expected !== next.cursor) throw Error();
        cursor = expected;
        events = history.slice(-64);
        clearTimeout(expire);
        if (next.preview.until) {
          const ms = next.preview.until * 1000 - Date.now();
          if (ms <= 0) throw Error();
          expire = setTimeout(offline, ms);
        }
        set({ ...next, events });
        freeze(false);
      } catch {
        if (closed) return;
        if (received) {
          cursor = 0;
          events = [];
        }
        offline();
      } finally {
        clearTimeout(timeout);
      }
      if (!closed) timer = setTimeout(poll, 1800);
    }
    void poll();
    return () => {
      closed = true;
      clearTimeout(timer);
      clearTimeout(expire);
      window.removeEventListener("offline", offline);
      document.removeEventListener("visibilitychange", resume);
    };
  }, [id, revision, call, tick]);
  return {
    data,
    stale,
    refresh: () => {
      freeze(true);
      bump((n) => n + 1);
    },
  };
}
