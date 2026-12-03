// Writes the static texts the Rust agent embeds, from the TS app (so they can't drift by hand-copying):
//   src/prompts/head.txt   the system prompt up to the embedded core.md
//   tests/fixtures/tools.json   the test tool catalog (app/test/tool-catalog.ts)
// Run from the repo root: bun rust/tools/gen-static.ts
import { writeFileSync } from "node:fs";
import coreFile from "../../app/src/prompts/core.md" with { type: "text" };
import { SYSTEM_PROMPT } from "../../app/src/agent";
import { TOOL_DEFS } from "../../app/test/tool-catalog";

const core = coreFile.replace(/<!--[\s\S]*?-->/g, "").trim();
if (!SYSTEM_PROMPT.endsWith(core)) throw new Error("the system prompt no longer ends with core.md");
const head = SYSTEM_PROMPT.slice(0, SYSTEM_PROMPT.length - core.length);
const out = "rust/crates/engineer-core";
writeFileSync(`${out}/src/prompts/head.txt`, head);
writeFileSync(`${out}/tests/fixtures/tools.json`, JSON.stringify(TOOL_DEFS));
console.log("head", head.length, "tools", TOOL_DEFS.length);

// Parity fixture for the prompt builders: every humor level, the owner options, world notes and the CLI notes.
import { CLI_NOTES, localOptions, personality, worldNotes } from "../../app/src/agent";
const facts = [
  undefined,
  { planet: "nauvis", brief: "A temperate world.", tips: [{ id: "a", title: "Tip A", text: "Do it.", indent: 0 }, { id: "b", title: "", text: "Only text", indent: 0 }] },
  { planet: "gleba", brief: "Swampy; things spoil.", patches: false },
  { brief: "No planet." },
  { planet: "fulgora" },
];
writeFileSync(
  `${out}/tests/fixtures/prompt-parity.json`,
  JSON.stringify({
    system: SYSTEM_PROMPT,
    personality: [undefined, 0, 1, 2, 3].map((h) => personality(h as never)),
    localOptions: [false, true].map((c) => localOptions(c)),
    cliNotes: CLI_NOTES,
    worldNotes: facts.map((f) => worldNotes(f as never)),
    facts,
  }),
);
