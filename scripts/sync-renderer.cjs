// Regenerates ui/pet/sprites/renderer.js from the mascot prototype's app.js.
//
//   node scripts/sync-renderer.cjs <path to prototype app.js>
//
// Keeps the drawing code as is and drops what the widget does differently:
// the prototype's demo page (everything from "---------- DOM ----------"),
// and UI text (state labels, triggers, speech lines, character names), which
// lives in /locales. New states and characters also need entries there and in
// renderer.d.ts / crates/core/src/config.rs.

const fs = require("fs");
const path = require("path");

const [src] = process.argv.slice(2);
if (!src) {
  console.error("usage: node scripts/sync-renderer.cjs <prototype app.js>");
  process.exit(1);
}
const out = path.join(__dirname, "..", "ui", "pet", "sprites", "renderer.js");
const proto = fs.readFileSync(src, "utf8").replace(/\r\n/g, "\n");

const domAt = proto.indexOf("// ---------- DOM ----------");
if (domAt < 0) throw new Error("no '---------- DOM ----------' marker in the prototype");
let code = proto.slice(0, domAt).trimEnd() + "\n";

// Title line → the widget's header.
code = code.replace(
  /^\/\/ -{10} Pixel pet[^\n]*\n/,
  "// ---------- Pixel pet renderer ----------\n" +
    "// Generated from the mascot prototype (claude-usage-widget-mascot/app.js) by\n" +
    "// scripts/sync-renderer.cjs: do not edit by hand. Only UI text moved to /locales.\n",
);

// STATES: keep frame timing only.
const statesStart = code.indexOf("const STATES = {");
const statesEnd = code.indexOf("\n};\n", statesStart);
if (statesStart < 0 || statesEnd < 0) throw new Error("STATES block not found");
// Each entry starts on a line "  name: {" and may continue on the next lines.
const entries = [];
for (const line of code.slice(statesStart, statesEnd).split("\n").slice(1)) {
  const start = line.match(/^ {2}(\w+):\s*\{/);
  if (start) entries.push([start[1], line]);
  else if (entries.length) entries[entries.length - 1][1] += "\n" + line;
}
if (!entries.length) throw new Error("no STATES entries");
const states = entries.map(([name, body]) => {
  const durs = body.match(/durs:\s*(\[[^\]]*\])/);
  if (!durs) throw new Error(`state ${name} has no durs`);
  const blink = /blinkLast:\s*true/.test(body) ? ", blinkLast: true" : "";
  return `  ${name}: { durs: ${durs[1]}${blink} },`;
});
code =
  code.slice(0, statesStart) +
  "// Frame timing per state. Labels and speech lines are translated: see /locales\n" +
  "// (state.<name>, pet.lines.<name>).\n" +
  "const STATES = {\n" +
  states.join("\n") +
  code.slice(statesEnd);

// Character names are translated too (character.<id>).
code = code.replace(/name: '[^']*', /g, "");

code += "\nexport { N, STATES, ORDER, CHARACTERS, renderFrame, frameAt };\n";
fs.writeFileSync(out, code);
console.log(`wrote ${path.relative(process.cwd(), out)}: states ${entries.map((e) => e[0]).join(", ")}`);
