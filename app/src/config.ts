import { existsSync, mkdirSync, readFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { CLI_KINDS, type CliKind } from "./cli/backends";
import {
  credentialName,
  Credentials,
  newGeneration,
  WriteError,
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
/** How much a model reasons, where its backend takes it (a coding CLI's own flag, an OpenAI-compatible `reasoning_effort`). */
export type Effort = "low" | "medium" | "high";
export const isEffort = (value: unknown): value is Effort => value === "low" || value === "medium" || value === "high";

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
  /** OpenAI-compatible servers: sent as `reasoning_effort` only when set (`think` is for servers that only toggle reasoning). */
  effort?: Effort;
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
 * Which credential a slot uses, bound to the endpoint it's for: `saved` (generation `id` in the OS store or
 * credentials.json, then its variable), `env` (only its variable, never stored), `none` (removed: no key, its variable
 * ignored). A binding for another endpoint (the address changed by hand) gives no key at all. No binding: the
 * variable, and only for the slot's default endpoint (any other needs the owner to confirm it in setup).
 */
export type Binding = {
  endpoint: string;
  source: "saved" | "env" | "none";
  id?: string;
  /**
   * For `saved`: the slot's variable may stand in when the saved key can't be read. Set only when the owner confirmed
   * the variable for this endpoint; the default endpoint always allows it.
   */
  envAllowed?: true;
};

/**
 * A local or OpenAI-compatible model the owner set up before, kept so they can switch back to it (profiles.ts). Never
 * holds a key: `credential` binds it to its endpoint's key only while that endpoint isn't the one in `local`/`openai`
 * (whose binding is `credentials[backend]`).
 */
export type StoredProfile = {
  /** Stable and unique: how the owner names it (`model <name>`). */
  name: string;
  backend: "local" | "openai";
  url: string;
  model: string;
  context: number;
  think: boolean;
  cheats?: boolean;
  effort?: Effort;
  credential?: Binding;
};

/**
 * A coding CLI the owner can have play the engineer (cli/): Claude Code, Codex or OpenCode, on their own login, so no key.
 * `model` is passed to the CLI when given (OpenCode needs one, as provider/model).
 */
export type CliProfile = {
  name: string;
  backend: CliKind;
  model?: string;
  /** Use the CLI although the machine has administrator policy files for it (they can't be turned off: README "Option D"). */
  allowManagedPolicy?: true;
  /** Offer the cheat tools (run_lua runs any Lua in the game!) on the owner's requests; off unless set. The map setting must allow them too. */
  cheats?: boolean;
  /** Passed to the CLI where it has a flag (Claude Code `--effort`, Codex `model_reasoning_effort`, OpenCode's `#variant` on the model). */
  effort?: Effort;
  /**
   * OpenCode through a local OpenAI-compatible server (llama-server, Ollama, LM Studio, vLLM): its address (up to and
   * including /v1). The model is then `local/<id>`. The server's key, if it wants one, comes from the credential store
   * (the `local` key for that same address) and goes to OpenCode in an environment variable, never in its config.
   */
  opencodeLocal?: { url: string };
};

export type Config = {
  /**
   * "local" uses `local` (Ollama, llama.cpp), "openai" uses `openai` (Chat Completions) instead of Claude; absent means
   * Claude. Always the active profile's backend: `provider`, `model` and `local`/`openai` mirror it.
   */
  provider?: "anthropic" | "local" | "openai";
  local?: LocalModel;
  openai?: OpenAIModel;
  /** Earlier local and OpenAI-compatible models (profiles.ts); the Claude ones are listed from MODELS. */
  profiles?: StoredProfile[];
  /**
   * The coding CLIs set up (profiles.ts lists them with the others). While one is the active profile, `provider` and
   * its blocks keep the last API model's settings (they aren't used) and no API key is needed to start.
   */
  cliProfiles?: CliProfile[];
  /** Whether each Claude model (by profile name, claude-sonnet…) is offered the cheat tools; the other profiles hold their own. */
  profileCheats?: Record<string, boolean>;
  /** The active profile's name (the settings above say the same; this keeps its name stable). */
  activeProfile?: string;
  /**
   * Empty when only a local model has been set up. This and the other credentials (`local.apiKey`, `openai.apiKey`,
   * `rcon.password`) are only in memory: they're kept in the OS credential store (credentials.ts), not in config.json
   * (an older file's are moved out on start).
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

/** An address fit for messages: no user name, password, query or fragment. */
export function redactUrl(url: string): string {
  if (!/^[a-z][\w+.-]*:\/\//i.test(url)) return url;
  try {
    const u = new URL(url);
    return `${u.protocol}//${u.host}${u.pathname === "/" ? "" : u.pathname}`;
  } catch {
    return url.replace(/\/\/[^/]*@/, "//").replace(/[?#].*$/, "");
  }
}

/** Why a server address can't be used (credentials or a query in it), or null. */
export function urlProblem(url: string): string | null {
  let u: URL;
  try {
    u = new URL(url);
  } catch {
    return "that isn't a valid address (it starts with http:// or https://)";
  }
  if (!/^https?:$/.test(u.protocol)) return "the address must start with http:// or https://";
  if (u.username || u.password) return "the address has a user name or password in it; give the key on its own when asked";
  if (u.search || u.hash) return "the address has a ? or # part in it; leave that out (keys are asked for separately)";
  return null;
}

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

/** The endpoint a slot's variable is used for without being confirmed in setup. */
export function defaultEndpoint(slot: Slot): string {
  return slot === "anthropic" ? ANTHROPIC_ENDPOINT
    : slot === "local" ? LOCAL_DEFAULTS.url.replace(/\/+$/, "")
    : slot === "openai" ? OPENAI_DEFAULTS.url.replace(/\/+$/, "")
    : "127.0.0.1:27015";
}

/** The coding CLI profile that's the active one, if any. */
export const cliActive = (config: Partial<Config>): CliProfile | undefined =>
  config.activeProfile === undefined ? undefined : config.cliProfiles?.find((p) => p.name === config.activeProfile);

/** The slot the active backend's key is in. */
export const activeSlot = (config: Partial<Config>): Slot =>
  config.provider === "local" ? "local" : config.provider === "openai" ? "openai" : "anthropic";

/** config.json's contents: everything but the credentials, except `plain` (ones not stored anywhere else yet). */
function sanitized(config: Config, plain: Partial<Record<Slot, string>> = {}): unknown {
  const copy = structuredClone(config) as Config;
  for (const slot of SLOTS) setSecret(copy, slot, plain[slot]);
  const out = copy as Partial<Config>;
  if (!plain.anthropic) delete out.apiKey;
  if (!plain.local) delete out.local?.apiKey;
  if (!plain.openai) delete out.openai?.apiKey;
  if (!plain.rcon && out.rcon) delete (out.rcon as Partial<Config["rcon"]>).password;
  // Only the known fields of each profile (never a key or anything else put there in memory).
  if (out.profiles) {
    const problems = profileProblems(out.profiles);
    if (problems.length) throw new Error(problems.join("; "));
    out.profiles = out.profiles.map((p) => cleanProfile(p)!);
    if (!out.profiles.length) delete out.profiles;
  }
  if (out.cliProfiles) {
    const problems = cliProblems(out.cliProfiles, (out.profiles ?? []).map((p) => p.name));
    if (problems.length) throw new Error(problems.join("; "));
    if (!out.cliProfiles.length) delete out.cliProfiles;
  }
  return out;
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

/** Saving the settings failed; the old settings and credentials were left as they were. */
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
  syncDir?: (dir: string) => void;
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
    syncDir: options.syncDir,
    platform: options.platform,
  });
}

const message = (error: unknown) => (error instanceof Error ? error.message : String(error));

type Found = { value?: string; /** The settings expect a key here and none could be read: why. */ missing?: string };

async function resolveSlot(creds: Credentials, config: Config, slot: Slot, options: ConfigOptions, warn: (line: string) => void): Promise<Found> {
  const endpoint = endpointOf(config, slot);
  if (!endpoint) return {};
  const binding = config.credentials?.[slot];
  if (!binding) {
    const env = creds.fromEnv(slot);
    if (!env || endpoint === defaultEndpoint(slot)) return { value: env };
    warn(`${ENV_VARS[slot]} is set but isn't used for ${redactUrl(endpoint)} until you confirm it in --setup.`);
    return {};
  }
  if (binding.source === "none") return {};
  if (binding.endpoint !== endpoint)
    return {
      missing: `it was set up for ${redactUrl(binding.endpoint)}, and the address is now ${redactUrl(endpoint)}; run --setup to give one for the new address`,
    };
  if (binding.source === "env") return creds.fromEnv(slot) ? { value: creds.fromEnv(slot) } : { missing: `${ENV_VARS[slot]} isn't set` };
  const name = credentialName(config.appId, slot, endpoint, binding.id);
  const found = await creds.resolve(name, slot, { env: Boolean(binding.envAllowed) || endpoint === defaultEndpoint(slot) });
  if (found.conflict) return { missing: `the credential store and ${creds.file} hold different ones; run --setup to choose one` };
  if (!found.value) return { missing: found.storeError ?? found.fileError ?? `not in the credential store, ${ENV_VARS[slot]} or ${creds.file}` };
  if (found.from === "file") {
    // Same name, same value: safe to write even if an earlier attempt half-landed.
    if (!options.readOnly && !found.storeError && (await creds.put(name, found.value)).result === "stored") {
      try {
        creds.dropFile(name);
      } catch {}
      return { value: found.value };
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
 * Makes sure the active backend's key and the RCON password are there before the app starts (after setup, which
 * reads leniently). Throws CredentialError when one the settings expect can't be read, or a required one is missing.
 */
export async function ensureUsable(config: Config, options: ConfigOptions = {}) {
  const creds = credentials(options);
  const warn = options.warn ?? ((line: string) => console.warn(line));
  for (const slot of (cliActive(config) ? ["rcon"] : [activeSlot(config), "rcon"]) as Slot[]) {
    if (secretOf(config, slot)) continue;
    const found = await resolveSlot(creds, config, slot, options, warn);
    if (found.missing) throw new CredentialError(slot, found.missing);
    if (found.value) setSecret(config, slot, found.value);
    else if (slot === "anthropic" || slot === "rcon") throw new CredentialError(slot, "none was given");
  }
}

/**
 * Moves credentials an older config.json holds in plaintext: every one of them (inactive backends' too) put in the
 * OS store under a fresh generation and read back, else (not on Windows, where the file isn't owner-only) the private
 * credentials.json; then config.json rewritten without them, last. Anything that can't be mapped, a mismatch or a
 * failed write removes what was written and leaves config.json as it was; the next start tries again.
 */
async function migrate(creds: Credentials, config: Config, options: ConfigOptions, warn: (line: string) => void) {
  const legacy = SLOTS.filter((slot) => secretOf(config, slot));
  if (!legacy.length) return;
  const written: string[] = [];
  const keep = async (why: string) => {
    for (const name of written) await creds.remove(name);
    warn(`${why} config.json was left as it was (its credentials still in it); this is tried again at the next start.`);
  };
  const problems = profileProblems(config.profiles);
  if (problems.length) return keep(`config.json has ${problems.join("; ")}.`);
  const unmapped = legacy.filter((slot) => !endpointOf(config, slot));
  if (unmapped.length) return keep(`The address the ${unmapped.map((s) => LABELS[s]).join(" and ")} is for can't be read.`);
  const bindings = { ...config.credentials };
  const windows = (options.platform ?? process.platform) === "win32";
  for (const slot of legacy) {
    const endpoint = endpointOf(config, slot)!;
    const value = secretOf(config, slot)!;
    const id = newGeneration();
    const name = credentialName(config.appId, slot, endpoint, id);
    const put = await creds.put(name, value);
    // Never undo a name this run didn't create (a write that failed may still have landed: undone too).
    if (!(put.result === "stored" && put.existed) && put.result !== "conflict") written.push(name);
    if (put.result === "mismatch" || put.result === "conflict")
      return keep(`The OS credential store gave back a different ${LABELS[slot]} than it was given.`);
    if (put.result === "unavailable") {
      if (windows) return keep(`The OS credential store isn't available (${put.error}).`);
      try {
        const filed = creds.putFile(name, value);
        if (filed === "conflict") return keep(`${creds.file} already has another value under the same name.`);
        // Already in the file before this run: not this run's to undo.
        if (filed === "existed" && written.includes(name)) written.splice(written.indexOf(name), 1);
      } catch (error) {
        return keep(`Couldn't keep the ${LABELS[slot]} in ${creds.file} (${message(error)}).`);
      }
      warn(
        `The OS credential store isn't available (${put.error}): the ${LABELS[slot]} moves from config.json to ` +
          `${creds.file} (only your user can read it; not encrypted). It moves to the store at a later start once that works.`,
      );
    }
    bindings[slot] = { endpoint, source: "saved", id };
  }
  try {
    writePrivate(file(), JSON.stringify(sanitized({ ...config, credentials: bindings }), null, 2), options);
  } catch (error) {
    if (!(error instanceof WriteError && error.renamed)) return keep(`Couldn't rewrite config.json without its credentials (${message(error)}).`);
    warn(`config.json was rewritten without its credentials, but it couldn't be confirmed on disk (${message(error)}).`);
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
  const wanted = options.slots ?? (cliActive(config) ? ["rcon"] : [activeSlot(config), "rcon"]);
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
  normalize(config, warn);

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
  if (cliActive(config)) {
    for (const slot of wanted) required(slot);
    return config;
  }
  if (provider === "anthropic" ? wanted.includes("anthropic") && !required("anthropic") : !(provider === "local" ? config.local : config.openai)?.model) return null;
  // A keyed endpoint is never quietly used without its key.
  for (const slot of wanted) required(slot);
  return config;
}

/** Longest profile name (profiles.ts generates names within it). */
export const PROFILE_NAME_MAX = 64;
const PROFILE_NAME = /^[a-z0-9][a-z0-9._-]*$/;

/** A profile's key binding with only its fields, or why it can't be used: it must be well formed and for `url` itself. */
function checkBinding(value: unknown, url: string): { binding: Binding } | { problem: string } {
  if (!value || typeof value !== "object") return { problem: "its key binding isn't valid" };
  const b = value as Record<string, unknown>;
  if (b.source !== "saved" && b.source !== "env" && b.source !== "none") return { problem: "its key binding isn't valid" };
  if (typeof b.endpoint !== "string" || urlProblem(b.endpoint)) return { problem: "its key binding's address can't be used" };
  if (b.endpoint.replace(/\/+$/, "") !== url) return { problem: "its key binding is for another address" };
  if (b.id !== undefined && (typeof b.id !== "string" || !b.id)) return { problem: "its key binding isn't valid" };
  if (b.envAllowed !== undefined && b.envAllowed !== true) return { problem: "its key binding isn't valid" };
  const binding: Binding = { endpoint: url, source: b.source };
  if (typeof b.id === "string") binding.id = b.id;
  if (b.envAllowed === true) binding.envAllowed = true;
  return { binding };
}

/**
 * A stored profile with only its known fields, or why it can't be used: a name that isn't a plain lowercase id of at
 * most 64 characters (or is a Claude model's), another backend, an address urlProblem rejects (user info, a query,
 * not http), no model, or a declared key binding that isn't valid or isn't for its address (never read as keyless).
 */
export function checkProfile(value: unknown): { profile: StoredProfile } | { problem: string } {
  if (!value || typeof value !== "object") return { problem: "it isn't a profile" };
  const p = value as Record<string, unknown>;
  if (typeof p.name !== "string" || p.name.length > PROFILE_NAME_MAX || !PROFILE_NAME.test(p.name) || p.name.startsWith("claude-"))
    return { problem: `its name isn't a lowercase name of at most ${PROFILE_NAME_MAX} letters, digits, ".", "_" or "-" (and not claude-…)` };
  if (p.backend !== "local" && p.backend !== "openai") return { problem: 'its backend isn\'t "local" or "openai"' };
  if (typeof p.url !== "string" || urlProblem(p.url)) return { problem: "its address can't be used" };
  if (typeof p.model !== "string" || !p.model.trim() || p.model.length > 200) return { problem: "it has no model name" };
  const defaults = p.backend === "local" ? LOCAL_DEFAULTS : OPENAI_DEFAULTS;
  const url = p.url.replace(/\/+$/, "");
  const profile: StoredProfile = {
    name: p.name,
    backend: p.backend,
    url,
    model: p.model,
    context: Number.isInteger(p.context) && (p.context as number) > 0 ? (p.context as number) : defaults.context,
    think: typeof p.think === "boolean" ? p.think : defaults.think,
  };
  if (typeof p.cheats === "boolean") profile.cheats = p.cheats;
  if (p.backend === "openai" && isEffort(p.effort)) profile.effort = p.effort;
  if (p.credential !== undefined) {
    const checked = checkBinding(p.credential, url);
    if ("problem" in checked) return checked;
    profile.credential = checked.binding;
  }
  return { profile };
}

/** A coding CLI profile with only its known fields, or why it can't be used. */
export function checkCliProfile(value: unknown): { profile: CliProfile } | { problem: string } {
  if (!value || typeof value !== "object") return { problem: "it isn't a profile" };
  const p = value as Record<string, unknown>;
  if (typeof p.name !== "string" || p.name.length > PROFILE_NAME_MAX || !PROFILE_NAME.test(p.name) || p.name.startsWith("claude-") && Object.keys(MODELS).includes(p.name.slice(7)))
    return { problem: `its name isn't a lowercase name of at most ${PROFILE_NAME_MAX} letters, digits, ".", "_" or "-" (and not a Claude model's)` };
  if (!CLI_KINDS.includes(p.backend as CliKind)) return { problem: `its backend isn't one of ${CLI_KINDS.join(", ")}` };
  if (p.model !== undefined && (typeof p.model !== "string" || !p.model.trim() || p.model.length > 200 || /[\s]/.test(p.model.trim()) )) return { problem: "its model isn't a model name" };
  if (p.allowManagedPolicy !== undefined && p.allowManagedPolicy !== true) return { problem: "its allowManagedPolicy isn't true" };
  const profile: CliProfile = { name: p.name, backend: p.backend as CliKind };
  if (typeof p.model === "string") profile.model = p.model.trim();
  if (p.opencodeLocal !== undefined) {
    const local = p.opencodeLocal as { url?: unknown } | null;
    if (p.backend !== "opencode") return { problem: "only OpenCode can use a local server" };
    if (!local || typeof local.url !== "string" || urlProblem(local.url)) return { problem: "its local server's address can't be used" };
    if (!profile.model || !/^local\/[\w.:+-]{1,100}$/.test(profile.model)) return { problem: 'its model must be "local/<model name>" for a local server' };
    profile.opencodeLocal = { url: local.url.replace(/\/+$/, "") };
  }
  if (p.allowManagedPolicy === true) profile.allowManagedPolicy = true;
  if (p.cheats !== undefined) {
    if (typeof p.cheats !== "boolean") return { problem: "its cheats isn't true or false" };
    profile.cheats = p.cheats;
  }
  if (p.effort !== undefined) {
    if (!isEffort(p.effort)) return { problem: "its effort isn't low, medium or high" };
    profile.effort = p.effort;
  }
  return { profile };
}

/** What's wrong with a settings file's coding CLI profiles, one line each, duplicates and names shared with other profiles included. */
export function cliProblems(list: unknown, others: readonly string[] = []): string[] {
  if (list === undefined) return [];
  if (!Array.isArray(list)) return ['"cliProfiles" isn\'t a list'];
  const names = new Set<string>(others);
  return list.flatMap((p, i) => {
    const checked = checkCliProfile(p);
    const raw = (p as { name?: unknown } | null)?.name;
    const label = typeof raw === "string" && raw.length <= PROFILE_NAME_MAX && PROFILE_NAME.test(raw) ? `"${raw}"` : `number ${i + 1}`;
    if ("problem" in checked) return [`coding CLI profile ${label}: ${checked.problem}`];
    if (names.has(checked.profile.name)) return [`coding CLI profile ${label}: another profile has the same name`];
    names.add(checked.profile.name);
    return [];
  });
}

/** A stored profile with only its known fields, or null (checkProfile says why). */
export function cleanProfile(value: unknown): StoredProfile | null {
  const checked = checkProfile(value);
  return "profile" in checked ? checked.profile : null;
}

/** What's wrong with a settings file's profiles, one line each (no addresses or values), duplicates included. */
export function profileProblems(list: unknown): string[] {
  if (list === undefined) return [];
  if (!Array.isArray(list)) return ['"profiles" isn\'t a list'];
  const names = new Set<string>();
  return list.flatMap((p, i) => {
    const checked = checkProfile(p);
    const raw = (p as { name?: unknown } | null)?.name;
    const label = typeof raw === "string" && raw.length <= PROFILE_NAME_MAX && PROFILE_NAME.test(raw) ? `"${raw}"` : `number ${i + 1}`;
    if ("problem" in checked) return [`model profile ${label}: ${checked.problem}`];
    if (names.has(checked.profile.name)) return [`model profile ${label}: another one has the same name`];
    names.add(checked.profile.name);
    return [];
  });
}

function normalize(config: Config, warn: (line: string) => void) {
  if (config.local) config.local = { ...LOCAL_DEFAULTS, ...config.local };
  if (config.openai) config.openai = { ...OPENAI_DEFAULTS, ...config.openai };
  if (!(config.model in MODELS)) config.model = DEFAULT_MODEL;
  config.effort ??= "medium";
  if (!(config.humor !== undefined && config.humor in HUMOR_LABELS)) config.humor = DEFAULT_HUMOR;
  config.apiKey ??= "";
  if (config.profileCheats !== undefined) {
    const known = new Set(Object.keys(MODELS).map((k) => `claude-${k}`));
    const clean = Object.fromEntries(Object.entries(config.profileCheats && typeof config.profileCheats === "object" ? config.profileCheats : {}).filter(([k, v]) => known.has(k) && typeof v === "boolean"));
    if (Object.keys(clean).length) config.profileCheats = clean;
    else delete config.profileCheats;
  }
  // Hand-edited profiles: only well-formed ones (a usable address, known fields), first of each name. The rest are
  // left out of this run with a warning; config.json keeps them (saveConfig refuses to drop them).
  for (const problem of profileProblems(config.profiles))
    warn(`${problem}. It's left out until config.json is fixed; settings can't be saved until then.`);
  const names = new Set<string>();
  const profiles = (Array.isArray(config.profiles) ? config.profiles : []).flatMap((p) => {
    const clean = cleanProfile(p);
    if (!clean || names.has(clean.name)) return [];
    names.add(clean.name);
    return [clean];
  });
  if (profiles.length) config.profiles = profiles;
  else delete config.profiles;
  for (const problem of cliProblems(config.cliProfiles, [...names]))
    warn(`${problem}. It's left out until config.json is fixed; settings can't be saved until then.`);
  const cliNames = new Set<string>(names);
  const clis = (Array.isArray(config.cliProfiles) ? config.cliProfiles : []).flatMap((p) => {
    const checked = checkCliProfile(p);
    if (!("profile" in checked) || cliNames.has(checked.profile.name)) return [];
    cliNames.add(checked.profile.name);
    return [checked.profile];
  });
  if (clis.length) config.cliProfiles = clis;
  else delete config.cliProfiles;
}

/** What setup decided for a credential: a new value to save, the slot's variable only (never stored), or none. */
export type Change = { value: string } | { env: true } | { remove: true };

export type SaveOptions = ConfigOptions & {
  /** The settings before this save: their credentials are removed only after the new ones are committed. */
  previous?: Config | null;
  /** Per slot; a slot not listed keeps its binding (and a plaintext credential not moved yet stays as it is). */
  changes?: Partial<Record<Slot, Change>>;
  /** For tests: the generation ids new credentials get. */
  generation?: () => string;
  /**
   * Asked when the OS store can't take a credential: keep it in the private credentials.json instead? Declining
   * fails the save.
   */
  allowFallback?: (slot: Slot) => boolean;
};

/**
 * Saves the settings as one change: each new credential is written under a fresh generation and read back (the OS
 * store, else the fallback file by consent), then config.json switches to them, and only after that are the
 * replaced generations removed. Any failure before config.json is in place removes the new generations and throws
 * SaveError: the old settings and credentials are untouched. A slot without a change keeps its binding, and a
 * plaintext credential still in config.json (not moved yet) stays there as it is.
 */
export async function saveConfig(config: Config, options: SaveOptions = {}) {
  const warn = options.warn ?? ((line: string) => console.warn(line));
  const creds = credentials(options);
  const previous = options.previous;
  const bindings: Partial<Record<Slot, Binding>> = { ...config.credentials };
  const staged: string[] = [];
  const replaced: string[] = [];
  const fail = async (why: string): Promise<never> => {
    const problems: string[] = [];
    for (const name of staged) {
      const problem = await creds.remove(name);
      if (problem) problems.push(problem);
    }
    throw new SaveError(
      `Settings not saved: ${why}. The old settings and credentials are unchanged.` +
        (problems.length ? ` An unused copy of a new credential may be left in the credential store (${problems.join("; ")}).` : ""),
    );
  };

  // Plaintext credentials still in config.json and not changed now: not stored anywhere else, so they stay.
  const plain: Partial<Record<Slot, string>> = {};
  let onDisk: Partial<Config> | null = null;
  try {
    onDisk = JSON.parse(readFileSync(file(false), "utf8"));
  } catch (error) {
    // Only a missing file is "no settings yet": anything else could hide credentials this save would lose.
    if ((error as NodeJS.ErrnoException).code !== "ENOENT")
      await fail(`the current config.json can't be read (${error instanceof SyntaxError ? "it isn't valid JSON" : ((error as NodeJS.ErrnoException).code ?? "error")})`);
  }
  if (onDisk !== null && (typeof onDisk !== "object" || Array.isArray(onDisk))) await fail("the current config.json isn't a settings file");
  // Never drop a profile silently: one config.json has that can't be used stays until it's fixed by hand, and the
  // new settings' own must all be valid.
  const kept = profileProblems(onDisk?.profiles);
  if (kept.length) await fail(`config.json has ${kept.join("; ")}; fix or remove it by hand first, so it isn't lost`);
  const own = profileProblems(config.profiles);
  if (own.length) await fail(own.join("; "));
  const keptCli = cliProblems(onDisk?.cliProfiles);
  if (keptCli.length) await fail(`config.json has ${keptCli.join("; ")}; fix or remove it by hand first, so it isn't lost`);
  const ownCli = cliProblems(config.cliProfiles, (config.profiles ?? []).map((p) => p.name));
  if (ownCli.length) await fail(ownCli.join("; "));
  // A key still only in config.json (its move to the credential store failed) is lost if its block moves to another
  // address: refused until it has been moved, so switching models or setup never drops it.
  for (const slot of ["local", "openai"] as const) {
    const old = onDisk ? endpointOf(onDisk, slot) : null;
    if (onDisk && secretOf(onDisk, slot) && old !== endpointOf(config, slot))
      await fail(
        `the ${LABELS[slot]} for ${redactUrl(old ?? "?")} is still only in config.json (it couldn't be moved to the credential store yet), ` +
          `and this would drop it; start the app once with the credential store available so it's moved, then try again`,
      );
  }
  if (onDisk)
    for (const slot of SLOTS) {
      const value = secretOf(onDisk, slot);
      if (value && !options.changes?.[slot] && endpointOf(onDisk, slot) === endpointOf(config, slot)) plain[slot] = value;
    }

  for (const slot of SLOTS) {
    const change = options.changes?.[slot];
    if (!change) continue;
    const endpoint = endpointOf(config, slot);
    const old = previous?.credentials?.[slot];
    if (old?.source === "saved" && previous?.appId) replaced.push(credentialName(previous.appId, slot, old.endpoint, old.id));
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
    const id = (options.generation ?? newGeneration)();
    const name = credentialName(config.appId, slot, endpoint, id);
    const put = await creds.put(name, change.value);
    // Removed again on failure (a write that timed out may have landed), unless the name was there before this save.
    if (!(put.result === "stored" && put.existed) && put.result !== "conflict") staged.push(name);
    if (put.result === "conflict") await fail(`the credential store already has another value under the new ${LABELS[slot]}'s name`);
    if (put.result === "mismatch") await fail(`the OS credential store gave back a different ${LABELS[slot]} than it was given`);
    if (put.result === "unavailable") {
      if (!options.allowFallback?.(slot))
        await fail(`the OS credential store couldn't take the ${LABELS[slot]} (${put.error}); set ${ENV_VARS[slot]} instead, or allow the private file`);
      try {
        const filed = creds.putFile(name, change.value);
        if (filed === "conflict") await fail(`${creds.file} already has another value under the same name`);
        // Already in the file before this save: not this save's to remove.
        if (filed === "existed" && staged.includes(name)) staged.splice(staged.indexOf(name), 1);
      } catch (error) {
        if (error instanceof SaveError) throw error;
        await fail(`the ${LABELS[slot]} couldn't be written to ${creds.file} (${message(error)})`);
      }
      warn(
        `The OS credential store couldn't take the ${LABELS[slot]} (${put.error}): saved in ${creds.file} ` +
          ((options.platform ?? process.platform) === "win32" ? "(not encrypted, and not limited to your user on Windows)." : "(only your user can read it; not encrypted)."),
      );
    }
    // The variable may stand in only where the owner allowed it: the default endpoint, or this endpoint's earlier
    // confirmation (never one given for another address).
    const allowed = endpoint === defaultEndpoint(slot) || (old?.endpoint === endpoint && (old.source === "env" || old.envAllowed === true));
    bindings[slot] = allowed ? { endpoint, source: "saved", id, envAllowed: true } : { endpoint, source: "saved", id };
  }

  const next = { ...config, credentials: Object.keys(bindings).length ? bindings : undefined };
  try {
    writePrivate(file(), JSON.stringify(sanitized(next, plain), null, 2), options);
  } catch (error) {
    if (!(error instanceof WriteError && error.renamed)) await fail(`config.json couldn't be written (${message(error)})`);
    // In place but maybe not durable: keep the old generations too, so either file finds its credentials.
    config.credentials = next.credentials;
    warn(`Settings saved, but config.json couldn't be confirmed on disk (${message(error)}); the previous credentials are kept too.`);
    return;
  }
  config.credentials = next.credentials;

  // Committed: now the replaced generations can go (never one the new settings or a kept profile still use).
  const inUse = new Set(
    SLOTS.map((slot) => {
      const b = next.credentials?.[slot];
      return b?.source === "saved" ? credentialName(config.appId, slot, b.endpoint, b.id) : "";
    }),
  );
  for (const p of next.profiles ?? [])
    if (p.credential?.source === "saved") inUse.add(credentialName(config.appId, p.backend, p.credential.endpoint, p.credential.id));
  for (const name of replaced) {
    if (inUse.has(name)) continue;
    const problem = await creds.remove(name);
    if (problem) warn(`Couldn't remove an old credential (${problem}).`);
  }
}

export function configPath() {
  return file(false);
}
