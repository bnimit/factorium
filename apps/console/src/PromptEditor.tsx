import React, { useState } from "react";
import catalog from "../../../config/agents.json";
import instructions from "../../../config/app-specialists.json";

export function PromptEditor({
  values,
  set,
}: {
  values: Record<string, string>;
  set: (v: Record<string, string>) => void;
}) {
  const [role, select] = useState("intake");
  const item = catalog.agents.find((a) => a.id === role)!;
  const value = values[role] ?? "";
  const bytes = new TextEncoder().encode(value).length;
  function edit(v: string) {
    const copy = { ...values };
    if (v) copy[role] = v;
    else delete copy[role];
    set(copy);
  }
  return (
    <details>
      <summary>
        Specialist instructions · {Object.keys(values).length} custom
      </summary>
      <p>
        Preferences apply to this new project. Host checks and fixed output
        requirements still apply. Keep secrets out.
      </p>
      <label>
        Specialist
        <select value={role} onChange={(e) => select(e.target.value)}>
          {catalog.agents.map((a) => (
            <option key={a.id} value={a.id}>
              {a.name}
            </option>
          ))}
        </select>
      </label>
      <strong>
        Catalog v{item.version} · {item.output}
      </strong>
      <p>{item.system_prompt}</p>
      <label>
        Additional system instructions
        <textarea
          rows={3}
          value={value}
          onChange={(e) => edit(e.target.value)}
        />
      </label>
      <small>{bytes} / 480 UTF-8 bytes</small>{" "}
      <button type="button" onClick={() => edit("")}>
        Reset instructions
      </button>
      <details>
        <summary>Compare with default</summary>
        <p>{instructions[role as keyof typeof instructions]}</p>
        <p>{value.trim() ? "Your addition · " + value : "No change"}</p>
      </details>
    </details>
  );
}
