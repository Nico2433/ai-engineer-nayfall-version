// What the owner can choose from without running --setup: the providers found on this machine and the models each offers.
// Providers: the installed coding CLIs (claude-code, codex, opencode: found and version-gated as cli/resolve does), the Claude
// API when a Claude key is there, and the OpenAI-compatible and local servers already configured (with their key, read the
// way a profile's is). Models: OpenCode's own list (`opencode models`, in the app's isolated home: its free ones and the
// signed-in provider's) plus the local server's, Codex's (`codex debug models`), Claude Code's (its documented aliases),
// Claude's known ones, and a server's `GET /v1/models`. The slow part (programs, HTTP) runs in the background into a cache
// (`ModelCatalog`), never in the runner's tick; `choices` is the pure part that merges config and cache, tested alone.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { CredentialError, MODELS, checkCliProfile, checkProfile, endpointOf, type CliProfile, type Config, type StoredProfile } from "./config";
import { CLI_COMMANDS, CLI_LABELS, childEnv, managedSettings, type CliKind } from "./cli/backends";
import { parseVersion, versionVerdict } from "./cli/resolve";
import { materialize, listProfiles, modelAlias, profileKey, uniqueName, slug, trimUrl, cliLabel, labelOf, safeModel, tokenLike, type Profile, type PublicProfile } from "./profiles";

/** What Claude Code's `--model` accepts as an alias (its --help: "an alias for the latest model, or a model's full name"). */
export const CLAUDE_CODE_MODELS = ["sonnet", "opus", "haiku"];
/** The longest model list taken from one provider. */
const MAX_PER_PROVIDER = 60;
/** How long a detection stands before the next catalog read starts another in the background. */
export const DETECT_TTL_MS = 10 * 60 * 1000;

/** What a background look found. `unavailable` says why a coding CLI isn't offered (shown in the terminal). */
export type Detection = {
  /** A coding CLI found and accepted: its selectable model ids (empty when it only has its own default). */
  cli: Partial<Record<CliKind, string[]>>;
  unavailable: Partial<Record<CliKind, string>>;
  /** Models of each configured server: "<backend> <address>" -> ids; absent when it couldn't be asked. */
  endpoints: Record<string, string[]>;
  /** Servers whose key is missing: "<backend> <address>". */
  keyless: string[];
};

export const NO_DETECTION: Detection = { cli: {}, unavailable: {}, endpoints: {}, keyless: [] };

/** What the owner sees of a model: its profile (saved or not yet), its provider and its own name. Public parts only. */
export type Choice = {
  profile: Profile;
  provider: string;
  providerLabel: string;
  /** The short id typed after the provider (`/ai model codex gpt-5`). */
  model: string;
  modelLabel: string;
  saved: boolean;
};

export type PublicChoice = PublicProfile & { provider: string; provider_label: string; model: string; model_label: string };

const PROVIDER_ORDER = ["claude", "claude-code", "codex", "opencode"];
const endpointKey = (backend: string, url: string) => `${backend} ${trimUrl(url)}`;

/** The address a server's model list is asked at: `<base>/v1/models` (a base that already ends in /v1 isn't doubled). */
export function modelsUrl(url: string): string {
  const base = trimUrl(url);
  return `${base.endsWith("/v1") ? base : `${base}/v1`}/models`;
}

/** The ids in a `/v1/models` answer, in its order, de-duplicated and cut. Anything else is no list. */
export function parseModelList(body: unknown): string[] {
  const data = (body as { data?: unknown })?.data;
  if (!Array.isArray(data)) return [];
  const ids = data.map((m) => (m as { id?: unknown })?.id).filter((id): id is string => typeof id === "string" && id.length > 0 && id.length <= 200);
  return [...new Set(ids)].slice(0, MAX_PER_PROVIDER);
}

/** The slugs in `codex debug models` (a JSON catalog): the ones it lists to pick from, else every one. */
export function parseCodexModels(text: string): string[] {
  try {
    const list = (JSON.parse(text) as { models?: Array<{ slug?: unknown; visibility?: unknown }> }).models ?? [];
    const slugs = (shown: boolean) => list.filter((m) => typeof m.slug === "string" && (!shown || m.visibility === undefined || m.visibility === "list")).map((m) => m.slug as string);
    const picked = slugs(true);
    return [...new Set(picked.length ? picked : slugs(false))].slice(0, MAX_PER_PROVIDER);
  } catch {
    return [];
  }
}

/** A server model id as shown: its short name when the id is plain, else the opaque label (raw ids stay in the app). */
const shownModel = (id: string) => (tokenLike(id) ? safeModel(id).label : modelAlias(id));

/**
 * Every model the owner can choose, grouped by provider: the saved profiles first (always, found or not), then the detected
 * ones not saved yet (named as saving them would name them, so choosing one makes exactly that profile). Doesn't change
 * `config` and reads no key.
 */
export function choices(config: Config, env: Record<string, string | undefined>, found: Detection = NO_DETECTION): Choice[] {
  const copy: Config = { ...config, profiles: config.profiles?.map((p) => ({ ...p })), cliProfiles: config.cliProfiles?.map((p) => ({ ...p })) };
  const saved = listProfiles(config, env);
  const out: Choice[] = [];
  const taken = new Set([...saved.map((p) => p.name), ...Object.keys(MODELS).map((k) => `claude-${k}`)]);
  // Servers in order of first appearance: local, local-2, openai…
  const stored = materialize(copy);
  const servers: string[] = [];
  const serverOf = (p: Pick<StoredProfile, "backend" | "url">) => {
    const key = endpointKey(p.backend, p.url);
    if (!servers.includes(key)) servers.push(key);
    return key;
  };
  // (The server in use is the first of its kind: local, then local-2…)
  for (const backend of ["local", "openai"] as const) {
    const url = endpointOf(config, backend);
    if (url && config[backend]?.model) serverOf({ backend, url });
  }
  for (const p of stored) serverOf(p);
  for (const key of Object.keys(found.endpoints)) if (!servers.includes(key)) servers.push(key);
  const serverId = (key: string) => {
    const backend = key.split(" ")[0]!;
    const same = servers.filter((s) => s.startsWith(`${backend} `));
    const n = same.indexOf(key) + 1;
    return { id: n > 1 ? `${backend}-${n}` : backend, label: `${backend === "local" ? "Local server" : "OpenAI-compatible API"}${n > 1 ? ` ${n}` : ""}` };
  };

  for (const p of saved) {
    if (p.backend === "anthropic") out.push({ profile: p, provider: "claude", providerLabel: "Claude API", model: p.model, modelLabel: p.label, saved: true });
    else if (p.backend === "claude-code" || p.backend === "codex" || p.backend === "opencode") {
      const safe = p.model ? safeModel(p.model) : { key: "default", label: "default" };
      out.push({ profile: p, provider: p.backend, providerLabel: CLI_LABELS[p.backend], model: safe.key, modelLabel: safe.label, saved: true });
    } else {
      const sp = p as StoredProfile & { label: string };
      const s = serverId(serverOf(sp));
      const shown = shownModel(sp.model);
      out.push({ profile: p, provider: s.id, providerLabel: s.label, model: shown, modelLabel: shown, saved: true });
    }
  }

  // Detected, not saved: a coding CLI's models.
  const hasCli = (kind: CliKind, model: string | undefined, local?: string) =>
    saved.some((p) => p.backend === kind && (p as CliProfile).model === model && (p as CliProfile).opencodeLocal?.url === local);
  const cliOffer = (kind: CliKind): Array<{ model?: string; local?: string; label: string }> => {
    const ids = found.cli[kind];
    if (!ids) return [];
    const list: Array<{ model?: string; local?: string; label: string }> = [];
    if (kind !== "opencode") list.push({ label: "default" });
    for (const id of ids) list.push({ model: id, label: safeModel(id).label });
    if (kind === "opencode") {
      // The configured local servers, through OpenCode's own `local` provider.
      for (const [key, models] of Object.entries(found.endpoints)) {
        if (!key.startsWith("local ")) continue;
        const address = key.slice("local ".length);
        const base = address.endsWith("/v1") ? address : `${address}/v1`;
        for (const id of models) list.push({ model: `local/${id}`, local: base, label: `${shownModel(id)} (local server)` });
      }
    }
    return list;
  };
  for (const kind of ["claude-code", "codex", "opencode"] as const) {
    for (const o of cliOffer(kind)) {
      if (hasCli(kind, o.model, o.local)) continue;
      const safe = o.model ? safeModel(o.local ? o.model.slice("local/".length) : o.model) : null;
      const base = `${kind}${safe ? `-${o.local ? "local-" : ""}${slug(safe.key)}` : ""}`;
      const candidate = { name: uniqueName(base, new Set(taken)), backend: kind, ...(o.model ? { model: o.model } : {}), ...(o.local ? { opencodeLocal: { url: o.local } } : {}) };
      // (Only a profile config.json would accept is advertised; allowManagedPolicy is never added: a CLI with machine-wide
      // settings isn't offered at all, detect.)
      if ("problem" in checkCliProfile(candidate)) continue;
      taken.add(candidate.name);
      const profile: Profile = { ...candidate, label: "" } as Profile;
      profile.label = cliLabel(profile as CliProfile);
      out.push({ profile, provider: kind, providerLabel: CLI_LABELS[kind], model: safe ? safe.key : "default", modelLabel: o.label, saved: false });
    }
  }

  // Detected, not saved: a configured server's models, on that server's settings (context, thinking, key binding).
  for (const key of servers) {
    const ids = found.endpoints[key];
    if (!ids) continue;
    const template = stored.find((p) => endpointKey(p.backend, p.url) === key);
    if (!template) continue;
    const s = serverId(key);
    for (const id of ids) {
      if (stored.some((p) => endpointKey(p.backend, p.url) === key && p.model === id)) continue;
      const safe = safeModel(id);
      const profile: StoredProfile = { ...template, name: uniqueName(`${template.backend}-${slug(tokenLike(id) ? safe.key : modelAlias(id))}`, new Set(taken)), model: id };
      delete profile.cheats;
      if ("problem" in checkProfile(profile)) continue;
      taken.add(profile.name);
      const full = { ...profile, label: labelOf(profile) };
      const shown = shownModel(id);
      out.push({ profile: full, provider: s.id, providerLabel: s.label, model: shown, modelLabel: shown, saved: false });
    }
  }

  // (The Claude API's known models are listed with the Claude key by listProfiles: nothing more to detect there.)
  const rank = (c: Choice) => {
    const i = PROVIDER_ORDER.indexOf(c.provider);
    return i >= 0 ? i : PROVIDER_ORDER.length + (c.provider.startsWith("local") ? 0 : 1);
  };
  return out
    .map((c, i) => ({ c, i }))
    .sort((a, b) => rank(a.c) - rank(b.c) || (a.c.provider === b.c.provider ? a.i - b.i : a.c.provider.localeCompare(b.c.provider)))
    .map((x) => x.c);
}

/** The providers of a choice list, in order: id and label. */
export function providersOf(list: Choice[]): Array<{ id: string; label: string }> {
  const out: Array<{ id: string; label: string }> = [];
  for (const c of list) if (!out.some((p) => p.id === c.provider)) out.push({ id: c.provider, label: c.providerLabel });
  return out;
}

export const publicChoice = (c: Choice): PublicChoice => ({
  name: c.profile.name,
  label: c.profile.label,
  provider: c.provider,
  provider_label: c.providerLabel,
  model: c.model,
  model_label: c.modelLabel,
});

/**
 * What `/ai model <provider> [model]` (and the terminal's) means: a profile name as before, else a provider and optionally
 * a model of it (its short id or label, any case). Returns the profile name, or the models of the provider to choose from,
 * or why not.
 */
export function pick(list: Choice[], words: string[]): { name: string } | { models: Choice[]; provider: string } | { problem: string } {
  const [first, ...rest] = words.map((w) => w.trim()).filter(Boolean);
  if (!first) return { problem: "Say which model." };
  const want = first.toLowerCase();
  const providers = providersOf(list);
  const provider = providers.find((p) => p.id.toLowerCase() === want || p.label.toLowerCase() === want);
  // A provider's id wins over a profile of the same name (the CLIs' default profiles are named like them): that profile is
  // "<provider> default".
  if (!provider && !rest.length) {
    const byName = list.find((c) => c.profile.name.toLowerCase() === want);
    if (byName) return { name: byName.profile.name };
  }
  if (!provider) return { problem: `There's no provider or model called "${first}". Choose a provider: ${providers.map((p) => p.id).join(", ")}.` };
  const inside = list.filter((c) => c.provider === provider.id);
  if (!rest.length) return inside.length === 1 ? { name: inside[0]!.profile.name } : { models: inside, provider: provider.id };
  const text = rest.join(" ").toLowerCase();
  const found = inside.find((c) => c.model.toLowerCase() === text || c.modelLabel.toLowerCase() === text || c.profile.name.toLowerCase() === text);
  if (!found) return { problem: `${provider.label} has no model called "${rest.join(" ")}". Its models: ${inside.map((c) => c.model).join(", ")}.` };
  return { name: found.profile.name };
}

/** Dependencies of the background look, replaceable in tests. */
export type DetectDeps = {
  which(command: string): string | null;
  /** Runs a program (own home, short timeout) and returns its output, or null when it failed. */
  run(path: string, args: string[], kind: CliKind): Promise<string | null>;
  fetchJson(url: string, key: string | undefined): Promise<unknown>;
  key(config: Config, p: StoredProfile): Promise<string | undefined>;
  exists?: (path: string) => boolean;
};

async function spawnText(argv: string[], env: Record<string, string>, cwd: string, timeout: number): Promise<string | null> {
  try {
    const proc = Bun.spawn(argv, { env, cwd, stdout: "pipe", stderr: "pipe", timeout });
    const [out, err, code] = await Promise.all([new Response(proc.stdout).text(), new Response(proc.stderr).text(), proc.exited]);
    // (Only a program that succeeded: its words, as cli/resolve.ts reads --version; a failed one's stderr is no version.)
    return code === 0 ? `${out} ${err}` : null;
  } catch {
    return null;
  }
}

export const realDeps = (options: { openCodeEnv?: () => { vars: Record<string, string>; cwd: string } } = {}): DetectDeps => ({
  which: (command) => Bun.which(command, { PATH: process["env"].PATH }),
  run: async (path, args, kind) => {
    if (kind === "opencode" && args[0] === "models" && options.openCodeEnv) {
      const home = options.openCodeEnv();
      return spawnText([path, ...args], home.vars, home.cwd, 60_000);
    }
    const scratch = mkdtempSync(join(tmpdir(), "aie-det-"));
    try {
      return await spawnText([path, ...args], childEnv(process["env"], scratch, false, {}), scratch, 20_000);
    } finally {
      rmSync(scratch, { recursive: true, force: true });
    }
  },
  fetchJson: async (url, key) => {
    // (No redirects: a key goes only to the address it is bound to, never to wherever an answer points.)
    const response = await fetch(url, { headers: key ? { authorization: `Bearer ${key}` } : {}, signal: AbortSignal.timeout(8000), redirect: "error" });
    if (!response.ok) throw new Error(`${response.status}`);
    return response.json();
  },
  key: (config, p) => profileKey(config, { ...p, label: "" }),
});

/**
 * Looks at the machine: which coding CLIs are installed and accepted (their version, the administrator's policy), what
 * models each offers, and what each configured server lists. Everything that fails is just absent; nothing throws.
 */
export async function detect(config: Config, deps: DetectDeps): Promise<Detection> {
  const found: Detection = { cli: {}, unavailable: {}, endpoints: {}, keyless: [] };
  const copy: Config = { ...config, profiles: config.profiles?.map((p) => ({ ...p })), cliProfiles: config.cliProfiles?.map((p) => ({ ...p })) };
  const stored = materialize(copy);

  // Servers first (OpenCode's list adds the local ones).
  const done = new Set<string>();
  await Promise.all(
    stored.map(async (p) => {
      const key = endpointKey(p.backend, p.url);
      if (done.has(key)) return;
      done.add(key);
      let secret: string | undefined;
      try {
        secret = await deps.key(config, p);
      } catch (error) {
        if (error instanceof CredentialError) found.keyless.push(key);
        return;
      }
      if (p.backend === "openai" && !secret) {
        found.keyless.push(key);
        return;
      }
      try {
        const ids = parseModelList(await deps.fetchJson(modelsUrl(p.url), secret));
        if (ids.length) found.endpoints[key] = ids;
      } catch {}
    }),
  );

  await Promise.all(
    (["claude-code", "codex", "opencode"] as const).map(async (kind) => {
      const path = deps.which(CLI_COMMANDS[kind]);
      if (!path) return;
      const output = await deps.run(path, ["--version"], kind);
      const verdict = versionVerdict(kind, output ? parseVersion(output) : null);
      if (verdict.refuse) {
        found.unavailable[kind] = verdict.refuse;
        return;
      }
      const managed = managedSettings(kind, deps.exists);
      // (A detected model is never offered under an administrator's policy, even when a saved profile allowed it: the allowance
      // is that profile's, not extended to the ones made here.)
      if (managed.length) {
        found.unavailable[kind] = `${CLI_LABELS[kind]} has machine-wide settings (${managed.join(", ")}); only a profile with "allowManagedPolicy" in config.json uses it (README "Option D").`;
        return;
      }
      if (kind === "claude-code") found.cli[kind] = CLAUDE_CODE_MODELS;
      else if (kind === "codex") found.cli[kind] = parseCodexModels((await deps.run(path, ["debug", "models"], kind)) ?? "");
      else {
        const text = (await deps.run(path, ["models", "--standalone"], kind)) ?? "";
        found.cli[kind] = text.split("\n").map((l) => l.trim()).filter((l) => /^[\w.-]+\/\S+$/.test(l)).slice(0, MAX_PER_PROVIDER);
      }
    }),
  );
  return found;
}

/**
 * The cached detection: `snapshot()` never waits; `refresh()` looks again (once at a time) and `stale` says a look is due.
 * A new look replaces the cache only when it ends, so a slow program or server never holds anything up.
 */
export class ModelCatalog {
  private found: Detection = NO_DETECTION;
  private at = 0;
  private running: Promise<void> | null = null;
  constructor(
    private readonly config: Config,
    private readonly deps: DetectDeps,
    private readonly now: () => number = Date.now,
  ) {}

  snapshot(): Detection {
    return this.found;
  }

  get stale(): boolean {
    return !this.running && this.now() - this.at > DETECT_TTL_MS;
  }

  /** Starts a look unless one is running; resolves when it ends (never rejects). */
  refresh(): Promise<void> {
    this.running ??= detect(this.config, this.deps)
      .then((found) => void (this.found = found))
      .catch(() => {})
      .finally(() => {
        this.at = this.now();
        this.running = null;
      });
    return this.running;
  }

  /** A look in the background when one is due; returns at once. */
  maybeRefresh() {
    if (this.stale) void this.refresh();
  }
}

/** The terminal's (and `model`'s) listing: models grouped under their providers, `*` the active one, a note on each unavailable CLI. */
export function listing(list: Choice[], active: string, pending: string | undefined, found: Detection = NO_DETECTION): string[] {
  const lines: string[] = [];
  for (const provider of providersOf(list)) {
    lines.push(`${provider.label}  (model ${provider.id} <model>)`);
    for (const c of list.filter((x) => x.provider === provider.id))
      lines.push(`  ${c.profile.name === active ? "*" : " "} ${c.model.padEnd(28)} ${c.modelLabel}${c.saved ? "" : "  (not saved yet: choosing it saves it)"}${c.profile.name === pending ? "  (switching to it)" : ""}`);
  }
  for (const [kind, why] of Object.entries(found.unavailable)) lines.push(`${CLI_LABELS[kind as CliKind]} isn't offered: ${why}`);
  for (const key of found.keyless) lines.push(`${key.startsWith("openai") ? "An OpenAI-compatible server" : "A local server"} needs its key to list its models: set its key with --setup.`);
  return lines;
}
