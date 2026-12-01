// Makes the page's figures from the recorded session (art/session/session.json) and the real engine: each of
// the session's graphs as the engine draws it, the first one's source, what a compaction keeps of the
// conversation, and a few more things the engine draws. Nothing on the page draws a graph itself. The session
// played on the first page is its own screens, which art/session/render.mjs writes.
// Run with: node art/record.mjs (it needs `ligament` on PATH).
import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const wait = (ms) => new Promise((done) => setTimeout(done, ms));

const session = JSON.parse(readFileSync(new URL("./session/session.json", import.meta.url), "utf8"));
// Wide enough that the session's widest graph is drawn and not listed.
const room = (source) => { const said = execFileSync("ligament", ["render", "--hash", "--columns", "400"], { input: source }).toString().split("\n"); return [Number(/^columns (\d+)/m.exec(said.join("\n"))[1]), said.length - said.findIndex((line) => line.startsWith("columns")) - 1]; };
const COLUMNS = Math.max(92, ...session.versions.map((v) => room(v.source)[0] + 2));
const [FIRST, EDITED] = session.versions;
if (!(FIRST && EDITED?.by === "user" && EDITED.parent === FIRST.version))
  throw new Error("the session is not the one the page tells: a graph, and the person's edit of it");

// A drawing for the transcript: the packed cells `render --cells` answers with, as rows of [text, fg, bg] runs.
export function drawn(source, columns = COLUMNS) {
  const [size, packed] = execFileSync("ligament", ["render", "--cells", "--columns", String(columns)], { input: source }).toString().trim().split("\n").slice(-1)[0].split(/ (?=[^ ]+$)/);
  const [cols, rows] = size.split(" ").map(Number);
  const cells = new Uint32Array(new Uint8Array(Buffer.from(packed, "base64")).buffer);
  const hex = (c) => (c > 0xffffff ? "" : `#${c.toString(16).padStart(6, "0")}`);
  const out = [];
  for (let y = 0; y < rows; y++) {
    const row = [];
    for (let x = 0; x < cols; x++) {
      const i = (y * cols + x) * 3, ch = String.fromCodePoint(cells[i]), fg = hex(cells[i + 1]), bg = hex(cells[i + 2]);
      const last = row[row.length - 1];
      if (last && last[1] === fg && last[2] === bg) last[0] += ch; else row.push([ch, fg, bg]);
    }
    out.push(row);
  }
  return { cols, rows: out };
}


// What a compaction keeps of that conversation, by the engine, from the conversation as it was stored.
const history = session.turns.map((turn) => ({ text: turn.text, model: turn.who === "assistant" }));
const kept = JSON.parse(execFileSync("ligament", ["lineage", "--carry"], { input: JSON.stringify({ history }) }).toString());
const carry = { rows: kept.text.split("\n").filter((line) => /^  \S+@\d/.test(line)).map((line) => line.trim()), drawn: kept.carried };

// The plate's joint as the graph it is, which the hero's engraving resolves into.
const KNEE = `flowchart TB
  femur[femur] -->|collateral| tibia[tibia]
  femur -->|cruciate| tibia
  femur -->|collateral| fibula[fibula]
  tibia -->|patellar| patella[patella]
`;

// The session's versions, as a graph: each one and the version it was made from.
const VERSIONS = "flowchart LR\n" + session.versions.map((v, n) => `  v${n}["${v.version}"]\n` + (v.parent ? `  v${session.versions.findIndex((p) => p.version === v.parent)} --> v${n}\n` : "")).join("");

// What else the engine draws, each a thing a model writes unasked: classes with their colours, a group with
// shapes and states, a state diagram, and a graph too wide for its room, which is listed.
// The three a docs page shows beside its drawing are kept in one file, so the page prints the source that was drawn.
const { styled: STYLED, grouped: GROUPED, states: STATES } = JSON.parse(readFileSync(new URL("./sources.json", import.meta.url), "utf8"));
const TOO_WIDE = `flowchart LR
${[1, 2, 3, 4].map((n) => `  a${n}[read part ${n}] --> b${n}[check part ${n}] --> c${n}[write part ${n}]`).join("\n")}
  c1 & c2 & c3 & c4 --> done[report]
`;
// A model check as /statechart (pstack) charts it: ligament's own canvas messages, checked with the child's
// number check taken out, which is the case a line sent again is applied twice in. The file is the skill's chart as
// it wrote it (.claude/skills/verify-control-socket, NoFilter.cfg); the engine supplies the colours its classes name.
const CHECKED = readFileSync(new URL("./checked.mmd", import.meta.url), "utf8");
// A drawing the engine answers as rows of plain text, a graph listed among them, as one run a row.
const listed = (source, columns) => ({ rows: execFileSync("ligament", ["render", "--columns", String(columns)], { input: source }).toString().trimEnd().split("\n").map((row) => [[row, "", ""]]) });

const about = (source) => /^about (.*)$/m.exec(execFileSync("ligament", ["hash"], { input: source }).toString())?.[1] ?? "";
const look = execFileSync("ligament", ["look"]).toString();
const demo = {
  fade: /^fade (.*)$/m.exec(look)[1].split(" "),
  columns: COLUMNS,
  drawings: session.versions.map((v) => ({ label: v.version, parent: v.parent, by: v.by, about: about(v.source), ...drawn(v.source, COLUMNS) })),
  source: FIRST.source,
  knee: drawn(KNEE, 40),
  versions: drawn(VERSIONS, COLUMNS),
  styled: drawn(STYLED, 76),
  grouped: drawn(GROUPED, 76),
  states: drawn(STATES, 76),
  listed: listed(TOO_WIDE, 44),
  checked: drawn(CHECKED, room(CHECKED)[0]),
  carry,
};
const out = fileURLToPath(new URL("../src/demo.json", import.meta.url));
writeFileSync(out, JSON.stringify(demo));
console.log(`${COLUMNS} columns, ${demo.drawings.length} versions → ${out}`);
