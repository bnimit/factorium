export type Draft = {
  note: string;
  goal: string;
  features: string[];
  excluded: string[];
  answers: { question: string; answer: string }[];
  evidence: { source: string; observation: string }[];
};
export type Candidate = { understanding: string; question: string };

const text = (v: unknown, n: number) =>
  typeof v === "string" &&
  !!v.trim() &&
  new TextEncoder().encode(v).length <= n &&
  !/[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f-\u009f]|-----BEGIN|github_pat_|ghp_|\bsk-|AKIA|Bearer /.test(
    v,
  );
export function validDraft(value: unknown): value is Draft {
  if (!value || typeof value !== "object" || Object.keys(value).length !== 6)
    return false;
  const d = value as Draft;
  if (
    !text(d.note, 4096) ||
    !(d.goal === "" || text(d.goal, 500)) ||
    !Array.isArray(d.features) ||
    !Array.isArray(d.excluded)
  )
    return false;
  const entries = [...d.features, ...d.excluded];
  return (
    entries.length <= 32 &&
    entries.every((s) => text(s, 200)) &&
    new Set(entries.map((s) => s.trim().toLowerCase())).size ===
      entries.length &&
    Array.isArray(d.answers) &&
    d.answers.length <= 12 &&
    d.answers.every(
      (a) =>
        a &&
        Object.keys(a).length === 2 &&
        text(a.question, 200) &&
        text(a.answer, 500),
    ) &&
    Array.isArray(d.evidence) &&
    d.evidence.length <= 12 &&
    d.evidence.every(
      (e) =>
        e &&
        Object.keys(e).length === 2 &&
        text(e.source, 200) &&
        text(e.observation, 500),
    )
  );
}
