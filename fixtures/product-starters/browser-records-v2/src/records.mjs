// Generic local persistence. The product supplies its own fields and rules.
const requireValid = (condition) => {
  if (!condition) throw new Error("Invalid record snapshot");
};
const id = (s) => typeof s === "string" && /^[A-Za-z0-9_-]{1,64}$/.test(s);
const exact = (value, keys) =>
  value &&
  Object.getPrototypeOf(value) === Object.prototype &&
  Object.keys(value).length === keys.length &&
  keys.every((k) => Object.hasOwn(value, k));
export function calendarDay(value) {
  requireValid(
    typeof value === "string" &&
      /^\d{4}-\d\d-\d\d$/.test(value) &&
      new Date(value + "T00:00:00Z").toISOString().startsWith(value),
  );
  return value;
}
export function records(scope, schema, accept, store = localStorage) {
  requireValid(
    id(scope) &&
      Number.isSafeInteger(schema) &&
      schema >= 1 &&
      schema <= 16 &&
      typeof accept === "function",
  );
  const key = "records-v2-" + scope;
  const parse = (raw, version = schema, validate = accept) => {
    requireValid(typeof raw === "string" && raw.length <= 512000);
    const data = JSON.parse(raw);
    requireValid(
      exact(data, ["scope", "schema", "revision", "rows"]) &&
        data.scope === scope &&
        data.schema === version &&
        Number.isSafeInteger(data.revision) &&
        data.revision >= 0 &&
        Array.isArray(data.rows) &&
        data.rows.length <= 2000,
    );
    const ids = new Set();
    for (const row of data.rows) {
      requireValid(
        exact(row, ["id", "kind", "day", "links", "fields"]) &&
          id(row.id) &&
          !ids.has(row.id) &&
          id(row.kind),
      );
      ids.add(row.id);
      if (row.day !== null) calendarDay(row.day);
      requireValid(
        Array.isArray(row.links) &&
          row.links.length <= 64 &&
          new Set(row.links).size === row.links.length,
      );
      requireValid(
        row.fields &&
          Object.getPrototypeOf(row.fields) === Object.prototype &&
          Object.entries(row.fields).every(
            ([k, v]) =>
              id(k) &&
              !["__proto__", "constructor", "prototype"].includes(k) &&
              (typeof v === "boolean" ||
                Number.isSafeInteger(v) ||
                (typeof v === "string" && v.length <= 2048)),
          ),
      );
    }
    for (const row of data.rows) {
      requireValid(row.links.every((link) => ids.has(link) && link !== row.id));
    }
    requireValid(validate(structuredClone(data.rows)) === true);
    return data;
  };
  function read() {
    const raw = store.getItem(key);
    return raw === null ? { scope, schema, revision: 0, rows: [] } : parse(raw);
  }
  const write = (prior, rows) => {
    const next = JSON.stringify({
      scope,
      schema,
      revision: prior.revision + 1,
      rows,
    });
    const data = parse(next);
    // One storage operation. Quota errors leave the prior snapshot intact.
    store.setItem(key, next);
    return data;
  };
  const locked = (fn) => navigator.locks.request(key, fn);
  const commit = (revision, transform) =>
    locked(() => {
      const current = read();
      requireValid(current.revision === revision);
      return write(current, transform(structuredClone(current.rows)));
    });
  return {
    read,
    put: (revision, row) =>
      commit(revision, (rows) => [...rows.filter((v) => v.id !== row.id), row]),
    remove: (revision, key, confirmed) =>
      commit(revision, (rows) => {
        requireValid(confirmed === true && rows.some((v) => v.id === key));
        return rows.filter((v) => v.id !== key);
      }),
    find: (term, month = "") =>
      read().rows.filter(
        (v) =>
          (!month || v.day?.slice(0, 7) === month) &&
          Object.values(v.fields).some((s) =>
            String(s).toLowerCase().includes(term.toLowerCase()),
          ),
      ),
    backup: () => JSON.stringify(read()),
    restore: (revision, raw, confirmed) =>
      commit(revision, () => {
        requireValid(confirmed === true);
        return parse(raw).rows;
      }),
    recover: (damaged, backup, confirmed) =>
      locked(() => {
        requireValid(confirmed === true && damaged === store.getItem(key));
        let invalid = false;
        try {
          parse(damaged);
        } catch {
          invalid = true;
        }
        requireValid(invalid);
        const copy = parse(backup);
        return write(copy, copy.rows);
      }),
    migrate: (revision, validateOld, transform, confirmed) =>
      locked(() => {
        requireValid(confirmed === true && schema > 1);
        const prior = parse(store.getItem(key), schema - 1, validateOld);
        requireValid(prior.revision === revision);
        const rows = transform(structuredClone(prior.rows));
        requireValid(
          rows.length === prior.rows.length &&
            prior.rows.every(
              (old, i) => old.id === rows[i].id && old.kind === rows[i].kind,
            ),
        );
        const backup = JSON.stringify(prior);
        return { backup, current: write(prior, rows) };
      }),
  };
}
