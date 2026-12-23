// Only suggest a runnable preview when the note describes its core action.
const resources = {
  loan: [
    "tool",
    "book",
    "bike",
    "camera",
    "drill",
    "device",
    "instrument",
    "laptop",
    "vehicle",
    "toy",
  ],
  reserve: [
    "room",
    "desk",
    "appointment",
    "court",
    "seat",
    "studio",
    "table",
    "slot",
  ],
  track: [
    "task",
    "assignment",
    "deadline",
    "chore",
    "order",
    "project",
    "milestone",
    "ticket",
    "application",
    "job",
  ],
};
export type Mode = keyof typeof resources;
export function matchPreview(text: string) {
  const note = text.toLowerCase().replace(/\s+/g, " ");
  if (/\b(no|not|don't|don’t|never|without|instead of|avoid)\b/.test(note))
    return;
  const loan =
    /\b(lend|lending|borrow|borrowing|borrowed|loans?|check out)\b/.exec(note);
  const reserve =
    /\b(book|booking|reserve|reserving|schedule|scheduling|reservations?)\b/.exec(
      note,
    );
  const track =
    /\b(track|tracking|manage|organize|monitor|list|checklist)\b/.exec(note);
  const matches = [];
  for (const mode of Object.keys(resources) as Mode[]) {
    const term = resources[mode].find((word) =>
      new RegExp("\\b" + word + "s?\\b").test(note),
    );
    const action = { loan, reserve, track }[mode];
    if (!action) continue;
    const supported =
      mode === "loan"
        ? (term || /\b(equipment|inventory|returns?|due back)\b/.test(note)) &&
          !/\b(money|mortgage|bank|credit|interest|debt)\b/.test(note)
        : mode === "reserve"
          ? term ||
            (/\b(meetings?|bookings|reservations?|time slots?)\b/.test(note) &&
              action[0] !== "book")
          : term || /\b(homework|due dates?|to[- ]do|checklist)\b/.test(note);
    if (supported)
      matches.push({
        mode,
        action: action[0],
        record: term ? term[0].toUpperCase() + term.slice(1) : undefined,
      });
  }
  return matches.length === 1 ? matches[0] : undefined;
}
export const billExample = (note: string) => /\bbills?\b/i.test(note);

// Each recognized capability supplies its own editable acceptance example.
// An empty result deliberately leaves scope to the creator.
export function capabilities(text: string) {
  // Avoid suggesting actions the creator explicitly excluded.
  const note = text.replace(
    /\b(?:no|not|don't|don’t|never|without|instead of|avoid)\b[^.,;!?\n]*/gi,
    " ",
  );
  const results: { title: string; check: string }[] = [];
  const add = (title: string, check: string) => results.push({ title, check });
  const platform = [
    /\bandroid\b/i.test(note) && "Android",
    /\bios\b/i.test(note) && "iOS",
  ]
    .filter(Boolean)
    .join(" and ");
  const journal = /\b(journal(?:ing|ling)?|diar(?:y|ies))\b/i.test(note);
  const voice = /\b(voice|audio|dictat(?:e|ion|ing)|spoken|speech)\b/i.test(
    note,
  );
  const notes = /\b(notes?|memos?)\b/i.test(note);
  const automatic = /\b(auto(?:matically|matic)?|ai)\b/i.test(note);
  const subject = journal
    ? "entries"
    : notes
      ? "notes"
      : /\b(photo|image)s?\b/i.test(note)
        ? "photos"
        : "items";
  const item = journal
    ? "entry"
    : notes
      ? "note"
      : subject === "photos"
        ? "photo"
        : "item";
  const target = platform ? " on " + platform : "";
  if (voice)
    add(
      "Capture voice" + (notes || journal ? " notes" : " recordings") + target,
      "Start and stop a recording" +
        target +
        " and save it without typing. If microphone access is denied, explain how to retry.",
    );
  if (journal)
    add(
      "Keep a daily journal",
      "Reopen the journal, choose a date and " +
        (voice ? "play the saved recording" : "read the saved entry") +
        " for that day.",
    );
  else if (notes)
    add(
      "Save and revisit notes",
      "Reopen a saved note and verify its contents match the original.",
    );
  if (/\b(labels?|labell?ing|tags?|tagging)\b/i.test(note))
    add(
      (automatic ? "Automatically label " : "Label ") + subject,
      (automatic
        ? "A new " + item + " receives a relevant label automatically. "
        : "Add a label to a saved " + item + ". ") +
        "Correct the label and verify it stays changed after reopening.",
    );
  if (
    /\b(group|grouping|cluster|clustering|categorize|categorise|categorization)\b/i.test(
      note,
    )
  )
    add(
      (automatic ? "Automatically group " : "Group related ") + subject,
      "Two related " +
        subject +
        (automatic
          ? " are grouped automatically. An unrelated "
          : " appear together. An unrelated ") +
        item +
        " stays separate. Moving one preserves its contents.",
    );
  if (/\b(search|searching|filter|filtering|find)\b/i.test(note))
    add(
      "Search " + subject,
      "A matching search returns the relevant " +
        subject +
        ". A search with no matches offers a way to clear the filter.",
    );
  if (/\b(remind|reminders?|notify|notifications?|alerts?)\b/i.test(note))
    add(
      "Set reminders",
      "A reminder arrives once at the chosen time. Turning it off stops future reminders.",
    );
  if (/\b(lists?|checklists?|to[- ]do)\b/i.test(note) && !notes && !journal)
    add(
      "Save a list",
      "After adding an item, the person can reopen the list and see the saved item exactly once.",
    );
  if (/\b(share|shared|sharing|invite|inviting)\b/i.test(note))
    add(
      "Control sharing",
      "An invited person can access the shared " +
        item +
        ". A person without access cannot open it.",
    );
  if (/\b(upload|import)(s|ing)?\b/i.test(note))
    add(
      "Import files",
      "A valid file imports once. Invalid input identifies the problem and leaves existing data unchanged.",
    );
  return results;
}
export function proposeChecks(note: string) {
  const preview = matchPreview(note);
  const checks = capabilities(note).map((c) => c.check);
  if (preview?.mode === "loan")
    checks.unshift(
      "An active loan shows the borrower and due date. A second loan is blocked until the item is returned.",
    );
  if (preview?.mode === "reserve")
    checks.unshift(
      "A reservation blocks overlapping times for the same resource. Adjacent slots remain available.",
    );
  if (preview?.mode === "track")
    checks.unshift(
      "Open tasks show their deadlines. Completing a task removes it from the overdue view.",
    );
  if (!checks.length)
    checks.push(
      "With a realistic example, a first-time user can demonstrate the intended result for “" +
        Array.from(note.trim().replace(/\s+/g, " ")).slice(0, 180).join("") +
        "”.",
    );
  checks.push(
    "An interrupted attempt can be retried without losing progress or duplicating work.",
  );
  return checks.join("\n");
}
