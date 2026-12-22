const events = [];
retry({ submit() { events.push("submitted"); }, focus() { events.push("focused"); } });
require("node:assert/strict").deepEqual(events, ["submitted", "focused"]);
process.stdout.write("PASS");
