// The models the owner can switch between (`model <name>` in the terminal; the game's picker later): every Claude
// model when there's a Claude key, and every local or OpenAI-compatible model set up so far. The active one is
// mirrored in config.json's `provider`, `model` and `local`/`openai` (so loading, setup and the credential checks
// read it as before) and named in `activeProfile`. Keys stay with the credentials module, bound to their endpoint, and
// are read only when a profile is about to be used.
import Anthropic from "@anthropic-ai/sdk";
import type { MessagesAPI } from "./agent";
import {
  ANTHROPIC_ENDPOINT,
  CredentialError,
  cliActive,
  endpointOf,
  LOCAL_DEFAULTS,
  MODELS,
  OPENAI_DEFAULTS,
  PROFILE_NAME_MAX,
  resolveCredential,
  saveConfig,
  secretOf,
  type Binding,
  type CliProfile,
  type Config,
  type ConfigOptions,
  type LocalModel,
  type ModelKey,
  type StoredProfile,
} from "./config";
import { CLI_LABELS, childEnv } from "./cli/backends";
import { CliDriver, cliRoot, opencodeLogin } from "./cli/driver";
import { opencodeLoggedIn, resolveCli } from "./cli/resolve";
import { ENV_VARS } from "./credentials";
import { chmodSync, existsSync, mkdirSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname } from "node:path";
import { openAIMessages } from "./openai";
import { choices, publicChoice, NO_DETECTION, type Choice, type Detection, type PublicChoice } from "./detect";

export type Profile =
  | { name: string; label: string; backend: "anthropic"; model: ModelKey; cheats?: boolean }
  | (StoredProfile & { label: string })
  | (CliProfile & { label: string });

/** A coding CLI profile (Claude Code, Codex, OpenCode): no address, no key. */
export const isCli = (p: Profile): p is CliProfile & { label: string } => p.backend === "claude-code" || p.backend === "codex" || p.backend === "opencode";

/** What the game and other players may see of a profile: never its address or key. */
export type PublicProfile = { name: string; label: string };

export const publicProfile = (p: Profile): PublicProfile => ({ name: p.name, label: p.label });

export const trimUrl = (url: string) => url.replace(/\/+$/, "");

export const slug = (text: string) =>
  text
    .toLowerCase()
    .replace(/[^a-z0-9._-]+/g, "-")
    .replace(/^[-._]+|[-._]+$/g, "")
    .replace(/-{2,}/g, "-") || "model";

/**
 * A model id safe to show: a path or URL-like id (a file on a server, "host:port", an address) never shows its host,
 * path or query, only the last part of it, in plain characters; an id that is only an address shows as "model".
 */
export function modelAlias(model: string): string {
  const noHost = model.trim().replace(/^[a-z][\w+.-]*:\/\/[^/?#]*/i, "");
  const last = noHost.replace(/[?#].*$/, "").split(/[/\\]/).filter(Boolean).at(-1) ?? "";
  const plain = last.replace(/^.*@/, "").replace(/[^\w.:+-]+/g, "-").replace(/^[-.:]+|[-.:]+$/g, "").slice(0, 60);
  const addressLike =
    /:\d+$/.test(plain) || /^\d{1,3}(\.\d{1,3}){3}$/.test(plain) || /^([a-z0-9-]+\.){2,}[a-z]{2,}$/i.test(plain) || /^[a-z][\w+.-]*:$/i.test(plain);
  return !plain || addressLike ? "model" : plain;
}

/**
 * A model id as the game and the profile names may show it: a plain id (letters, digits, ". _ : + -", "/" between a provider
 * and a model) as it is, else (a URL, host, a token-like run) an opaque key and label made from its hash; the raw id stays in
 * the app and is only ever passed to the program or server it came from.
 */
/** Whether an id holds something shaped like a key or token (a known prefix, or a long unbroken run). */
export const tokenLike = (id: string) =>
  /(^|[^A-Za-z0-9])(sk|pk|rk|ghp|gho|xox[a-z]|AKIA|eyJ)[-_A-Za-z0-9]{12,}/.test(id) || /[A-Za-z0-9+_=-]{40,}/.test(id);

export function safeModel(id: string): { key: string; label: string; raw: boolean } {
  const plain =
    /^[A-Za-z0-9][A-Za-z0-9._:+\/-]{0,63}$/.test(id) &&
    !/:\/\/|\.\./.test(id) &&
    !tokenLike(id) &&
    modelAlias(id) !== "model";
  if (plain) return { key: id, label: id.includes("/") ? modelAlias(id) : id, raw: false };
  const hash = new Bun.CryptoHasher("sha256").update(id).digest("hex");
  return { key: `m-${hash.slice(0, 8)}`, label: `model ${hash.slice(0, 6)}`, raw: true };
}

export const cliLabel = (p: CliProfile) => `${CLI_LABELS[p.backend]}${p.model ? ` (${safeModel(p.model).label})` : ""} (coding CLI)`;

export const labelOf = (p: Omit<StoredProfile, "name">) => `${tokenLike(p.model) ? safeModel(p.model).label : modelAlias(p.model)} (${p.backend === "local" ? "local" : "OpenAI-compatible API"})`;

/** Same backend, address and model: the same profile. */
const sameModel = (a: Pick<StoredProfile, "backend" | "url" | "model">, b: Pick<StoredProfile, "backend" | "url" | "model">) =>
  a.backend === b.backend && trimUrl(a.url) === trimUrl(b.url) && a.model === b.model;

/** The local or OpenAI-compatible block in use as a profile's fields (no name yet). */
function legacyBlock(config: Config, backend: "local" | "openai"): Omit<StoredProfile, "name"> | null {
  const block = config[backend];
  if (!block?.model) return null;
  const defaults = backend === "local" ? LOCAL_DEFAULTS : OPENAI_DEFAULTS;
  const entry: Omit<StoredProfile, "name"> = {
    backend,
    url: trimUrl(block.url ?? defaults.url),
    model: block.model,
    context: block.context ?? defaults.context,
    think: block.think ?? defaults.think,
  };
  if (block.cheats !== undefined) entry.cheats = block.cheats;
  if (backend === "openai" && block.effort) entry.effort = block.effort;
  return entry;
}

/** `base`, or `base-2`, `base-3`…, cut so that every candidate fits PROFILE_NAME_MAX (checkProfile would refuse it). */
export function uniqueName(base: string, taken: Set<string>): string {
  let name = base.slice(0, PROFILE_NAME_MAX);
  for (let i = 2; taken.has(name); i++) {
    const suffix = `-${i}`;
    name = `${base.slice(0, PROFILE_NAME_MAX - suffix.length)}${suffix}`;
  }
  taken.add(name);
  return name;
}

const claudeName = (key: ModelKey) => `claude-${key}`;

/**
 * Adds the local and OpenAI-compatible blocks in use to `config.profiles` when they aren't there yet (named once, so the
 * name stays), and refreshes a listed one's settings from them (the active settings win). Returns the stored profiles.
 */
export function materialize(config: Config): StoredProfile[] {
  const stored = (config.profiles ??= []);
  const taken = new Set<string>([...Object.keys(MODELS).map((k) => claudeName(k as ModelKey)), ...stored.map((p) => p.name), ...(config.cliProfiles ?? []).map((p) => p.name)]);
  for (const backend of ["local", "openai"] as const) {
    const block = legacyBlock(config, backend);
    if (!block) continue;
    const existing = stored.find((p) => sameModel(p, block));
    if (existing) {
      existing.context = block.context;
      existing.think = block.think;
      if (block.cheats === undefined) delete existing.cheats;
      else existing.cheats = block.cheats;
      if (block.effort === undefined) delete existing.effort;
      else existing.effort = block.effort;
    } else stored.push({ name: uniqueName(`${backend}-${slug(modelAlias(block.model))}`, taken), ...block });
  }
  if (!stored.length) delete config.profiles;
  return stored;
}

/** Whether a Claude key is there to use: in memory, bound in the settings, or its variable (default endpoint). */
function claudeKeyed(config: Config, env: Record<string, string | undefined>): boolean {
  if (secretOf(config, "anthropic")) return true;
  const binding = config.credentials?.anthropic;
  if (binding) return binding.source !== "none" && binding.endpoint === ANTHROPIC_ENDPOINT;
  return Boolean(env[ENV_VARS.anthropic]);
}

/**
 * Every profile, in a stable order: the Claude models (only with a Claude key, or the active one), then the stored and
 * in-use local and OpenAI-compatible models. Doesn't change `config` and reads no key.
 */
export function listProfiles(config: Config, env: Record<string, string | undefined> = process.env): Profile[] {
  const copy: Config = { ...config, profiles: config.profiles?.map((p) => ({ ...p })) };
  const stored = materialize(copy);
  const claude: Profile[] = (Object.keys(MODELS) as ModelKey[])
    .filter((key) => claudeKeyed(config, env) || (isClaude(config) && config.model === key))
    .map((key) => ({
      name: claudeName(key),
      label: MODELS[key].label.replace(/ \(.*\)$/, ""),
      backend: "anthropic",
      model: key,
      ...(config.profileCheats?.[claudeName(key)] !== undefined ? { cheats: config.profileCheats[claudeName(key)] } : {}),
    }));
  return [...claude, ...stored.map((p) => ({ ...p, label: labelOf(p) })), ...(config.cliProfiles ?? []).map((p) => ({ ...p, label: cliLabel(p) }))];
}

const isClaude = (config: Config) => config.provider !== "local" && config.provider !== "openai" && !cliActive(config);

/** The active profile's name, from the settings in use. */
export function activeName(config: Config): string {
  const cli = cliActive(config);
  if (cli) return cli.name;
  if (isClaude(config)) return claudeName(config.model);
  const block = legacyBlock(config, config.provider as "local" | "openai");
  const copy: Config = { ...config, profiles: config.profiles?.map((p) => ({ ...p })) };
  return materialize(copy).find((p) => block && sameModel(p, block))?.name ?? "";
}

/** The key binding a stored profile uses: its endpoint's binding in the settings when that's the endpoint in use, else its own. */
function bindingOf(config: Config, p: StoredProfile): Binding | undefined {
  return trimUrl(p.url) === endpointOf(config, p.backend) ? config.credentials?.[p.backend] : p.credential;
}

/** The settings with `p` as its backend's block and binding: what the credentials module resolves a key from. */
function asActive(config: Config, p: StoredProfile, apiKey?: string): Config {
  const block: LocalModel = { url: trimUrl(p.url), model: p.model, context: p.context, think: p.think, ...(p.cheats !== undefined ? { cheats: p.cheats } : {}), ...(p.effort ? { effort: p.effort } : {}) };
  if (apiKey) block.apiKey = apiKey;
  const credentials = { ...config.credentials };
  const binding = bindingOf(config, p);
  if (binding) credentials[p.backend] = binding;
  else delete credentials[p.backend];
  return { ...config, provider: p.backend, [p.backend]: block, credentials };
}

/**
 * A profile's key: the one in memory when it's the active one's, else read now from the credentials module (OS store,
 * variable, private file) under its endpoint's binding. Throws CredentialError when the settings expect one that can't
 * be read, or Claude has none. Undefined: no key (a local server without one).
 */
export async function profileKey(config: Config, p: Profile, options: ConfigOptions = {}): Promise<string | undefined> {
  // A coding CLI is on its own login (or none); only OpenCode through a local server may need that server's key, read
  // from the credential store when it's the same address the local model's key is bound to.
  if (isCli(p)) {
    if (p.backend !== "opencode" || !p.opencodeLocal) return undefined;
    const same = (a: string) => trimUrl(a).replace(/\/v1$/, "");
    const local = endpointOf(config, "local");
    if (!local || same(local) !== same(p.opencodeLocal.url)) return undefined;
    if (secretOf(config, "local")) return secretOf(config, "local");
    const found = await resolveCredential(config, "local", options);
    if (found.missing) throw new CredentialError("local", found.missing);
    return found.value;
  }
  if (p.backend === "anthropic") {
    const key = secretOf(config, "anthropic") ?? (await resolveCredential(config, "anthropic", options)).value;
    if (!key) throw new CredentialError("anthropic", "none was given");
    return key;
  }
  // The key of the endpoint in that backend's block is already in memory, active or not (a key not moved out of
  // config.json yet is only there).
  if (endpointOf(config, p.backend) === trimUrl(p.url) && secretOf(config, p.backend)) return secretOf(config, p.backend);
  const found = await resolveCredential(asActive(config, p), p.backend, options);
  if (found.missing) throw new CredentialError(p.backend, found.missing);
  return found.value;
}

/** What the agent reads of the settings for one backend. `provider` is "cli" for a coding CLI (never in config.json). */
export type AgentSettings = Pick<Config, "model" | "effort" | "humor" | "local" | "openai"> & {
  provider?: Config["provider"] | "cli";
  /** Whether this profile is offered the cheat tools (the map's setting and the owner's request decide the rest). */
  cheats?: boolean;
};

/** A profile ready to use: its client and the agent's settings for it. */
export type Backend = {
  name: string;
  label: string;
  /** Claude takes Anthropic's extensions (thinking signatures, compaction); the others get plain requests. */
  family: "claude" | "plain";
  api: MessagesAPI;
  settings: AgentSettings;
  /** A coding CLI's driver: turns run through it, not through `api`. */
  cli?: CliDriver;
  /** Something the owner should be told when this backend is activated (a coding CLI's machine-wide settings). */
  notice?: string;
};

const openCodeEnv = (login: { home: string; db: string }) => childEnv(process["env"], login.home, false, { OPENCODE_DB: login.db });

/**
 * The models OpenCode offers in its app-owned home: without a login, the ones that need none (its free models); after
 * `opencodeSignIn`, the signed-in provider's too. Empty when it can't be asked.
 */
export function opencodeModels(path: string): string[] {
  const home = opencodeIsolated();
  const ran = Bun.spawnSync([path, "models", "--standalone"], { env: home.vars, cwd: home.cwd, stdout: "pipe", stderr: "pipe", timeout: 60_000 });
  if (ran.exitCode !== 0) return [];
  return String(ran.stdout).split("\n").map((l) => l.trim()).filter((l) => /^[\w.-]+\/\S+$/.test(l));
}

/** OpenCode's app-owned home (made private) and the variables and folder to run it with: never the owner's own. */
export function opencodeIsolated(): { vars: Record<string, string>; cwd: string } {
  const login = opencodeLogin(cliRoot());
  mkdirSync(login.home, { recursive: true, mode: 0o700 });
  chmodSync(login.home, 0o700);
  chmodSync(dirname(login.home), 0o700);
  return { vars: openCodeEnv(login), cwd: tmpdir() };
}

/**
 * OpenCode's optional sign-in to a provider for this app (setup): `opencode auth login` run interactively with its own home and database
 * (never the owner's), so what it keeps is only the provider the owner signs in to here. Returns whether it worked.
 */
export function opencodeSignIn(path: string): boolean {
  const login = opencodeLogin(cliRoot());
  mkdirSync(login.home, { recursive: true, mode: 0o700 });
  chmodSync(login.home, 0o700);
  chmodSync(dirname(login.home), 0o700);
  const ran = Bun.spawnSync([path, "auth", "login", "--standalone"], { env: openCodeEnv(login), cwd: login.home, stdin: "inherit", stdout: "inherit", stderr: "inherit" });
  return ran.exitCode === 0 && opencodeSignedIn(path);
}

/** Whether OpenCode has a login in the app-owned database (made in setup). */
export function opencodeSignedIn(path: string): boolean {
  const root = cliRoot();
  const login = opencodeLogin(root);
  if (!existsSync(login.db)) return false;
  return opencodeLoggedIn(path, openCodeEnv(login), tmpdir());
}

/** For a coding CLI there's no Messages API: the agent never calls it. */
const noApi = { beta: { messages: { stream: () => { throw new Error("A coding CLI has no Messages API."); } } } } as unknown as MessagesAPI;

/**
 * The client and settings for a profile: Claude through Anthropic's API (its extensions, effort, cost; the key only
 * ever sent to api.anthropic.com), a local server through its Messages API (a dummy key when it needs none), an
 * OpenAI-compatible server through the Chat Completions translation (paid when it has a key). This is where other
 * backends plug in.
 */
export function createBackend(p: Profile, key: string | undefined, base: Pick<Config, "effort" | "humor" | "model">): Backend {
  const shared = { name: p.name, label: p.label };
  if (isCli(p)) {
    // Fail closed: the program (by its absolute path), a version the lock-down was tested with, no administrator policy
    // unless the owner allowed it, and for OpenCode a login of its own (never the owner's database).
    const found = resolveCli(p.backend, { allowManagedPolicy: p.allowManagedPolicy });
    if (p.backend === "opencode") {
      if (!p.model) throw new Error(`OpenCode needs a model, as provider/model (opencode models lists them): add "model" to its profile in config.json.`);
    }
    return {
      ...shared,
      family: "plain",
      api: noApi,
      settings: { provider: "cli", model: base.model, effort: base.effort, humor: base.humor, ...(p.cheats ? { cheats: true } : {}) },
      cli: new CliDriver(p.backend, { model: p.model, command: found.path, ...(p.effort ? { effort: p.effort } : {}), ...(p.opencodeLocal ? { local: { url: p.opencodeLocal.url, ...(key ? { key } : {}) } } : {}) }),
      ...(found.warnings.length ? { notice: found.warnings.join(" ") } : {}),
    };
  }
  if (p.backend === "anthropic") {
    if (!key) throw new CredentialError("anthropic", "none was given");
    return {
      ...shared,
      family: "claude",
      // Pinned: the key is only ever sent to Anthropic, whatever ANTHROPIC_BASE_URL says.
      api: new Anthropic({ apiKey: key, baseURL: ANTHROPIC_ENDPOINT, maxRetries: 3 }),
      settings: { provider: "anthropic", model: p.model, effort: base.effort, humor: base.humor, ...(p.cheats ? { cheats: true } : {}) },
    };
  }
  const block: LocalModel = { url: trimUrl(p.url), model: p.model, context: p.context, think: p.think, ...(p.cheats !== undefined ? { cheats: p.cheats } : {}), ...(p.effort ? { effort: p.effort } : {}) };
  if (key) block.apiKey = key;
  return {
    ...shared,
    family: "plain",
    api:
      p.backend === "openai"
        ? openAIMessages(block.url, key, undefined, p.effort)
        : new Anthropic({ apiKey: key || "ollama", baseURL: block.url, maxRetries: 1, timeout: 10 * 60 * 1000 }),
    settings: { provider: p.backend, model: base.model, effort: base.effort, humor: base.humor, [p.backend]: block },
  };
}

/**
 * Makes `p` the active profile in `config` (in memory): its backend's block and binding become the ones in use, and
 * the block it replaces stays a profile with its own binding.
 */
export function activate(config: Config, p: Profile, key: string | undefined) {
  config.activeProfile = p.name;
  // A coding CLI is only named: the API settings stay as they were, for switching back.
  if (isCli(p)) {
    // A detected model chosen for the first time becomes a saved profile (no key: a coding CLI is on its own login).
    const saved = (config.cliProfiles ??= []);
    if (!saved.some((s) => s.name === p.name)) {
      const { label: _label, ...rest } = p;
      saved.push(rest);
    }
    return;
  }
  if (p.backend === "anthropic") {
    config.provider = "anthropic";
    config.model = p.model;
    if (key) config.apiKey = key;
    return;
  }
  const stored = materialize(config);
  // Every profile on the endpoint in use keeps that endpoint's binding as its own (it stops being the one in use).
  const current = endpointOf(config, p.backend);
  const binding = config.credentials?.[p.backend];
  for (const s of stored) if (s.backend === p.backend && trimUrl(s.url) === current && binding?.endpoint === current) s.credential = binding;
  const target = stored.find((s) => s.name === p.name) ?? stored[stored.push({ ...p }) - 1]!;
  delete (target as Partial<Profile>).label;
  const next = asActive({ ...config, credentials: { ...config.credentials } }, { ...target, credential: target.credential }, key);
  config.provider = p.backend;
  config[p.backend] = next[p.backend];
  config.credentials = next.credentials;
  if (config.credentials && !Object.keys(config.credentials).length) delete config.credentials;
  attach(config);
}

/** Profiles on an endpoint in use follow its binding: their own copy goes (one key per endpoint). */
export function attach(config: Config) {
  for (const s of config.profiles ?? []) if (trimUrl(s.url) === endpointOf(config, s.backend)) delete s.credential;
}

/** Before setup changes an address: every profile on the endpoint in use keeps that endpoint's binding as its own. */
export function detach(config: Config) {
  materialize(config);
  for (const s of config.profiles ?? []) {
    const binding = config.credentials?.[s.backend];
    if (trimUrl(s.url) === endpointOf(config, s.backend) && binding?.endpoint === trimUrl(s.url)) s.credential = binding;
  }
}

/**
 * The profiles of the settings in use, and switching between them: `prepare` reads the key and builds the backend
 * (nothing is changed or saved), `commit` saves the choice in config.json (no secrets).
 */
export class Profiles {
  /**
   * `found` is the cached detection (detect.ts ModelCatalog): the providers and models found on this machine appear
   * beside the saved profiles, and choosing one saves it as a profile. Without it only the saved ones are listed.
   */
  constructor(
    readonly config: Config,
    private readonly options: ConfigOptions = {},
    private readonly found?: { snapshot(): Detection; maybeRefresh?(): void },
  ) {}

  /** Every model grouped by provider: the saved profiles and the detected ones not saved yet. */
  choices(): Choice[] {
    this.found?.maybeRefresh?.();
    return choices(this.config, this.options.env ?? process["env"], this.found?.snapshot() ?? NO_DETECTION);
  }

  /** What the game gets: names, labels and grouping, never an address or key. */
  publicChoices(): PublicChoice[] {
    return this.choices().map(publicChoice);
  }

  list(): Profile[] {
    const saved = listProfiles(this.config, this.options.env);
    if (!this.found) return saved;
    const names = new Set(saved.map((p) => p.name));
    return [...saved, ...this.choices().filter((c) => !names.has(c.profile.name)).map((c) => c.profile)];
  }

  get active(): string {
    return activeName(this.config);
  }

  find(name: string): Profile | undefined {
    return this.list().find((p) => p.name === name.trim());
  }

  /** The active profile's backend (at start). */
  async current(): Promise<Backend> {
    return this.prepare(this.active);
  }

  /** Reads the profile's key and builds its backend. Throws a message for the owner when it can't be used. */
  async prepare(name: string): Promise<Backend & { key?: string }> {
    const p = this.find(name);
    if (!p) throw new Error(`There's no model called "${name}". Choose one of: ${this.list().map((x) => x.name).join(", ")}.`);
    let key: string | undefined;
    try {
      key = await profileKey(this.config, p, this.options);
    } catch (error) {
      // Nothing is asked in game or here: a key that's missing is set in setup.
      if (error instanceof CredentialError) error.message = `${p.label} needs its key, and it isn't available. Set its key with --setup. (${error.message})`;
      throw error;
    }
    return { ...createBackend(p, key, this.config), key };
  }

  /** Saves `backend` as the active profile (config.json, without secrets). On failure nothing changes. */
  async commit(backend: Backend & { key?: string }) {
    const p = this.find(backend.name);
    if (!p) throw new Error(`There's no model called "${backend.name}".`);
    const next = structuredClone(this.config);
    activate(next, p, backend.key);
    await saveConfig(next, this.options);
    for (const key of Object.keys(this.config)) delete (this.config as Record<string, unknown>)[key];
    Object.assign(this.config, next);
  }
}
