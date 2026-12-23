// An offline readback probe. No product input.
const fs = require("node:fs");
if (process.argv[2] === "save") fs.writeFileSync("/tmp/example", "saved");
else process.stdout.write(fs.readFileSync("/tmp/example", "utf8"));
