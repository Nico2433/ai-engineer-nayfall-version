import { test, expect, beforeEach, afterEach } from "bun:test";
import { chmodSync, existsSync, mkdtempSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import {
  CredentialError,
  ensureUsable,
  LOCAL_DEFAULTS,
  loadConfig,
  redactUrl,
  resolveCredential,
  SaveError,
  saveConfig,
  urlProblem,
  type Change,
  type Config,
  type ConfigOptions,
} from "../src/config";
import { credentialName, type SecretStore, type Slot } from "../src/credentials";
import { askSecret, confirmEnv, keepOption } from "../src/setup";
import { MemoryStore } from "./fakes";

// Every test gets its own data folder and an in-memory store: never the real keyring or the owner's config.
let home: string;
let previousHome: string | undefined;
beforeEach(() => {
  previousHome = process.env.AI_ENGINEER_HOME;
  home = mkdtempSync(join(tmpdir(), "aie-config-"));
  process.env.AI_ENGINEER_HOME = home;
});
afterEach(() => {
  if (previousHome === undefined) delete process.env.AI_ENGINEER_HOME;
  else process.env.AI_ENGINEER_HOME = previousHome;
  rmSync(home, { recursive: true, force: true });
});

const SLOT_LIST: Slot[] = ["anthropic", "openai", "local", "rcon"];
const SECRETS = { anthropic: "SENTINEL-anthropic-0123456789abcdefghij", openai: "SENTINEL-openai-xyz", local: "SENTINEL-local-123", rcon: "SENTINEL-rcon-456" };
const APP = "app-1";
const ENDPOINTS = { anthropic: "https://api.anthropic.com", openai: "https://api.openai.com/v1", local: "http://localhost:8080", rcon: "127.0.0.1:27015" };
const base = (slot: Slot) => credentialName(APP, slot, ENDPOINTS[slot]);
/** The generation names stored for a slot's endpoint. */
const generations = (store: MemoryStore, slot: Slot, endpoint = ENDPOINTS[slot]) =>
  [...store.values.keys()].filter((n) => n.startsWith(credentialName(APP, slot, endpoint) + "#"));
const valuesFor = (store: MemoryStore, slot: Slot, endpoint?: string) => generations(store, slot, endpoint).map((n) => store.values.get(n));

/** An older version's config.json: every credential in plaintext, the Claude one inactive. */
const legacy = (): any => ({
  provider: "local",
  local: { url: "http://localhost:8080/", model: "qwen", context: 16384, think: true, apiKey: SECRETS.local },
  openai: { url: "https://api.openai.com/v1", model: "gpt-5-mini", context: 128000, think: false, apiKey: SECRETS.openai },
  apiKey: SECRETS.anthropic,
  model: "sonnet",
  effort: "medium",
  humor: 2,
  rcon: { host: "127.0.0.1", port: 27015, password: SECRETS.rcon },
  appId: APP,
});
/** The same settings migrated: no values, every slot bound to generation g0. */
const migrated = (): any => {
  const c = legacy();
  delete c.apiKey;
  delete c.local.apiKey;
  delete c.openai.apiKey;
  delete c.rcon.password;
  c.local.url = "http://localhost:8080";
  c.credentials = Object.fromEntries(SLOT_LIST.map((slot) => [slot, { endpoint: ENDPOINTS[slot], source: "saved", id: "g0" }]));
  return c;
};
const g0 = (slot: Slot) => `${base(slot)}#g0`;

const configFile = () => join(home, "config.json");
const credsFile = () => join(home, "credentials.json");
const write = (config: unknown) => writeFileSync(configFile(), JSON.stringify(config, null, 2));
const onDisk = () => readFileSync(configFile(), "utf8");
const mode = (path: string) => statSync(path).mode & 0o777;
const posix = process.platform !== "win32";
const empty = () => new MemoryStore();
const filled = () => {
  const store = new MemoryStore();
  for (const slot of SLOT_LIST) store.values.set(g0(slot), SECRETS[slot]);
  return store;
};

function expectSecretFree(text: string, extra: string[] = []) {
  for (const value of [...Object.values(SECRETS), ...extra]) expect(text).not.toContain(value);
  expect(text).not.toContain("apiKey");
  expect(text).not.toContain("password");
}

function run(store: SecretStore | undefined, extra: ConfigOptions = {}) {
  const warnings: string[] = [];
  const options: ConfigOptions = { store, env: {}, warn: (line) => warnings.push(line), ...extra };
  return { warnings, load: () => loadConfig(options), options };
}

// ---------- Migration ----------

test("every credential in an old config.json moves to the store, inactive backends' too", async () => {
  write(legacy());
  const store = empty();
  const { load, warnings } = run(store);
  const config = (await load())!;
  expect([config.local?.apiKey, config.openai?.apiKey, config.apiKey, config.rcon.password]).toEqual([SECRETS.local, SECRETS.openai, SECRETS.anthropic, SECRETS.rcon]);
  for (const slot of SLOT_LIST) expect(valuesFor(store, slot)).toEqual([SECRETS[slot]]);
  expectSecretFree(onDisk());
  const bindings = JSON.parse(onDisk()).credentials;
  for (const slot of SLOT_LIST) expect(store.values.get(credentialName(APP, slot, ENDPOINTS[slot], bindings[slot].id))).toBe(SECRETS[slot]);
  if (posix) expect(mode(configFile())).toBe(0o600);
  expect(warnings).toEqual([]);
  const again = (await run(store).load())!;
  expect([again.local?.apiKey, again.rcon.password]).toEqual([SECRETS.local, SECRETS.rcon]);
});

test("a local key with no url in the file is bound to the default address", async () => {
  const c = legacy();
  delete c.local.url;
  write(c);
  const store = empty();
  await run(store).load();
  expect(valuesFor(store, "local", LOCAL_DEFAULTS.url)).toEqual([SECRETS.local]);
  expectSecretFree(onDisk());
});

test("an unmappable slot keeps the original file, and a later save never strips what wasn't moved", async () => {
  const c = legacy();
  delete c.rcon.port;
  write(c);
  const original = onDisk();
  const store = empty();
  const { load, warnings } = run(store, { slots: ["local"] });
  const config = (await load())!;
  expect(onDisk()).toBe(original);
  expect(store.values.size).toBe(0);
  expect(warnings.join("\n")).toContain("RCON password");

  // Setup changes only the local key: the others stay in config.json exactly as they were.
  const next = structuredClone(config);
  next.local!.apiKey = "new-local";
  await saveConfig(next, { store, env: {}, warn: () => {}, previous: config, changes: { local: { value: "new-local" } } });
  const saved = JSON.parse(onDisk());
  expect(saved.local.apiKey).toBeUndefined();
  expect(saved.apiKey).toBe(SECRETS.anthropic);
  expect(saved.openai.apiKey).toBe(SECRETS.openai);
  expect(saved.rcon.password).toBe(SECRETS.rcon);
  expect(valuesFor(store, "local")).toEqual(["new-local"]);
});

test("a mismatch on one slot undoes the others and keeps the file; setup still keeps unmoved plaintext", async () => {
  write(legacy());
  const original = onDisk();
  const store = empty();
  store.mangle = SECRETS.rcon;
  const { load, warnings } = run(store);
  const config = (await load())!;
  expect(onDisk()).toBe(original);
  expect(store.values.size).toBe(0);
  expect(warnings.join("\n")).toContain("left as it was");

  store.mangle = false;
  const next = structuredClone(config);
  await saveConfig(next, { store, env: {}, warn: () => {}, previous: config, changes: { openai: { remove: true } } });
  const saved = JSON.parse(onDisk());
  expect(saved.openai.apiKey).toBeUndefined();
  expect(saved.credentials.openai.source).toBe("none");
  expect([saved.apiKey, saved.local.apiKey, saved.rcon.password]).toEqual([SECRETS.anthropic, SECRETS.local, SECRETS.rcon]);
});

test("an unavailable store: a warning, the private 0600 file, the store again later", async () => {
  write(legacy());
  const store = empty();
  store.fail = "no Secret Service on the bus";
  const { load, warnings } = run(store);
  expect((await load())!.local?.apiKey).toBe(SECRETS.local);
  expectSecretFree(onDisk());
  expect(Object.values(JSON.parse(readFileSync(credsFile(), "utf8"))).sort()).toEqual(Object.values(SECRETS).sort());
  if (posix) expect(mode(credsFile())).toBe(0o600);
  expect(warnings.join("\n")).toContain("credentials.json");
  for (const value of Object.values(SECRETS)) expect(warnings.join("\n")).not.toContain(value);

  const locked = run(store);
  expect((await locked.load())!.rcon.password).toBe(SECRETS.rcon);
  expect(locked.warnings.join("\n")).toContain("credentials.json");

  store.fail = null;
  const later = run(store);
  expect((await later.load())!.local?.apiKey).toBe(SECRETS.local);
  expect(valuesFor(store, "local")).toEqual([SECRETS.local]);
  expect(valuesFor(store, "anthropic")).toEqual([]);
  expect(later.warnings).toEqual([]);
});

test("AI_ENGINEER_NO_KEYRING=1 never touches the OS store", async () => {
  write(legacy());
  const { load } = run(undefined, { env: { AI_ENGINEER_NO_KEYRING: "1" } });
  expect((await load())!.rcon.password).toBe(SECRETS.rcon);
  expect(Object.keys(JSON.parse(readFileSync(credsFile(), "utf8"))).length).toBe(4);
});

test("on Windows an unavailable store keeps the original file", async () => {
  write(legacy());
  const original = onDisk();
  const store = empty();
  store.fail = "no store";
  const { load, warnings } = run(store, { platform: "win32" });
  expect((await load())!.apiKey).toBe(SECRETS.anthropic);
  expect(onDisk()).toBe(original);
  expect(existsSync(credsFile())).toBe(false);
  expect(warnings.join("\n")).toContain("left as it was");
});

test("a failed rewrite undoes the store writes and keeps the original; the next start finishes", async () => {
  write(legacy());
  const original = onDisk();
  const store = empty();
  const failing = run(store, {
    rename: () => {
      throw new Error("disk full");
    },
  });
  expect((await failing.load())!.rcon.password).toBe(SECRETS.rcon);
  expect(onDisk()).toBe(original);
  expect(store.values.size).toBe(0);
  expect(failing.warnings.join("\n")).toContain("disk full");
  const retry = run(store);
  expect((await retry.load())!.rcon.password).toBe(SECRETS.rcon);
  expectSecretFree(onDisk());
  expect(retry.warnings).toEqual([]);
});

// ---------- Reading ----------

test("read-only loading writes nothing, creates no folder and reads only what it asks for", async () => {
  write(migrated());
  const store = filled();
  const config = (await run(store, { readOnly: true, slots: ["local"] }).load())!;
  expect(config.local?.apiKey).toBe(SECRETS.local);
  expect(config.rcon.password).toBe("");
  expect(store.touched).toEqual([g0("local")]);
  process.env.AI_ENGINEER_HOME = join(home, "not-there");
  expect(await run(store, { readOnly: true, slots: ["local"] }).load()).toBeNull();
  expect(existsSync(join(home, "not-there"))).toBe(false);
});

test("only the active backend and RCON are read at start; others when needed", async () => {
  write(migrated());
  const store = filled();
  const config = (await run(store).load())!;
  expect(store.touched.sort()).toEqual([g0("local"), g0("rcon")].sort());
  expect(config.apiKey).toBe("");
  expect((await resolveCredential(config, "anthropic", { store, env: {} })).value).toBe(SECRETS.anthropic);
});

test("variables only for the endpoint they're authorized for; a removed key stays removed", async () => {
  const c = migrated();
  const store = filled();
  const env = { AI_ENGINEER_LOCAL_API_KEY: "env-local", AI_ENGINEER_RCON_PASSWORD: "env-rcon" };
  write(c);
  expect((await run(store, { env }).load())!.local?.apiKey).toBe(SECRETS.local);
  store.values.delete(g0("local"));
  // The saved key is gone: the variable stands in only where it was allowed for this (non-default) address.
  expect(await run(store, { env }).load().catch((e) => e)).toBeInstanceOf(CredentialError);
  write({ ...c, credentials: { ...c.credentials, local: { ...c.credentials.local, envAllowed: true } } });
  expect((await run(store, { env }).load())!.local?.apiKey).toBe("env-local");
  write(c);

  // The address changed by hand: neither the old key nor the variable goes to the new one.
  write({ ...c, local: { ...c.local, url: "http://elsewhere:8080" } });
  const moved = await run(store, { env }).load().catch((e) => e);
  expect(moved).toBeInstanceOf(CredentialError);
  expect(moved.message).toContain("http://elsewhere:8080");
  write({ ...c, rcon: { host: "10.0.0.2", port: 27015 } });
  expect(await run(store, { env }).load().catch((e) => e)).toBeInstanceOf(CredentialError);

  // Removed in setup: the variable is ignored.
  write({ ...c, credentials: { ...c.credentials, local: { endpoint: "http://localhost:8080", source: "none" } } });
  expect((await run(store, { env }).load())!.local?.apiKey).toBeUndefined();
  // Bound to the variable in setup.
  write({ ...c, credentials: { ...c.credentials, local: { endpoint: "http://localhost:8080", source: "env" } } });
  expect((await run(store, { env }).load())!.local?.apiKey).toBe("env-local");
  expect(await run(store, { env: {} }).load().catch((e) => e)).toBeInstanceOf(CredentialError);
  // Never bound: only for the default address.
  write({ ...c, credentials: { rcon: c.credentials.rcon } });
  const unbound = run(store, { env });
  expect((await unbound.load())!.local?.apiKey).toBeUndefined();
  expect(unbound.warnings.join("\n")).toContain("AI_ENGINEER_LOCAL_API_KEY is set but isn't used");
  write({ ...c, local: { ...c.local, url: LOCAL_DEFAULTS.url }, credentials: { rcon: c.credentials.rcon } });
  expect((await run(store, { env }).load())!.local?.apiKey).toBe("env-local");
});

test("a locked or silent store never turns a saved credential into none", async () => {
  write(migrated());
  const store = filled();
  store.fail = "the collection is locked";
  const locked = await run(store, { env: { AI_ENGINEER_RCON_PASSWORD: "env-pass" } }).load().catch((e) => e);
  expect(locked).toBeInstanceOf(CredentialError);
  expect(locked.slot).toBe("local");

  const silent: SecretStore = { get: () => new Promise(() => {}), set: () => new Promise(() => {}), delete: () => new Promise(() => {}) };
  const started = performance.now();
  const timedOut = await run(silent, { timeoutMs: 50 }).load().catch((e) => e);
  expect(timedOut).toBeInstanceOf(CredentialError);
  expect(timedOut.message).toContain("didn't answer");
  expect(performance.now() - started).toBeLessThan(5000);
});

test("a store that disagrees with credentials.json is a conflict; a malformed file is an error", async () => {
  write(migrated());
  const store = filled();
  writeFileSync(credsFile(), JSON.stringify({ [g0("local")]: "newer-file-key" }));
  const error = await run(store).load().catch((e) => e);
  expect(error).toBeInstanceOf(CredentialError);
  expect(error.message).toContain("hold different ones");
  store.values.delete(g0("local"));
  writeFileSync(credsFile(), "{oops");
  const malformed = await run(store).load().catch((e) => e);
  expect(malformed).toBeInstanceOf(CredentialError);
  expect(malformed.message).toContain("isn't valid JSON");
});

test("Claude without any key still asks for setup", async () => {
  write({ ...legacy(), provider: "anthropic", apiKey: "" });
  expect(await run(empty()).load()).toBeNull();
});

test("after a lenient setup, an unreadable active key or RCON password stops the start", async () => {
  write(migrated());
  const store = filled();
  const config = (await run(store, { lenient: true }).load())!;
  await ensureUsable(config, { store, env: {} });
  expect(config.local?.apiKey).toBe(SECRETS.local);

  store.fail = "locked";
  const lenient = (await run(store, { lenient: true }).load())!;
  expect(lenient.local?.apiKey).toBeUndefined();
  expect(await ensureUsable(lenient, { store, env: {} }).catch((e) => e)).toBeInstanceOf(CredentialError);

  const claude = { ...structuredClone(lenient), provider: "anthropic" as const, apiKey: "", credentials: {} };
  claude.rcon.password = "p";
  const none = await ensureUsable(claude, { store, env: {} }).catch((e) => e);
  expect(none).toBeInstanceOf(CredentialError);
  expect(none.slot).toBe("anthropic");
});

// ---------- URLs ----------

test("addresses are redacted in messages and rejected in setup when they carry credentials", async () => {
  expect(redactUrl("https://user:pw@host:8080/v1?key=abc#x")).toBe("https://host:8080/v1");
  expect(redactUrl("127.0.0.1:27015")).toBe("127.0.0.1:27015");
  expect(urlProblem("http://localhost:8080")).toBeNull();
  expect(urlProblem("https://user:pw@host/v1")).toContain("user name or password");
  expect(urlProblem("https://host/v1?api_key=x")).toContain("?");
  expect(urlProblem("host:8080")).not.toBeNull();

  const c = migrated();
  write({ ...c, local: { ...c.local, url: "http://me:SENTINEL-pw@elsewhere:8080/?token=SENTINEL-q" } });
  const error = await run(filled()).load().catch((e) => e);
  expect(error).toBeInstanceOf(CredentialError);
  expect(error.message).toContain("http://elsewhere:8080");
  expect(error.message).not.toContain("SENTINEL");
});

// ---------- No leaks ----------

const leaky = () => {
  const c = legacy();
  c.credentials = { local: { endpoint: "http://localhost:8080", source: "saved", id: "g0" } };
  delete c.local.apiKey;
  return c;
};

test("a CredentialError carries no settings or credentials, however it's printed", async () => {
  write(leaky());
  const error = await run(empty(), { env: { AI_ENGINEER_ANTHROPIC_API_KEY: "SENTINEL-env" } }).load().catch((e) => e);
  expect(error).toBeInstanceOf(CredentialError);
  const views = [String(error), error.toString(), JSON.stringify(error), Bun.inspect(error), error.stack ?? "", JSON.stringify(Object.entries(error))];
  for (const view of views) for (const value of [...Object.values(SECRETS), "SENTINEL-env"]) expect(view).not.toContain(value);
});

const ROOT = resolve(import.meta.dir, "../..");
async function child(args: string[]) {
  const proc = Bun.spawn([process.execPath, ...args], {
    cwd: ROOT,
    env: { ...process.env, AI_ENGINEER_HOME: home, AI_ENGINEER_NO_KEYRING: "1", AI_ENGINEER_RCON_PASSWORD: "SENTINEL-env" },
    stdout: "pipe",
    stderr: "pipe",
  });
  const timer = setTimeout(() => proc.kill(9), 60_000);
  const [out, err] = await Promise.all([new Response(proc.stdout).text(), new Response(proc.stderr).text()]);
  await proc.exited;
  clearTimeout(timer);
  return { out, err, code: proc.exitCode };
}

test("an uncaught CredentialError prints no credential", async () => {
  write(leaky());
  const script = join(home, "load.ts");
  writeFileSync(script, `import { loadConfig } from ${JSON.stringify(join(ROOT, "app/src/config.ts"))};\nawait loadConfig({ readOnly: true });\n`);
  const { out, err, code } = await child([script]);
  expect(code).not.toBe(0);
  expect(err).toContain("CredentialError");
  for (const value of [...Object.values(SECRETS), "SENTINEL-env"]) expect(out + err).not.toContain(value);
}, 70_000);

test("eval:planets reports a missing key without printing any credential", async () => {
  write(leaky());
  const { out, err, code } = await child(["scripts/eval-planets.ts"]);
  expect(code).toBe(1);
  expect(err).toContain("local model server's API key");
  for (const value of [...Object.values(SECRETS), "SENTINEL-env"]) expect(out + err).not.toContain(value);
}, 70_000);

// ---------- Setup ----------

test("setup's key question never shows the key: Enter keeps, - removes, text replaces", () => {
  const asked: string[] = [];
  const answer = (reply: string) => (question: string) => (asked.push(question), reply);
  expect(askSecret("API key", "the saved one", true, answer(""))).toEqual({ keep: true });
  expect(askSecret("API key", "the saved one", true, answer("-"))).toEqual({ remove: true });
  expect(askSecret("API key", "the saved one", true, answer(" new-key "))).toEqual({ value: "new-key" });
  expect(askSecret("API key", null, true, answer(""))).toEqual({ remove: true });
  expect(askSecret("Password", "the saved one", false, answer("-"))).toEqual({ value: "-" });
  expect(asked[0]).toBe("API key [Enter keeps the saved one, - removes it]: ");
});

test("what Enter keeps; Enter never carries a key or a variable to a new address", async () => {
  write(migrated());
  const previous = (await run(filled()).load())!;
  const env = { AI_ENGINEER_LOCAL_API_KEY: "SENTINEL-env" };
  expect(keepOption(previous, "local", "http://localhost:8080", env)).toEqual({ change: null, value: SECRETS.local, label: "the saved one" });
  expect(keepOption(previous, "local", "http://new:1", {})).toBeNull();
  expect(keepOption(previous, "local", "http://new:1", env)).toBeNull();
  const removed = { ...previous, credentials: { ...previous.credentials, local: { endpoint: "http://localhost:8080", source: "none" as const } } };
  expect(keepOption(removed, "local", "http://localhost:8080", env)).toBeNull();
  const envBound = { ...previous, credentials: { ...previous.credentials, local: { endpoint: "http://localhost:8080", source: "env" as const } } };
  envBound.local = { ...previous.local!, apiKey: undefined };
  expect(keepOption(envBound, "local", "http://localhost:8080", env)?.change).toEqual({ env: true });

  // A variable for an address it isn't authorized for is used only once the owner says yes.
  const asked: string[] = [];
  expect(confirmEnv(previous, "local", "http://new:1", env, (q) => (asked.push(q), false))).toBeUndefined();
  expect(confirmEnv(previous, "local", "http://new:1", env, () => true)).toBe("SENTINEL-env");
  expect(asked[0]).toContain("http://new:1");
  expect(asked[0]).not.toContain("SENTINEL");
  expect(confirmEnv(envBound, "local", "http://localhost:8080", env, () => true)).toBeUndefined();

  // Keeping an env-only key stores nothing.
  const store = filled();
  await saveConfig(structuredClone(envBound), { store, env, previous: envBound, changes: { local: { env: true } } });
  expect([...store.values.values()]).not.toContain("SENTINEL-env");
  expect(JSON.parse(onDisk()).credentials.local).toEqual({ endpoint: "http://localhost:8080", source: "env" });
  expectSecretFree(onDisk(), ["SENTINEL-env"]);
});

async function loaded(store: MemoryStore) {
  write(migrated());
  return (await loadConfig({ store, env: {}, warn: () => {}, slots: SLOT_LIST }))!;
}
const edit = (previous: Config, change: (c: Config) => void) => {
  const config = structuredClone(previous);
  change(config);
  return config;
};

test("saves keep, replace and remove keys under new generations; config.json stays secret-free", async () => {
  const store = filled();
  const previous = await loaded(store);
  const options = { store, env: {}, warn: () => {}, previous };

  await saveConfig(structuredClone(previous), options);
  expect(store.values.get(g0("openai"))).toBe(SECRETS.openai);
  expectSecretFree(onDisk());

  // A same-endpoint rotation: a new generation, the old one gone only after config.json switched.
  await saveConfig(edit(previous, (c) => (c.openai!.apiKey = "sk-rotated")), { ...options, changes: { openai: { value: "sk-rotated" } } });
  expect(valuesFor(store, "openai")).toEqual(["sk-rotated"]);
  const id = JSON.parse(onDisk()).credentials.openai.id;
  expect(id).not.toBe("g0");
  expect(store.values.get(credentialName(APP, "openai", ENDPOINTS.openai, id))).toBe("sk-rotated");
  expectSecretFree(onDisk(), ["sk-rotated"]);

  await saveConfig(edit(previous, (c) => (c.openai!.apiKey = undefined)), { ...options, changes: { openai: { remove: true } } });
  expect(store.values.has(g0("openai"))).toBe(false);
  expect(JSON.parse(onDisk()).credentials.openai).toEqual({ endpoint: ENDPOINTS.openai, source: "none" });

  const moved = edit(previous, (c) => (c.local = { ...c.local!, url: "http://other:8080", apiKey: "new-local" }));
  await saveConfig(moved, { ...options, changes: { local: { value: "new-local" } } });
  expect(store.values.has(g0("local"))).toBe(false);
  expect(valuesFor(store, "local", "http://other:8080")).toEqual(["new-local"]);
  expectSecretFree(onDisk(), ["new-local"]);
  if (posix) expect(mode(configFile())).toBe(0o600);
});

test("a failed save after an address change leaves the old settings and secrets untouched", async () => {
  const store = filled();
  const previous = await loaded(store);
  const before = onDisk();
  const moved = edit(previous, (c) => (c.local = { ...c.local!, url: "http://other:8080", apiKey: "new-local" }));
  const changes: Partial<Record<Slot, Change>> = { local: { value: "new-local" }, rcon: { value: "new-rcon" } };
  const error = await saveConfig(moved, {
    store,
    env: {},
    warn: () => {},
    previous,
    changes,
    rename: () => {
      throw new Error("rename failed");
    },
  }).catch((e) => e);
  expect(error).toBeInstanceOf(SaveError);
  expect(error.message).toContain("unchanged");
  expect(onDisk()).toBe(before);
  expect(store.values.get(g0("local"))).toBe(SECRETS.local);
  expect(store.values.get(g0("rcon"))).toBe(SECRETS.rcon);
  expect(valuesFor(store, "local", "http://other:8080")).toEqual([]);
  expect(valuesFor(store, "rcon")).toEqual([SECRETS.rcon]);
  for (const view of [String(error), Bun.inspect(error)]) expect(view).not.toContain("new-local");
});

test("a timed-out write that landed anyway never replaces the credential in use", async () => {
  const store = filled();
  const previous = await loaded(store);
  const before = onDisk();
  // Commits the value, then never answers (as a Secret Service call that hung after writing).
  const landing: SecretStore = {
    get: (name) => store.get(name),
    set: (name, value) => (store.values.set(name, value), new Promise(() => {})),
    delete: (name) => store.delete(name),
  };
  const rotated = edit(previous, (c) => (c.openai!.apiKey = "sk-rotated"));
  const declined = await saveConfig(rotated, {
    store: landing,
    env: {},
    warn: () => {},
    previous,
    changes: { openai: { value: "sk-rotated" } },
    timeoutMs: 50,
    allowFallback: () => false,
  }).catch((e) => e);
  expect(declined).toBeInstanceOf(SaveError);
  expect(onDisk()).toBe(before);
  // The old generation is untouched; the half-written one is under a name nothing refers to.
  expect(store.values.get(g0("openai"))).toBe(SECRETS.openai);
  expect((await loadConfig({ store, env: {}, warn: () => {}, slots: ["openai"] }))!.openai?.apiKey).toBe(SECRETS.openai);

  // With the fallback allowed: the file holds the same value under the new name, so no conflict once it's read.
  const saved = await saveConfig(rotated, {
    store: landing,
    env: {},
    warn: () => {},
    previous,
    changes: { openai: { value: "sk-rotated" } },
    timeoutMs: 50,
    allowFallback: () => true,
  });
  expect(saved).toBeUndefined();
  expect((await loadConfig({ store, env: {}, warn: () => {}, slots: ["openai"] }))!.openai?.apiKey).toBe("sk-rotated");
}, 20_000);

test("config.json in place but not confirmed on disk: committed, and the old generation is kept", async () => {
  const store = filled();
  const previous = await loaded(store);
  const warnings: string[] = [];
  await saveConfig(edit(previous, (c) => (c.openai!.apiKey = "sk-rotated")), {
    store,
    env: {},
    warn: (l) => warnings.push(l),
    previous,
    changes: { openai: { value: "sk-rotated" } },
    platform: "linux",
    syncDir: () => {
      throw new Error("EIO");
    },
  });
  expect(JSON.parse(onDisk()).credentials.openai.id).not.toBe("g0");
  expect(store.values.get(g0("openai"))).toBe(SECRETS.openai);
  expect(valuesFor(store, "openai").sort()).toEqual([SECRETS.openai, "sk-rotated"].sort());
  expect(warnings.join("\n")).toContain("couldn't be confirmed");
});

test("a declined fallback or a mismatch fails the save and changes nothing", async () => {
  const store = filled();
  const previous = await loaded(store);
  const before = onDisk();
  const rotated = edit(previous, (c) => (c.apiKey = "sk-ant-rotated"));
  store.fail = "locked";
  const declined = await saveConfig(rotated, { store, env: {}, warn: () => {}, previous, changes: { anthropic: { value: "sk-ant-rotated" } }, allowFallback: () => false }).catch((e) => e);
  expect(declined).toBeInstanceOf(SaveError);
  expect(declined.message).toContain("AI_ENGINEER_ANTHROPIC_API_KEY");
  expect(onDisk()).toBe(before);
  expect(existsSync(credsFile())).toBe(false);

  store.fail = null;
  store.mangle = "sk-ant-rotated";
  const mismatch = await saveConfig(rotated, { store, env: {}, warn: () => {}, previous, changes: { anthropic: { value: "sk-ant-rotated" } }, allowFallback: () => true }).catch((e) => e);
  expect(mismatch).toBeInstanceOf(SaveError);
  expect(onDisk()).toBe(before);
  expect(existsSync(credsFile())).toBe(false);
  expect(valuesFor(store, "anthropic")).toEqual([SECRETS.anthropic]);
});

test("the plaintext fallback by consent: 0600 file, and a failed save removes it again", async () => {
  const store = filled();
  const previous = await loaded(store);
  store.fail = "locked";
  const warnings: string[] = [];
  const rotated = edit(previous, (c) => (c.apiKey = "sk-ant-rotated"));
  await saveConfig(rotated, { store, env: {}, warn: (l) => warnings.push(l), previous, changes: { anthropic: { value: "sk-ant-rotated" } }, allowFallback: () => true });
  expect(Object.values(JSON.parse(readFileSync(credsFile(), "utf8")))).toEqual(["sk-ant-rotated"]);
  if (posix) expect(mode(credsFile())).toBe(0o600);
  expectSecretFree(onDisk(), ["sk-ant-rotated"]);
  expect(warnings.join("\n")).not.toContain("sk-ant-rotated");

  const current = JSON.parse(onDisk());
  const failed = await saveConfig(edit(previous, (c) => (c.apiKey = "sk-ant-third")), {
    store,
    env: {},
    warn: () => {},
    previous: { ...previous, credentials: current.credentials },
    changes: { anthropic: { value: "sk-ant-third" } },
    allowFallback: () => true,
    rename: (from, to) => {
      if (to.endsWith("config.json")) throw new Error("rename failed");
      renameSync(from, to);
    },
  }).catch((e) => e);
  expect(failed).toBeInstanceOf(SaveError);
  expect(Object.values(JSON.parse(readFileSync(credsFile(), "utf8")))).toEqual(["sk-ant-rotated"]);
});

// ---------- Final review ----------

test("a variable declined for one address never stands in for that address's saved key", async () => {
  // Server A's variable is set; the owner declined it for B and entered a key for B.
  const store = filled();
  const previous = await loaded(store);
  const env = { AI_ENGINEER_LOCAL_API_KEY: "SENTINEL-env-for-A" };
  const atB = edit(previous, (c) => (c.local = { ...c.local!, url: "http://b:8080", apiKey: "key-for-b" }));
  await saveConfig(atB, { store, env, warn: () => {}, previous, changes: { local: { value: "key-for-b" } } });
  const binding = JSON.parse(onDisk()).credentials.local;
  expect(binding.envAllowed).toBeUndefined();

  // The keyring is out: the variable is not sent to B, the start stops instead.
  store.fail = "locked";
  const error = await run(store, { env: { ...env, AI_ENGINEER_RCON_PASSWORD: "p" } }).load().catch((e) => e);
  expect(error).toBeInstanceOf(CredentialError);

  // Confirmed for B in setup (an env binding), then a key entered: the variable may stand in there.
  store.fail = null;
  const confirmed = { ...atB, credentials: { ...atB.credentials, local: { endpoint: "http://b:8080", source: "env" as const } } };
  write({ ...JSON.parse(onDisk()), credentials: confirmed.credentials });
  await saveConfig(edit(confirmed, (c) => (c.local!.apiKey = "key-for-b-2")), { store, env, warn: () => {}, previous: confirmed, changes: { local: { value: "key-for-b-2" } } });
  expect(JSON.parse(onDisk()).credentials.local.envAllowed).toBe(true);
  store.fail = "locked";
  expect((await run(store, { env: { ...env, AI_ENGINEER_RCON_PASSWORD: "p" } }).load())!.local?.apiKey).toBe("SENTINEL-env-for-A");

  // The default address always allows it.
  const atDefault = edit(previous, (c) => (c.local = { ...c.local!, url: LOCAL_DEFAULTS.url, apiKey: "key-default" }));
  store.fail = null;
  await saveConfig(atDefault, { store, env, warn: () => {}, previous, changes: { local: { value: "key-default" } } });
  expect(JSON.parse(onDisk()).credentials.local.envAllowed).toBe(true);
});

test("setup aborts without writing when the current config.json can't be read", async () => {
  const store = filled();
  const previous = await loaded(store);
  const rotated = edit(previous, (c) => (c.openai!.apiKey = "sk-rotated"));
  const save = () => saveConfig(rotated, { store, env: {}, warn: () => {}, previous, changes: { openai: { value: "sk-rotated" } } }).catch((e) => e);

  writeFileSync(configFile(), "{ broken");
  const malformed = await save();
  expect(malformed).toBeInstanceOf(SaveError);
  expect(malformed.message).toContain("isn't valid JSON");
  expect(onDisk()).toBe("{ broken");
  expect(valuesFor(store, "openai")).toEqual([SECRETS.openai]);

  writeFileSync(configFile(), "[1]");
  expect(await save()).toBeInstanceOf(SaveError);

  if (posix && process.getuid?.() !== 0) {
    writeFileSync(configFile(), "{}");
    chmodSync(configFile(), 0);
    const unreadable = await save();
    chmodSync(configFile(), 0o600);
    expect(unreadable).toBeInstanceOf(SaveError);
    expect(readFileSync(configFile(), "utf8")).toBe("{}");
    expect(valuesFor(store, "openai")).toEqual([SECRETS.openai]);
  }

  // Absent is fine: a first save.
  rmSync(configFile());
  expect(await save()).toBeUndefined();
});

test("a generation name that existed before the save is neither rolled back nor deleted", async () => {
  const store = filled();
  const previous = await loaded(store);
  // The "new" generation is the one already in use (as a collision would be), with the same value.
  const same = edit(previous, (c) => (c.openai!.apiKey = SECRETS.openai));
  const failing = await saveConfig(same, {
    store,
    env: {},
    warn: () => {},
    previous,
    changes: { openai: { value: SECRETS.openai } },
    generation: () => "g0",
    rename: () => {
      throw new Error("rename failed");
    },
  }).catch((e) => e);
  expect(failing).toBeInstanceOf(SaveError);
  expect(store.values.get(g0("openai"))).toBe(SECRETS.openai);

  await saveConfig(same, { store, env: {}, warn: () => {}, previous, changes: { openai: { value: SECRETS.openai } }, generation: () => "g0" });
  expect(store.values.get(g0("openai"))).toBe(SECRETS.openai);
  expect(JSON.parse(onDisk()).credentials.openai.id).toBe("g0");

  // Another value under an existing name is refused, and the existing one stays.
  const other = await saveConfig(edit(previous, (c) => (c.openai!.apiKey = "different")), {
    store,
    env: {},
    warn: () => {},
    previous,
    changes: { openai: { value: "different" } },
    generation: () => "g0",
  }).catch((e) => e);
  expect(other).toBeInstanceOf(SaveError);
  expect(store.values.get(g0("openai"))).toBe(SECRETS.openai);
});

test("addresses are redacted in setup prompts and eval:planets output", () => {
  const sources = ["app/src/setup.ts", "scripts/eval-planets.ts"].map((p) => readFileSync(join(ROOT, p), "utf8"));
  for (const source of sources) for (const line of source.split("\n").filter((l) => /\$\{(start|local)\.url\}/.test(l))) expect(line).toContain("redactUrl");
  expect(redactUrl("http://u:SENTINEL@h:1/v1?k=SENTINEL")).not.toContain("SENTINEL");
});
