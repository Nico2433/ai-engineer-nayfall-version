import { copyFileSync, existsSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { spawnSync } from "node:child_process";
import Anthropic from "@anthropic-ai/sdk";
import {
  ANTHROPIC_ENDPOINT,
  DEFAULT_HUMOR,
  DEFAULT_MODEL,
  defaultEndpoint,
  endpointOf,
  redactUrl,
  resolveCredential,
  urlProblem,
  secretOf,
  setSecret,
  type Change,
  cliActive,
  type CliProfile,
  checkCliProfile,
  type Effort,
  isEffort,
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
import { CLI_COMMANDS, CLI_KINDS, CLI_LABELS, managedSettings, type CliKind } from "./cli/backends";
import { resolveCli } from "./cli/resolve";
import { ENV_VARS, LABELS, type Slot } from "./credentials";
import { activeName, attach, detach, materialize, opencodeModels, opencodeSignIn } from "./profiles";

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

/** The cheats question every profile gets (off unless the owner says yes). */
function askCheats(first: boolean, current: boolean | undefined, extra: string[] = []): boolean {
  explain(
    first,
    "\nCheats let the engineer spawn items and run any Lua in your game (run_lua can do anything the game's scripts can).",
    "Only your own requests can use them, and the map setting \"Allow cheats\" must be on too.",
    ...extra,
  );
  return yesNo("Offer cheats to this model?", current);
}

/** The reasoning-effort question where a backend takes one: Enter keeps the answer, "none" sends nothing. */
function askReasoning(question: string, current: Effort | undefined): Effort | undefined {
  const answer = ask(`${question} (none/low/medium/high) [${current ?? "none"}]: `, current ?? "none").toLowerCase();
  return isEffort(answer) ? answer : answer === "none" ? undefined : current;
}

type Changes = Partial<Record<Slot, Change>>;
export type KeyChoice = { keep: true } | { remove: true } | { value: string };

/**
 * What Enter keeps for a slot's credential at `endpoint`, or null when there's nothing to keep. `change` is null when
 * the saved one stays as it is, `{ env }` when it's the slot's variable already authorized for this endpoint (never
 * copied into storage), `{ value }` for a plaintext one still to be stored. A removed key stays removed, and Enter
 * never carries a key (saved or from a variable) over to another address.
 */
export function keepOption(
  previous: Config | null,
  slot: Slot,
  endpoint: string,
  env: Record<string, string | undefined> = process.env,
): { change: Change | null; value?: string; label: string } | null {
  const same = previous !== null && endpointOf(previous, slot) === endpoint;
  const binding = previous?.credentials?.[slot];
  const value = previous ? secretOf(previous, slot) : undefined;
  const fromEnv = env[ENV_VARS[slot]] || undefined;
  if (same && binding?.endpoint === endpoint && binding.source === "none") return null;
  if (same && binding?.endpoint === endpoint && binding.source === "saved")
    return { change: null, value, label: value ? "the saved one" : "the saved one, which can't be read right now" };
  if (envAuthorized(previous, slot, endpoint) && fromEnv && (!value || value === fromEnv))
    return { change: { env: true }, value: fromEnv, label: `using ${ENV_VARS[slot]}` };
  if (same && value) return { change: { value }, value, label: "the saved one" };
  return null;
}

/** The slot's variable may be used for `endpoint` without asking: bound to it in setup, or the default endpoint unbound. */
function envAuthorized(previous: Config | null, slot: Slot, endpoint: string): boolean {
  const binding = previous?.credentials?.[slot];
  if (!binding) return endpoint === defaultEndpoint(slot);
  if (binding.endpoint !== endpoint || binding.source === "none") return false;
  return binding.source === "env" || binding.envAllowed === true || endpoint === defaultEndpoint(slot);
}

/** Asks before a slot's variable is first used for an endpoint it isn't authorized for. */
export function confirmEnv(
  previous: Config | null,
  slot: Slot,
  endpoint: string,
  env: Record<string, string | undefined> = process.env,
  confirm: (question: string) => boolean = (q) => yesNo(q, false),
): string | undefined {
  const fromEnv = env[ENV_VARS[slot]] || undefined;
  if (!fromEnv || envAuthorized(previous, slot, endpoint)) return undefined;
  return confirm(`${ENV_VARS[slot]} is set. Send it as the key for ${redactUrl(endpoint)}?`) ? fromEnv : undefined;
}

/** Asks for a server address until it has no credentials or query in it. */
function askUrl(question: string, fallback: string): string {
  while (true) {
    const url = ask(question, fallback).replace(/\/+$/, "");
    const problem = urlProblem(url);
    if (!problem) return url;
    console.log(`That address can't be used: ${problem}.`);
  }
}

/**
 * Asks for a credential without ever showing it: Enter keeps `keep` (when there's one), "-" removes it (when
 * `removable`), anything else replaces it. With nothing to keep, Enter means none.
 */
export function askSecret(question: string, keep: string | null, removable: boolean, answer: (q: string) => string = (q) => ask(q)): KeyChoice {
  const hint = keep ? ` [Enter keeps ${keep}${removable ? ", - removes it" : ""}]` : "";
  const typed = answer(`${question}${hint}: `).trim();
  if (!typed) return keep ? { keep: true } : { remove: true };
  if (typed === "-" && removable) return { remove: true };
  return { value: typed };
}

/** Asks for a slot's credential and records the decision in `changes`; `now` is the value to use this run. */
function askKey(question: string, previous: Config | null, slot: Slot, endpoint: string, removable: boolean, changes: Changes): KeyChoice & { now?: string } {
  const offer = keepOption(previous, slot, endpoint);
  if (!offer) {
    const confirmed = confirmEnv(previous, slot, endpoint);
    if (confirmed) {
      changes[slot] = { env: true };
      return { keep: true, now: confirmed };
    }
  }
  const choice = askSecret(question, offer?.label ?? null, removable);
  if ("keep" in choice) {
    if (offer?.change) changes[slot] = offer.change;
    else delete changes[slot];
    return { ...choice, now: offer?.value };
  }
  changes[slot] = choice;
  return { ...choice, now: "value" in choice ? choice.value : undefined };
}

async function askApiKey(previous: Config | null, changes: Changes): Promise<string> {
  explain(
    !keepOption(previous, "anthropic", ANTHROPIC_ENDPOINT),
    "\nYour engineer uses Claude through your own Anthropic API key (usage is billed to your account).",
    "Create one at https://console.anthropic.com/settings/keys",
    "Tip: make it in a workspace with a spend limit, just for this app.\n",
  );
  while (true) {
    // The saved key was checked when it was entered, so keeping it needs no request.
    const choice = askKey("Anthropic API key", previous, "anthropic", ANTHROPIC_ENDPOINT, false, changes);
    if ("keep" in choice) return choice.now ?? "";
    if ("remove" in choice) {
      delete changes.anthropic;
      continue;
    }
    const key = choice.value;
    if (!/^sk-ant-[\w-]{20,}$/.test(key)) {
      console.log("That doesn't look like an Anthropic API key (they start with sk-ant-).");
      delete changes.anthropic;
      continue;
    }
    try {
      await new Anthropic({ apiKey: key, baseURL: ANTHROPIC_ENDPOINT, maxRetries: 1 }).models.list({ limit: 1 });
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

function askProvider(previous: Config | null): NonNullable<Config["provider"]> | CliKind {
  console.log("\nWho should play your engineer?");
  console.log("  1. Claude, through your Anthropic API key (recommended)");
  console.log("  2. A local model on this computer, through Ollama or llama.cpp's llama-server (free, much less capable)");
  console.log("  3. Any OpenAI-compatible API (OpenAI, OpenRouter, llama.cpp, vLLM, LM Studio...)");
  console.log("  4. Claude Code, on your own login (no API key; it uses your subscription)");
  console.log("  5. Codex, on your own login (no API key)");
  console.log("  6. OpenCode, on your own login (no API key)");
  const cli = previous && cliActive(previous);
  const fallback = cli ? String(4 + CLI_KINDS.indexOf(cli.backend)) : previous?.provider === "local" ? "2" : previous?.provider === "openai" ? "3" : "1";
  const choice = ask(`Choose 1-6 [${fallback}]: `, fallback);
  return choice === "2" ? "local" : choice === "3" ? "openai" : CLI_KINDS[Number(choice) - 4] ?? "anthropic";
}

/**
 * A coding CLI as the engineer (cli/): its model is optional (OpenCode needs one, provider/model). Reuses the profile
 * set up before for the same CLI and model, else adds one named after the CLI.
 */
function askCli(kind: CliKind, previous: Config | null): { profiles: CliProfile[]; active: CliProfile } {
  const before = previous?.cliProfiles ?? [];
  const current = cliActive(previous ?? {}) ?.backend === kind ? cliActive(previous ?? {}) : before.find((p) => p.backend === kind);
  explain(
    !current,
    kind === "opencode"
      ? "\nOpenCode plays the engineer; it needs no account (its free models, or a local server, work without one)."
      : `\n${CLI_LABELS[kind]} plays the engineer on your own login: log in with \`${CLI_COMMANDS[kind]}\` first if you haven't.`,
    "The app serves the game's tools to it over a local connection that only exists while the app runs, and leaves it",
    "no shell, files or web. Its usage counts against your subscription or account, like any other use of it.",
  );
  const command = CLI_COMMANDS[kind];
  const found = Bun.which(command, { PATH: process["env"].PATH });
  if (!found) console.log(`(${command} isn't installed or isn't on the PATH yet: install it before starting.)`);
  else
    try {
      const resolved = resolveCli(kind, { allowManagedPolicy: true });
      console.log(`Found ${CLI_LABELS[kind]} ${resolved.version} (${resolved.path}).`);
      for (const warning of resolved.warnings) console.log(`Warning: ${warning}`);
    } catch (error) {
      console.log(`${error instanceof Error ? error.message : String(error)}`);
    }
  let model: string | undefined;
  let opencodeLocal: { url: string } | undefined;
  if (kind === "opencode") {
    // OpenCode needs no account: its own free models, a local server, or a provider you sign in to (the app has a
    // database and home of its own for it: your own OpenCode login and settings are never used).
    console.log("\nWhich model should OpenCode use?");
    console.log("  1. One of OpenCode's free models (no account or login)");
    console.log("  2. A model on a local OpenAI-compatible server (llama-server, Ollama, LM Studio, vLLM)");
    console.log("  3. A provider you sign in to (opencode auth login)");
    const start = current?.opencodeLocal ? "2" : current?.model && !current.model.startsWith("opencode/") ? "3" : "1";
    const choice = ask(`Choose 1-3 [${start}]: `, start);
    const pick = (models: string[], fallback: string) => {
      models.forEach((m, i) => console.log(`  ${i + 1}. ${m}`));
      while (true) {
        const answer = ask(`Model (number or name)${fallback ? ` [${fallback}]` : ""}: `, fallback);
        const chosen = models[Number(answer) - 1] ?? answer;
        if (chosen && "profile" in checkCliProfile({ name: "x", backend: kind, model: chosen })) return chosen;
        console.log("That isn't a model name (provider/model, no spaces).");
      }
    };
    if (choice === "2") {
      const urlStart = current?.opencodeLocal?.url ?? "http://127.0.0.1:8080/v1";
      const url = askUrl(`Server address, including /v1 [${redactUrl(urlStart)}]: `, urlStart);
      const id = ask(`Model name the server serves${current?.model?.startsWith("local/") ? ` [${current.model.slice(6)}]` : ""}: `, current?.model?.slice(6) ?? "");
      model = `local/${id}`;
      opencodeLocal = { url: url.replace(/\/+$/, "") };
      if (!("profile" in checkCliProfile({ name: "x", backend: kind, model, opencodeLocal }))) {
        console.log("That model name or address can't be used; run --setup again.");
        model = undefined;
        opencodeLocal = undefined;
      } else console.log("(If the server wants a key, it's the key you gave for the local model at the same address.)");
    } else {
      if (choice === "3" && found && !opencodeSignIn(found)) console.log("OpenCode isn't signed in; only the models that need no login are listed.");
      const models = found ? opencodeModels(found) : [];
      const free = choice === "3" ? models : models.filter((m) => m.startsWith("opencode/"));
      if (!free.length) console.log("(Couldn't list OpenCode's models: type one as provider/model.)");
      model = pick(free, current?.model && !current.model.startsWith("local/") ? current.model : (free[0] ?? ""));
    }
  } else
    while (true) {
      const start = current?.model ?? "";
      const answer = ask(`Model (Enter for ${CLI_LABELS[kind]}'s own default)${start ? ` [${start}]` : ""}: `, start);
      model = answer || undefined;
      if (!model || "profile" in checkCliProfile({ name: "x", backend: kind, model })) break;
      console.log("That isn't a model name (no spaces).");
    }
  // Administrator policy files for the CLI can't be turned off: it isn't used unless the owner accepts them.
  const managed = managedSettings(kind);
  const allowManaged = managed.length
    ? yesNo(`${CLI_LABELS[kind]} reads machine-wide settings (${managed.join(", ")}) that the app can't turn off and that may add tools or instructions to the engineer. Use it anyway?`, current?.allowManagedPolicy === true)
    : false;
  const cheats = askCheats(current?.cheats === undefined, current?.cheats, ["(run_lua is arbitrary Lua: leave cheats off for a coding CLI unless you really want it.)"]);
  const effort = askReasoning(
    kind === "opencode"
      ? "Effort (OpenCode takes it as a model variant, provider/model#effort, which only some models have; none otherwise)"
      : `${CLI_LABELS[kind]}'s reasoning effort`,
    current?.effort,
  );
  const same = before.find(
    (p) =>
      p.backend === kind && p.model === model && p.opencodeLocal?.url === opencodeLocal?.url && (p.allowManagedPolicy === true) === allowManaged &&
      (p.cheats === true) === cheats && p.effort === effort,
  );
  const taken = new Set([...before.map((p) => p.name), ...(previous?.profiles ?? []).map((p) => p.name)]);
  let name = kind as string;
  for (let i = 2; !same && taken.has(name); i++) name = `${kind}-${i}`;
  const active: CliProfile = same ?? { name, backend: kind, ...(model ? { model } : {}), ...(allowManaged ? { allowManagedPolicy: true as const } : {}), ...(opencodeLocal ? { opencodeLocal } : {}), ...(cheats ? { cheats } : {}), ...(effort ? { effort } : {}) };
  return { profiles: same ? before : [...before, active], active };
}

async function askLocal(previousConfig: Config | null, changes: Changes): Promise<LocalModel> {
  const previous = previousConfig?.local;
  const start = previous ?? LOCAL_DEFAULTS;
  explain(
    !previous,
    "\nA local model runs free on your own computer, using Ollama (https://ollama.com) or llama.cpp's llama-server",
    "(started with --jinja, for tool calls).",
    "It plays far worse than Claude: expect more mistakes, and slow turns without a graphics card.",
  );
  console.log("");
  const url = askUrl(`Model server address [${redactUrl(start.url)}]: `, start.url);
  // A key belongs to its server: a new address never gets the old one, and nothing is sent there unconfirmed.
  let apiKey: string | undefined;
  if (keepOption(previousConfig, "local", url)) apiKey = askKey("The server's API key", previousConfig, "local", url, true, changes).now;
  else {
    apiKey = confirmEnv(previousConfig, "local", url);
    changes.local = apiKey ? { env: true } : { remove: true };
  }
  let installed: string[];
  while (true) {
    try {
      installed = await localModels(url, fetch, apiKey);
      break;
    } catch (error) {
      if (error instanceof KeyNeeded) {
        // llama-server started with --api-key (or LLAMA_API_KEY) wants it on every request.
        const choice = askSecret("The server asks for an API key (llama-server's --api-key or LLAMA_API_KEY). Key", null, false);
        apiKey = "value" in choice ? choice.value : undefined;
        changes.local = apiKey ? { value: apiKey } : { remove: true };
        continue;
      }
      ask(`Couldn't reach a model server at ${redactUrl(url)}. Start Ollama or llama-server, then press Enter to try again.`);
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

async function askOpenAI(previousConfig: Config | null, changes: Changes): Promise<OpenAIModel> {
  const previous = previousConfig?.openai;
  const start = previous ?? OPENAI_DEFAULTS;
  explain(
    !previous,
    "\nAny server with OpenAI's Chat Completions API and tool calls: OpenAI, OpenRouter, or your own",
    "(llama.cpp's llama-server with --jinja, vLLM, LM Studio). Its address includes /v1.",
    "With an API key, every response is billed to that key, and automatic turns are limited like with Claude.",
  );
  console.log("");
  const url = askUrl(`API address [${redactUrl(start.url)}]: `, start.url);
  // A key belongs to its server: a new address never gets the old one.
  const keep = keepOption(previousConfig, "openai", url);
  const apiKey = askKey(keep ? "API key" : "API key (Enter for none)", previousConfig, "openai", url, true, changes).now;
  let offered: string[] = [];
  try {
    const response = await fetch(`${url}/models`, { headers: apiKey ? { authorization: `Bearer ${apiKey}` } : {} });
    offered = (((await response.json()) as { data?: { id: string }[] }).data ?? []).map((m) => m.id).sort();
  } catch {
    console.log(`Couldn't list the models at ${redactUrl(url)}; type the model's name.`);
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
  explain(previous?.effort === undefined, "\nSome models take a reasoning effort (OpenAI's reasoning_effort). Leave it at none for servers that don't.");
  const effort = askReasoning("Reasoning effort to ask for", start.effort);
  return { url, model, apiKey, context: Number.isInteger(context) && context >= 8192 ? context : start.context, think: start.think, cheats, ...(effort ? { effort } : {}) };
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

async function askRcon(previousConfig: Config | null, changes: Changes): Promise<Config["rcon"]> {
  const previous = previousConfig?.rcon;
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
    changes.rcon = { value: existing.password };
    return existing;
  }
  if (path && ini && ask("Turn on RCON in Factorio's settings for you? [Y/n] ", "y").toLowerCase().startsWith("y")) {
    while (factorioRunning()) ask("Close Factorio completely first (it overwrites its settings when it exits), then press Enter.");
    const rcon = { host: "127.0.0.1", port: 27015, password: crypto.randomUUID().replaceAll("-", "") };
    copyFileSync(path, path + ".ai-engineer-backup");
    writeFileSync(path, writeRcon(ini, `${rcon.host}:${rcon.port}`, rcon.password));
    console.log(`Done (backup saved as ${path}.ai-engineer-backup).`);
    changes.rcon = { value: rcon.password };
    return rcon;
  }
  const start = previous ?? { host: "127.0.0.1", port: 27015, password: "" };
  console.log("\nEnter your RCON details (for a server: its --rcon-port and --rcon-password).");
  const host = ask(`Host [${start.host}]: `, start.host);
  const port = Number(ask(`Port [${start.port}]: `, String(start.port)));
  const rcon = { host, port: Number.isInteger(port) ? port : start.port, password: "" };
  // The saved password is kept only for the same server.
  const endpoint = endpointOf({ rcon }, "rcon")!;
  while (true) {
    const choice = askKey("Password", previousConfig, "rcon", endpoint, false, changes);
    if (!("remove" in choice)) return { ...rcon, password: choice.now ?? "" };
    delete changes.rcon;
  }
}

/**
 * Asks every setting, run at each start: the first time with explanations, after that with the
 * last answers as defaults, so Enter through them keeps everything.
 */
export async function runSetup(saved: Config | null, options: SaveOptions = {}): Promise<Config> {
  console.log(saved ? "=== AI Engineer settings (press Enter to keep each one) ===" : "=== AI Engineer setup ===");
  const previous = saved && structuredClone(saved);
  const chosen = askProvider(previous);
  const cliKind = CLI_KINDS.includes(chosen as CliKind) ? (chosen as CliKind) : undefined;
  // A coding CLI isn't an API provider: the API settings stay as they were (for switching back).
  const provider = cliKind ? previous?.provider : (chosen as NonNullable<Config["provider"]>);
  const claude = provider === "anthropic" && !cliKind;
  const cli = cliKind ? askCli(cliKind, previous) : undefined;
  // The chosen backend's key, read only now if it was inactive.
  if (previous && provider && !cliKind && !secretOf(previous, provider)) setSecret(previous, provider, (await resolveCredential(previous, provider, options)).value);
  const changes: Changes = {};
  // The models set up before stay profiles to switch back to, each keeping its own endpoint's key binding.
  const kept = previous ? structuredClone(previous) : null;
  if (kept) detach(kept);
  // (In the order they're asked: the key first, then the model, its cheats and effort.)
  const apiKey = claude ? await askApiKey(previous, changes) : (previous?.apiKey ?? "");
  const claudeModel = claude ? askModel(previous?.model) : (previous?.model ?? DEFAULT_MODEL);
  const claudeName = `claude-${claudeModel}`;
  const profileCheats = { ...previous?.profileCheats };
  if (claude) profileCheats[claudeName] = askCheats(previous?.profileCheats?.[claudeName] === undefined, previous?.profileCheats?.[claudeName]);
  const config: Config = {
    provider,
    // Settings for the option not chosen are kept, so switching back doesn't ask again.
    local: provider === "local" && !cliKind ? await askLocal(previous, changes) : previous?.local,
    openai: provider === "openai" && !cliKind ? await askOpenAI(previous, changes) : previous?.openai,
    apiKey,
    model: claudeModel,
    effort: claude ? askEffort(previous?.effort) : (previous?.effort ?? "medium"),
    humor: askHumor(previous?.humor),
    rcon: await askRcon(previous, changes),
    appId: previous?.appId ?? crypto.randomUUID(),
    credentials: previous?.credentials,
    profiles: kept?.profiles,
    cliProfiles: cli ? cli.profiles : previous?.cliProfiles,
    ...(Object.keys(profileCheats).length ? { profileCheats } : {}),
    ...(cli ? { activeProfile: cli.active.name } : {}),
  };
  if (!config.cliProfiles?.length) delete config.cliProfiles;
  materialize(config);
  attach(config);
  config.activeProfile = activeName(config);
  const windows = process.platform === "win32";
  await saveConfig(config, {
    ...options,
    previous,
    changes,
    // Plaintext only when the owner agrees to it.
    allowFallback: (slot) =>
      yesNo(
        `The OS credential store isn't available. Save the ${LABELS[slot]} in a file instead? It isn't encrypted` +
          (windows ? ", and on Windows it isn't limited to your user." : " (only your user can read it)."),
        false,
      ),
  });
  console.log(previous ? "\nSettings saved.\n" : "\nSettings saved. Start or host your game, then keep this app running while you play.\n");
  return config;
}
