// What was said in the recorded session, and each version drawn in it: take/transcript.jsonl, as Claude Code
// stored it, cut down to the words. Run after record.sh: node art/session/extract.mjs → art/session/session.json.
// Everything on the site that shows this conversation or one of its graphs is made from that file.
import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";

const here = (name) => new URL(name, import.meta.url);
const turns = [];
for (const line of readFileSync(here("take/transcript.jsonl"), "utf8").split("\n").filter(Boolean)) {
  const row = JSON.parse(line), content = row.message?.content;
  if (row.type === "user" && typeof content === "string") {
    // A skill's own text arrives as a message from the person, and is nothing they said.
    if (!content.startsWith("Base directory for this skill")) turns.push({ who: "user", text: content });
  } else if (row.type === "assistant" && Array.isArray(content)) {
    for (const block of content) if (block.type === "text" && block.text.trim()) turns.push({ who: "assistant", text: block.text });
  }
}
// What the model said before reaching for a tool is not its answer: a turn's answer is its last words.
const said = turns.filter((turn, i) => turn.who === "user" || turns[i + 1]?.who !== "assistant");
const history = said.map((turn) => ({ text: turn.text, model: turn.who === "assistant" }));
const versions = JSON.parse(execFileSync("ligament", ["lineage", "--list"], { input: JSON.stringify({ history }) }).toString())
  .map(({ version, parent, body, by_assistant }) => ({ version, parent, by: by_assistant ? "assistant" : "user", source: body }));
writeFileSync(here("session.json"), JSON.stringify({ turns: said, versions }, null, 2) + "\n");
console.log(said.map((turn) => `${turn.who}: ${turn.text.split("\n")[0].slice(0, 90)}`).join("\n"));
console.log(versions.map((v) => `${v.version}${v.parent ? ` ← ${v.parent}` : ""} (${v.by})`).join("\n"));
