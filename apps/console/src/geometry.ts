// Routing bends and local line icons adapted from the approved Vivid canvas.
// Translate private drawing indices to public IDs before joining projection data.
import replay from "../../../design/replay.json";
import vivid from "../../../design/vivid.json";
export const labels = [
  "Intake",
  "Market",
  "Research",
  "Product lead",
  "Feasibility",
  "UX / UI",
  "Tech lead",
  "QA lead",
  "Backend",
  "Frontend",
  "Integration",
  "Code review",
  "QA tests",
  "Security",
  "Performance",
  "User testing",
  "Docs",
  "Marketing",
  "Release / SRE",
  "Insights",
];
// Minimal line icons drawn locally for the offline design reference.
export const glyphs = [
  "M3 5H21V19H3Z M3 12H8L10 15H14L16 12H21",
  "M3 3V21H21 M8 16V11 M13 16V5 M18 16V8",
  "M3 4H17V14H9L5 18V14H3Z M17 8H21V20L17 17H13",
  "M7 5H4V21H20V5H17 M8 3H16V7H8Z M8 12H16 M8 16H14",
  "M12 2A10 10 0 1 0 12 22A10 10 0 1 0 12 2 M16 8L13 13L8 16L11 11Z",
  "M3 4H21V20H3Z M3 9H21 M10 9V20",
  "M9 2H15V8H9Z M12 8V12 M5 16V12H19V16 M2 16H8V22H2Z M16 16H22V22H16Z",
  "M3 7L5 9L9 4 M12 7H21 M3 16L5 18L9 13 M12 16H21",
  "M3 6C3 1 21 1 21 6V18C21 23 3 23 3 18Z M3 6C3 11 21 11 21 6 M3 12C3 17 21 17 21 12",
  "M7 6L2 12L7 18 M17 6L22 12L17 18 M14 3L10 21",
  "M6 3V21 M18 3V7Q18 12 6 12 M3 18L6 21L9 18",
  "M9 5L2 12L9 19 M15 5L22 12L15 19 M10 12L12 14L16 10",
  "M8 3H16 M10 3V10L4 21H20L14 10V3 M8 14H16",
  "M12 2L20 5V12Q20 17 12 22Q4 17 4 12V5Z M8 11L11 14L16 9",
  "M3 18A10 10 0 1 1 21 18Z M12 15L18 8",
  "M3 20Q3 13 10 13T17 20 M10 3A4 4 0 1 0 10 11A4 4 0 1 0 10 3 M16 12Q22 12 22 19",
  "M12 6Q8 3 2 4V18Q8 17 12 20Q16 17 22 18V4Q16 3 12 6V20",
  "M3 9H9L20 3V19L9 14H3Z M7 14L9 21H12L10 15",
  "M6 12L13 5L21 3L19 11L12 18Z M7 17L3 21 M9 20L7 22 M4 15L2 17",
  "M3 3V21H21 M6 16L11 10L14 13L21 5",
];
export const details = [
  "Mapped one import report to a synthetic fixture.",
  "Compared two public import workflows.",
  "Prepared the study protocol and recorded evidence gaps.",
  "Defined six acceptance criteria and a recovery metric.",
  "Traced the validator and estimated a minimal change.",
  "Specified error focus, retry and safe feature numbers.",
  "Separated API and interface ownership.",
  "Mapped AC1–AC6 to fixtures and review steps.",
  "Ensure a retry creates exactly one layer.",
  "Display a safe feature number and restore keyboard focus.",
  "Assemble both patches against the pinned base.",
  "Inspect compatibility and retry handling independently.",
  "AC3 checks layer count after correction and retry.",
  "Check logs for sensitive source data.",
  "Compare p95 import latency with baseline.",
  "Keep human observations separate from synthetic checks.",
  "Verify the recovery guide against the candidate.",
  "Draft release copy with verified limitations.",
  "Check the rollback plan and stage the review packet.",
  "Measure successful retries after an observed rollout.",
];
export const gates = [
  [
    "G1 · Scope",
    "Product owner",
    "The product owner accepts the research and funds design.",
  ],
  [
    "G2 · Build",
    "Engineering lead",
    "The engineering lead approves the defined test plan and isolated build.",
  ],
  [
    "G3 · Draft PR",
    "Maintainer",
    "A maintainer must approve the exact branch, candidate and pull request text.",
  ],
  [
    "Draft receipt",
    "Git host",
    "The broker records a verified draft receipt before tracking any release.",
  ],
  [
    "G4 · Deploy",
    "Release owner",
    "Merge and deployment require human approval and separate receipts.",
  ],
  [
    "G5 · Publish",
    "Comms owner",
    "The communications owner reviews the exact public copy and channel.",
  ],
];
export const routes = [
  "Build approval → Backend and frontend",
  "QA automation → Backend",
  "Integration → Four independent checks",
  "Release and marketing → Maintainer",
  "Maintainer → Draft receipt",
];
export const summary = [
  "Both engineers receive the approved API contract. Integration waits for both patches.",
  "AC3 failed. Retry created two layers. The backend engineer receives the failing test and trace for one last repair.",
  "Candidate 5 replaces candidate 4. The new checks must pass before user testing can begin.",
  "The maintainer reviews the exact draft. The simulated user-study waiver is recorded separately.",
  "The simulated draft was recorded. Deployment and publication still require human action.",
];

export const ids = [
  ...vivid.teams.flatMap((t) => t.roles),
  "G1",
  "G2",
  "G3",
  "draft_pr_receipt",
  "G4",
  "G5",
];
export function icon(i: number) {
  return (
    glyphs[i] ||
    (i === 23
      ? "M5 2H19V22L15 19L12 22L9 19L5 22Z M9 9H15 M9 13H15"
      : "M4 21Q4 14 10 14T16 21 M10 3A4 4 0 1 0 10 11A4 4 0 1 0 10 3 M15 10L17 12L22 6")
  );
}
export function geometry(width: number, selected: number, step: number) {
  const w = Math.max(98, Math.min((width - 168) / 5, 174)),
    slot = (width - 32 - w) / 4;
  function x(c: number) {
    return 16 + w / 2 + c * slot;
  }
  function pose(i: number) {
    const { column: c, center_y: y } = replay.nodes.find(
      (n) => n.id === ids[i],
    )!;
    return { x: x(c), y };
  }

  const lines: { from: string; to: string; d: string; related: boolean }[] = [];
  function edge(a: number, b: number, d: string, optional = false) {
    const related = a === selected || b === selected;
    if (optional && (!related || (step === 1 && a === 12))) return;
    lines.push({ from: ids[a], to: ids[b], d, related });
  }
  function connect(a: number, b: number) {
    const A = pose(a),
      B = pose(b);
    if (A.x === B.x) {
      const sign = Math.sign(B.y - A.y);
      edge(
        a,
        b,
        "M" + A.x + " " + (A.y + sign * 22) + " V" + (B.y - sign * 28),
      );
    } else {
      const sign = Math.sign(B.x - A.x),
        u = A.x + (sign * w) / 2,
        v = B.x - sign * (w / 2 + 5),
        m = (u + v) / 2;
      edge(
        a,
        b,
        "M" +
          u +
          " " +
          A.y +
          " C" +
          m +
          " " +
          A.y +
          " " +
          m +
          " " +
          B.y +
          " " +
          (v - sign * 6) +
          " " +
          B.y +
          " L" +
          v +
          " " +
          B.y,
      );
    }
  }
  for (const [a, b] of [
    [0, 1],
    [0, 2],
    [0, 4],
    [1, 3],
    [2, 3],
    [4, 3],
    [3, 20],
    [20, 5],
    [5, 6],
    [6, 7],
    [7, 21],
    [21, 8],
    [21, 9],
    [8, 10],
    [9, 10],
    [10, 16],
    [12, 15],
    [11, 15],
    [13, 15],
    [14, 15],
    [15, 17],
    [15, 18],
    [17, 22],
    [18, 22],
    [22, 23],
    [23, 24],
    [24, 19],
    [24, 25],
  ])
    connect(a, b);
  const left = x(0) + slot / 2,
    mid = x(1) + slot / 2,
    right = x(2) + slot / 2,
    far = x(3) + slot / 2;
  for (const i of [12, 11, 13, 14]) {
    const y = pose(i).y;
    edge(
      10,
      i,
      "M" +
        x(0) +
        " 250 V283 Q" +
        x(0) +
        " 296 " +
        (x(0) + 13) +
        " 296 H" +
        (left - 10) +
        " Q" +
        left +
        " 296 " +
        left +
        " 306 V" +
        (y - 10) +
        " Q" +
        left +
        " " +
        y +
        " " +
        (left + 9) +
        " " +
        y +
        " H" +
        (x(1) - w / 2 - 5),
    );
    edge(
      i,
      18,
      "M" +
        (x(1) + w / 2) +
        " " +
        y +
        " H" +
        mid +
        " V465 H" +
        right +
        " V459 H" +
        (x(3) - w / 2 - 5),
      true,
    );
  }
  for (const i of [17, 18]) {
    const y = pose(i).y + 10;
    edge(
      16,
      i,
      "M" +
        x(0) +
        " 442 V537 Q" +
        x(0) +
        " 549 " +
        (x(0) + 12) +
        " 549 H" +
        (mid - 10) +
        " Q" +
        mid +
        " 549 " +
        mid +
        " 539 V482 Q" +
        mid +
        " 470 " +
        (mid + 12) +
        " 470 H" +
        (right - 9) +
        " Q" +
        right +
        " 470 " +
        right +
        " 461 V" +
        y +
        " H" +
        (x(3) - w / 2 - 5),
    );
  }
  edge(4, 6, "M" + x(1) + " 158 V167 H" + x(4) + " V200", true);
  edge(5, 7, "M" + x(4) + " 105 V154 H" + x(3) + " V200", true);
  edge(3, 7, "M" + x(2) + " 105 V144 H" + x(3) + " V200", true);
  if (step !== 1)
    edge(7, 12, "M" + x(3) + " 250 V296 H" + x(1) + " V304", true);
  edge(
    2,
    15,
    "M" + (x(1) + w / 2) + " 74 H" + mid + " V308 H" + x(2) + " V376",
    true,
  );
  edge(5, 16, "M" + x(4) + " 105 V172 H8 V420 H" + (x(0) - w / 2 - 4), true);
  edge(
    17,
    25,
    "M" +
      x(3) +
      " 337 V304 H" +
      far +
      " V610 H" +
      (x(2) + w / 2 + 12) +
      " V589 H" +
      (x(2) + w / 2 + 5),
    true,
  );
  if (step === 1) {
    const X = x(1),
      tip = X + w / 2 + 4;
    edge(
      12,
      8,
      "M" +
        (X + w / 2) +
        " 332 H" +
        (mid + 8) +
        " Q" +
        (mid + 20) +
        " 332 " +
        (mid + 20) +
        " 320 V270 Q" +
        (mid + 20) +
        " 258 " +
        (mid + 8) +
        " 258 H" +
        tip,
    );
  }

  return { w, pose, lines };
}
