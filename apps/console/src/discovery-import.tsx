import { useState } from "react";
import { matchPreview } from "./idea-match";
import runtime from "../../../config/studio-runtime.json";

export function DiscoveryImport({
  copy,
  workspace = false,
}: {
  copy: (goal: string) => void;
  workspace?: boolean;
}) {
  const [draft, setDraft] = useState<{
    goal: string;
    markdown: string;
    revision: number;
    checksum: string;
  } | null>(null);
  const [selected, select] = useState("");
  const [message, setMessage] = useState("");
  async function check(file: File) {
    setDraft(null);
    select("");
    setMessage("");
    try {
      if (file.size > 131072) throw Error();
      const { manifest, markdown, checksum } = JSON.parse(await file.text());
      if (
        typeof manifest !== "string" ||
        typeof markdown !== "string" ||
        typeof checksum !== "string"
      )
        throw Error();
      const bytes = new TextEncoder().encode(manifest + "\n" + markdown);
      const digest = Array.from(
        new Uint8Array(await crypto.subtle.digest("SHA-256", bytes)),
        (v) => v.toString(16).padStart(2, "0"),
      ).join("");
      if (digest !== checksum) throw Error();
      const { schema, goal, revision } = JSON.parse(manifest);
      if (
        schema !== "factorium.discovery.v1" ||
        typeof goal !== "string" ||
        !goal.trim() ||
        goal.length > 1000 ||
        !Number.isSafeInteger(revision) ||
        revision < 1
      )
        throw Error();
      setDraft({ goal, markdown, revision, checksum });
    } catch {
      setMessage("Invalid discovery package, unknown format or changed bytes.");
    }
  }
  const mode = draft && matchPreview(draft.goal)?.mode;
  return (
    <details>
      <summary>Open a discovery package</summary>
      <p>
        Only the proposed goal can be copied. Check it before saving. No
        permissions or results transfer.
      </p>
      <label>
        Verify a planning file locally
        <input
          type="file"
          accept=".json"
          onChange={(e) => {
            const f = e.target.files?.[0];
            if (f) void check(f);
          }}
        />
      </label>
      <p role="status">{message}</p>
      {draft && (
        <>
          <p>
            Integrity matched · revision {draft.revision}. Origin and current
            approval are unverified.
          </p>
          <code style={{ overflowWrap: "anywhere" }}>{draft.checksum}</code>
          <pre style={{ whiteSpace: "pre-wrap", overflowWrap: "anywhere" }}>
            {draft.markdown}
          </pre>
          <p>
            {mode && Object.hasOwn(runtime.templates, mode)
              ? "Possible Studio example after separate confirmation · " + mode
              : "Plan only · no matching preview required."}
          </p>
          <p>Proposed goal · {draft.goal}</p>
          {workspace && (
            <>
              <button onClick={() => select(draft.goal)}>
                Select proposed goal
              </button>
              <label>
                Words to copy into a new private idea
                <textarea
                  value={selected}
                  onChange={(e) => select(e.target.value)}
                />
              </label>
              <p>Original → new idea</p>
              <pre>
                {draft.goal} → {selected || "Nothing selected"}
              </pre>
              <p>
                Remove sensitive details and re-enter exclusions from the brief.
                Permissions, evidence and approvals stay behind.
              </p>
            </>
          )}
          <button
            type="button"
            disabled={
              workspace &&
              (!selected.trim() ||
                /@|https?:|bearer |password|sk-|ghp_/i.test(selected))
            }
            onClick={() => {
              copy(workspace ? selected : draft.goal);
              setDraft(null);
              setMessage(
                "Unreviewed goal copied. Check the idea note before saving.",
              );
            }}
          >
            Copy goal to new unreviewed idea
          </button>
        </>
      )}
    </details>
  );
}
