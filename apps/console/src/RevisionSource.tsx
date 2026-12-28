import React, { useEffect, useState } from "react";
import { format } from "prettier/standalone";
import * as babel from "prettier/plugins/babel";
import * as estree from "prettier/plugins/estree";
import { CopyOutput } from "./CopyOutput";

// Parse for display only. Execution, comparison, copying and download use source.
export function RevisionSource({
  revision,
  source,
  copyLabel,
}: {
  revision?: number;
  source: string;
  copyLabel?: string;
}) {
  // Remount on a swap so a previous preview never appears beside new bytes.
  return (
    <SourceView
      key={source}
      source={source}
      copyLabel={
        copyLabel ??
        (revision === undefined
          ? undefined
          : "revision " + revision + " source")
      }
    />
  );
}

function SourceView({
  source,
  copyLabel,
}: {
  source: string;
  copyLabel?: string;
}) {
  const [formatted, setFormatted] = useState<string>();
  const [original, setOriginal] = useState(false);
  useEffect(() => {
    let current = true;
    if (/\bexport\s+function\b/.test(source)) {
      void format(source, {
        parser: "babel",
        plugins: [babel, estree],
        printWidth: 76,
      })
        .then((result) => {
          if (current) setFormatted(result.trimEnd());
        })
        .catch(() => {
          if (current) setFormatted(undefined);
        });
    }
    return () => {
      current = false;
    };
  }, [source]);
  const toggle = formatted && formatted !== source;
  return (
    <>
      <div className="output-heading revision-toolbar">
        <span>
          app.mjs ·{" "}
          {toggle && !original ? "Formatted preview" : "Original source"}
        </span>
        <div className="actions">
          {toggle && (
            <button type="button" onClick={() => setOriginal(!original)}>
              {original ? "Show formatted" : "Show original"}
            </button>
          )}
          {copyLabel && <CopyOutput label={copyLabel} text={source} />}
        </div>
      </div>
      <pre tabIndex={0}>{(!original && formatted) || source}</pre>
    </>
  );
}
