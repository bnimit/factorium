import React, { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import "./copy-output.css";

type Output = { label: string; text: string };

// The caller supplies just the intended payload, never a container's innerText.
export function CopyOutput({ label, text }: Output) {
  const [state, setState] = useState<"idle" | "copied" | "manual">("idle");
  const generation = useRef(0);
  const timer = useRef<number | undefined>(undefined);
  useEffect(() => {
    setState("idle");
    return () => {
      generation.current++;
      window.clearTimeout(timer.current);
    };
  }, [text, label]);

  async function copy() {
    const request = ++generation.current;
    window.clearTimeout(timer.current);
    try {
      await navigator.clipboard.writeText(text);
      if (request !== generation.current) return;
      setState("copied");
      timer.current = window.setTimeout(() => setState("idle"), 1800);
    } catch {
      if (request === generation.current) setState("manual");
    }
  }
  const copied = state === "copied";
  return (
    <>
      <button
        className="copy-output"
        type="button"
        aria-label={"Copy " + label}
        title={copied ? "Copied" : "Copy " + label}
        data-copied={copied}
        disabled={!text}
        onClick={() => void copy()}
      >
        <svg
          viewBox="0 0 24 24"
          width="18"
          height="18"
          fill="none"
          stroke="currentColor"
          strokeWidth="1.8"
          strokeLinejoin="round"
          strokeLinecap="round"
          aria-hidden="true"
        >
          {copied ? (
            <path d="m4 12 5 5L20 6" />
          ) : (
            <>
              <rect x="8" y="8" width="12" height="13" rx="2" />
              <path d="M15.5 5V4a1 1 0 0 0-1-1H5a2 2 0 0 0-2 2v10a1 1 0 0 0 1 1h1" />
            </>
          )}
        </svg>
      </button>
      <span className="copy-status" role="status">
        {copied ? "Copied " + label : ""}
      </span>
      {state === "manual" &&
        createPortal(
          <ManualCopy
            label={label}
            text={text}
            close={() => setState("idle")}
          />,
          document.body,
        )}
    </>
  );
}

function ManualCopy({ label, text, close }: Output & { close: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const node = dialog.current!;
    node.showModal();
    node.querySelector("textarea")?.select();
    return () => node.close();
  }, []);
  return (
    <dialog
      className="manual-copy"
      ref={dialog}
      aria-label="Copy manually"
      onClose={close}
    >
      <h2>Copy manually</h2>
      <p>
        Clipboard access is unavailable. Use your device’s Copy command on the
        selected text.
      </p>
      <textarea
        aria-label={label}
        readOnly
        rows={7}
        value={text}
        spellCheck={false}
      />
      <button type="button" onClick={() => dialog.current?.close()}>
        Close
      </button>
    </dialog>
  );
}
