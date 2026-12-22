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
        ? "Check the current issue, branch, CI results and review status before continuing."
        : r.status === 502
          ? "GitHub is unavailable or access changed. Check the installation."
          : "Check your session and access, then try again.",
    );
  return r.json();
}
