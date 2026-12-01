import { test, expect, beforeEach, afterEach } from "bun:test";
import { existsSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { CredentialError, loadConfig, saveConfig, type Config, type ConfigOptions } from "../src/config";
import { credentialName } from "../src/credentials";
import { askSecret } from "../src/setup";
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

const SECRETS = { anthropic: "sk-ant-api-key-0123456789abcdefghij", openai: "sk-openai-key-xyz", local: "llama-key-123", rcon: "rcon-pass-456" };
const APP = "app-1";
const name = {
  anthropic: credentialName(APP, "anthropic", "https://api.anthropic.com"),
  openai: credentialName(APP, "openai", "https://api.openai.com/v1"),
  local: credentialName(APP, "local", "http://localhost:8080"),
  rcon: credentialName(APP, "rcon", "127.0.0.1:27015"),
};

/** An older version's config.json: every credential in plaintext, the Claude one inactive. */
const legacy = () => ({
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

const configFile = () => join(home, "config.json");
const credsFile = () => join(home, "credentials.json");
const write = (config: unknown) => writeFileSync(configFile(), JSON.stringify(config, null, 2));
const onDisk = () => readFileSync(configFile(), "utf8");
const mode = (path: string) => statSync(path).mode & 0o777;
const posix = process.platform !== "win32";

function expectSecretFree(text: string) {
  for (const value of Object.values(SECRETS)) expect(text).not.toContain(value);
  expect(text).not.toContain("apiKey");
  expect(text).not.toContain("password");
}

function run(store: MemoryStore, extra: ConfigOptions = {}) {
  const warnings: string[] = [];
  const options: ConfigOptions = { store, env: {}, warn: (line) => warnings.push(line), ...extra };
  return { warnings, load: () => loadConfig(options), options };
}

test("every credential in an old config.json moves to the store, inactive backends' too", async () => {
  write(legacy());
  const store = new MemoryStore();
  const { load, warnings } = run(store);
  const config = (await load())!;
  expect(config.local?.apiKey).toBe(SECRETS.local);
  expect(config.openai?.apiKey).toBe(SECRETS.openai);
  expect(config.apiKey).toBe(SECRETS.anthropic);
  expect(config.rcon.password).toBe(SECRETS.rcon);
  for (const slot of ["anthropic", "openai", "local", "rcon"] as const) expect(store.values.get(name[slot])).toBe(SECRETS[slot]);
  expectSecretFree(onDisk());
  expect(JSON.parse(onDisk()).keys).toEqual({ anthropic: true, openai: true, local: true, rcon: true });
  if (posix) expect(mode(configFile())).toBe(0o600);
  expect(warnings).toEqual([]);
  expect(existsSync(credsFile())).toBe(false);

  // The next start reads them from the store alone.
  const again = (await run(store).load())!;
  expect(again.local?.apiKey).toBe(SECRETS.local);
  expect(again.rcon.password).toBe(SECRETS.rcon);
});

test("an unavailable store: a warning, the private 0600 file, and the store again at a later start", async () => {
  write(legacy());
  const store = new MemoryStore();
  store.fail = "no Secret Service on the bus";
  const { load, warnings } = run(store);
  const config = (await load())!;
  expect(config.local?.apiKey).toBe(SECRETS.local);
  expectSecretFree(onDisk());
  expect(Object.keys(JSON.parse(readFileSync(credsFile(), "utf8"))).sort()).toEqual(Object.values(name).sort());
  if (posix) expect(mode(credsFile())).toBe(0o600);
  expect(warnings.length).toBeGreaterThan(0);
  expect(warnings.join("\n")).toContain("credentials.json");
  for (const value of Object.values(SECRETS)) expect(warnings.join("\n")).not.toContain(value);

  // Still locked: read from the file, with a warning.
  const locked = run(store);
  expect((await locked.load())!.rcon.password).toBe(SECRETS.rcon);
  expect(locked.warnings.join("\n")).toContain("credentials.json");

  store.fail = null;
  const later = run(store);
  expect((await later.load())!.apiKey).toBe(SECRETS.anthropic);
  expect(store.values.get(name.anthropic)).toBe(SECRETS.anthropic);
  expect(existsSync(credsFile())).toBe(false);
  expect(later.warnings).toEqual([]);
});

test("a read-back mismatch or a conflict keeps the original config.json", async () => {
  write(legacy());
  const original = onDisk();
  const store = new MemoryStore();
  store.mangle = true;
  const mismatch = run(store);
  expect((await mismatch.load())!.apiKey).toBe(SECRETS.anthropic);
  expect(onDisk()).toBe(original);
  expect(mismatch.warnings.join("\n")).toContain("left as it was");

  const other = new MemoryStore();
  other.values.set(name.openai, "a-different-key");
  const conflict = run(other);
  expect((await conflict.load())!.openai?.apiKey).toBe(SECRETS.openai);
  expect(onDisk()).toBe(original);
  expect(other.values.get(name.openai)).toBe("a-different-key");
  expect(conflict.warnings.join("\n")).toContain("different OpenAI-compatible API key");
  for (const value of [...Object.values(SECRETS), "a-different-key"]) expect(conflict.warnings.join("\n")).not.toContain(value);
});

test("a failed rewrite keeps the original; the next start finishes the move", async () => {
  write(legacy());
  const original = onDisk();
  const store = new MemoryStore();
  const failing = run(store, {
    rename: () => {
      throw new Error("disk full");
    },
  });
  expect((await failing.load())!.rcon.password).toBe(SECRETS.rcon);
  expect(onDisk()).toBe(original);
  expect(failing.warnings.join("\n")).toContain("disk full");

  // Interrupted after the store took them: the same values there are no conflict.
  const retry = run(store);
  expect((await retry.load())!.rcon.password).toBe(SECRETS.rcon);
  expectSecretFree(onDisk());
  expect(retry.warnings).toEqual([]);
});

test("read-only loading (eval:planets) migrates and writes nothing", async () => {
  write(legacy());
  const original = onDisk();
  const store = new MemoryStore();
  const config = (await run(store, { readOnly: true }).load())!;
  expect(config.local?.apiKey).toBe(SECRETS.local);
  expect(onDisk()).toBe(original);
  expect(store.values.size).toBe(0);
});

test("the store comes before the environment, the environment before credentials.json", async () => {
  write({ ...legacy(), apiKey: undefined, local: { ...legacy().local, apiKey: undefined }, openai: undefined, rcon: { host: "127.0.0.1", port: 27015 }, keys: { rcon: true, local: true } });
  const store = new MemoryStore();
  writeFileSync(credsFile(), JSON.stringify({ [name.rcon]: "file-pass", [name.local]: "file-key" }));
  const env = { AI_ENGINEER_RCON_PASSWORD: "env-pass", AI_ENGINEER_ANTHROPIC_API_KEY: "env-anthropic" };
  const first = (await run(store, { env }).load())!;
  expect(first.rcon.password).toBe("env-pass");
  // A slot with nothing saved still takes its variable.
  expect(first.apiKey).toBe("env-anthropic");
  // Only in the file: read from it, and moved to the store now that it works.
  expect(first.local?.apiKey).toBe("file-key");
  expect(store.values.get(name.local)).toBe("file-key");
  store.values.set(name.rcon, "store-pass");
  expect((await run(store, { env }).load())!.rcon.password).toBe("store-pass");
});

test("a locked store never turns a saved credential into none", async () => {
  write({ ...legacy(), apiKey: undefined, local: { ...legacy().local, apiKey: undefined }, openai: { ...legacy().openai, apiKey: undefined }, rcon: { host: "127.0.0.1", port: 27015 }, keys: { rcon: true, local: true, openai: true } });
  const store = new MemoryStore();
  store.fail = "the collection is locked";
  const locked = run(store, { env: { AI_ENGINEER_RCON_PASSWORD: "env-pass" } });
  const error = await locked.load().catch((e) => e);
  expect(error).toBeInstanceOf(CredentialError);
  expect((error as CredentialError).slot).toBe("local");
  expect((error as CredentialError).message).toContain("AI_ENGINEER_LOCAL_API_KEY");
  expect((error as CredentialError).message).toContain("locked");
  expect((error as CredentialError).config.local?.model).toBe("qwen");

  // An inactive backend's missing key is only a warning.
  const env = { AI_ENGINEER_RCON_PASSWORD: "env-pass", AI_ENGINEER_LOCAL_API_KEY: "env-local" };
  const inactive = run(store, { env });
  expect((await inactive.load())!.local?.apiKey).toBe("env-local");
  expect(inactive.warnings.join("\n")).toContain("OpenAI-compatible API key");

  // Nothing anywhere for a keyed local server: still an error, not a free server.
  store.fail = null;
  expect(await run(store, { env: { AI_ENGINEER_RCON_PASSWORD: "p" } }).load().catch((e) => e)).toBeInstanceOf(CredentialError);
});

test("Claude without any key still asks for setup", async () => {
  write({ ...legacy(), provider: "anthropic", apiKey: "" });
  expect(await run(new MemoryStore()).load()).toBeNull();
});

test("setup's key question never shows the key: Enter keeps, - removes, text replaces", () => {
  const asked: string[] = [];
  const answer = (reply: string) => (question: string) => (asked.push(question), reply);
  expect(askSecret("API key", true, true, answer(""))).toEqual({ keep: true });
  expect(askSecret("API key", true, true, answer("-"))).toEqual({ remove: true });
  expect(askSecret("API key", true, true, answer(" new-key "))).toEqual({ value: "new-key" });
  expect(askSecret("API key", false, true, answer(""))).toEqual({ remove: true });
  // A required one can't be removed: "-" is just what was typed.
  expect(askSecret("Password", true, false, answer("-"))).toEqual({ value: "-" });
  expect(asked[0]).toBe("API key [Enter keeps the saved one, - removes it]: ");
  for (const question of asked) for (const value of Object.values(SECRETS)) expect(question).not.toContain(value);
});

test("saves keep, replace and remove keys in the store; config.json stays secret-free", async () => {
  write(legacy());
  const store = new MemoryStore();
  const { options } = run(store);
  const previous = (await loadConfig(options))!;
  const next = (change: (c: Config) => void) => {
    const config = structuredClone(previous);
    change(config);
    return config;
  };

  // Keep: everything as it was.
  await saveConfig(next(() => {}), { ...options, previous });
  expect(store.values.get(name.openai)).toBe(SECRETS.openai);
  expectSecretFree(onDisk());

  // Replace.
  await saveConfig(next((c) => (c.openai!.apiKey = "sk-rotated")), { ...options, previous });
  expect(store.values.get(name.openai)).toBe("sk-rotated");
  expect(onDisk()).not.toContain("sk-rotated");
  expectSecretFree(onDisk());

  // Remove.
  const removed = next((c) => {
    c.openai!.apiKey = undefined;
    delete c.keys!.openai;
  });
  await saveConfig(removed, { ...options, previous });
  expect(store.values.has(name.openai)).toBe(false);
  expect(JSON.parse(onDisk()).keys.openai).toBeUndefined();

  // A new server address: the old address's key goes, none is forwarded.
  const moved = next((c) => {
    c.local = { ...c.local!, url: "http://other:8080", apiKey: undefined };
    delete c.keys!.local;
  });
  await saveConfig(moved, { ...options, previous });
  expect(store.values.has(name.local)).toBe(false);
  expect(store.values.has(credentialName(APP, "local", "http://other:8080"))).toBe(false);

  // Marked as saved but unreadable right now (value unknown): left alone.
  const unknown = next((c) => (c.apiKey = ""));
  await saveConfig(unknown, { ...options, previous });
  expect(store.values.get(name.anthropic)).toBe(SECRETS.anthropic);
  expectSecretFree(onDisk());
  if (posix) expect(mode(configFile())).toBe(0o600);
});

test("setup's plaintext fallback only by opt-in", async () => {
  write(legacy());
  const store = new MemoryStore();
  const { options, warnings } = run(store);
  const previous = (await loadConfig(options))!;
  store.fail = "locked";
  const rotated = structuredClone(previous);
  rotated.apiKey = "sk-ant-rotated-key-0123456789abcdef";
  await saveConfig(rotated, { ...options, previous, allowFallback: () => false });
  expect(existsSync(credsFile())).toBe(false);
  expect(warnings.join("\n")).toContain("AI_ENGINEER_ANTHROPIC_API_KEY");
  expectSecretFree(onDisk());

  await saveConfig(rotated, { ...options, previous, allowFallback: (slot) => slot === "anthropic" });
  expect(JSON.parse(readFileSync(credsFile(), "utf8"))[name.anthropic]).toBe("sk-ant-rotated-key-0123456789abcdef");
  if (posix) expect(mode(credsFile())).toBe(0o600);
  expect(onDisk()).not.toContain("rotated");
  for (const value of [...Object.values(SECRETS), "sk-ant-rotated-key-0123456789abcdef"]) expect(warnings.join("\n")).not.toContain(value);
});
