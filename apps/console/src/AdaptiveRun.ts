import type { AppRun } from "./AppDecisions";
import { ids } from "./geometry";

export type Plan = {
  digest: string;
  roles: Record<string, { selected: boolean; reason: string }>;
  nodes: Record<string, { role?: string; after: string[]; phase: number }>;
};
type Transition = {
  task: string;
  at: number;
  state: string;
  reference: string;
  micros: number;
};
export type Route = {
  plan: Plan;
  state: {
    events: Transition[];
    pending?: string;
    done: Record<string, string>;
  };
  outputs: Record<
    string,
    { summary: string; steps: string[]; decision: string }
  >;
  base: number;
  options: {
    performance?: boolean;
    migration?: boolean;
    repair?: boolean;
    copy?: boolean;
    prompts?: Record<string, string>;
  };
};
export type Point = {
  status: string;
  reason: string;
  selected: boolean;
  after: string[];
  output?: unknown;
  events?: Transition[];
};
export type Projection = {
  nodes: Record<string, Point>;
  label: string;
  current?: string;
  summary: string;
  repair?: { from: string; to: string };
  tools: string[];
};
const roles = ids.slice(0, 20);

export function platformProjection(
  selected: string[],
  states: Record<string, string> = {},
  reports: Record<string, unknown> = {},
): Projection {
  const nodes: Record<string, Point> = {};
  for (const id of ids) {
    const chosen = selected.includes(id) && states[id] !== "outside";
    nodes[id] = {
      status: states[id] ?? (chosen ? "Planned" : "Outside scope"),
      selected: chosen,
      reason: chosen
        ? "Included in the platform plan"
        : "Outside the selected plan",
      after: [],
      output: reports[id],
    };
  }
  return {
    nodes,
    label: "Platform · planning preview",
    tools: [],
    summary: "Select a specialist to inspect this plan.",
  };
}
export function localProjection(
  r: AppRun,
  route: Route,
  evidence: Record<string, unknown>,
): Projection {
  const { plan, state, outputs } = route,
    nodes: Record<string, Point> = {};
  const tasks = Object.keys(plan.nodes);
  const complete = (id: string) => !!state.done[id];
  const stopped = ["failed", "blocked", "stopped"].includes(r.state);
  const failed = state.events
    .filter((e) => e.state === "invalid" || e.state === "cancelled")
    .at(-1);
  const last = r.turns?.at(-1);
  const fault = [
    "local_checks_failed",
    "startup_target",
    "migration_conflict",
  ].includes(r.reason)
    ? "tool.checks"
    : r.reason === "specialist_blocked"
      ? state.events.at(-1)?.task
      : r.reason === "invalid_reply"
        ? failed?.task
        : undefined;
  for (const id of [...roles, ...tasks.filter((t) => !roles.includes(t))]) {
    const n = plan.nodes[id],
      chosen = !!n;
    const events = state.events.filter((e) => e.task === id);
    const running = r.state === "running" && r.role === id;
    const status =
      id === fault
        ? r.reason === "invalid_reply"
          ? "Invalid reply"
          : "Blocked"
        : !chosen
          ? "Outside scope"
          : complete(id)
            ? "Complete"
            : running
              ? r.in_flight || !n.role
                ? "Working"
                : "Preparing"
              : stopped
                ? r.state === "stopped"
                  ? "Cancelled"
                  : "Blocked"
                : r.state === "paused"
                  ? "Paused"
                  : r.gate
                    ? "Needs approval"
                    : n.after.every(complete)
                      ? r.in_flight
                        ? "In queue"
                        : "Ready"
                      : "Waiting";
    const reason =
      id === fault
        ? (last?.issue?.reason ?? r.reason.replaceAll("_", " "))
        : (plan.roles[id]?.reason ?? "Local host check");
    nodes[id] = {
      status,
      reason,
      selected: chosen,
      events,
      after: n?.after ?? [],
      output: outputs[id] ?? evidence[id],
    };
  }
  // A specialist may set criteria and later review measurements. Keep the
  // stable visual identity and let the inspector expose both assignments.
  for (const key of tasks.filter((k) => k.endsWith(".review"))) {
    const id = plan.nodes[key].role;
    if (id && nodes[id]) {
      const first = nodes[id],
        second = nodes[key];
      nodes[id] = {
        ...second,
        status: !complete(id)
          ? first.status
          : second.status === "Waiting"
            ? "Criteria set"
            : second.status,
        reason: first.reason + " · Criteria and measured review",
        after: !complete(id) ? first.after : second.after,
        events: [...(first.events ?? []), ...(second.events ?? [])],
        output: { criteria: first.output, review: second.output },
      };
    }
  }
  const gate = (
    id: string,
    approved: boolean,
    waiting: boolean,
    reason: string,
    after: string[],
  ) => {
    nodes[id] = {
      status: approved ? "Approved" : waiting ? "Your turn" : "Waiting",
      selected: true,
      after,
      reason,
    };
  };
  if (plan.nodes.product)
    gate(
      "G1",
      !!r.proposal_build ||
        route.base > 0 ||
        (complete("design") &&
          r.autonomy === "supervised" &&
          r.state !== "stopped"),
      ["proposal", "requirements", "clarification"].includes(r.gate ?? ""),
      "Scope is reviewed with the sketch in Collaborative mode.",
      ["product"],
    );
  if (plan.nodes["gate.build"])
    gate(
      "G2",
      complete("gate.build"),
      r.gate === "architecture",
      "Build admission requires the frozen contract, lead and QA plan.",
      plan.nodes["gate.build"].after,
    );
  for (const id of ids.slice(20))
    nodes[id] ??= {
      status: "Unavailable",
      selected: false,
      reason: "Outside this local approval. No external action is available.",
      after: [],
    };
  const paid = tasks.filter((id) => plan.nodes[id].role);
  const owner = r.checks?.repair?.role;
  const source =
    r.checks?.previous?.[0]?.location === "pass"
      ? "review"
      : r.checks?.previous?.[0]
        ? "automation"
        : undefined;
  return {
    nodes,
    label:
      r.origin === "loopback_fixture" ? "Local · fixture" : "Local · Anthropic",
    current: (
      fault ??
      r.role ??
      state.pending ??
      state.events.at(-1)?.task
    )?.replace(/\.review$/, ""),
    tools: tasks.filter((t) => t.startsWith("tool.")),
    summary:
      paid.filter(complete).length +
      " of " +
      paid.length +
      " assignments complete",
    repair: owner && source ? { from: source, to: owner } : undefined,
  };
}
