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

export function WorkspaceLink() {
  const [show, set] = useState(false);
  useEffect(() => {
    void github("")
      .then((v) => set(v.repositories))
      .catch(() => set(false));
  }, []);
  return show ? (
    <section>
      <a className="run-link" href="/?account=github">
        GitHub workspace
      </a>
    </section>
  ) : null;
}
type Repo = {
  id: number;
  name: string;
  base: string;
  version: number;
  active: boolean;
};
type Registry = {
  installation: number;
  allowed: number[];
  role: string;
  repositories: Repo[];
};
export function Workspace() {
  const [data, set] = useState<Registry>(),
    [note, say] = useState(""),
    [busy, lock] = useState(false);
  async function load() {
    try {
      set(await github("/repositories"));
    } catch (e) {
      say((e as Error).message);
    }
  }
  useEffect(() => {
    void load();
  }, []);
  async function change(id: number, action: string) {
    lock(true);
    say("");
    try {
      const expected =
        data?.repositories.find((r) => r.id === id)?.version ?? 0;
      await github("/repositories", {
        repository: id,
        action,
        expected,
        key: crypto.randomUUID(),
      });
      await load();
    } catch (e) {
      say((e as Error).message);
    } finally {
      lock(false);
    }
  }
  const admin = data?.role === "admin";
  return (
    <div className="account-shell gh">
      <div className="account-links">
        <a className="brand" href="/">
          Factorium
        </a>
        <a href="/?account=home">Back to account</a>
      </div>
      <header>
        <div className="bands" aria-hidden>
          {["#ff5226", "#ffbf00", "#00b786", "#355bff", "#ab46ff"].map(
            (color) => (
              <span key={color} style={{ background: color }} />
            ),
          )}
        </div>
        <h1>GitHub workspace</h1>
        {data && (
          <p>
            Installation {data.installation} · {data.role} ·{" "}
            {data.repositories.filter((r) => r.active).length} connected
          </p>
        )}
      </header>
      {note && <p role="alert">{note}</p>}
      {data?.allowed.map((id) => {
        const r = data.repositories.find((r) => r.id === id);
        if (!admin && !r?.active) return null;
        return (
          <section key={id}>
            <div className="account-links">
              <div>
                <h2>{r?.active ? r.name : "Repository " + id}</h2>
                <p>
                  {r?.active
                    ? "#" + id + " · " + r.base + " · Connected"
                    : "Approved for connection"}
                </p>
              </div>
              {admin && (
                <div className="group">
                  <button
                    disabled={busy}
                    onClick={() => void change(id, "connect")}
                  >
                    {r?.active ? "Revalidate" : "Connect repository"}
                  </button>
                  {r?.active && (
                    <button
                      disabled={busy}
                      onClick={() => void change(id, "disconnect")}
                    >
                      Disconnect
                    </button>
                  )}
                </div>
              )}
            </div>
            {r?.active && <Issues key={r.version} repo={r} role={data.role} />}
          </section>
        );
      })}
    </div>
  );
}

type Issue = {
  title: string;
  state: string;
  number: number;
  url: string;
  revision: number;
};
function Issues({ repo, role }: { repo: Repo; role: string }) {
  const path = "/repositories/" + repo.id + "/issues";
  const [items, set] = useState<Issue[]>([]),
    [busy, lock] = useState(false),
    [note, say] = useState("");
  async function refresh(sync = false) {
    lock(true);
    try {
      const result = sync ? await github(path, {}) : null;
      set(await github(path));
      say(result ? result.changed + " revisions saved" : "");
    } catch (e) {
      set([]);
      say((e as Error).message);
    } finally {
      lock(false);
    }
  }
  useEffect(() => {
    void refresh();
  }, [path]);
  return (
    <div className="gh-inbox">
      <div className="account-links">
        <strong>Issues · {items.length}</strong>
        <div className="group">
          <button disabled={busy} onClick={() => void refresh()}>
            Refresh
          </button>
          {["admin", "operator"].includes(role) && (
            <button
              className="primary"
              disabled={busy}
              onClick={() => void refresh(true)}
            >
              Sync issues
            </button>
          )}
        </div>
      </div>
      <p role="status">{busy ? "Loading…" : note}</p>
      {items.map((item) => (
        <div key={item.number} className="run-link">
          <a href={item.url} rel="noreferrer" target="_blank">
            #{item.number} {item.title}
          </a>
          <span>
            {item.state} · v{item.revision}
          </span>
        </div>
      ))}
    </div>
  );
}
