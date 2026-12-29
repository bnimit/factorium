import { platformProjection } from "./AdaptiveRun";
import { FactoryReview } from "./factory-review";
import { Factory } from "./factory";
import { Cases } from "./cases";
import { Comparison, Improvement, Documents } from "./review";
import { Registry } from "./registry";
import { Controls } from "./controls";
import {
  useLayoutEffect,
  useRef,
  useState,
  Fragment,
  type CSSProperties,
  type PointerEvent,
} from "react";
import { createRoot } from "react-dom/client";
import {
  geometry,
  labels,
  icon,
  ids,
  gates,
  details,
  summary,
  routes,
} from "./geometry";
import { run, useLive, type View } from "./live";
import replay from "../../../design/replay.json";
import vivid from "../../../design/vivid.json";
import catalog from "../../../config/agents.json";
import workflow from "../../../config/visualizer-pilot.json";
import "./reference.css";
import "./console.css";

import { Accounts, accountPage } from "./accounts";
const teams = vivid.teams;
const agent = (id: string) => catalog.agents.find((a) => a.id === id);
const gate = (id: string) => gates[ids.indexOf(id) - 20];

const team = (id: string) => teams.find((t) => t.roles.includes(id));
const after = (id: string) =>
  workflow.steps.find((s) => (s.gate ?? s.agent ?? s.checkpoint) === id)
    ?.after ?? [];
const done = (state: string) =>
  ["complete", "repair_requested", "waived", "approved", "recorded"].includes(
    state,
  );
function status(state: string) {
  switch (state) {
    case "outside":
      return ["wait", "–", "Out of scope"];
    case "dependency":
      return ["wait", "○", "Pending"];
    case "capacity":
      return ["wait", "◷", "Capacity"];
    case "failed":
      return ["failed", "!", "AC3 failed"];
    case "repair_requested":
      return ["hot", "↩", "Needs fix"];
    case "working":
      return ["hot", "◉", "Working"];
    case "needs_review":
      return ["hot", "◇", "Needs review"];
    case "waiting":
      return ["wait", "◇", "Human gate"];
    default:
      return [
        done(state) ? "done" : "wait",
        done(state) ? "✓" : "○",
        state.charAt(0).toUpperCase() + state.slice(1),
      ];
  }
}
function observed(id: string, v: View) {
  if (v.brief) {
    if (id === "draft_pr_receipt" && v.receipt) return "recorded";
    if (id === v.gate && v.phase === "waiting") return "needs_review";
    if (id === v.gate && v.phase === "cancelled") return "cancelled";
    if (v.events.some((e) => e.kind === "checked" && e.actor === id))
      return agent(id) ? "complete" : "approved";
    if (v.reports?.some((r) => r.role === id)) return "complete";
    if (v.plan?.omitted[id]) return "outside";
    if (v.events.at(-1)?.kind === "assignment" && v.events.at(-1)?.actor === id)
      return "working";
    return v.phase === "blocked"
      ? "blocked"
      : v.phase === "cancelled"
        ? "inactive"
        : "dependency";
  }
  if (v.plan?.omitted[id]) return "outside";
  if (id === "G0" && v.seq > 0) return "approved";
  if (v.reports?.some((r) => r.role === id)) return "complete";
  if (v.events.some((e) => e.kind === "checked" && e.actor === id))
    return agent(id) ? "complete" : "approved";
  if (v.events.at(-1)?.kind === "assignment" && v.events.at(-1)?.actor === id)
    return "working";
  if (id === "automation" && v.manifest?.verdict === "pass") return "complete";
  if (
    id === "automation" &&
    v.phase === "building" &&
    v.events.at(-1)?.kind === "verification"
  )
    return "working";
  const report = v.discovery?.find((item) => item.role === id);
  if (report) return report.status === "pass" ? "complete" : "blocked";
  if (
    !v.plan &&
    v.discovery?.at(-1)?.role === "product" &&
    v.discovery.at(-1)?.status === "pass" &&
    ["G1", "G2"].includes(id)
  )
    return "approved";
  if (
    v.phase === "queued" &&
    v.events.at(-1)?.kind === "discovery" &&
    !v.discovery?.some((x) => x.role === "product")
  ) {
    const active =
      v.discovery?.length === 4
        ? ["product"]
        : v.discovery?.length
          ? ["research", "market", "feasibility"]
          : ["intake"];
    if (active.includes(id)) return "working";
  }
  if (v.patches?.some((p) => p.role === id)) return "complete";
  if (v.phase === "building" && ["backend", "frontend"].includes(id))
    return "working";
  if (id === "G3")
    return v.phase === "waiting"
      ? "needs_review"
      : v.receipt || v.phase === "recording"
        ? "approved"
        : "pending";
  if (id === "draft_pr_receipt") return v.receipt ? "recorded" : "pending";
  if (v.phase === "blocked") return "blocked";
  if (v.plan && agent(id)) {
    const ready = after(id).every(
      (parent) =>
        v.events.some((e) => e.kind === "checked" && e.actor === parent) ||
        v.discovery?.some((r) => r.role === parent && r.status === "pass") ||
        (parent === "automation" && v.manifest),
    );
    return ready ? "capacity" : "dependency";
  }
  return "inactive";
}
const clamp = (n: number, min: number, max: number) =>
  Math.max(min, Math.min(n, max));
const initial = { zoom: 1, x: 0, y: 0 };
const distance = (a: number[], b: number[]) =>
  Math.hypot(a[0] - b[0], a[1] - b[1]);

function Console() {
  const { view, connection } = useLive();
  const [step, jump] = useState(run === null ? 1 : -1);
  const [selected, select] = useState(run === null ? "automation" : "backend");
  const [editing, edit] = useState(false),
    [drafts, draft] = useState<Record<string, string>>({});
  const [still, pause] = useState(false),
    [peek, preview] = useState(false);
  const [cw, resize] = useState(1000),
    [camera, move] = useState(initial);
  const graph = useRef<HTMLDivElement>(null),
    invoker = useRef<HTMLElement | null>(null);
  const points = useRef(new Map<number, number[]>()),
    dragged = useRef(false);
  useLayoutEffect(() => {
    if (!graph.current) return;
    const observer = new ResizeObserver(([entry]) => {
      resize(entry.contentRect.width);
      move(initial);
    });
    observer.observe(graph.current);
    return () => observer.disconnect();
  }, [!!view]);
  useLayoutEffect(() => {
    if (connection.startsWith("Access")) draft({});
  }, [connection]);
  if (run !== null && !view)
    return (
      <div className="frame empty">
        <h2>Factorium</h2>
        {connection.startsWith("Access") && (
          <a href="/?account=login">Sign in</a>
        )}
        <p>
          {connection} {connection === "Loading" ? run : ""}
        </p>
      </div>
    );
  const planningLabels: Record<string, string> = view?.brief
    ? {
        G0: "Project brief",
        G2: "G2 · Plan",
        G3: "G3 · Handoff",
        draft_pr_receipt: "Local receipt",
      }
    : {};
  const name = (id: string) =>
    planningLabels[id] ??
    agent(id)?.name ??
    gate(id)?.[0] ??
    "Authorized issue";
  const frame = replay.checkpoints[step];
  const platform = view
    ? platformProjection(
        ids,
        Object.fromEntries(ids.map((id) => [id, observed(id, view)])),
        Object.fromEntries(
          (view.reports ?? []).map((r) => [r.role, r.summary]),
        ),
      )
    : null;
  const states: Record<string, string> = platform
    ? Object.fromEntries(ids.map((id) => [id, platform.nodes[id].status]))
    : { ...frame.agents, ...frame.checkpoints };
  const transfers = view
    ? ids
        .filter((id) => ["working", "needs_review"].includes(states[id]))
        .flatMap((to) => after(to).map((from) => ({ from, to })))
    : frame.transfers;
  const active = (a: string, b: string) =>
    transfers.some((t) => t.from === a && t.to === b);
  const width = clamp(cw, 650, 1100),
    fit = Math.min(1, cw / width),
    height = Math.max(320, 624 * fit);
  const { pose, w, lines } = geometry(width, ids.indexOf(selected), step);
  const scale = camera.zoom * fit;
  function bound(offset: number, space: number) {
    return space >= 0 ? space / 2 : clamp(offset, space, 0);
  }
  const x = bound(camera.x, cw - width * scale),
    y = bound(camera.y, height - 624 * scale);
  function center(id: string, zoom = camera.zoom) {
    const p = pose(ids.indexOf(id));
    move({
      zoom,
      x: cw / 2 - p.x * fit * zoom,
      y: height / 2 - p.y * fit * zoom,
    });
  }
  function zoomBy(factor: number, cx = cw / 2, cy = height / 2) {
    const zoom = clamp(camera.zoom * factor, 0.65, Math.max(3, 2.4 / fit));
    move({
      zoom,
      x: cx - ((cx - x) * zoom) / camera.zoom,
      y: cy - ((cy - y) * zoom) / camera.zoom,
    });
    preview(false);
  }
  function reveal(id: string) {
    const p = pose(ids.indexOf(id)),
      left = x + p.x * scale,
      top = y + p.y * scale;
    if (
      left - (w * scale) / 2 < 0 ||
      left + (w * scale) / 2 > cw ||
      top - 23 * scale < 0 ||
      top + 23 * scale > height
    )
      center(id);
  }
  function show(id: string, from?: HTMLElement) {
    invoker.current = from ?? null;
    select(id);
    edit(false);
    reveal(id);
    preview(!!from);
  }
  function dismiss() {
    preview(false);
    invoker.current?.focus({ preventScroll: true });
  }
  function advance(i: number) {
    jump(i);
    show(["G2", "automation", "integration", "G3", "draft_pr_receipt"][i]);
    move(initial);
  }
  function pointer(e: PointerEvent) {
    const map = points.current,
      prev = map.get(e.pointerId);
    if (!prev) return;
    const next = [e.clientX, e.clientY];
    if (!dragged.current && distance(prev, next) < 4) return;
    dragged.current = true;
    preview(false);
    graph.current?.setPointerCapture(e.pointerId);
    map.set(e.pointerId, next);
    if (map.size === 1)
      move({ ...camera, x: x + next[0] - prev[0], y: y + next[1] - prev[1] });
    else {
      const other = [...map.entries()].find(([id]) => id !== e.pointerId)![1],
        box = graph.current!.getBoundingClientRect();
      zoomBy(
        distance(other, next) / Math.max(1, distance(other, prev)),
        (next[0] + other[0]) / 2 - box.left,
        (next[1] + other[1]) / 2 - box.top,
      );
    }
  }
  const role = agent(selected),
    current = status(states[selected]),
    index = ids.indexOf(selected);
  const info = view
    ? ((selected === "automation" ? view.manifest?.log : undefined) ??
      (view.brief && selected === view.gate ? view.subject : undefined) ??
      (view.brief && selected === "draft_pr_receipt"
        ? view.receipt?.id
        : undefined) ??
      view.plan?.omitted[selected] ??
      (platform?.nodes[selected]?.output as string | undefined) ??
      view.discovery?.find((report) => report.role === selected)?.summary ??
      view.patches?.find((p) => p.role === selected)?.check ??
      (!view.brief && selected === "G3"
        ? view.subject
        : selected === "draft_pr_receipt"
          ? view.receipt?.id
          : undefined) ??
      (states[selected] === "dependency"
        ? "Waiting for " + after(selected).map(name).join(", ")
        : states[selected] === "capacity"
          ? "Ready for a worker slot"
          : undefined) ??
      "No assignment recorded for this role in the local pilot.")
    : step === 1 && ["backend", "automation"].includes(selected)
      ? summary[step]
      : states[selected] === "waived"
        ? "Simulated AC5 waiver. No human study took place."
        : (details[index] ?? gate(selected)[1] + " · " + gate(selected)[2]);
  const links = ids.flatMap((to) =>
    after(to)
      .filter((from) => ids.includes(from))
      .map((from) => ({ from, to })),
  );
  if (step === 1) links.push({ from: "automation", to: "backend" });
  const incoming = (id: string) =>
    links
      .filter((l) => l.to === id)
      .map((l) => name(l.from))
      .join(", ") || "Issue";
  const outgoing = (id: string) =>
    links
      .filter((l) => l.from === id)
      .map((l) => name(l.to))
      .join(", ") || "Project owner";
  const sizes = view?.plan
    ? teams.map(
        (t) => t.roles.filter((id) => view.plan!.roles.includes(id)).length,
      )
    : view
      ? view.pins
        ? [4, 1, 2, 1, 0]
        : [0, 0, 2, 0, 0]
      : [4, 4, 4, 4, 4];
  const totals = teams.map(
    (t) => t.roles.filter((id) => done(states[id])).length,
  );
  const frozen = !!view && connection !== "Live";
  return (
    <div
      className="frame"
      onKeyDown={(e) => {
        if (e.key === "Escape" && peek) dismiss();
      }}
    >
      <div className="bar">
        <span className="brand group">
          <svg
            width="20"
            height="20"
            viewBox="0 0 24 24"
            aria-hidden
            fill="currentColor"
          >
            <path d="M2 4H21L17 9H2ZM2 11H16L12 16H2ZM2 18H11L7 23H2Z" />
          </svg>
          Factorium
        </span>
        <span className="tag">Simulation · {view ? "Worker" : "Replay"}</span>
        {location.protocol !== "file:" && (
          <a className="account-link" href="/">
            Projects &amp; workspaces
          </a>
        )}
        {location.protocol !== "file:" && (
          <a href="/?account=home">{view ? "Account" : "Account / Sign in"}</a>
        )}
        {location.protocol !== "file:" && (
          <a href="/settings" target="_blank" rel="noreferrer">
            Settings
          </a>
        )}
        {view && (
          <a href="/?demo=1" target="_blank" rel="noreferrer">
            Open replay
          </a>
        )}
      </div>
      <div className="title">
        <div className="swiss-id">
          {view ? view.id.slice(-4) : "042"}
          <small>Run / 20 agents</small>
        </div>
        <h2>{view?.brief?.title ?? "GeoJSON import recovery"}</h2>
        <div className="metrics group">
          <span>
            <b>
              {totals.reduce((a, b) => a + b)}/
              {view ? sizes.reduce((a, b) => a + b) : 20}
            </b>{" "}
            complete
          </span>
          <span>
            <b>{Object.values(states).filter((s) => s === "working").length}</b>{" "}
            working
          </span>
          <span>
            {view ? (
              <b>
                {view.cost
                  ? "$" +
                    (view.cost.settled / 1e6).toFixed(2) +
                    " / $" +
                    view.cost.cap / 1e6
                  : "Budget pending"}
              </b>
            ) : (
              <>
                <b>${frame.spent_usd}</b> / $15
              </>
            )}
          </span>
        </div>
      </div>
      {view?.brief && (
        <FactoryReview
          key={view.subject ?? view.id}
          view={view}
          frozen={frozen}
        />
      )}
      {view ? (
        <div className="stream row" data-connection={connection} role="status">
          <b>
            {connection} · {view.phase} · {view.role}
          </b>
          <span>
            Event {view.seq} · {new Date(view.changed).toLocaleTimeString()} ·{" "}
            {view.id}
          </span>
        </div>
      ) : (
        <div className="timeline" aria-label="Replay checkpoint">
          {replay.checkpoints.map((f, i) => (
            <button
              key={i}
              aria-pressed={step === i}
              onClick={() => advance(i)}
            >
              {f.label}
            </button>
          ))}
        </div>
      )}
      <div className="tools">
        <select
          aria-label="Inspect agent or gate"
          value={selected}
          onChange={(e) => show(e.target.value, e.currentTarget)}
        >
          {replay.nodes.map(({ id }) => (
            <option key={id} value={id}>
              {name(id)} · {status(states[id])[2]}
            </option>
          ))}
        </select>
        <a className="skip" href="#inspector">
          Skip to inspector
        </a>
        <div className="toolbar">
          <button
            id="fm3-minus"
            aria-label="Zoom out"
            onClick={() => zoomBy(0.8)}
          >
            −
          </button>
          <output id="fm3-zoom">{Math.round(camera.zoom * 100)}%</output>
          <button
            id="fm3-plus"
            aria-label="Zoom in"
            onClick={() => zoomBy(1.25)}
          >
            +
          </button>
          <button
            onClick={() => {
              move(initial);
              preview(false);
            }}
          >
            Fit all
          </button>
          <button
            id="fm3-focus"
            onClick={() => {
              center(selected, Math.max(camera.zoom, 1.6, 1.5 / fit));
              preview(false);
            }}
          >
            Focus
          </button>
        </div>
      </div>
      <div className="team-strip">
        {teams.map((t, i) => (
          <span
            key={t.key}
            aria-label={
              !sizes[i]
                ? t.label + " outside scope"
                : t.label + " " + totals[i] + (" of " + sizes[i]) + " delivered"
            }
            data-outside={!sizes[i]}
            style={
              {
                "--team": t.color,
                "--team-done": totals[i] * (100 / (sizes[i] || 1)) + "%",
              } as CSSProperties
            }
          >
            {t.label}
            <small className="team-tally">
              {sizes[i] ? totals[i] + "/" + sizes[i] : "Outside scope"}
            </small>
          </span>
        ))}
      </div>
      <div
        className="graph"
        ref={graph}
        style={{ height: height + 2 }}
        aria-label="Agent handoffs"
        role="group"
        onPointerDown={(e) => {
          if (!points.current.size) dragged.current = false;
          points.current.set(e.pointerId, [e.clientX, e.clientY]);
        }}
        onPointerMove={pointer}
        onPointerUp={(e) => points.current.delete(e.pointerId)}
        onPointerCancel={(e) => points.current.delete(e.pointerId)}
        onPointerLeave={(e) => points.current.delete(e.pointerId)}
      >
        <div
          className={
            "world " +
            (w < 148 ? "compact " : "") +
            (w < 126 ? "small " : "") +
            (w < 111 ? "tight" : "")
          }
          style={{
            width,
            height: 624,
            transform:
              "translate(" + x + "px," + y + "px) scale(" + scale + ")",
          }}
        >
          <svg className="links" aria-hidden>
            <defs>
              {["future", "past", "active", "related"].map((k) => (
                <marker
                  key={k}
                  id={k}
                  markerWidth="7"
                  markerHeight="8"
                  refX="6"
                  refY="4"
                  orient="auto"
                  markerUnits="userSpaceOnUse"
                >
                  <path
                    d="M0 0L7 4L0 8Z"
                    fill={
                      k === "active"
                        ? "#ef3d1f"
                        : k === "related"
                          ? "#364258"
                          : "#737f94"
                    }
                  />
                </marker>
              ))}
            </defs>
            {lines
              .sort((a, b) => +active(a.from, a.to) - +active(b.from, b.to))
              .map(({ from, to, d, related }) => {
                const hot = active(from, to),
                  kind = hot
                    ? "active"
                    : done(states[from])
                      ? "past"
                      : "future";
                return (
                  <Fragment key={from + to}>
                    {hot && <path className="handoff-glow" d={d} />}
                    <path
                      data-from={from}
                      data-to={to}
                      className={
                        "route " + kind + (related && !hot ? " related" : "")
                      }
                      d={d}
                      markerEnd={
                        "url(#" + (related && !hot ? "related" : kind) + ")"
                      }
                    />
                    {hot && !still && !frozen && (
                      <path className="pulse" d={d} pathLength={100} />
                    )}
                  </Fragment>
                );
              })}
          </svg>
          <div className="mapkey" aria-hidden>
            <span>Delivered</span>
            <span>Handoff</span>
            <span>Pending</span>
          </div>
          {replay.nodes.map(({ id }) => {
            const i = ids.indexOf(id),
              p = pose(i),
              [kind, mark, text] = status(states[id]);
            return (
              <button
                key={id}
                id={id}
                data-role={i}
                data-state={states[id]}
                aria-label={[name(id), text, team(id)?.label].join(" ")}
                aria-pressed={selected === id}
                onFocus={(e) => {
                  if (e.currentTarget.matches(":focus-visible")) reveal(id);
                }}
                onClick={(e) => {
                  if (!dragged.current || !e.detail) show(id, e.currentTarget);
                }}
                className={"node " + kind + (i >= 20 ? " gate" : "")}
                style={
                  {
                    width: w,
                    height: 44,
                    left: p.x - w / 2,
                    top: p.y - 22,
                    "--team": team(id)?.color,
                  } as CSSProperties
                }
              >
                <span className="symbol" aria-hidden>
                  <svg
                    width="15"
                    height="15"
                    viewBox="0 0 24 24"
                    fill="none"
                    stroke="currentColor"
                    strokeWidth="1.8"
                    strokeLinecap="round"
                    strokeLinejoin="round"
                  >
                    <path d={icon(i)} />
                  </svg>
                </span>
                <span>
                  <span className="node-title">
                    {planningLabels[id] ?? labels[i] ?? gate(id)[0]}
                  </span>
                  <span className="node-state">
                    <i aria-hidden>{mark}</i>
                    {text}
                  </span>
                </span>
              </button>
            );
          })}
        </div>
        {peek && (
          <div
            className="peek"
            style={
              {
                "--peek-team": team(selected)?.color,
                top:
                  y + pose(index).y * scale <= height / 2
                    ? y + (pose(index).y + 22) * scale + 10
                    : undefined,
                bottom:
                  y + pose(index).y * scale > height / 2
                    ? height - y - (pose(index).y - 22) * scale + 10
                    : undefined,
                left: clamp(x + pose(index).x * scale - 140, 8, cw - 288),
              } as CSSProperties
            }
          >
            <strong>
              {name(selected)} · {current[2]}
            </strong>
            <p>{info}</p>

            <button aria-label="Dismiss summary" onClick={dismiss}>
              ×
            </button>
          </div>
        )}
      </div>
      <div className="notice row">
        <div>
          <strong>
            {view
              ? (view.brief ? "Planning · " : "AC3 · ") + view.phase
              : routes[step]}
          </strong>
          <p>
            {view
              ? (view.events.at(-1)?.detail ?? "Waiting for worker")
              : summary[step]}
          </p>
        </div>
        {!view && (
          <button onClick={() => advance((step + 1) % 5)}>
            {
              [
                "View QA failure",
                "View retest",
                "View PR review",
                "Simulate approval",
                "Replay build",
              ][step]
            }
          </button>
        )}
      </div>
      {view?.plan && !view.brief && (
        <details className="evidence">
          <summary>
            Run plan · {view.plan.profile} · {view.plan.roles.length} of 20
            roles · through {view.plan.termination}
          </summary>
          <p>
            Policy v{view.policy?.revision} ·{" "}
            {view.skill
              ? "Retry skill v" + view.skill.revision
              : "Built-in verifier"}{" "}
            · {view.checks?.length} validated reports
          </p>
          <p>
            Plan digest · <code>{view.plan.digest}</code>
          </p>
          {view.failures?.map((f) => (
            <p key={f.trace}>
              Candidate {f.candidate} · AC3 failed · {f.trace} · assigned to{" "}
              {name(f.owner)}
            </p>
          ))}
          {Object.entries(view.plan.omitted).map(([id, reason]) => (
            <p key={id}>
              {name(id)} · {reason}
            </p>
          ))}
          {view.contexts?.map((m) => (
            <article key={m.role}>
              <strong>{name(m.role)}</strong> · {m.input} / {m.cap} input units
              ·{" "}
              {view.checks?.find((c) => c.producer === m.role)?.verdict ??
                "Pending"}
              <p>{view.checks?.find((c) => c.producer === m.role)?.check}</p>
            </article>
          ))}
        </details>
      )}
      {view?.discovery?.length ? (
        <details className="evidence" open={view.phase === "blocked"}>
          <summary>
            Discovery evidence · {view.discovery.length}/5 reports
          </summary>
          {view.discovery.map((item) => (
            <article key={item.role}>
              <strong>
                {name(item.role)} · {item.status}
              </strong>
              <p>
                {item.summary} {item.owner && " · Assigned to " + item.owner}
              </p>
              {item.citations.map((ref) => (
                <p className="sub" title={ref.digest} key={ref.id}>
                  {ref.id} · {ref.text}
                </p>
              ))}
            </article>
          ))}
        </details>
      ) : null}
      {view?.manifest && (
        <details className="versions">
          <summary>
            Verified patch · AC3 · {view.manifest.files.length} files
          </summary>
          <p>
            Independent check · {view.manifest.verdict} · Network egress{" "}
            {view.manifest.egress}
          </p>
          <p>
            Patch SHA-256 · <code>{view.manifest.digest}</code>
          </p>
          {view.manifest.files.map((f) => (
            <p key={f.path}>
              {f.path} · {f.bytes} bytes · <code>{f.sha256}</code>
            </p>
          ))}
          <pre>{view.manifest.patch}</pre>
          <a
            download="factorium-ac3.patch"
            href={
              "data:text/plain;charset=utf-8," +
              encodeURIComponent(view.manifest.patch)
            }
          >
            Download synthetic patch
          </a>
        </details>
      )}
      {view && !view.brief && <Controls view={view} frozen={frozen} />}
      {!view?.brief && view?.plan?.profile === "feature" && (
        <>
          <Comparison key={view.id} view={view} frozen={frozen} />
          <Improvement view={view} frozen={frozen} />
          {view.documents && (
            <Documents key={view.documents} view={view} frozen={frozen} />
          )}
        </>
      )}
      {view && !view.brief && (
        <Cases
          inspect={(id) => {
            if (agent(id)) {
              show(id);
              document.getElementById(id)?.focus();
            }
          }}
          key={view.id + view.role}
          view={view}
          frozen={frozen}
        />
      )}
      <section id="inspector" tabIndex={-1} className="inspector">
        <div className="row">
          <h3>
            {name(selected)} · {current[2]}
          </h3>
          {role && (
            <button onClick={() => edit(!editing)}>
              {editing ? "Assignment" : "System prompt"}
            </button>
          )}
        </div>
        {editing && role && view?.pins ? (
          <Registry
            key={selected + view.role}
            role={role}
            view={view}
            frozen={frozen}
          />
        ) : editing && role ? (
          <>
            <p>Local draft for a future run · {role.model_profile}</p>
            <textarea
              rows={5}
              aria-label="Draft system prompt"
              value={drafts[selected] ?? role.system_prompt}
              maxLength={2000}
              onChange={(e) => draft({ ...drafts, [selected]: e.target.value })}
            />
            <button
              onClick={() =>
                draft({ ...drafts, [selected]: role.system_prompt })
              }
            >
              Restore v1
            </button>
          </>
        ) : (
          <>
            <p>{info}</p>
            {view?.brief && view.reports?.some((r) => r.role === selected) && (
              <pre className="artifact">
                {JSON.stringify(
                  view.reports.find((r) => r.role === selected)?.payload,
                  null,
                  2,
                )}
              </pre>
            )}
            <p>
              <b>From </b>
              {incoming(selected)} <b> To </b>
              {outgoing(selected)}
            </p>
            {role && (
              <p className="sub">
                Output · {view?.brief ? "factory.plan.v1" : role.output} ·{" "}
                {role.max_calls} calls max
              </p>
            )}
          </>
        )}
      </section>
      {view && (
        <details open>
          <summary>Run evidence and events</summary>
          {view.cost && (
            <p>
              Fixture budget · ${view.cost.settled / 1e6} settled · $
              {view.cost.reserved / 1e6} reserved
            </p>
          )}
          <p>{view.documentation_impact}</p>
          {view.patches?.map((p) => (
            <p key={p.role}>
              {p.file} · {p.check}
            </p>
          ))}
          <p>Subject · {view.subject}</p>
          <p>Receipt · {view.receipt?.id ?? "None"}</p>
          <ol>
            {view.events.map((e) => (
              <li key={e.seq}>
                {e.actor} · {e.kind} · {e.detail}
              </li>
            ))}
          </ol>
        </details>
      )}
      <details>
        <summary>Text view · Teams, assignments and routes</summary>
        {teams.map((t, i) => (
          <p key={t.key}>
            {t.label} ·{" "}
            {sizes[i]
              ? totals[i] + "/" + sizes[i] + " delivered"
              : "Outside scope"}
          </p>
        ))}
        {replay.nodes.map(({ id }) => (
          <p key={id}>
            <button onClick={(e) => show(id, e.currentTarget)}>
              {team(id)?.label} {name(id)} · {status(states[id])[2]}
            </button>{" "}
            From {incoming(id)} to {outgoing(id)}
          </p>
        ))}
        <ul>
          {links.map(({ from, to }) => (
            <li key={from + to}>
              {name(from)} → {name(to)} ·{" "}
              {active(from, to)
                ? "Handoff"
                : done(states[from])
                  ? "Delivered"
                  : "Pending"}
            </li>
          ))}
        </ul>
      </details>
      <div className="foot row">
        <span>
          {view
            ? view.brief
              ? "Local planning · Synthetic inputs only"
              : "Local worker · Synthetic AC3 only"
            : "Elapsed " + frame.elapsed_hh_mm + " h · Simulated data"}
        </span>
        <button onClick={() => pause(!still)}>
          {still ? "Resume motion" : "Pause motion"}
        </button>
      </div>
    </div>
  );
}
const root = document.getElementById("factorium-network")!;
const workspace =
  !accountPage &&
  run === null &&
  location.protocol !== "file:" &&
  !new URLSearchParams(location.search).has("demo");
if (workspace) {
  root.id = "factory-root";
  document.title = "Factorium · Projects";
}
createRoot(root).render(
  accountPage ? <Accounts /> : workspace ? <Factory /> : <Console />,
);
