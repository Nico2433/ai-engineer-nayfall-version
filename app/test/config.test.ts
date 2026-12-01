import { test, expect, beforeEach, afterEach } from "bun:test";
import { existsSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import {
  CredentialError,
  LOCAL_DEFAULTS,
  loadConfig,
  resolveCredential,
  SaveError,
  saveConfig,
  type Change,
  type Config,
  type ConfigOptions,
} from "../src/config";
import { credentialName, type SecretStore, type Slot } from "../src/credentials";
import { askSecret, keepOption } from "../src/setup";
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

const SECRETS = { anthropic: "SENTINEL-anthropic-0123456789abcdefghij", openai: "SENTINEL-openai-xyz", local: "SENTINEL-local-123", rcon: "SENTINEL-rcon-456" };
const APP = "app-1";
const name = {
  anthropic: credentialName(APP, "anthropic", "https://api.anthropic.com"),
  openai: credentialName(APP, "openai", "https://api.openai.com/v1"),
  local: credentialName(APP, "local", "http://localhost:8080"),
  rcon: credentialName(APP, "rcon", "127.0.0.1:27015"),
};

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
/** The same settings after migration: no values, every slot bound. */
const migrated = (): any => {
  const c = legacy();
  delete c.apiKey;
  delete c.local.apiKey;
  delete c.openai.apiKey;
  delete c.rcon.password;
  c.local.url = "http://localhost:8080";
  c.credentials = Object.fromEntries(
    (["anthropic", "openai", "local", "rcon"] as Slot[]).map((slot) => [slot, { endpoint: name[slot].split("/").slice(2).join("/"), source: "saved" }]),
  );
  return c;
};

const configFile = () => join(home, "config.json");
const credsFile = () => join(home, "credentials.json");
const write = (config: unknown) => writeFileSync(configFile(), JSON.stringify(config, null, 2));
const onDisk = () => readFileSync(configFile(), "utf8");
const mode = (path: string) => statSync(path).mode & 0o777;
const posix = process.platform !== "win32";
const all = () => new MemoryStore();
const filled = () => {
  const store = new MemoryStore();
  for (const slot of Object.keys(name) as Slot[]) store.values.set(name[slot], SECRETS[slot]);
  return store;
};

function expectSecretFree(text: string, extra: string[] = []) {
  for (const value of [...Object.values(SECRETS), ...extra]) expect(text).not.toContain(value);
  expect(text).not.toContain("apiKey");
  expect(text).not.toContain("password");
}

function run(store: SecretStore, extra: ConfigOptions = {}) {
  const warnings: string[] = [];
  const options: ConfigOptions = { store, env: {}, warn: (line) => warnings.push(line), ...extra };
  return { warnings, load: () => loadConfig(options), options };
}

// ---------- Migration ----------

test("every credential in an old config.json moves to the store, inactive backends' too", async () => {
  write(legacy());
  const store = all();
  const { load, warnings } = run(store);
  const config = (await load())!;
  expect([config.local?.apiKey, config.openai?.apiKey, config.apiKey, config.rcon.password]).toEqual([SECRETS.local, SECRETS.openai, SECRETS.anthropic, SECRETS.rcon]);
  for (const slot of Object.keys(name) as Slot[]) expect(store.values.get(name[slot])).toBe(SECRETS[slot]);
  expectSecretFree(onDisk());
  expect(JSON.parse(onDisk()).credentials).toEqual(migrated().credentials);
  if (posix) expect(mode(configFile())).toBe(0o600);
  expect(warnings).toEqual([]);
  expect(existsSync(credsFile())).toBe(false);
  const again = (await run(store).load())!;
  expect([again.local?.apiKey, again.rcon.password]).toEqual([SECRETS.local, SECRETS.rcon]);
});

test("a local or OpenAI key with no url in the file is bound to the default address", async () => {
  const c = legacy();
  delete c.local.url;
  write(c);
  const store = all();
  await run(store).load();
  expect(store.values.get(credentialName(APP, "local", LOCAL_DEFAULTS.url))).toBe(SECRETS.local);
  expectSecretFree(onDisk());
});

test("a credential whose address can't be read keeps the whole original file", async () => {
  const c = legacy();
  delete c.rcon.port;
  write(c);
  const original = onDisk();
  const store = all();
  const { load, warnings } = run(store, { slots: ["local"] });
  expect((await load())!.local?.apiKey).toBe(SECRETS.local);
  expect(onDisk()).toBe(original);
  expect(store.values.size).toBe(0);
  expect(warnings.join("\n")).toContain("RCON password");
});

test("an unavailable store: a warning, the private 0600 file (flushed first), the store again later", async () => {
  write(legacy());
  const store = all();
  store.fail = "no Secret Service on the bus";
  const { load, warnings } = run(store);
  expect((await load())!.local?.apiKey).toBe(SECRETS.local);
  expectSecretFree(onDisk());
  expect(Object.keys(JSON.parse(readFileSync(credsFile(), "utf8"))).sort()).toEqual(Object.values(name).sort());
  if (posix) expect(mode(credsFile())).toBe(0o600);
  expect(warnings.join("\n")).toContain("credentials.json");
  for (const value of Object.values(SECRETS)) expect(warnings.join("\n")).not.toContain(value);

  const locked = run(store);
  expect((await locked.load())!.rcon.password).toBe(SECRETS.rcon);
  expect(locked.warnings.join("\n")).toContain("credentials.json");

  store.fail = null;
  const later = run(store);
  expect((await later.load())!.local?.apiKey).toBe(SECRETS.local);
  expect(store.values.get(name.local)).toBe(SECRETS.local);
  // Only the active backend's and RCON's moved: the inactive ones wait in the file until they're needed.
  expect(store.values.has(name.anthropic)).toBe(false);
  expect(later.warnings).toEqual([]);
});

test("AI_ENGINEER_NO_KEYRING=1 never touches the OS store", async () => {
  write(legacy());
  const { load } = run(undefined as unknown as SecretStore, { store: undefined, env: { AI_ENGINEER_NO_KEYRING: "1" } });
  expect((await load())!.rcon.password).toBe(SECRETS.rcon);
  expect(Object.keys(JSON.parse(readFileSync(credsFile(), "utf8"))).length).toBe(4);
});

test("on Windows an unavailable store keeps the original file (the fallback isn't owner-only there)", async () => {
  write(legacy());
  const original = onDisk();
  const store = all();
  store.fail = "no store";
  const { load, warnings } = run(store, { platform: "win32" });
  expect((await load())!.apiKey).toBe(SECRETS.anthropic);
  expect(onDisk()).toBe(original);
  expect(existsSync(credsFile())).toBe(false);
  expect(warnings.join("\n")).toContain("left as it was");
});

test("a read-back mismatch or a conflict keeps the original config.json", async () => {
  write(legacy());
  const original = onDisk();
  const store = all();
  store.mangle = true;
  const mismatch = run(store);
  expect((await mismatch.load())!.apiKey).toBe(SECRETS.anthropic);
  expect(onDisk()).toBe(original);
  expect(store.values.size).toBe(0);
  expect(mismatch.warnings.join("\n")).toContain("left as it was");

  const other = all();
  other.values.set(name.openai, "a-different-key");
  const conflict = run(other);
  expect((await conflict.load())!.openai?.apiKey).toBe(SECRETS.openai);
  expect(onDisk()).toBe(original);
  expect(other.values.get(name.openai)).toBe("a-different-key");
  for (const value of [...Object.values(SECRETS), "a-different-key"]) expect(conflict.warnings.join("\n")).not.toContain(value);
});

test("a different value already in credentials.json keeps the original config.json", async () => {
  write(legacy());
  const original = onDisk();
  writeFileSync(credsFile(), JSON.stringify({ [name.rcon]: "an-older-password" }));
  const store = all();
  store.fail = "locked";
  const { load, warnings } = run(store);
  expect((await load())!.rcon.password).toBe(SECRETS.rcon);
  expect(onDisk()).toBe(original);
  expect(JSON.parse(readFileSync(credsFile(), "utf8"))[name.rcon]).toBe("an-older-password");
  expect(warnings.join("\n")).toContain("different RCON password");
});

test("a failed rewrite keeps the original; the next start finishes the move", async () => {
  write(legacy());
  const original = onDisk();
  const store = all();
  const failing = run(store, {
    rename: () => {
      throw new Error("disk full");
    },
  });
  expect((await failing.load())!.rcon.password).toBe(SECRETS.rcon);
  expect(onDisk()).toBe(original);
  expect(failing.warnings.join("\n")).toContain("disk full");
  const retry = run(store);
  expect((await retry.load())!.rcon.password).toBe(SECRETS.rcon);
  expectSecretFree(onDisk());
  expect(retry.warnings).toEqual([]);
});

// ---------- Reading ----------

test("read-only loading (eval:planets) writes nothing, creates no folder and reads only what it asks for", async () => {
  write(migrated());
  const store = filled();
  const config = (await run(store, { readOnly: true, slots: ["local"] }).load())!;
  expect(config.local?.apiKey).toBe(SECRETS.local);
  expect(config.rcon.password).toBe("");
  expect(store.touched).toEqual([name.local]);
  process.env.AI_ENGINEER_HOME = join(home, "not-there");
  expect(await run(store, { readOnly: true, slots: ["local"] }).load()).toBeNull();
  expect(existsSync(join(home, "not-there"))).toBe(false);
});

test("only the active backend and RCON are read at start; others when needed", async () => {
  write(migrated());
  const store = filled();
  const config = (await run(store).load())!;
  expect(store.touched.sort()).toEqual([name.local, name.rcon].sort());
  expect(config.apiKey).toBe("");
  expect((await resolveCredential(config, "anthropic", { store, env: {} })).value).toBe(SECRETS.anthropic);
});

test("store before the environment; env only for the endpoint it's bound to; a removed key stays removed", async () => {
  const c = migrated();
  write(c);
  const store = filled();
  const env = { AI_ENGINEER_LOCAL_API_KEY: "env-local", AI_ENGINEER_RCON_PASSWORD: "env-rcon" };
  expect((await run(store, { env }).load())!.local?.apiKey).toBe(SECRETS.local);
  store.values.delete(name.local);
  expect((await run(store, { env }).load())!.local?.apiKey).toBe("env-local");

  // The address changed by hand: neither the old key nor the variable goes to the new one.
  write({ ...c, local: { ...c.local, url: "http://elsewhere:8080" } });
  const moved = await run(store, { env }).load().catch((e) => e);
  expect(moved).toBeInstanceOf(CredentialError);
  expect(moved.message).toContain("http://elsewhere:8080");
  // RCON's host changed: same.
  write({ ...c, rcon: { host: "10.0.0.2", port: 27015 } });
  expect(await run(store, { env }).load().catch((e) => e)).toBeInstanceOf(CredentialError);

  // Removed in setup: the variable is ignored.
  write({ ...c, credentials: { ...c.credentials, local: { endpoint: "http://localhost:8080", source: "none" } } });
  expect((await run(store, { env }).load())!.local?.apiKey).toBeUndefined();
  // Bound to the variable only.
  write({ ...c, credentials: { ...c.credentials, local: { endpoint: "http://localhost:8080", source: "env" } } });
  expect((await run(store, { env }).load())!.local?.apiKey).toBe("env-local");
  expect(await run(store, { env: {} }).load().catch((e) => e)).toBeInstanceOf(CredentialError);
  // Nothing bound at all (never set up): the variable.
  const unbound = { ...c, credentials: { rcon: c.credentials.rcon } };
  write(unbound);
  expect((await run(store, { env }).load())!.local?.apiKey).toBe("env-local");
});

test("a locked or silent store never turns a saved credential into none", async () => {
  write(migrated());
  const store = filled();
  store.fail = "the collection is locked";
  const locked = await run(store, { env: { AI_ENGINEER_RCON_PASSWORD: "env-pass" } }).load().catch((e) => e);
  expect(locked).toBeInstanceOf(CredentialError);
  expect(locked.slot).toBe("local");
  expect(locked.message).toContain("AI_ENGINEER_LOCAL_API_KEY");

  const silent: SecretStore = { get: () => new Promise(() => {}), set: () => new Promise(() => {}), delete: () => new Promise(() => {}) };
  const started = performance.now();
  const timedOut = await run(silent, { timeoutMs: 50 }).load().catch((e) => e);
  expect(timedOut).toBeInstanceOf(CredentialError);
  expect(timedOut.message).toContain("didn't answer");
  expect(performance.now() - started).toBeLessThan(5000);
});

test("when the store comes back disagreeing with credentials.json, that's a conflict, not the store's value", async () => {
  write(migrated());
  const store = filled();
  store.values.set(name.local, "stale-store-key");
  writeFileSync(credsFile(), JSON.stringify({ [name.local]: "newer-file-key" }));
  const error = await run(store).load().catch((e) => e);
  expect(error).toBeInstanceOf(CredentialError);
  expect(error.message).toContain("hold different ones");
  // A malformed file is an error too, not "no credentials".
  store.values.delete(name.local);
  writeFileSync(credsFile(), "{oops");
  const malformed = await run(store).load().catch((e) => e);
  expect(malformed).toBeInstanceOf(CredentialError);
  expect(malformed.message).toContain("isn't valid JSON");
});

test("Claude without any key still asks for setup", async () => {
  write({ ...legacy(), provider: "anthropic", apiKey: "" });
  expect(await run(all()).load()).toBeNull();
});

// ---------- No leaks ----------

test("a CredentialError carries no settings or credentials, however it's printed", async () => {
  const c = legacy();
  c.credentials = { local: { endpoint: "http://localhost:8080", source: "saved" } };
  delete c.local.apiKey;
  write(c);
  const error = await run(all(), { env: { AI_ENGINEER_ANTHROPIC_API_KEY: "SENTINEL-env" } }).load().catch((e) => e);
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
const leaky = () => {
  const c = legacy();
  c.credentials = { local: { endpoint: "http://localhost:8080", source: "saved" } };
  delete c.local.apiKey;
  return c;
};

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

test("what Enter keeps: the saved key, an env-only key (never stored), nothing for a new address or a removed key", async () => {
  write(migrated());
  const previous = (await run(filled()).load())!;
  const env = { AI_ENGINEER_LOCAL_API_KEY: "SENTINEL-env" };
  expect(keepOption(previous, "local", "http://localhost:8080", env)).toEqual({ change: null, value: SECRETS.local, label: "the saved one" });
  expect(keepOption(previous, "local", "http://new:1", {})).toBeNull();
  expect(keepOption(previous, "local", "http://new:1", env)).toEqual({ change: { env: true }, value: "SENTINEL-env", label: "using AI_ENGINEER_LOCAL_API_KEY" });
  const removed = { ...previous, credentials: { ...previous.credentials, local: { endpoint: "http://localhost:8080", source: "none" as const } } };
  expect(keepOption(removed, "local", "http://localhost:8080", env)).toBeNull();
  const unbound = { ...previous, credentials: {}, local: { ...previous.local!, apiKey: "SENTINEL-env" } };
  expect(keepOption(unbound, "local", "http://localhost:8080", env)?.change).toEqual({ env: true });

  // Keeping the env-only key stores nothing.
  const store = filled();
  const config = structuredClone(unbound);
  await saveConfig(config, { store, env, previous: unbound, changes: { local: { env: true } } });
  expect([...store.values.values()]).not.toContain("SENTINEL-env");
  expect(JSON.parse(onDisk()).credentials.local).toEqual({ endpoint: "http://localhost:8080", source: "env" });
  expectSecretFree(onDisk(), ["SENTINEL-env"]);
});

async function loaded(store: MemoryStore) {
  write(migrated());
  return (await loadConfig({ store, env: {}, warn: () => {}, slots: ["anthropic", "openai", "local", "rcon"] }))!;
}
const edit = (previous: Config, change: (c: Config) => void) => {
  const config = structuredClone(previous);
  change(config);
  return config;
};

test("saves keep, replace and remove keys; config.json stays secret-free", async () => {
  const store = filled();
  const previous = await loaded(store);
  const options = { store, env: {}, warn: () => {}, previous };

  await saveConfig(structuredClone(previous), options);
  expect(store.values.get(name.openai)).toBe(SECRETS.openai);
  expectSecretFree(onDisk());

  await saveConfig(edit(previous, (c) => (c.openai!.apiKey = "sk-rotated")), { ...options, changes: { openai: { value: "sk-rotated" } } });
  expect(store.values.get(name.openai)).toBe("sk-rotated");
  expectSecretFree(onDisk(), ["sk-rotated"]);

  await saveConfig(edit(previous, (c) => (c.openai!.apiKey = undefined)), { ...options, changes: { openai: { remove: true } } });
  expect(store.values.has(name.openai)).toBe(false);
  expect(JSON.parse(onDisk()).credentials.openai).toEqual({ endpoint: "https://api.openai.com/v1", source: "none" });

  // A new address with a new key: the old address's key goes, only after the save.
  const moved = edit(previous, (c) => (c.local = { ...c.local!, url: "http://other:8080", apiKey: "new-local" }));
  await saveConfig(moved, { ...options, changes: { local: { value: "new-local" } } });
  expect(store.values.has(name.local)).toBe(false);
  expect(store.values.get(credentialName(APP, "local", "http://other:8080"))).toBe("new-local");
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
  expect(store.values.get(name.local)).toBe(SECRETS.local);
  expect(store.values.get(name.rcon)).toBe(SECRETS.rcon);
  expect(store.values.has(credentialName(APP, "local", "http://other:8080"))).toBe(false);
  for (const view of [String(error), Bun.inspect(error)]) expect(view).not.toContain("new-local");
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
  const mismatch = await saveConfig(rotated, {
    store,
    env: {},
    warn: () => {},
    previous,
    changes: { anthropic: { value: "sk-ant-rotated" } },
    allowFallback: () => true,
  }).catch((e) => e);
  expect(mismatch).toBeInstanceOf(SaveError);
  expect(onDisk()).toBe(before);
  expect(existsSync(credsFile())).toBe(false);
  store.mangle = false;
  expect(store.values.get(name.anthropic)).toBe(SECRETS.anthropic);
});

test("the plaintext fallback by consent: 0600 file, and a failed save undoes it", async () => {
  const store = filled();
  const previous = await loaded(store);
  store.fail = "locked";
  const rotated = edit(previous, (c) => (c.apiKey = "sk-ant-rotated"));
  const warnings: string[] = [];
  await saveConfig(rotated, { store, env: {}, warn: (l) => warnings.push(l), previous, changes: { anthropic: { value: "sk-ant-rotated" } }, allowFallback: () => true });
  expect(JSON.parse(readFileSync(credsFile(), "utf8"))[name.anthropic]).toBe("sk-ant-rotated");
  if (posix) expect(mode(credsFile())).toBe(0o600);
  expectSecretFree(onDisk(), ["sk-ant-rotated"]);
  expect(warnings.join("\n")).not.toContain("sk-ant-rotated");

  const again = edit(previous, (c) => (c.apiKey = "sk-ant-third"));
  const failed = await saveConfig(again, {
    store,
    env: {},
    warn: () => {},
    previous,
    changes: { anthropic: { value: "sk-ant-third" } },
    allowFallback: () => true,
    rename: (from, to) => {
      if (to.endsWith("config.json")) throw new Error("rename failed");
      require("node:fs").renameSync(from, to);
    },
  }).catch((e) => e);
  expect(failed).toBeInstanceOf(SaveError);
  expect(JSON.parse(readFileSync(credsFile(), "utf8"))[name.anthropic]).toBe("sk-ant-rotated");
});
