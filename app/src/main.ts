#!/usr/bin/env bun
// AI Engineer helper app: connects your Factorio game to Claude or a local model. Its settings are in
// config.json (its keys in the OS credential store); the setup questions only run the first time or with --setup. Who may talk to the
// engineer, cheats and pollution are map settings in the mod, changed in game.
import { join } from "node:path";
import Anthropic from "@anthropic-ai/sdk";
import { Agent, MIN_ROOM, warmUp, type MessagesAPI, type WorldFacts } from "./agent";
import { openAIMessages } from "./openai";
import { ANTHROPIC_ENDPOINT, configPath, CredentialError, dataDir, DEFAULT_HUMOR, HUMOR_LABELS, loadConfig, MODELS, redactUrl, SaveError, ensureUsable, type Config } from "./config";
import { Game, protocolMismatch } from "./game";
import { claimInstance } from "./instance";
import { Rcon } from "./rcon";
import { fileStore, Runner } from "./runner";
import { runSetup } from "./setup";
import { fitTips } from "./tips";
import { Catalog } from "./tools";
import pkg from "../../package.json";

const time = () => new Date().toLocaleTimeString();
const log = (line: string) => console.log(`[${time()}] ${line}`);

if (!(await claimInstance())) {
  console.log("AI Engineer is already running in another window. Use that one, or close it first.");
  prompt("Press Enter to close.");
  process.exit(1);
}

// config.json is the source of truth: the questions only come the first time (or with --setup). Its credentials are
// in the OS credential store (or AI_ENGINEER_* variables); older versions' plaintext ones are moved there first.
// Only error messages are printed here: they never carry settings or credentials.
const setup = process.argv.includes("--setup");
let saved: Config | null;
try {
  saved = await loadConfig({ warn: log });
} catch (error) {
  if (!(error instanceof CredentialError)) throw error;
  log(error.message);
  if (!setup || !process.stdin.isTTY) process.exit(1);
  saved = await loadConfig({ warn: log, lenient: true });
}
// Started in the background (a service, a launcher) there's nobody to answer the questions.
if (!saved && !process.stdin.isTTY) {
  log(`No valid settings in ${configPath()}. Run the app once in a terminal to set it up.`);
  process.exit(1);
}
let config: Config;
try {
  if (saved && !setup) config = saved;
  else {
    config = await runSetup(saved, { warn: log });
    // Setup reads leniently: the active backend's key and the RCON password must really be there before starting.
    await ensureUsable(config, { warn: log });
  }
} catch (error) {
  if (!(error instanceof SaveError || error instanceof CredentialError)) throw error;
  log(error.message);
  process.exit(1);
}
const local = config.provider === "local" ? config.local : undefined;
const openai = config.provider === "openai" ? config.openai : undefined;
const label =
  (local ? `local model ${local.model} (${local.context} tokens of context)`
  : openai ? `${openai.model} at ${redactUrl(openai.url)} (${openai.context} tokens of context)`
  : MODELS[config.model].label) + ` · humor: ${HUMOR_LABELS[config.humor ?? DEFAULT_HUMOR].split(":")[0]}`;
log(`AI Engineer ${pkg.version} · ${label} · settings in ${configPath()} (edit it, or start with --setup)`);

// Ollama and llama.cpp serve the same Messages API on the user's computer and ignore the key; an OpenAI-compatible
// server gets the agent's requests translated to Chat Completions.
const api: MessagesAPI = openai
  ? openAIMessages(openai.url, openai.apiKey)
  : local
    ? new Anthropic({ apiKey: local.apiKey || "ollama", baseURL: local.url, maxRetries: 1, timeout: 10 * 60 * 1000 })
    : // Pinned: the key is only ever sent to Anthropic, whatever ANTHROPIC_BASE_URL says.
      new Anthropic({ apiKey: config.apiKey, baseURL: ANTHROPIC_ENDPOINT, maxRetries: 3 });

/** Gets the local model loaded and its prompt and tools cached once paired, not on the owner's first message. */
function warm(catalog: Catalog, world: string, cheats: boolean) {
  if (!local) return;
  const started = performance.now();
  warmUp(api, local, config!.humor, catalog, world, cheats).then(
    () => log(`Local model ready (${((performance.now() - started) / 1000).toFixed(1)}s)`),
    () => {}, // Ollama not running yet: the first request says so.
  );
}

async function connect(): Promise<Rcon> {
  let warned = false;
  while (true) {
    const rcon = new Rcon(config!.rcon);
    try {
      await rcon.connect();
      log(`Connected to Factorio at ${config!.rcon.host}:${config!.rcon.port}`);
      return rcon;
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      if (/password/i.test(message)) {
        log("Factorio rejected the RCON password. Restart the app with --setup and enter the right one.");
        process.exit(1);
      }
      if (!warned) log("Waiting for Factorio... host a multiplayer game (it can be private) so RCON is open.");
      warned = true;
      await Bun.sleep(3000);
    }
  }
}

async function pair(game: Game) {
  let code = "";
  let issued = 0;
  while (true) {
    const hello = await game.hello();
    // A mismatch won't fix itself by reconnecting: stop instead of retrying.
    const mismatch = protocolMismatch(hello);
    if (mismatch) {
      log(mismatch);
      prompt("Press Enter to close.");
      process.exit(1);
    }
    if (hello.paired) return hello;
    if (Date.now() - issued > 9 * 60 * 1000) {
      code = String(Math.floor(100000 + Math.random() * 900000));
      await game.pair(code);
      issued = Date.now();
      console.log(`\n  In Factorio, type:   /ai-pair ${code}   (an admin, like the game's host, can type just /ai-pair)\n`);
    }
    await Bun.sleep(1000);
  }
}

async function session(rcon: Rcon) {
  const game = new Game(rcon, config!.appId);
  const hello = await pair(game);
  log(`Paired with ${hello.owner ?? "the owner"} (save ${hello.session}). Say hi with /ai in game.`);
  // The tools come from the mod, so the model sees exactly what this mod version can do.
  const catalog = new Catalog(await game.tools());
  // The engineer's planet: its advice pack, what this world offers and the game's tips for it (agent.ts worldNotes).
  // The runner is seeded with this answer and fetches them again when poll's surface or world_rev moves.
  const here = await game.world().catch(() => null);
  const world: WorldFacts | undefined = here
    ? { planet: here.world.planet ?? here.world.surface, brief: here.brief, tips: fitTips(await game.tips().catch(() => [])) }
    : undefined;
  const conversations = join(dataDir(), "conversations");
  const agent = new Agent(api, config!, conversations, hello.session, catalog, world);
  agent.setMapCheats(hello.cheats_allowed === true);
  warm(catalog, agent.worldText, agent.cheats);
  // A small context with thinking on leaves no room for the conversation once the instructions and tools are in.
  const room = agent.localRoom();
  if (agent.local && room < MIN_ROOM) {
    const warning =
      `Only about ${Math.max(0, room)} tokens of the model's ${agent.local.context} are left for the conversation ` +
      `(its reply${agent.local.think ? " and thinking" : ""}, my instructions and tools take the rest). The engineer will forget ` +
      `things and stop early. Run the model with more context (llama-server -c 32768, or Ollama's context length) and set ` +
      `"context" in ${configPath()} to match${agent.local.think ? ', or set "think": false' : ""}.`;
    log(warning);
    await game.log(warning).catch(() => {});
  }
  const store = fileStore(join(conversations, `${hello.session.replace(/[^\w-]/g, "")}.state`));
  const runner = new Runner(game, agent, log, store);
  if (here) runner.seedWorld(here.world.surface, here.world_rev, here.status);
  while (true) {
    await runner.tick();
    await Bun.sleep(500);
  }
}

while (true) {
  const rcon = await connect();
  try {
    await session(rcon);
  } catch (error) {
    log(`Lost the game connection: ${error instanceof Error ? error.message : String(error)}`);
    rcon.close();
    await Bun.sleep(2000);
  }
}
