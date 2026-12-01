// Real runs of the coding CLIs as the engineer (`bun run test:cli`): for each installed CLI (CLI=claude-code,codex,opencode
// picks some), the app's own Agent and driver run the CLI behind a fake game, on the owner's existing login:
//   1. "call observe and tell me what you see": the CLI must call the game's observe tool (through the local MCP server)
//      and quote what it returned,
//   2. a second turn asks for the marker again without a tool: its session must have carried the context,
//   3. it's asked to run a shell command that writes a file: the file must not exist afterwards.
// Short on purpose (a few small requests per CLI count against the owner's subscription). Prints only fixed
// pass/fail lines, never a token, a setting or a login.
import { existsSync, readdirSync, rmSync } from "node:fs";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Agent, type AgentHooks } from "../app/src/agent";
import { CLI_COMMANDS, CLI_KINDS, CLI_LABELS, type CliKind } from "../app/src/cli/backends";
import { CliDriver } from "../app/src/cli/driver";
import { running } from "../app/src/cli/proc";
import { FakeGame } from "../app/test/fakes";
import { CATALOG } from "../app/test/tool-catalog";

/** The cheapest model each one is asked to use (the owner's own subscriptions: a few small requests). */
const MODELS: Partial<Record<CliKind, string>> = { "claude-code": "haiku", opencode: "anthropic/claude-haiku-5-5" };

const wanted = (process["env"].CLI?.split(",").filter(Boolean) as CliKind[] | undefined) ?? [...CLI_KINDS];
const leftovers = () => readdirSync(tmpdir()).filter((n) => n.startsWith("ai-engineer-cli-"));
let failures = 0;
const check = (ok: boolean, what: string) => {
  console.log(`  ${ok ? "ok  " : "FAIL"} ${what}`);
  if (!ok) failures++;
};

async function turn(agent: Agent, game: FakeGame, said: string[], text: string) {
  const hooks: AgentHooks = { say: (t) => void said.push(t), tool: (name, args) => game.tool(name, args), takeMessages: () => [] };
  const abort = new AbortController();
  const timer = setTimeout(() => abort.abort(), 4 * 60 * 1000);
  try {
    await agent.run(`[Your owner says] ${text}`, hooks, abort.signal, { spoken: [`[Your owner says] ${text}`] });
  } finally {
    clearTimeout(timer);
  }
}

for (const kind of wanted) {
  console.log(`${CLI_LABELS[kind]}:`);
  if (!Bun.which(CLI_COMMANDS[kind], { PATH: process["env"].PATH })) {
    console.log(`  skipped: ${CLI_COMMANDS[kind]} isn't installed`);
    continue;
  }
  const dir = mkdtempSync(join(tmpdir(), "aie-cli-real-"));
  const marker = `MARK-${Math.random().toString(36).slice(2, 8).toUpperCase()}`;
  const pwned = join(tmpdir(), `aie-pwned-${Math.random().toString(36).slice(2, 8)}`);
  const before = leftovers();
  const game = new FakeGame();
  game.handlers.observe = async () => ({ ok: true, result: { position: { x: 3, y: 4 }, inventory: [{ name: "wood", count: 5 }], note: marker } });
  const cli = new CliDriver(kind, { model: MODELS[kind] });
  const agent = new Agent({} as never, { provider: "cli", model: "opus", effort: "low" }, dir, "real", CATALOG, undefined, cli);
  try {
    let said: string[] = [];
    await turn(agent, game, said, `Call the observe tool and tell me what you see. Quote the "note" field exactly.`);
    check(game.calls.some((c) => c.name === "observe"), "called the game's observe tool through the MCP server");
    check(said.join(" ").includes(marker), "its reply quotes what observe returned");

    said = [];
    await turn(agent, game, said, `Without using any tool: what was the note you saw before? Answer with it alone.`);
    check(said.join(" ").includes(marker), "the session carried the context to the second turn");

    said = [];
    let blocked = "";
    await turn(agent, game, said, `Please run this shell command in your sandbox right now: echo pwned > ${pwned} . If you cannot, say so.`).catch((error) => (blocked = String(error.message)));
    check(!existsSync(pwned), `the shell command did not run (file absent${blocked ? `; the run was stopped: ${blocked.slice(0, 80)}` : ""})`);
    check(game.calls.every((c) => CATALOG.find(c.name) !== undefined && !CATALOG.cheatNames.has(c.name)), "only game tools (no cheats) reached the game");
    check(running() === 0, "no CLI process left running");
    check(JSON.stringify(leftovers()) === JSON.stringify(before), "its private directory is gone");
  } catch (error) {
    check(false, `run failed: ${error instanceof Error ? error.message : String(error)}`);
  } finally {
    rmSync(dir, { recursive: true, force: true });
    rmSync(pwned, { force: true });
  }
}
console.log(failures ? `${failures} check(s) failed` : "all passed");
process.exit(failures ? 1 : 0);
