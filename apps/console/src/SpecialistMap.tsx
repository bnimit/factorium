import React, { useRef, useEffect, useState, useId } from "react";
import { ids, labels, icon, gates, geometry } from "./geometry";
import vivid from "../../../design/vivid.json";
import type { Projection } from "./AdaptiveRun";
import "./SpecialistMap.css";

const tools: Record<string, string> = {
  "tool.assemble": "Assembly",
  "tool.checks": "Browser & database",
  "tool.verdict": "Host verdict",
  "gate.build": "Build gate",
};
const name = (id: string) =>
  tools[id] ??
  labels[ids.indexOf(id)] ??
  gates[ids.indexOf(id) - 20]?.[0] ??
  id;
export function SpecialistMap({ view }: { view: Projection }) {
  const wrap = useRef<HTMLDivElement>(null);
  const [size, resize] = useState(1000),
    [zoom, setZoom] = useState(100),
    [pinned, pin] = useState(""),
    [hover, peek] = useState("");
  const [motion, motionOn] = useState(
    !matchMedia("(prefers-reduced-motion: reduce)").matches,
  );
  const marker = useId().replaceAll(":", "");
  useEffect(() => {
    const el = wrap.current!;
    const ro = new ResizeObserver(() => resize(el.clientWidth));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  const { nodes, current, repair } = view;
  const chosen = hover || pinned || current || "intake",
    entry = nodes[chosen] ?? nodes.intake;
  const width = Math.max(840, Math.min(1100, size - 2));
  const { pose, w, lines } = geometry(width, ids.indexOf(chosen), 0);
  const scale = zoom / 100;
  const live = (id: string) =>
    ["Preparing", "Working"].includes(nodes[id]?.status);
  const planned = ids.slice(0, 20).filter((k) => nodes[k].selected).length;
  const focus = () => {
    const item = wrap.current?.querySelector<HTMLElement>(
      '[data-focus="true"]',
    );
    item?.focus();
    item?.scrollIntoView({ block: "nearest", inline: "center" });
  };
  const handlers = (id: string) => ({
    onMouseEnter: () => peek(id),
    onMouseLeave: () => peek(""),
    onFocus: () => peek(id),
    onBlur: () => peek(""),
    onClick: () => pin(id),
  });
  const history = entry.events ?? [];
  return (
    <div
      className="build-map specialist-map"
      data-motion={motion}
      onKeyDown={(e) => {
        if (e.key === "Escape") {
          pin("");
          peek("");
        }
      }}
    >
      <div className="sm-head">
        <div>
          <h2>Agent map</h2>
          <span>
            {view.label} · {planned} of 20 planned · {view.summary}
          </span>
        </div>
        <div className="sm-actions">
          <button
            type="button"
            onClick={() => motionOn(!motion)}
            aria-pressed={motion}
          >
            Motion {motion ? "on" : "off"}
          </button>
          <button
            type="button"
            aria-label="Zoom out"
            disabled={zoom <= 50}
            onClick={() => setZoom(zoom - 10)}
          >
            −
          </button>
          <button
            type="button"
            aria-label="Reset zoom"
            onClick={() => setZoom(100)}
          >
            {zoom}%
          </button>
          <button
            type="button"
            aria-label="Zoom in"
            disabled={zoom >= 180}
            onClick={() => setZoom(zoom + 10)}
          >
            +
          </button>
          <button
            type="button"
            onClick={() =>
              setZoom(Math.min(100, Math.floor(((size - 2) / width) * 100)))
            }
          >
            Fit all
          </button>
          <button type="button" onClick={focus}>
            Focus
          </button>
        </div>
      </div>
      <div className="sm-teams">
        {vivid.teams.map((t) => (
          <div key={t.key} style={{ "--team": t.color } as React.CSSProperties}>
            <div>
              {t.roles.map((k) => (
                <i key={k} data-done={nodes[k].status === "Complete"} />
              ))}
            </div>
            <span>{t.label}</span>
            <b>
              {t.roles.filter((k) => nodes[k].status === "Complete").length}/4
            </b>
          </div>
        ))}
      </div>
      <div className="sm-scroll" ref={wrap}>
        <div
          style={{
            width: width * scale,
            height: 624 * scale,
            margin: "auto",
            overflow: "hidden",
          }}
        >
          <div
            className="sm-stage"
            style={{ width, transform: "scale(" + scale + ")" }}
          >
            <svg aria-hidden="true" width={width} height={624}>
              <defs>
                {["#96a3b6", "#ef3d1f", "#364258"].map((fill, i) => (
                  <marker
                    key={i}
                    id={marker + i}
                    markerWidth="7"
                    markerHeight="7"
                    refX="6"
                    refY="3.5"
                    orient="auto"
                    markerUnits="userSpaceOnUse"
                  >
                    <path d="M0 0L7 3.5L0 7Z" fill={fill} />
                  </marker>
                ))}
              </defs>
              {lines.map(({ from, to, d, related }, i) => {
                const a = nodes[from],
                  b = nodes[to],
                  link = a.selected && b.selected;
                const passing =
                  link &&
                  live(to) &&
                  ["Complete", "Approved"].includes(a.status) &&
                  (b.after.includes(from) ||
                    from === "G2" ||
                    from === "G1" ||
                    (from === "integration" && to !== "docs") ||
                    to === "uat");
                const done =
                  link && ["Complete", "Approved"].includes(a.status);
                return (
                  <path
                    key={i}
                    d={d}
                    data-handoff={from + "-" + to}
                    className={
                      passing
                        ? "sm-flow"
                        : related && link
                          ? "sm-related"
                          : done
                            ? "sm-delivered"
                            : "sm-out"
                    }
                    markerEnd={
                      "url(#" +
                      marker +
                      (passing ? 1 : related && link ? 2 : 0) +
                      ")"
                    }
                  />
                );
              })}
              {repair &&
                (() => {
                  const a = pose(ids.indexOf(repair.from)),
                    b = pose(ids.indexOf(repair.to));
                  const x = a.x + w / 2;
                  return (
                    <path
                      className={live(repair.to) ? "sm-flow" : "sm-repair"}
                      d={
                        "M" +
                        x +
                        " " +
                        a.y +
                        " h18 V" +
                        b.y +
                        " H" +
                        (b.x + w / 2 + 3)
                      }
                      markerEnd={"url(#" + marker + "1)"}
                    />
                  );
                })()}
            </svg>
            {ids.map((id, i) => {
              const point = nodes[id],
                pos = pose(i),
                color = vivid.teams[Math.floor(i / 4)]?.color;
              return (
                <button
                  type="button"
                  key={id}
                  data-agent={i < 20 ? id : undefined}
                  data-stage={id}
                  data-focus={chosen === id}
                  data-status={point.status}
                  aria-pressed={pinned === id}
                  title={point.reason}
                  {...handlers(id)}
                  className={
                    "sm-node" +
                    (i >= 20 ? " sm-gate" : "") +
                    (point.selected ? "" : " sm-omitted")
                  }
                  style={
                    {
                      "--team": color,
                      width: w,
                      left: pos.x - w / 2,
                      top: pos.y - 22,
                    } as React.CSSProperties
                  }
                >
                  <i>
                    <svg
                      width="19"
                      height="19"
                      viewBox="0 0 24 24"
                      aria-hidden="true"
                    >
                      <path
                        d={icon(i)}
                        fill="none"
                        stroke="currentColor"
                        strokeWidth="1.65"
                        strokeLinecap="round"
                        strokeLinejoin="round"
                      />
                    </svg>
                  </i>
                  <span>
                    <b>{name(id)}</b>
                    <small>
                      {point.status === "Complete" ? "✓ " : ""}
                      {point.status}
                    </small>
                  </span>
                </button>
              );
            })}
            <div className="sm-key">
              — Delivered　 <b>→ Handoff</b>　┄ Reference path
            </div>
          </div>
        </div>
      </div>
      {view.tools.length > 0 && (
        <div className="sm-tools">
          <b>Local tools</b>
          {view.tools.map((id) => (
            <button type="button" data-tool={id} key={id} {...handlers(id)}>
              {name(id)} · {nodes[id].status}
            </button>
          ))}
        </div>
      )}
      <div className="build-proof sm-proof">
        <strong>
          {name(chosen)} · {entry.status}
        </strong>
        {pinned && (
          <button
            type="button"
            onClick={() => {
              pin("");
              peek("");
            }}
          >
            Follow current step
          </button>
        )}
        <p>
          {entry.reason}{" "}
          {entry.after.length > 0 &&
            "Requires " + entry.after.map(name).join(", ") + ". "}
        </p>
        {history.length > 0 && (
          <small>
            {history.filter((e) => e.state === "claimed").length} claims · $
            {(history.reduce((n, e) => n + e.micros, 0) / 1e6).toFixed(6)} ·
            Last event{" "}
            {new Date(history.at(-1)!.at * 1000).toLocaleTimeString()}
          </small>
        )}
        {pinned && (
          <div>
            {Object.entries(nodes).filter(([, node]) =>
              node.after.includes(chosen),
            ).length > 0 && (
              <p>
                Next ·{" "}
                {Object.entries(nodes)
                  .filter(([, node]) => node.after.includes(chosen))
                  .map(([id]) => name(id))
                  .join(", ")}
              </p>
            )}
            {history.length > 0 && (
              <details>
                <summary>Handoff history</summary>
                <ol>
                  {history.map((event, i) => (
                    <li key={i}>
                      {event.state} ·{" "}
                      {new Date(event.at * 1000).toLocaleTimeString()} ·{" "}
                      <code>{event.reference.slice(0, 16)}</code>
                    </li>
                  ))}
                </ol>
              </details>
            )}
          </div>
        )}
        {pinned && entry.output != null && (
          <pre>{JSON.stringify(entry.output, null, 2)}</pre>
        )}
      </div>
    </div>
  );
}
