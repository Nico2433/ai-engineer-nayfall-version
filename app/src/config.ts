import { existsSync, mkdirSync, readFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import {
  credentialName,
  Credentials,
  ENV_VARS,
  LABELS,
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
  /** Which credentials are saved for their current endpoints (never their values). */
  keys?: Partial<Record<Slot, true>>;
  model: ModelKey;
  effort: "low" | "medium" | "high";
  /** The engineer's sense of humor, for either model. */
  humor?: Humor;
  rcon: { host: string; port: number; password: string };
  /** Identifies this app install to the mod; pairing binds it to one player per save. */
  appId: string;
};

/** Per-user data folder: config, conversations. */
export function dataDir(): string {
  const base =
    process.env.AI_ENGINEER_HOME ||
    (process.platform === "win32"
      ? join(process.env.APPDATA || join(homedir(), "AppData", "Roaming"), "ai-engineer")
      : process.platform === "darwin"
        ? join(homedir(), "Library", "Application Support", "ai-engineer")
        : join(process.env.XDG_CONFIG_HOME || join(homedir(), ".config"), "ai-engineer"));
  mkdirSync(base, { recursive: true });
  return base;
}

const file = () => join(dataDir(), "config.json");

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
  else if (slot === "rcon") config.rcon.password = value ?? "";
  else if (config[slot]) config[slot]!.apiKey = value;
}

/** Where a slot's credential is used: its key is bound to it. Null when that backend isn't set up. */
export function endpointOf(config: Partial<Config>, slot: Slot): string | null {
  if (slot === "anthropic") return ANTHROPIC_ENDPOINT;
  if (slot === "rcon") return config.rcon ? `${config.rcon.host}:${config.rcon.port}` : null;
  const url = config[slot]?.url;
  return url ? url.replace(/\/+$/, "") : null;
}
const ANTHROPIC_ENDPOINT = "https://api.anthropic.com";

/** config.json's contents: everything but the credentials. */
function sanitized(config: Config): unknown {
  const copy = structuredClone(config) as Partial<Config>;
  delete copy.apiKey;
  delete copy.local?.apiKey;
  delete copy.openai?.apiKey;
  if (copy.rcon) delete (copy.rcon as Partial<Config["rcon"]>).password;
  return copy;
}

/** A credential the settings say exists couldn't be read: never treated as "no key". */
export class CredentialError extends Error {
  constructor(
    readonly slot: Slot,
    /** The settings without that credential, for --setup. */
    readonly config: Config,
    why: string,
  ) {
    super(
      `Couldn't get the ${LABELS[slot]} (${why}). Unlock your system's keyring (credential store), set ` +
        `${ENV_VARS[slot]} for this run, or start the app with --setup to enter it again.`,
    );
  }
}

export type ConfigOptions = {
  /** The OS credential store (Bun.secrets); tests pass their own. */
  store?: SecretStore;
  env?: Env;
  /** Where warnings go (they never contain a credential). */
  warn?: (line: string) => void;
  /** Read only: no migration, nothing written (scripts/eval-planets.ts). */
  readOnly?: boolean;
  /** For tests: replaces the rename that puts a written file in place. */
  rename?: (from: string, to: string) => void;
};

function credentials(options: ConfigOptions) {
  return new Credentials({ store: options.store ?? osStore(), dir: dataDir(), env: options.env, rename: options.rename });
}

/**
 * Reads config.json and its credentials. Credentials still in the file (older versions kept them there) are moved
 * to the OS store first, every one of them (inactive backends' too), each read back; config.json is rewritten without
 * them last. Where the store isn't available they go to the private credentials.json (and move on at a later start);
 * on a conflict, a mismatch or a failed write config.json is left as it was and that's reported. Returns null when
 * setup is needed; throws CredentialError when a credential the settings say exists can't be read.
 */
export async function loadConfig(options: ConfigOptions = {}): Promise<Config | null> {
  if (!existsSync(file())) return null;
  let config: Config;
  try {
    config = JSON.parse(readFileSync(file(), "utf8")) as Config;
    if (!config || typeof config !== "object") return null;
  } catch {
    return null;
  }
  if (!config.appId || !config.rcon) return null;
  const warn = options.warn ?? ((line: string) => console.warn(line));
  const creds = credentials(options);
  const appId = config.appId;
  const values: Partial<Record<Slot, string>> = {};
  const keys: Partial<Record<Slot, true>> = { ...config.keys };

  // 1. Credentials still in config.json.
  const legacy = SLOTS.filter((slot) => secretOf(config, slot) && endpointOf(config, slot));
  for (const slot of legacy) values[slot] = secretOf(config, slot);
  if (legacy.length && !options.readOnly) {
    let keepFile = false;
    for (const slot of legacy) {
      const endpoint = endpointOf(config, slot)!;
      const put = await creds.put(appId, slot, endpoint, values[slot]!, { overwrite: false });
      if (put.result === "stored") keys[slot] = true;
      else if (put.result === "unavailable") {
        try {
          creds.putFile(appId, slot, endpoint, values[slot]!);
          keys[slot] = true;
          warn(
            `The OS credential store isn't available (${put.error}): the ${LABELS[slot]} moved from config.json to ` +
              `${creds.file} (owner-only, not encrypted). It moves to the store at a later start once that works.`,
          );
        } catch (error) {
          keepFile = true;
          warn(`Couldn't keep the ${LABELS[slot]} in ${creds.file} (${error instanceof Error ? error.message : error}).`);
        }
      } else {
        keepFile = true;
        warn(
          put.result === "conflict"
            ? `config.json has a different ${LABELS[slot]} than the OS credential store: using config.json's for now. Run the app with --setup to choose one.`
            : `The OS credential store gave back a different ${LABELS[slot]} than it was given: it stays in config.json for now.`,
        );
      }
    }
    if (keepFile) warn(`config.json was left as it was (its credentials still in it); moving them is tried again at the next start.`);
    else {
      try {
        writePrivate(file(), JSON.stringify(sanitized({ ...config, keys }), null, 2), options.rename);
      } catch (error) {
        warn(
          `Couldn't rewrite config.json without its credentials (${error instanceof Error ? error.message : error}): ` +
            `it was left as it was, and this is tried again at the next start.`,
        );
      }
    }
  }
  config.keys = Object.keys(keys).length ? keys : undefined;

  // 2. The rest: the OS store, the environment, credentials.json.
  const missing: Partial<Record<Slot, string>> = {};
  for (const slot of SLOTS) {
    const endpoint = endpointOf(config, slot);
    if (values[slot] || !endpoint) continue;
    if (!keys[slot]) {
      values[slot] = creds.fromEnv(slot);
      continue;
    }
    const found = await creds.resolve(appId, slot, endpoint);
    if (!found.value) {
      missing[slot] = found.storeError ?? `not in the credential store, ${ENV_VARS[slot]} or ${creds.file}`;
      continue;
    }
    values[slot] = found.value;
    if (found.from !== "file") continue;
    if (!options.readOnly && !found.storeError) {
      const put = await creds.put(appId, slot, endpoint, found.value, { overwrite: false });
      if (put.result === "stored") {
        creds.dropFile(credentialName(appId, slot, endpoint));
        continue;
      }
    }
    warn(`The ${LABELS[slot]} is read from ${creds.file} (owner-only, not encrypted): the OS credential store isn't available.`);
  }
  for (const slot of SLOTS) setSecret(config, slot, values[slot]);

  // 3. Validate, now that the credentials are known.
  const provider = config.provider ?? "anthropic";
  const required = (slot: Slot) => {
    if (missing[slot]) throw new CredentialError(slot, normalized(config), missing[slot]!);
    return Boolean(values[slot]);
  };
  if (!required("rcon")) return null;
  if (provider === "anthropic" ? !required("anthropic") : provider === "local" ? !config.local?.model : !config.openai?.model) return null;
  // A keyed endpoint is never quietly used without its key.
  if (provider !== "anthropic") required(provider);
  for (const slot of SLOTS) if (missing[slot]) warn(`Couldn't get the ${LABELS[slot]} (${missing[slot]}); it's needed only to switch to that backend.`);
  return normalized(config);
}

function normalized(config: Config): Config {
  if (config.local) config.local = { ...LOCAL_DEFAULTS, ...config.local };
  if (config.openai) config.openai = { ...OPENAI_DEFAULTS, ...config.openai };
  if (!(config.model in MODELS)) config.model = DEFAULT_MODEL;
  config.effort ??= "medium";
  if (!(config.humor !== undefined && config.humor in HUMOR_LABELS)) config.humor = DEFAULT_HUMOR;
  config.apiKey ??= "";
  return config;
}

export type SaveOptions = ConfigOptions & {
  /** The settings before this save: credentials of an endpoint that changed or was dropped are removed. */
  previous?: Config | null;
  /** Asked when the OS store can't take a credential: keep it in the private credentials.json instead? */
  allowFallback?: (slot: Slot) => boolean;
};

/**
 * Saves the settings: each credential into the OS store (read back), then config.json without any. A credential
 * that's absent and not marked as kept (`keys`) is removed; one marked but unknown (unreadable now) is left alone.
 */
export async function saveConfig(config: Config, options: SaveOptions = {}) {
  const warn = options.warn ?? ((line: string) => console.warn(line));
  const creds = credentials(options);
  const keys: Partial<Record<Slot, true>> = { ...config.keys };
  const previous = options.previous;
  for (const slot of SLOTS) {
    const endpoint = endpointOf(config, slot);
    const value = secretOf(config, slot);
    const before = previous?.keys?.[slot] && previous.appId ? endpointOf(previous, slot) : null;
    if (before && (before !== endpoint || (!value && !keys[slot]))) {
      const error = await creds.remove(previous!.appId, slot, before);
      if (error) warn(`Couldn't remove the old ${LABELS[slot]} from the OS credential store (${error}).`);
    }
    if (!endpoint) {
      delete keys[slot];
      continue;
    }
    if (!value) {
      if (keys[slot]) continue;
      const error = await creds.remove(config.appId, slot, endpoint);
      if (error) warn(`Couldn't remove the ${LABELS[slot]} from the OS credential store (${error}).`);
      continue;
    }
    keys[slot] = true;
    const put = await creds.put(config.appId, slot, endpoint, value, { overwrite: true });
    if (put.result === "stored") {
      creds.dropFile(credentialName(config.appId, slot, endpoint));
      continue;
    }
    const why = put.result === "unavailable" ? put.error : "it gave back a different value";
    if (options.allowFallback?.(slot)) {
      creds.putFile(config.appId, slot, endpoint, value);
      warn(`The OS credential store couldn't take the ${LABELS[slot]} (${why}): saved in ${creds.file} (owner-only, not encrypted).`);
    } else
      warn(`The OS credential store couldn't take the ${LABELS[slot]} (${why}): not saved. Set ${ENV_VARS[slot]} to give it to the app.`);
  }
  config.keys = Object.keys(keys).length ? keys : undefined;
  writePrivate(file(), JSON.stringify(sanitized(config), null, 2), options.rename);
}

export function configPath() {
  return file();
}
