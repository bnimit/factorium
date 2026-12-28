export function dateKey(value) {
  return [
    value.getFullYear(),
    String(value.getMonth() + 1).padStart(2, "0"),
    String(value.getDate()).padStart(2, "0"),
  ].join("-");
}

export function week(now) {
  return Array.from({ length: 7 }, (_, i) =>
    dateKey(new Date(now.getFullYear(), now.getMonth(), now.getDate() + i - 6)),
  );
}
