import { useEffect, useState } from "react";

type Connection = { sso: boolean; linked: boolean; login?: string };
export async function github(path: string, body?: object) {
  const r = await fetch("/v1/github" + path, {
    method: body ? "POST" : "GET",
    headers: { "X-Factorium": "local", "Content-Type": "application/json" },
    body: JSON.stringify(body),
    cache: "no-store",
  });
  if (!r.ok)
    throw Error(
      r.status === 409
        ? "The review changed. Refresh and check the current version."
        : r.status === 502
          ? "GitHub is unavailable or access changed. Check the installation."
          : "Check your session and access, then try again.",
    );
  return r.json();
}
export function GitHubIdentity({ account = false }: { account?: boolean }) {
  const [state, set] = useState<Connection>();
  const [busy, lock] = useState(false),
    [note, say] = useState("");
  useEffect(() => {
    void github("")
      .then(set)
      .catch(() => say("GitHub status unavailable."));
  }, []);
  async function connect() {
    lock(true);
    try {
      if (account && state?.linked) {
        await github("/unlink", {});
        set(await github(""));
      } else {
        location.assign((await github("/start", { link: account })).url);
      }
    } catch (e) {
      say((e as Error).message);
    } finally {
      lock(false);
    }
  }
  if (!state?.sso) return note ? <p role="status">{note}</p> : null;
  return (
    <div className="account-links">
      {account && (
        <strong>{state.linked ? "@" + state.login : "GitHub sign-in"}</strong>
      )}
      <button type="button" disabled={busy} onClick={() => void connect()}>
        {account
          ? state.linked
            ? "Unlink GitHub"
            : "Link GitHub"
          : "Sign in with GitHub"}
      </button>
      {note && <p role="status">{note}</p>}
    </div>
  );
}
