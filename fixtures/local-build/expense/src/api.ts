export type Write = {
  id: string;
  label: string;
  amount_cents: number;
  people: number;
};
export type Collection = {
  items: Write[];
  total_cents: number;
  shares_cents: number[];
};
export const people = __COUNT__;
export async function request(body?: Write): Promise<Collection> {
  const token = location.hash.slice(1) || sessionStorage.getItem("preview");
  if (location.hash) {
    sessionStorage.setItem("preview", location.hash.slice(1));
    history.replaceState(null, "", "/");
  }
  const result = await fetch("__PATH__", {
    headers: {
      Authorization: "Bearer " + token,
      "Content-Type": "application/json",
    },
    method: body ? "POST" : "GET",
    body: body ? JSON.stringify(body) : undefined,
    signal: AbortSignal.timeout(10000),
  });
  if (!result.ok)
    throw new Error(
      result.status === 409
        ? "This entry changed. Reload before editing again."
        : result.status === 422
          ? "Check the values and try again."
          : result.status === 403
            ? "Preview closed. Return to Factorium."
            : "Service unavailable. Retry your entry.",
    );
  return result.json();
}
