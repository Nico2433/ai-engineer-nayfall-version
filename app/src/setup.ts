import { copyFileSync, existsSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { spawnSync } from "node:child_process";
import Anthropic from "@anthropic-ai/sdk";
import {
  DEFAULT_HUMOR,
  DEFAULT_MODEL,
  endpointOf,
  HUMOR_LABELS,
  LOCAL_DEFAULTS,
  MODELS,
  OPENAI_DEFAULTS,
  saveConfig,
  type Config,
  type SaveOptions,
  type Humor,
  type LocalModel,
  type ModelKey,
  type OpenAIModel,
} from "./config";
import { LABELS, SLOTS, type Slot } from "./credentials";

const ask = (question: string, fallback = "") => (prompt(question) ?? "").trim() || fallback;

/** Factorio's config.ini for this user, if it exists. */
export function factorioConfigPath(): string | null {
  const candidates =
    process.platform === "win32"
      ? [join(process.env.APPDATA || join(homedir(), "AppData", "Roaming"), "Factorio", "config", "config.ini")]
      : process.platform === "darwin"
        ? [join(homedir(), "Library", "Application Support", "factorio", "config", "config.ini")]
        : [join(homedir(), ".factorio", "config", "config.ini")];
  return candidates.find((path) => existsSync(path)) ?? null;
}

function factorioRunning(): boolean {
  if (process.platform === "win32") {
    const result = spawnSync("tasklist", ["/FI", "IMAGENAME eq factorio.exe", "/NH"], { encoding: "utf8" });
    return (result.stdout || "").toLowerCase().includes("factorio.exe");
  }
  const result = spawnSync("pgrep", ["-x", "factorio"], { encoding: "utf8" });
  return result.status === 0;
}

/** Read or set the [other] local-rcon-* keys in Factorio's config.ini text. */
export function readRcon(ini: string): { host: string; port: number; password: string } | null {
  const socket = ini.match(/^local-rcon-socket=(.+)$/m)?.[1]?.trim();
  const password = ini.match(/^local-rcon-password=(.+)$/m)?.[1]?.trim();
  if (!socket || !password) return null;
  const at = socket.lastIndexOf(":");
  const port = Number(socket.slice(at + 1));
  return Number.isInteger(port) ? { host: socket.slice(0, at) || "127.0.0.1", port, password } : null;
}

export function writeRcon(ini: string, socket: string, password: string): string {
  const lines = ini.split(/\r?\n/);
  const set = (key: string, value: string) => {
    const index = lines.findIndex((line) => new RegExp(`^;?\\s*${key}=`).test(line));
    if (index >= 0) {
      lines[index] = `${key}=${value}`;
      return;
    }
    let section = lines.findIndex((line) => line.trim() === "[other]");
    if (section < 0) {
      lines.push("", "[other]");
      section = lines.length - 1;
    }
    lines.splice(section + 1, 0, `${key}=${value}`);
  };
  set("local-rcon-socket", socket);
  set("local-rcon-password", password);
  return lines.join(ini.includes("\r\n") ? "\r\n" : "\n");
}

/** The models a local server offers: Ollama's `/api/tags`, else the OpenAI-style `/v1/models` (llama.cpp). Throws when unreachable. */
export async function localModels(url: string, get: typeof fetch = fetch, apiKey?: string): Promise<string[]> {
  const headers: Record<string, string> = apiKey ? { authorization: `Bearer ${apiKey}`, "x-api-key": apiKey } : {};
  const ollama = await get(`${url}/api/tags`, { headers });
  if (ollama.ok) return ((await ollama.json()) as { models?: { name: string }[] }).models?.map((m) => m.name) ?? [];
  const response = await get(`${url}/v1/models`, { headers });
  if (response.status === 401) throw new KeyNeeded();
  const openai = (await response.json()) as { data?: { id: string }[] };
  return openai.data?.map((m) => m.id) ?? [];
}

/** The local server asked for an API key (or rejected the one given). */
export class KeyNeeded extends Error {}

/** Prints an option's explanation the first time it's asked; after that, its question is enough. */
const explain = (first: boolean, ...lines: string[]) => {
  if (first) for (const line of lines) console.log(line);
};

const yesNo = (question: string, current: boolean | undefined) =>
  ask(`${question} [${current ? "Y/n" : "y/N"}] `, current ? "y" : "n").toLowerCase().startsWith("y");

/** Which credentials are saved (`Config.keys`); a removed one is dropped from it. */
type Keys = Partial<Record<Slot, true>>;
export type KeyChoice = { keep: true } | { remove: true } | { value: string };

/**
 * Asks for a credential without ever showing the saved one: Enter keeps it, "-" removes it (when `removable`),
 * anything else replaces it. With nothing saved, Enter means none.
 */
export function askSecret(question: string, saved: boolean, removable: boolean, answer: (q: string) => string = (q) => ask(q)): KeyChoice {
  const hint = saved ? (removable ? " [Enter keeps the saved one, - removes it]" : " [Enter keeps the saved one]") : "";
  const typed = answer(`${question}${hint}: `).trim();
  if (!typed) return saved ? { keep: true } : { remove: true };
  if (typed === "-" && removable) return { remove: true };
  return { value: typed };
}

async function askApiKey(previous: string | undefined, keys: Keys): Promise<string> {
  const saved = Boolean(keys.anthropic || previous);
  explain(
    !saved,
    "\nYour engineer uses Claude through your own Anthropic API key (usage is billed to your account).",
    "Create one at https://console.anthropic.com/settings/keys",
    "Tip: make it in a workspace with a spend limit, just for this app.\n",
  );
  while (true) {
    // The saved key was checked when it was entered, so keeping it needs no request.
    const choice = askSecret("Anthropic API key", saved, false);
    if ("keep" in choice) return previous ?? "";
    if ("remove" in choice) continue;
    const key = choice.value;
    if (!/^sk-ant-[\w-]{20,}$/.test(key)) {
      console.log("That doesn't look like an Anthropic API key (they start with sk-ant-).");
      continue;
    }
    try {
      await new Anthropic({ apiKey: key, maxRetries: 1 }).models.list({ limit: 1 });
      return key;
    } catch (error) {
      console.log(
        error instanceof Anthropic.AuthenticationError
          ? "Anthropic rejected that key. Check it and try again."
          : `Couldn't check the key (${error instanceof Error ? error.message : error}). Try again.`,
      );
    }
  }
}

function askModel(previous: ModelKey | undefined): ModelKey {
  const keys = Object.keys(MODELS) as ModelKey[];
  const start = String(keys.indexOf(previous ?? DEFAULT_MODEL) + 1);
  console.log("\nWhich Claude model should play? Everything the engineer does is paid for with your API key.");
  keys.forEach((key, i) => console.log(`  ${i + 1}. ${MODELS[key].label}`));
  const choice = Number(ask(`Choose 1-${keys.length} [${start}]: `, start));
  return keys[choice - 1] ?? previous ?? DEFAULT_MODEL;
}

function askEffort(previous: Config["effort"] | undefined): Config["effort"] {
  const levels: Config["effort"][] = ["low", "medium", "high"];
  const start = String(levels.indexOf(previous ?? "medium") + 1);
  console.log("\nHow hard should Claude think before acting?");
  explain(!previous, "More effort makes fewer mistakes but each action costs more and takes longer.");
  console.log("  1. Low  2. Medium (recommended)  3. High");
  return levels[Number(ask(`Choose 1-3 [${start}]: `, start)) - 1] ?? previous ?? "medium";
}

function askProvider(previous: Config | null): NonNullable<Config["provider"]> {
  console.log("\nWho should play your engineer?");
  console.log("  1. Claude, through your Anthropic API key (recommended)");
  console.log("  2. A local model on this computer, through Ollama or llama.cpp's llama-server (free, much less capable)");
  console.log("  3. Any OpenAI-compatible API (OpenAI, OpenRouter, llama.cpp, vLLM, LM Studio...)");
  const fallback = previous?.provider === "local" ? "2" : previous?.provider === "openai" ? "3" : "1";
  const choice = ask(`Choose 1-3 [${fallback}]: `, fallback);
  return choice === "2" ? "local" : choice === "3" ? "openai" : "anthropic";
}

async function askLocal(previous: LocalModel | undefined, keys: Keys): Promise<LocalModel> {
  const start = previous ?? LOCAL_DEFAULTS;
  explain(
    !previous,
    "\nA local model runs free on your own computer, using Ollama (https://ollama.com) or llama.cpp's llama-server",
    "(started with --jinja, for tool calls).",
    "It plays far worse than Claude: expect more mistakes, and slow turns without a graphics card.",
  );
  console.log("");
  const url = ask(`Model server address [${start.url}]: `, start.url).replace(/\/+$/, "");
  // A key belongs to its server: a new address never gets the old one.
  let apiKey: string | undefined;
  if (previous && url === endpointOf({ local: previous }, "local") && (keys.local || previous.apiKey)) {
    const choice = askSecret("The server's API key", true, true);
    if ("remove" in choice) delete keys.local;
    apiKey = "value" in choice ? choice.value : "keep" in choice ? previous.apiKey : undefined;
  } else delete keys.local;
  let installed: string[];
  while (true) {
    try {
      installed = await localModels(url, fetch, apiKey);
      break;
    } catch (error) {
      if (error instanceof KeyNeeded) {
        // llama-server started with --api-key (or LLAMA_API_KEY) wants it on every request.
        const choice = askSecret("The server asks for an API key (llama-server's --api-key or LLAMA_API_KEY). Key", false, false);
        apiKey = "value" in choice ? choice.value : undefined;
        continue;
      }
      ask(`Couldn't reach a model server at ${url}. Start Ollama or llama-server, then press Enter to try again.`);
    }
  }
  if (installed.length) {
    console.log("Installed models:");
    installed.forEach((name, i) => console.log(`  ${i + 1}. ${name}`));
  } else console.log("No models installed yet.");
  let model: string;
  while (true) {
    const answer = ask(`Model (number or name) [${start.model}]: `, start.model);
    model = installed[Number(answer) - 1] ?? answer;
    if (installed.includes(model) || installed.includes(`${model}:latest`)) break;
    console.log(`${model} isn't served there. With Ollama, download it with   ollama pull ${model}   (llama-server serves the model it was started with).`);
    if (ask("Use it anyway (after downloading)? [y/N] ", "n").toLowerCase().startsWith("y")) break;
  }
  explain(
    !previous,
    "\nThe engineer needs at least 8K tokens of context; 16K suits an 8 GB graphics card, more needs more VRAM.",
    "Ollama defaults to 4K: raise it in its app (Settings > Context length) or with OLLAMA_CONTEXT_LENGTH.",
    "llama-server takes it with -c (e.g. -c 16384).",
  );
  const context = Number(ask(`Context length the server runs the model with [${start.context}]: `, String(start.context)));
  explain(
    !previous,
    "\nThinking lets the model reason before each action. It makes far fewer mistakes, but each action",
    "can take a minute or more. Without it, the engineer acts in seconds but often gets things wrong.",
    "(Some models, like qwen3:4b, always think.)",
  );
  const think = !ask(`Let the model think? [${start.think ? "Y/n" : "y/N"}] `, start.think ? "y" : "n").toLowerCase().startsWith("n");
  explain(
    previous?.cheats === undefined,
    "\nCheats let the engineer spawn items and run any Lua command in your game, which makes up for a",
    "small model's mistakes. Only your own requests can use them, and the map setting \"Allow cheats\" must be on.",
    "(Who else may talk to the engineer is a map setting too: Settings > Mod settings > Map, in game.)",
  );
  const cheats = yesNo("Offer cheats to the model?", start.cheats);
  return { url, model, apiKey, context: Number.isInteger(context) && context >= 8192 ? context : start.context, think, cheats };
}

async function askOpenAI(previous: OpenAIModel | undefined, keys: Keys): Promise<OpenAIModel> {
  const start = previous ?? OPENAI_DEFAULTS;
  explain(
    !previous,
    "\nAny server with OpenAI's Chat Completions API and tool calls: OpenAI, OpenRouter, or your own",
    "(llama.cpp's llama-server with --jinja, vLLM, LM Studio). Its address includes /v1.",
    "With an API key, every response is billed to that key, and automatic turns are limited like with Claude.",
  );
  console.log("");
  const url = ask(`API address [${start.url}]: `, start.url).replace(/\/+$/, "");
  // A key belongs to its server: a new address never gets the old one.
  const same = previous !== undefined && url === endpointOf({ openai: previous }, "openai") && Boolean(keys.openai || previous.apiKey);
  const choice = askSecret(same ? "API key" : "API key (Enter for none)", same, true);
  if ("remove" in choice || !same) delete keys.openai;
  const apiKey = "value" in choice ? choice.value : "keep" in choice ? previous?.apiKey : undefined;
  let offered: string[] = [];
  try {
    const response = await fetch(`${url}/models`, { headers: apiKey ? { authorization: `Bearer ${apiKey}` } : {} });
    offered = (((await response.json()) as { data?: { id: string }[] }).data ?? []).map((m) => m.id).sort();
  } catch {
    console.log(`Couldn't list the models at ${url}; type the model's name.`);
  }
  if (offered.length && offered.length <= 40) offered.forEach((name, i) => console.log(`  ${i + 1}. ${name}`));
  else if (offered.length) console.log(`${offered.length} models available; type the name of one.`);
  const answer = ask(`Model (number or name) [${start.model}]: `, start.model);
  const model = offered[Number(answer) - 1] ?? answer;
  const context = Number(ask(`Context length the model gets, in tokens [${start.context}]: `, String(start.context)));
  explain(
    previous?.cheats === undefined,
    "\nCheats let the engineer spawn items and run any Lua in your game, only on your own requests, and only",
    "when the map setting \"Allow cheats\" is on too.",
  );
  const cheats = yesNo("Offer cheats to the model?", start.cheats);
  return { url, model, apiKey, context: Number.isInteger(context) && context >= 8192 ? context : start.context, think: start.think, cheats };
}

function askHumor(previous: Humor | undefined): Humor {
  const start = previous ?? DEFAULT_HUMOR;
  console.log("\nHow much of a sense of humor should your engineer have?");
  explain(
    previous === undefined,
    "(Stranded on an alien planet, a little company helps. It never jokes instead of working, and replies stay short.)",
  );
  for (const level of [0, 1, 2, 3] as Humor[]) console.log(`  ${level}. ${HUMOR_LABELS[level]}`);
  const choice = Number(ask(`Choose 0-3 [${start}]: `, String(start)));
  return choice in HUMOR_LABELS ? (choice as Humor) : start;
}

async function askRcon(previous: Config["rcon"] | undefined, keys: Keys): Promise<Config["rcon"]> {
  explain(
    !previous,
    "\nThe app talks to Factorio over RCON, which Factorio opens when you host a multiplayer game",
    "(Multiplayer > Host new game, or Host saved game; it can be private and just you).",
  );
  const path = factorioConfigPath();
  const ini = path ? readFileSync(path, "utf8") : null;
  const existing = ini ? readRcon(ini) : null;
  if (existing) {
    console.log(`Found RCON settings in ${path} (${existing.host}:${existing.port}).`);
    return existing;
  }
  if (path && ini && ask("Turn on RCON in Factorio's settings for you? [Y/n] ", "y").toLowerCase().startsWith("y")) {
    while (factorioRunning()) ask("Close Factorio completely first (it overwrites its settings when it exits), then press Enter.");
    const rcon = { host: "127.0.0.1", port: 27015, password: crypto.randomUUID().replaceAll("-", "") };
    copyFileSync(path, path + ".ai-engineer-backup");
    writeFileSync(path, writeRcon(ini, `${rcon.host}:${rcon.port}`, rcon.password));
    console.log(`Done (backup saved as ${path}.ai-engineer-backup).`);
    return rcon;
  }
  const start = previous ?? { host: "127.0.0.1", port: 27015, password: "" };
  console.log("\nEnter your RCON details (for a server: its --rcon-port and --rcon-password).");
  const host = ask(`Host [${start.host}]: `, start.host);
  const port = Number(ask(`Port [${start.port}]: `, String(start.port)));
  const rcon = { host, port: Number.isInteger(port) ? port : start.port, password: "" };
  // The saved password is kept only for the same server.
  const same = previous !== undefined && endpointOf({ rcon }, "rcon") === endpointOf({ rcon: previous }, "rcon") && Boolean(keys.rcon || previous.password);
  if (!same) delete keys.rcon;
  while (true) {
    const choice = askSecret("Password", same, false);
    if ("keep" in choice) return { ...rcon, password: previous?.password ?? "" };
    if ("value" in choice) return { ...rcon, password: choice.value };
  }
}

/**
 * Asks every setting, run at each start: the first time with explanations, after that with the
 * last answers as defaults, so Enter through them keeps everything.
 */
export async function runSetup(previous: Config | null, options: SaveOptions = {}): Promise<Config> {
  console.log(previous ? "=== AI Engineer settings (press Enter to keep each one) ===" : "=== AI Engineer setup ===");
  const provider = askProvider(previous);
  const claude = provider === "anthropic";
  const keys: Keys = { ...previous?.keys };
  const config: Config = {
    provider,
    // Settings for the option not chosen are kept, so switching back doesn't ask again.
    local: provider === "local" ? await askLocal(previous?.local, keys) : previous?.local,
    openai: provider === "openai" ? await askOpenAI(previous?.openai, keys) : previous?.openai,
    apiKey: claude ? await askApiKey(previous?.apiKey || undefined, keys) : (previous?.apiKey ?? ""),
    model: claude ? askModel(previous?.model) : (previous?.model ?? DEFAULT_MODEL),
    effort: claude ? askEffort(previous?.effort) : (previous?.effort ?? "medium"),
    humor: askHumor(previous?.humor),
    rcon: await askRcon(previous?.rcon, keys),
    appId: previous?.appId ?? crypto.randomUUID(),
    keys,
  };
  // The new install id would get none of the old one's credentials.
  if (previous && previous.appId !== config.appId) for (const slot of SLOTS) delete keys[slot];
  await saveConfig(config, {
    ...options,
    previous,
    // Plaintext only when the owner agrees to it.
    allowFallback: (slot) =>
      yesNo(`The OS credential store isn't available. Save the ${LABELS[slot]} in a private file instead (owner-only, not encrypted)?`, false),
  });
  console.log(previous ? "\nSettings saved.\n" : "\nSettings saved. Start or host your game, then keep this app running while you play.\n");
  return config;
}
