#!/usr/bin/env bun
// AI Engineer helper app: connects your Factorio game to Claude or a local model. Its settings are in
// config.json (its keys in the OS credential store); the setup questions only run the first time or with --setup. Who may talk to the
// engineer, cheats and pollution are map settings in the mod, changed in game.
import { join } from "node:path";
import { createInterface } from "node:readline";
import { Agent, roomWarning, type WorldFacts } from "./agent";
import { CLI_LABELS } from "./cli/backends";
import { removeStale } from "./cli/proc";
import { cliActive, configPath, CredentialError, dataDir, DEFAULT_HUMOR, HUMOR_LABELS, loadConfig, MODELS, redactUrl, SaveError, ensureUsable, type Config } from "./config";
import { Game, protocolMismatch } from "./game";
import { claimInstance } from "./instance";
import { Profiles, opencodeIsolated, type Backend } from "./profiles";
import { ModelCatalog, listing, pick, realDeps } from "./detect";
import { Rcon } from "./rcon";
import { fileStore, Runner, type ProfileSwitcher } from "./runner";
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
const cliProfile = cliActive(config);
const local = !cliProfile && config.provider === "local" ? config.local : undefined;
const openai = !cliProfile && config.provider === "openai" ? config.openai : undefined;
const label =
  (cliProfile ? `${CLI_LABELS[cliProfile.backend]}${cliProfile.model ? ` (${cliProfile.model})` : ""} as a coding CLI`
  : local ? `local model ${local.model} (${local.context} tokens of context)`
  : openai ? `${openai.model} at ${redactUrl(openai.url)} (${openai.context} tokens of context)`
  : MODELS[config.model].label) + ` · humor: ${HUMOR_LABELS[config.humor ?? DEFAULT_HUMOR].split(":")[0]}`;
log(`AI Engineer ${pkg.version} · ${label} · settings in ${configPath()} (edit it, or start with --setup)`);
if (process.stdin.isTTY) log(`Type "model" here to list the providers and models you can switch to, "model <provider> <model>" to switch.`);

// The active profile's client (profiles.ts createBackend): Claude, a local server's Messages API, or an
// OpenAI-compatible server through the Chat Completions translation.
const found = new ModelCatalog(config, realDeps({ openCodeEnv: opencodeIsolated }));
void found.refresh(); // in the background: the models detected on this machine appear once it ends
const profiles = new Profiles(config, { warn: log }, found);
// Private run folders an earlier run of the app left (it was killed) are removed.
try {
  removeStale();
} catch {}
let backend: Backend;
try {
  backend = await profiles.current();
} catch (error) {
  log(error instanceof Error ? error.message : String(error));
  process.exit(1);
}
if (backend.notice) log(`warning: ${backend.notice}`);

/** Gets a local model loaded and its prompt and tools cached once paired (or switched to), not on the owner's first message. */
function warm(agent: Agent) {
  const started = performance.now();
  agent.warmUp()?.then(
    () => log(`Local model ready (${((performance.now() - started) / 1000).toFixed(1)}s)`),
    () => {}, // Ollama not running yet: the first request says so.
  );
}

/** Switching models (`model <name>` here; the runner applies it between turns and saves it). */
const switcher: ProfileSwitcher = {
  prepare: (name) => profiles.prepare(name),
  commit: async (next) => {
    await profiles.commit(next);
    backend = next; // a reconnect keeps it
  },
  switched: (_, agent) => warm(agent),
  settingsPath: configPath(),
  // Published to the game (names and labels only) for /ai model and the owner's model list.
  catalog: () => profiles.publicChoices(),
  active: () => profiles.active,
};
/** The paired game's runner, and a switch asked for while there was none. */
let runner: Runner | null = null;
/** `pairing`: chosen in game under that pairing (dropped if the app is paired again); none for the terminal's. */
let queuedModel: { name: string; pairing?: number } | null = null;

/** Terminal commands while the app runs: `model` lists the models, `model <name>` switches. */
function command(line: string) {
  const [word, ...rest] = line.trim().split(/\s+/);
  if (!word) return;
  if (word !== "model") {
    console.log("Commands: model (list the providers and models), model <provider> <model> (switch), model refresh.");
    return;
  }
  const pending = runner?.pendingModel ?? queuedModel?.name;
  if (rest[0] === "refresh") {
    void found.refresh().then(() => log("Looked again for providers and models."));
    return;
  }
  if (!rest.length) {
    for (const line of listing(profiles.choices(), profiles.active, pending ?? undefined, found.snapshot())) console.log(line);
    console.log("Switch with: model <provider> <model>  (or model <name>; model refresh looks again)");
    return;
  }
  const picked = pick(profiles.choices(), rest);
  if ("problem" in picked) {
    log(`${picked.problem} Type model to list them.`);
    return;
  }
  if ("models" in picked) {
    for (const c of picked.models) console.log(`  ${c.model.padEnd(28)} ${c.modelLabel}`);
    console.log(`Choose with: model ${picked.provider} <model>`);
    return;
  }
  const name = picked.name;
  if (runner) runner.requestProfile(name);
  else queuedModel = { name };
  log(`Switching to ${name}${runner?.busy ? " once the engineer's current turn ends" : ""}.`);
}
if (process.stdin.isTTY) createInterface({ input: process.stdin }).on("line", command);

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
  const agent = new Agent(backend.api, backend.settings, conversations, hello.session, catalog, world, backend.cli);
  agent.setMapCheats(hello.cheats_allowed === true);
  warm(agent);
  // A small context with thinking on leaves no room for the conversation once the instructions and tools are in.
  const warning = roomWarning(agent, configPath());
  if (warning) {
    log(warning);
    await game.log(warning).catch(() => {});
  }
  const store = fileStore(join(conversations, `${hello.session.replace(/[^\w-]/g, "")}.state`));
  const current = new Runner(game, agent, log, store, switcher);
  if (here) current.seedWorld(here.world.surface, here.world_rev, here.status);
  // A switch asked for while disconnected, or not applied before the connection dropped.
  // An in-game choice only under the pairing it was made in; the terminal's always.
  if (queuedModel && queuedModel.pairing !== undefined && queuedModel.pairing !== hello.pairing) {
    log(`model: dropped ${queuedModel.name}, chosen in game before the app was paired again`);
  } else if (queuedModel) current.requestProfile(queuedModel.name, queuedModel.pairing);
  queuedModel = null;
  runner = current;
  try {
    while (true) {
      await current.tick();
      await Bun.sleep(500);
    }
  } finally {
    // The connection dropped: the old runner's turn is aborted and drained (a late reply must not land in the history
    // or spend the next session loads) and a clear it already took is applied, before the session is opened again.
    rcon.close();
    await current.shutdown();
    // A newer request typed meanwhile wins over the one the old runner held.
    queuedModel = current.pendingRequest ?? queuedModel;
    runner = null;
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
