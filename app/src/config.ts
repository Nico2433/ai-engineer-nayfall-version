import { existsSync, mkdirSync, readFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import {
  credentialName,
  Credentials,
  ENV_VARS,
  LABELS,
  NO_KEYRING,
  noStore,
  osStore,
  SLOTS,
  writePrivate,
  type Env,
  type SecretStore,
  type Slot,
} from "./credentials";

/** Dollars per million tokens. `cacheWrite` is the 5-minute rate; 1-hour writes cost 2x input (`HOUR_WRITE`). */
type Price = { input: number; output: number; cacheRead: number; cacheWrite: number };
const HOUR_WRITE = 2;

// The first model is the default.
export const MODELS = {
  sonnet: {
    id: "claude-sonnet-5-5",
    label: "Claude Sonnet 5.5 (recommended)",
    updates: true,
    fallback: true,
    price: { input: 2, output: 10, cacheRead: 0.2, cacheWrite: 2.5 } as Price,
  },
  haiku: {
    id: "claude-haiku-5-5",
    label: "Claude Haiku 5.5 (by far the cheapest, less capable)",
    updates: false,
    fallback: false,
    // Prompts over 100K tokens cost 5x as much (longPrompt).
    price: { input: 0.1, output: 0.5, cacheRead: 0.01, cacheWrite: 0.125 } as Price,
    longPrompt: { input: 0.5, output: 2.5, cacheRead: 0.05, cacheWrite: 0.625 } as Price,
  },
  opus: {
    id: "claude-opus-5-5",
    label: "Claude Opus 5.5 (smartest, about twice Sonnet's price)",
    updates: true,
    fallback: true,
    price: { input: 4, output: 20, cacheRead: 0.2, cacheWrite: 5 } as Price,
  },
} as const;
export type ModelKey = keyof typeof MODELS;
export const DEFAULT_MODEL: ModelKey = "sonnet";

export type Usage = {
  input_tokens: number;
  output_tokens: number;
  cache_read_input_tokens?: number | null;
  cache_creation_input_tokens?: number | null;
  /** The cache writes split by lifetime. */
  cache_creation?: { ephemeral_5m_input_tokens?: number; ephemeral_1h_input_tokens?: number } | null;
};

/** Estimated dollars for one response. `model` is the id that answered (it can differ after a fallback). */
export function costOf(model: string, fallback: ModelKey, usage: Usage | undefined): number {
  if (!usage) return 0;
  const entry: (typeof MODELS)[ModelKey] = Object.values(MODELS).find((m) => m.id === model) ?? MODELS[fallback];
  const cacheRead = usage.cache_read_input_tokens ?? 0;
  const cacheWrite = usage.cache_creation_input_tokens ?? 0;
  const prompt = usage.input_tokens + cacheRead + cacheWrite;
  const price = "longPrompt" in entry && prompt > 100_000 ? entry.longPrompt : entry.price;
  const hourWrite = Math.min(usage.cache_creation?.ephemeral_1h_input_tokens ?? 0, cacheWrite);
  return (
    (usage.input_tokens * price.input +
      usage.output_tokens * price.output +
      cacheRead * price.cacheRead +
      (cacheWrite - hourWrite) * price.cacheWrite +
      hourWrite * price.input * HOUR_WRITE) /
    1_000_000
  );
}

/**
 * A model served on this computer by Ollama or llama.cpp's llama-server (their Anthropic-compatible `/v1/messages`). No caching,
 * compaction or fallback there, so the agent sends a plain request and trims old turns itself.
 */
export type LocalModel = {
  url: string;
  model: string;
  /** The context length Ollama runs the model with (`OLLAMA_CONTEXT_LENGTH` or the app's slider). */
  context: number;
  /** Let the model reason before acting: fewer mistakes, much slower. Some models always reason. */
  think: boolean;
  /** The server's key, when it asks for one (llama-server's --api-key or LLAMA_API_KEY). Ollama needs none. */
  apiKey?: string;
  /** Offer the cheat tools (spawn items, run any Lua in the game), used only on the owner's requests. The map setting must allow them too. */
  cheats?: boolean;
};
export const LOCAL_DEFAULTS: LocalModel = { url: "http://localhost:11434", model: "qwen3:4b", context: 16384, think: true };

/**
 * A model behind an OpenAI-compatible Chat Completions API (OpenAI, OpenRouter, llama.cpp, vLLM...). Sent the same
 * plain requests as a local model. `url` includes the version (".../v1"). With an `apiKey` it counts as paid:
 * automatic turns are limited per owner message, as with Claude. No cost estimate (prices vary by server).
 */
export type OpenAIModel = LocalModel & { apiKey?: string };
export const OPENAI_DEFAULTS: OpenAIModel = { url: "https://api.openai.com/v1", model: "gpt-5-mini", context: 128000, think: false };

/** How much humor the engineer talks with: 0 none (all business) to 3 (constant banter). */
export type Humor = 0 | 1 | 2 | 3;
export const HUMOR_LABELS: Record<Humor, string> = {
  0: "None: all business",
  1: "Dry: the odd understated remark",
  2: "Witty: a good-humored companion (recommended)",
  3: "Comedian: jokes, puns and banter",
};
export const DEFAULT_HUMOR: Humor = 2;

/**
 * Which credential a slot uses, bound to the endpoint it's for: `saved` (the OS store, its variable, credentials.json),
 * `env` (only its variable, never stored), `none` (removed: no key, its variable ignored). A binding for another
 * endpoint (the address changed by hand) gives no key at all. No binding: only the variable, for any endpoint.
 */
export type Binding = { endpoint: string; source: "saved" | "env" | "none" };

export type Config = {
  /** "local" uses `local` (Ollama, llama.cpp), "openai" uses `openai` (Chat Completions) instead of Claude; absent means Claude. */
  provider?: "anthropic" | "local" | "openai";
  local?: LocalModel;
  openai?: OpenAIModel;
  /**
   * Empty when only a local model has been set up. This and the other credentials (`local.apiKey`, `openai.apiKey`,
   * `rcon.password`) are only in memory: they're kept in the OS credential store (credentials.ts), never in config.json.
   */
  apiKey: string;
  /** Each credential's binding (never its value). */
  credentials?: Partial<Record<Slot, Binding>>;
  model: ModelKey;
  effort: "low" | "medium" | "high";
  /** The engineer's sense of humor, for either model. */
  humor?: Humor;
  rcon: { host: string; port: number; password: string };
  /** Identifies this app install to the mod; pairing binds it to one player per save. */
  appId: string;
};

function baseDir(): string {
  return (
    process.env.AI_ENGINEER_HOME ||
    (process.platform === "win32"
      ? join(process.env.APPDATA || join(homedir(), "AppData", "Roaming"), "ai-engineer")
      : process.platform === "darwin"
        ? join(homedir(), "Library", "Application Support", "ai-engineer")
        : join(process.env.XDG_CONFIG_HOME || join(homedir(), ".config"), "ai-engineer"))
  );
}

/** Per-user data folder: config, conversations. Created unless `create` is false. */
export function dataDir(create = true): string {
  const base = baseDir();
  if (create) mkdirSync(base, { recursive: true });
  return base;
}

const file = (create = true) => join(dataDir(create), "config.json");

/** Claude's API: its key is only ever sent here (the SDK gets this as its baseURL, whatever ANTHROPIC_BASE_URL says). */
export const ANTHROPIC_ENDPOINT = "https://api.anthropic.com";

/** The credential each slot holds in memory (`""` or undefined: none). */
export function secretOf(config: Partial<Config>, slot: Slot): string | undefined {
  const value =
    slot === "anthropic" ? config.apiKey
    : slot === "openai" ? config.openai?.apiKey
    : slot === "local" ? config.local?.apiKey
    : config.rcon?.password;
  return typeof value === "string" && value ? value : undefined;
}

export function setSecret(config: Config, slot: Slot, value: string | undefined) {
  if (slot === "anthropic") config.apiKey = value ?? "";
  else if (slot === "rcon") {
    if (config.rcon) config.rcon.password = value ?? "";
  } else if (config[slot]) config[slot]!.apiKey = value;
}

/**
 * Where a slot's credential is used: its key is bound to it. A local or OpenAI block without a `url` uses the default
 * one, as the app does. Null when that backend isn't set up, or its address can't be read.
 */
export function endpointOf(config: Partial<Config>, slot: Slot): string | null {
  if (slot === "anthropic") return ANTHROPIC_ENDPOINT;
  if (slot === "rcon") {
    const rcon = config.rcon;
    return rcon && typeof rcon.host === "string" && rcon.host && Number.isInteger(rcon.port) ? `${rcon.host}:${rcon.port}` : null;
  }
  const block = config[slot];
  if (!block || typeof block !== "object") return null;
  const url = block.url === undefined ? (slot === "local" ? LOCAL_DEFAULTS : OPENAI_DEFAULTS).url : block.url;
  return typeof url === "string" && url ? url.replace(/\/+$/, "") : null;
}

/** The slot the active backend's key is in. */
export const activeSlot = (config: Partial<Config>): Slot =>
  config.provider === "local" ? "local" : config.provider === "openai" ? "openai" : "anthropic";

/** config.json's contents: everything but the credentials. */
function sanitized(config: Config): unknown {
  const copy = structuredClone(config) as Partial<Config>;
  delete copy.apiKey;
  delete copy.local?.apiKey;
  delete copy.openai?.apiKey;
  if (copy.rcon) delete (copy.rcon as Partial<Config["rcon"]>).password;
  return copy;
}

/** A credential the settings say exists couldn't be read: never treated as "no key". Carries no settings or values. */
export class CredentialError extends Error {
  constructor(
    readonly slot: Slot,
    why: string,
  ) {
    super(
      `Couldn't get the ${LABELS[slot]} (${why}). Unlock your system's keyring (credential store), set ` +
        `${ENV_VARS[slot]} for this run, or start the app with --setup to enter it again.`,
    );
    this.name = "CredentialError";
  }
}

/** Saving the settings failed; the old settings and credentials were left as they were (or `undo` says what wasn't). */
export class SaveError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "SaveError";
  }
}

export type ConfigOptions = {
  /** The OS credential store (Bun.secrets in a child process); tests pass their own. */
  store?: SecretStore;
  env?: Env;
  /** Where warnings go (they never contain a credential). */
  warn?: (line: string) => void;
  /** Read only: no migration, nothing written, no folder created (scripts/eval-planets.ts). */
  readOnly?: boolean;
  /** The slots to read (default: the active backend's and RCON's; others are read when needed, `resolveCredential`). */
  slots?: Slot[];
  /** For setup: a credential that can't be read is left empty with a warning instead of throwing. */
  lenient?: boolean;
  /** Per store operation (default 10 s). */
  timeoutMs?: number;
  /** For tests. */
  rename?: (from: string, to: string) => void;
  platform?: NodeJS.Platform;
};

function credentials(options: ConfigOptions) {
  const env = options.env ?? process.env;
  const store = options.store ?? (env[NO_KEYRING] === "1" ? noStore : osStore());
  return new Credentials({
    store,
    dir: dataDir(!options.readOnly),
    env,
    timeoutMs: options.timeoutMs,
    rename: options.rename,
    platform: options.platform,
  });
}

const message = (error: unknown) => (error instanceof Error ? error.message : String(error));

type Found = { value?: string; /** The settings expect a key here and none could be read: why. */ missing?: string };

async function resolveSlot(creds: Credentials, config: Config, slot: Slot, options: ConfigOptions, warn: (line: string) => void): Promise<Found> {
  const endpoint = endpointOf(config, slot);
  if (!endpoint) return {};
  const binding = config.credentials?.[slot];
  if (!binding) return { value: creds.fromEnv(slot) };
  if (binding.source === "none") return {};
  if (binding.endpoint !== endpoint)
    return { missing: `it was saved for ${binding.endpoint}, and the address is now ${endpoint}; run --setup to give one for the new address` };
  if (binding.source === "env") return creds.fromEnv(slot) ? { value: creds.fromEnv(slot) } : { missing: `${ENV_VARS[slot]} isn't set` };
  const found = await creds.resolve(config.appId, slot, endpoint, { env: true });
  if (found.conflict)
    return { missing: `the credential store and ${creds.file} hold different ones; run --setup to choose one` };
  if (!found.value) return { missing: found.storeError ?? found.fileError ?? `not in the credential store, ${ENV_VARS[slot]} or ${creds.file}` };
  if (found.from === "file") {
    if (!options.readOnly && !found.storeError) {
      const name = credentialName(config.appId, slot, endpoint);
      const put = await creds.put(config.appId, slot, endpoint, found.value, { overwrite: false });
      if (put.result === "stored") {
        try {
          creds.dropFile(name);
        } catch {}
        return { value: found.value };
      }
      if (put.result === "mismatch") await creds.restore(name, put.previous);
    }
    warn(`The ${LABELS[slot]} is read from ${creds.file} (not encrypted): the OS credential store isn't available.`);
  }
  return { value: found.value };
}

/** Reads one more credential when it's needed (an inactive backend, at a switch or in setup). */
export async function resolveCredential(config: Config, slot: Slot, options: ConfigOptions = {}): Promise<Found> {
  return resolveSlot(credentials(options), config, slot, options, options.warn ?? ((line) => console.warn(line)));
}

/**
 * Moves credentials an older config.json holds in plaintext: every one of them (inactive backends' too) put in the
 * OS store and read back, else (not on Windows, where the file isn't owner-only) the private credentials.json; then
 * config.json rewritten without them, last. Anything that can't be mapped, a conflict, a mismatch or a failed write
 * leaves config.json as it was; the next start tries again. Returns the bindings once config.json was rewritten.
 */
async function migrate(creds: Credentials, config: Config, options: ConfigOptions, warn: (line: string) => void) {
  const legacy = SLOTS.filter((slot) => secretOf(config, slot));
  if (!legacy.length) return;
  const keep = (why: string) => warn(`${why} config.json was left as it was (its credentials still in it); this is tried again at the next start.`);
  const unmapped = legacy.filter((slot) => !endpointOf(config, slot));
  if (unmapped.length) return keep(`The address the ${unmapped.map((s) => LABELS[s]).join(" and ")} is for can't be read.`);
  const bindings = { ...config.credentials };
  const windows = (options.platform ?? process.platform) === "win32";
  for (const slot of legacy) {
    const endpoint = endpointOf(config, slot)!;
    const value = secretOf(config, slot)!;
    const name = credentialName(config.appId, slot, endpoint);
    const put = await creds.put(config.appId, slot, endpoint, value, { overwrite: false });
    if (put.result === "conflict")
      return keep(`config.json has a different ${LABELS[slot]} than the OS credential store: using config.json's for now. Run --setup to choose one.`);
    if (put.result === "mismatch") {
      await creds.restore(name, put.previous);
      return keep(`The OS credential store gave back a different ${LABELS[slot]} than it was given.`);
    }
    if (put.result === "unavailable") {
      if (windows) return keep(`The OS credential store isn't available (${put.error}).`);
      let file;
      try {
        file = creds.putFile(name, value, { overwrite: false });
      } catch (error) {
        return keep(`Couldn't keep the ${LABELS[slot]} in ${creds.file} (${message(error)}).`);
      }
      if (file.result === "conflict") return keep(`${creds.file} has a different ${LABELS[slot]} than config.json: using config.json's for now.`);
      warn(
        `The OS credential store isn't available (${put.error}): the ${LABELS[slot]} moves from config.json to ` +
          `${creds.file} (only your user can read it; not encrypted). It moves to the store at a later start once that works.`,
      );
    } else {
      // Already in the store; a stale copy in the fallback file would conflict with it later.
      try {
        const old = creds.readFile()[name];
        if (old !== undefined && old !== value)
          return keep(`${creds.file} has a different ${LABELS[slot]} than config.json: using config.json's for now.`);
      } catch (error) {
        return keep(`${message(error)}.`);
      }
    }
    bindings[slot] = { endpoint, source: "saved" };
  }
  try {
    writePrivate(file(), JSON.stringify(sanitized({ ...config, credentials: bindings }), null, 2), options);
  } catch (error) {
    return keep(`Couldn't rewrite config.json without its credentials (${message(error)}).`);
  }
  config.credentials = bindings;
}

/**
 * Reads config.json and the credentials it needs now (the active backend's and RCON's, or `slots`), migrating an
 * older file's plaintext credentials first. Returns null when setup is needed; throws CredentialError when a
 * credential the settings say exists can't be read (never treated as "no key").
 */
export async function loadConfig(options: ConfigOptions = {}): Promise<Config | null> {
  const path = file(!options.readOnly);
  if (!existsSync(path)) return null;
  let config: Config;
  try {
    config = JSON.parse(readFileSync(path, "utf8")) as Config;
    if (!config || typeof config !== "object") return null;
  } catch {
    return null;
  }
  if (!config.appId) return null;
  const wanted = options.slots ?? [activeSlot(config), "rcon"];
  if (wanted.includes("rcon") && !config.rcon) return null;
  const warn = options.warn ?? ((line: string) => console.warn(line));
  const creds = credentials(options);

  // Plaintext credentials an older version left: used as they are this time, moved out of the file.
  const values: Partial<Record<Slot, string>> = {};
  for (const slot of SLOTS) values[slot] = secretOf(config, slot);
  if (!options.readOnly) await migrate(creds, config, options, warn);

  const missing: Partial<Record<Slot, string>> = {};
  for (const slot of wanted) {
    if (values[slot]) continue;
    const found = await resolveSlot(creds, config, slot, options, warn);
    values[slot] = found.value;
    if (found.missing) missing[slot] = found.missing;
  }
  for (const slot of SLOTS) setSecret(config, slot, values[slot]);
  normalize(config);

  if (options.lenient) {
    for (const slot of SLOTS) if (missing[slot]) warn(`Couldn't get the ${LABELS[slot]} (${missing[slot]}).`);
    return config;
  }
  const required = (slot: Slot) => {
    if (missing[slot]) throw new CredentialError(slot, missing[slot]!);
    return Boolean(values[slot]);
  };
  if (wanted.includes("rcon") && !required("rcon")) return null;
  const provider = activeSlot(config);
  if (provider === "anthropic" ? wanted.includes("anthropic") && !required("anthropic") : !(provider === "local" ? config.local : config.openai)?.model) return null;
  // A keyed endpoint is never quietly used without its key.
  for (const slot of wanted) required(slot);
  return config;
}

function normalize(config: Config) {
  if (config.local) config.local = { ...LOCAL_DEFAULTS, ...config.local };
  if (config.openai) config.openai = { ...OPENAI_DEFAULTS, ...config.openai };
  if (!(config.model in MODELS)) config.model = DEFAULT_MODEL;
  config.effort ??= "medium";
  if (!(config.humor !== undefined && config.humor in HUMOR_LABELS)) config.humor = DEFAULT_HUMOR;
  config.apiKey ??= "";
}

/** What setup decided for a credential: a new value to save, the slot's variable only (never stored), or none. */
export type Change = { value: string } | { env: true } | { remove: true };

export type SaveOptions = ConfigOptions & {
  /** The settings before this save: their credentials are removed only after the new ones are committed. */
  previous?: Config | null;
  /** Per slot; a slot not listed keeps its binding (and the endpoint it was saved for). */
  changes?: Partial<Record<Slot, Change>>;
  /**
   * Asked when the OS store can't take a credential: keep it in the private credentials.json instead? Declining
   * fails the save.
   */
  allowFallback?: (slot: Slot) => boolean;
};

/**
 * Saves the settings as one change: new credentials are written and read back first (the OS store, else the
 * fallback file by consent), then config.json; only after that are the replaced credentials removed. Any failure
 * undoes the writes already made and throws SaveError, leaving the old settings and credentials as they were.
 */
export async function saveConfig(config: Config, options: SaveOptions = {}) {
  const warn = options.warn ?? ((line: string) => console.warn(line));
  const creds = credentials(options);
  const previous = options.previous;
  const bindings: Partial<Record<Slot, Binding>> = { ...config.credentials };
  const undo: Array<() => Promise<string | undefined>> = [];
  const after: Array<{ slot: Slot; endpoint: string }> = [];
  const fail = async (why: string): Promise<never> => {
    const problems: string[] = [];
    for (const step of undo.reverse()) {
      const problem = await step();
      if (problem) problems.push(problem);
    }
    throw new SaveError(
      `Settings not saved: ${why}. ` +
        (problems.length
          ? `Some credentials couldn't be put back as they were (${problems.join("; ")}); run --setup again.`
          : "The old settings and credentials are unchanged."),
    );
  };

  for (const slot of SLOTS) {
    const change = options.changes?.[slot];
    if (!change) continue;
    const endpoint = endpointOf(config, slot);
    const old = previous?.credentials?.[slot];
    if (old?.source === "saved" && previous?.appId) {
      const replaced = old.endpoint !== endpoint || !("value" in change);
      if (replaced) after.push({ slot, endpoint: old.endpoint });
    }
    if (!endpoint) {
      if ("value" in change) await fail(`the address the ${LABELS[slot]} is for can't be read`);
      delete bindings[slot];
      continue;
    }
    if ("remove" in change) {
      bindings[slot] = { endpoint, source: "none" };
      continue;
    }
    if ("env" in change) {
      bindings[slot] = { endpoint, source: "env" };
      continue;
    }
    const name = credentialName(config.appId, slot, endpoint);
    const put = await creds.put(config.appId, slot, endpoint, change.value, { overwrite: true });
    if (put.result === "stored") {
      undo.push(() => creds.restore(name, put.previous));
      // A copy in the fallback file would now disagree with the store.
      after.push({ slot, endpoint: "file:" + endpoint });
    } else if (put.result === "mismatch") {
      undo.push(() => creds.restore(name, put.previous));
      await fail(`the OS credential store gave back a different ${LABELS[slot]} than it was given`);
    } else if (put.result === "unavailable") {
      if (!options.allowFallback?.(slot))
        await fail(`the OS credential store couldn't take the ${LABELS[slot]} (${put.error}); set ${ENV_VARS[slot]} instead, or allow the private file`);
      try {
        const saved = creds.putFile(name, change.value, { overwrite: true });
        if (saved.result === "stored")
          undo.push(async () => {
            try {
              creds.restoreFile(name, saved.previous);
            } catch (error) {
              return message(error);
            }
          });
      } catch (error) {
        await fail(`the ${LABELS[slot]} couldn't be written to ${creds.file} (${message(error)})`);
      }
      warn(
        `The OS credential store couldn't take the ${LABELS[slot]} (${put.error}): saved in ${creds.file} ` +
          ((options.platform ?? process.platform) === "win32" ? "(not encrypted, and not limited to your user on Windows)." : "(only your user can read it; not encrypted)."),
      );
    } else await fail(`unexpected answer from the credential store`);
    bindings[slot] = { endpoint, source: "saved" };
  }

  const next = { ...config, credentials: Object.keys(bindings).length ? bindings : undefined };
  try {
    writePrivate(file(), JSON.stringify(sanitized(next), null, 2), options);
  } catch (error) {
    await fail(`config.json couldn't be written (${message(error)})`);
  }
  config.credentials = next.credentials;

  // Committed: now the replaced credentials can go.
  for (const { slot, endpoint } of after) {
    if (endpoint.startsWith("file:")) {
      try {
        creds.dropFile(credentialName(config.appId, slot, endpoint.slice(5)));
      } catch (error) {
        warn(`Couldn't tidy ${creds.file} (${message(error)}).`);
      }
      continue;
    }
    const problem = await creds.remove(previous!.appId, slot, endpoint);
    if (problem) warn(`Couldn't remove the old ${LABELS[slot]} (${problem}).`);
  }
}

export function configPath() {
  return file(false);
}
