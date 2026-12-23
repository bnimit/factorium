import { GitHubIdentity, Workspace, WorkspaceLink } from "./github";
import { useEffect, useState, type FormEvent } from "react";
import "./accounts.css";

type Member = {
  email: string;
  actor: string;
  role: string;
  enabled: boolean;
  version: number;
};
type Me = {
  email?: string;
  actor: string;
  role: string;
  runs: { id: string; profile: string; phase: string }[];
};
const params = new URLSearchParams(location.search);
export const accountPage = params.get("account");
const token = accountPage === "reset" ? location.hash.slice(1) : "";
if (token) history.replaceState(null, "", location.pathname + location.search);
const root = "/v1/accounts/";
const authHeaders = {
  "Content-Type": "application/json",
  "X-Factorium": "local",
};
const actions = {
  login: "Sign in",
  signup: "Create account",
  forgot: "Request reset link",
  reset: "Reset password",
  password: "Change password",
};
type Action = keyof typeof actions;

async function send(action: string, body: object) {
  const response = await fetch(root + action, {
    method: "POST",
    headers: authHeaders,
    body: JSON.stringify(body),
  });
  if (!response.ok) {
    if (response.status === 429)
      throw Error("Too many attempts. Try again in five minutes.");
    if (response.status === 409)
      throw Error(
        action === "signup"
          ? "Unable to create this account. Try signing in or resetting your password."
          : "This record changed. Reload to review it.",
      );
    if (action === "login")
      throw Error(
        "Sign-in failed. Check your email and password or ask your admin about access.",
      );
    if (action === "reset" && response.status === 401)
      throw Error("This link is invalid or expired. Request another link.");
    if (response.status === 422)
      throw Error(
        "Check your email and use at least 15 characters for a new password.",
      );
    throw Error("The request failed. Check your session and try again.");
  }
}
const message = (e: unknown) =>
  e instanceof Error ? e.message : "Unable to reach Factorium.";

function Credentials({ mode }: { mode: Action }) {
  const [busy, setBusy] = useState(false),
    [note, setNote] = useState("");
  const changing = ["reset", "signup", "password"].includes(mode);
  async function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const form = e.currentTarget;
    const values = Object.fromEntries(new FormData(form));
    if (changing && values.password !== values.confirm)
      return setNote("Passwords do not match.");
    delete values.confirm;
    if (mode === "reset") values.token = token;
    setBusy(true);
    setNote("");
    try {
      await send(mode, values);
      form.reset();
      if (mode === "forgot")
        setNote(
          "If this account exists, a link was placed in the local mailbox. It expires in 15 minutes.",
        );
      else if (mode === "password" || mode === "reset")
        location.replace("/?account=login&changed=1");
      else location.replace("/?account=home");
    } catch (e) {
      setNote(message(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <form className="account-form" onSubmit={submit}>
      <h2>{actions[mode]}</h2>
      {mode === "login" && params.get("github") === "failed" && (
        <p role="alert">
          GitHub sign-in failed. Sign in with your password and link GitHub from
          your account first.
        </p>
      )}
      {params.has("changed") && <p>Password updated. Sign in again.</p>}
      {mode === "signup" && (
        <p>
          Start as a viewer of the sample project. Use a test email and a unique
          password.
        </p>
      )}
      {mode === "forgot" && (
        <p>
          Reset links go to the private mailbox folder printed at startup. This
          demo sends no email.
        </p>
      )}
      {!["password", "reset"].includes(mode) && (
        <label>
          Email
          <input
            required
            name="email"
            type="email"
            autoComplete="username"
            placeholder="alex@example.test"
            maxLength={254}
          />
        </label>
      )}
      {mode === "password" && (
        <label>
          Current password
          <input
            name="current"
            type="password"
            required
            autoComplete="current-password"
          />
        </label>
      )}
      {mode !== "forgot" && (
        <label>
          {changing ? "New password" : "Password"}
          <input
            name="password"
            type="password"
            minLength={changing ? 15 : 1}
            maxLength={256}
            required
            autoComplete={changing ? "new-password" : "current-password"}
          />
          {changing && <small>At least 15 characters</small>}
        </label>
      )}
      {changing && (
        <label>
          Confirm password
          <input
            name="confirm"
            type="password"
            required
            maxLength={256}
            autoComplete="new-password"
          />
        </label>
      )}
      <button className="primary" disabled={busy}>
        {busy ? "Working…" : actions[mode]}
      </button>
      {note && <p role="status">{note}</p>}
      {mode === "login" && <GitHubIdentity />}
      {mode !== "password" && (
        <div className="account-links">
          {mode !== "login" && <a href="/?account=login">Sign in</a>}
          {mode === "login" && <a href="/?account=signup">Create account</a>}
          {(mode === "login" || mode === "reset") && (
            <a href="/?account=forgot">Forgot password?</a>
          )}
        </div>
      )}
    </form>
  );
}

function Directory() {
  const [members, setMembers] = useState<Member[]>([]),
    [note, setNote] = useState(""),
    [busy, setBusy] = useState(false);
  async function load() {
    const r = await fetch(root + "members", { cache: "no-store" });
    if (!r.ok) {
      setMembers([]);
      throw Error("Administrator access required.");
    }
    setMembers(await r.json());
  }
  useEffect(() => {
    void load().catch((e) => setNote(message(e)));
  }, []);
  async function update(e: FormEvent<HTMLFormElement>, m: Member) {
    e.preventDefault();
    const form = new FormData(e.currentTarget);
    setBusy(true);
    try {
      await send("members", {
        actor: m.actor,
        role: form.get("role"),
        enabled: form.has("enabled"),
        version: m.version,
      });
      await load();
      setNote("Saved. Existing sessions for " + m.email + " have ended.");
    } catch (e) {
      setNote(message(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <section>
      <h2>Project members</h2>
      <p>
        Manage registered accounts. Saving ends the member’s sessions and
        cancels any pending reset link.
      </p>
      {members.length === 0 && <p>No registered accounts yet.</p>}
      {members.map((m) => (
        <form
          className="member"
          key={m.actor + m.version}
          onSubmit={(e) => update(e, m)}
        >
          <strong>{m.email}</strong>
          <select
            name="role"
            aria-label={"Role for " + m.email}
            defaultValue={m.role}
          >
            {["viewer", "operator", "editor"].map((role) => (
              <option key={role}>{role}</option>
            ))}
          </select>
          <label>
            <input type="checkbox" name="enabled" defaultChecked={m.enabled} />{" "}
            Enabled
          </label>
          <button disabled={busy}>Save</button>
        </form>
      ))}
      <p role="status">{note}</p>
    </section>
  );
}

function Home() {
  const [me, setMe] = useState<Me>(),
    [note, setNote] = useState(""),
    [busy, setBusy] = useState(false);
  useEffect(() => {
    let active = true;
    async function refresh() {
      const r = await fetch(root + "me", { cache: "no-store" });
      if (!active) return;
      if (r.status === 401 || r.status === 403) {
        location.replace("/?account=login");
        return;
      }
      if (!r.ok) throw Error("Unable to load account.");
      setMe(await r.json());
    }
    const load = () => void refresh().catch((e) => setNote(message(e)));
    load();
    const timer = setInterval(load, 30000);
    return () => {
      active = false;
      clearInterval(timer);
    };
  }, []);
  async function launch(profile: string) {
    setBusy(true);
    try {
      const r = await fetch("/v1/projects/visualizer-import-pilot/runs", {
        method: "POST",
        headers: authHeaders,
        body: JSON.stringify({
          key: crypto.randomUUID(),
          profile,
          expected: 1,
          reason: "Local operator request",
        }),
      });
      if (!r.ok)
        throw Error("Run unavailable. Check project admission and budget.");
      location.assign("/?run=" + encodeURIComponent((await r.json()).id));
    } catch (e) {
      setNote(message(e));
      setBusy(false);
    }
  }
  return (
    <>
      {note && <p role="status">{note}</p>}
      {me && (
        <>
          <section>
            <h2>{me.email ?? "Demo · " + me.actor}</h2>
            <div className="account-links">
              <strong>Project role · {me.role}</strong>
              {me.role === "admin" && (
                <a href="/settings" target="_blank" rel="noreferrer">
                  AI settings
                </a>
              )}
              <button
                onClick={() =>
                  void send("logout", {})
                    .then(() => location.replace("/?account=login"))
                    .catch((e) => setNote(message(e)))
                }
              >
                Sign out
              </button>
            </div>
          </section>
          {me.email && <GitHubIdentity account />}
          {me.role !== "viewer" && <WorkspaceLink />}
          {me.role === "admin" && <Directory />}
          <section>
            <h2>Recent runs</h2>
            {me.role === "operator" && (
              <div className="account-links">
                <a href="/">New project</a>
                <span>GeoJSON sample</span>
                {["discovery", "feature"].map((p) => (
                  <button
                    key={p}
                    disabled={busy}
                    onClick={() => void launch(p)}
                  >
                    Start {p}
                  </button>
                ))}
              </div>
            )}
            {!me.runs.length && <p>No runs yet.</p>}
            {me.runs.map((r) => (
              <a
                className="run-link"
                key={r.id}
                href={"/?run=" + encodeURIComponent(r.id)}
              >
                <strong>
                  {r.profile} / {r.id.slice(-8)}
                </strong>
                <span>{r.phase} →</span>
              </a>
            ))}
          </section>
          {me.email && <Credentials mode="password" />}
        </>
      )}
    </>
  );
}

export function Accounts() {
  if (accountPage === "github") return <Workspace />;
  const mode: Action =
    accountPage === "signup" ||
    accountPage === "forgot" ||
    accountPage === "reset"
      ? accountPage
      : "login";
  return (
    <div className="account-shell">
      <div className="account-links">
        <a className="brand" href="/">
          Factorium
        </a>
        <a href="/?demo=1">Open replay ↗</a>
      </div>
      <div className="account-grid">
        <header>
          <div className="bands" aria-hidden>
            {["#ff5226", "#ffbf00", "#00b786", "#355bff", "#ab46ff"].map(
              (color) => (
                <span key={color} style={{ background: color }} />
              ),
            )}
          </div>
          <p>01 / LOCAL WORKSPACE</p>
          <h1>{accountPage === "home" ? "Your account" : "Factorium"}</h1>
          <p>Software factory · Simulation</p>
        </header>
        <div>
          {accountPage === "home" ? <Home /> : <Credentials mode={mode} />}
        </div>
      </div>
    </div>
  );
}
