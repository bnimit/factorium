// Input is one checked-in synthetic source file. The host verifies the edit.
const { role, base } = JSON.parse(require("node:fs").readFileSync(0, "utf8"));
const interfaces = Object.values(require("node:os").networkInterfaces()).flat();
if (interfaces.some((i) => !i.internal)) process.exit(2);
const socket = require("node:net").createConnection(80, "192.0.2.1");
socket.on("connect", () => process.exit(3));
socket.on("error", (e) => {
  if (e.code !== "ENETUNREACH") process.exit(4);
  const source = role === "backend"
    ? base.replace("if valid {", "if valid && !layers.contains(&id) {")
    : base.replace("control.submit();", "control.submit();\n  control.focus();");
  process.stdout.write(JSON.stringify({ source, egress: "denied", log: "token=CANARY" }));
});
