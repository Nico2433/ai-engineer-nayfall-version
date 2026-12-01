// Regressions from the model-picker review: plaintext keys not moved yet, profile validation, safe labels.
import { test, expect, beforeEach, afterEach } from "bun:test";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { loadConfig, SaveError, saveConfig, type Config } from "../src/config";
import { listProfiles, modelAlias, Profiles, publicProfile } from "../src/profiles";
import { MemoryStore } from "./fakes";

let home: string;
let previousHome: string | undefined;
beforeEach(() => {
  previousHome = process.env.AI_ENGINEER_HOME;
  home = mkdtempSync(join(tmpdir(), "aie-psafety-"));
  process.env.AI_ENGINEER_HOME = home;
});
afterEach(() => {
  if (previousHome === undefined) delete process.env.AI_ENGINEER_HOME;
  else process.env.AI_ENGINEER_HOME = previousHome;
  rmSync(home, { recursive: true, force: true });
});

const LOCAL = "http://127.0.0.1:9999";
const OTHER = "http://127.0.0.1:9998";
const configFile = () => join(home, "config.json");
const noEnv = {};

/** A config.json whose local key couldn't be moved to the store yet (still in plaintext), with another profile. */
function plaintextOnDisk(): Config {
  const config: Config = {
    provider: "local",
    local: { url: LOCAL, model: "qwen", context: 32768, think: true, apiKey: "SENTINEL-plain" },
    openai: { url: "https://api.openai.com/v1", model: "gpt-5-mini", context: 128000, think: false },
    profiles: [{ name: "local-other", backend: "local", url: OTHER, model: "other", context: 16384, think: true }],
    apiKey: "",
    model: "sonnet",
    effort: "medium",
    rcon: { host: "127.0.0.1", port: 27015, password: "" },
    appId: "app-1",
    credentials: { openai: { endpoint: "https://api.openai.com/v1", source: "none" } },
  };
  writeFileSync(configFile(), JSON.stringify(config));
  return structuredClone(config);
}

test("a key still only in config.json is never dropped by moving its block to another address", async () => {
  const config = plaintextOnDisk();
  const profiles = new Profiles(config, { store: new MemoryStore(), env: noEnv });
  await expect(profiles.commit(await profiles.prepare("local-other"))).rejects.toBeInstanceOf(SaveError);
  // Nothing changed: the key is still on disk and in use.
  expect(JSON.parse(readFileSync(configFile(), "utf8")).local.apiKey).toBe("SENTINEL-plain");
  expect(config.local?.url).toBe(LOCAL);
  // Switching to another backend keeps the block (and its key) as it is; switching back finds the key again.
  await profiles.commit(await profiles.prepare("openai-gpt-5-mini"));
  expect(JSON.parse(readFileSync(configFile(), "utf8")).local.apiKey).toBe("SENTINEL-plain");
  const back = await profiles.prepare("local-qwen");
  expect(back.settings.local?.apiKey).toBe("SENTINEL-plain");
  await profiles.commit(back);
  expect(config.provider).toBe("local");
  // Setup replacing the address is refused the same way.
  const moved = { ...structuredClone(config), local: { ...config.local!, url: OTHER } };
  await expect(saveConfig(moved, { store: new MemoryStore(), env: noEnv, changes: { local: { value: "new" } } })).rejects.toBeInstanceOf(SaveError);
  expect(JSON.parse(readFileSync(configFile(), "utf8")).local).toMatchObject({ url: LOCAL, apiKey: "SENTINEL-plain" });
});

/** A settings file (plaintext RCON password: moved to the fake store on load) with the given profiles. */
function withProfiles(profiles: unknown[]) {
  writeFileSync(
    configFile(),
    JSON.stringify({
      provider: "local",
      local: { url: LOCAL, model: "qwen", context: 32768, think: true },
      apiKey: "",
      model: "sonnet",
      effort: "medium",
      rcon: { host: "127.0.0.1", port: 27015, password: "SENTINEL-rcon" },
      appId: "app-1",
      profiles,
    }),
  );
}
const OK = { name: "local-ok", backend: "local", url: OTHER + "/", model: "ok", context: 8192, think: false, apiKey: "SENTINEL-key", extra: { x: 1 }, credential: { endpoint: OTHER, source: "saved", id: "g1", junk: 1 } };

test("unusable profiles are left out with a warning, never silently, and config.json keeps them until fixed", async () => {
  const store = new MemoryStore();
  withProfiles([
    { name: "local-userinfo", backend: "local", url: "http://user:pw@127.0.0.1:1", model: "m" },
    { name: "local-query", backend: "local", url: "http://127.0.0.1:1/?key=SENTINEL-q", model: "m" },
    { name: "local-ftp", backend: "local", url: "ftp://127.0.0.1", model: "m" },
    { name: "claude-sonnet", backend: "local", url: OTHER, model: "m" },
    { name: "Bad Name", backend: "local", url: OTHER, model: "m" },
    { name: "x".repeat(65), backend: "local", url: OTHER, model: "m" },
    // A declared binding that's malformed, or for another address, or with user info: the whole profile is refused,
    // never read as a keyless one.
    { name: "local-badbinding", backend: "local", url: OTHER, model: "m", credential: { endpoint: OTHER, source: "kept" } },
    { name: "local-otherbinding", backend: "local", url: OTHER, model: "m", credential: { endpoint: LOCAL, source: "saved", id: "g2" } },
    { name: "local-secretbinding", backend: "local", url: OTHER, model: "m", credential: { endpoint: "http://user:SENTINEL-pw@127.0.0.1:9998", source: "saved", id: "g3" } },
    OK,
  ]);
  const original = readFileSync(configFile(), "utf8");
  const warnings: string[] = [];
  const config = (await loadConfig({ store, env: noEnv, warn: (l) => warnings.push(l) }))!;
  expect(config.profiles).toEqual([
    { name: "local-ok", backend: "local", url: OTHER, model: "ok", context: 8192, think: false, credential: { endpoint: OTHER, source: "saved", id: "g1" } },
  ]);
  const profileWarnings = warnings.filter((w) => w.startsWith("model profile"));
  expect(profileWarnings).toHaveLength(9);
  for (const name of ["local-userinfo", "local-query", "local-ftp", "claude-sonnet", "number 5", "number 6", "local-badbinding", "local-otherbinding", "local-secretbinding"])
    expect(profileWarnings.some((w) => w.startsWith(`model profile ${name.startsWith("number") ? name : `"${name}"`}:`))).toBe(true);
  expect(warnings.join("\n")).not.toContain("SENTINEL");
  expect(warnings.join("\n")).not.toContain("user:");
  // Nothing is written over them: not by the key move at load, not by a later save.
  expect(readFileSync(configFile(), "utf8")).toBe(original);
  await expect(saveConfig(config, { store, env: noEnv })).rejects.toBeInstanceOf(SaveError);
  expect(readFileSync(configFile(), "utf8")).toBe(original);
});

test("valid profiles are saved field by field; one that's invalid in memory fails the save instead of vanishing", async () => {
  const store = new MemoryStore();
  withProfiles([OK]);
  const config = (await loadConfig({ store, env: noEnv }))!;
  (config.profiles![0] as Record<string, unknown>).apiKey = "SENTINEL-memory";
  await saveConfig(config, { store, env: noEnv });
  const disk = readFileSync(configFile(), "utf8");
  expect(disk).not.toContain("SENTINEL");
  expect(disk).not.toContain("extra");
  expect(disk).not.toContain("junk");
  expect(JSON.parse(disk).profiles[0].credential).toEqual({ endpoint: OTHER, source: "saved", id: "g1" });
  config.profiles![0]!.url = "http://user:pw@127.0.0.1:1";
  await expect(saveConfig(config, { store, env: noEnv })).rejects.toBeInstanceOf(SaveError);
  expect(readFileSync(configFile(), "utf8")).toBe(disk);
});

test("generated names fit the 64-character limit, collision suffix included, and survive a save", async () => {
  const long = "a".repeat(120);
  const config: Config = {
    provider: "local",
    local: { url: LOCAL, model: long, context: 32768, think: true },
    openai: { url: "https://api.openai.com/v1", model: "gpt-5-mini", context: 128000, think: false },
    profiles: [{ name: `local-${long}`.slice(0, 64), backend: "local", url: OTHER, model: long, context: 16384, think: true, credential: { endpoint: OTHER, source: "saved", id: "g1" } }],
    apiKey: "",
    model: "sonnet",
    effort: "medium",
    rcon: { host: "127.0.0.1", port: 27015, password: "" },
    appId: "app-1",
    credentials: { openai: { endpoint: "https://api.openai.com/v1", source: "none" } },
  };
  const names = listProfiles(config, noEnv).map((p) => p.name);
  expect(names.every((n) => n.length <= 64)).toBe(true);
  expect(names).toContain(`local-${long}`.slice(0, 62) + "-2");
  const profiles = new Profiles(config, { store: new MemoryStore(), env: noEnv });
  await profiles.commit(await profiles.prepare("openai-gpt-5-mini"));
  const saved = JSON.parse(readFileSync(configFile(), "utf8"));
  expect(saved.profiles.map((p: { name: string }) => p.name).sort()).toEqual(names.filter((n) => n.startsWith("local-") || n.startsWith("openai-")).sort());
  expect(saved.profiles.find((p: { url: string }) => p.url === OTHER).credential).toEqual({ endpoint: OTHER, source: "saved", id: "g1" });
});

test("a model id that is a path or an address never shows its host in a name or label", () => {
  expect(modelAlias("qwen3:4b")).toBe("qwen3:4b");
  expect(modelAlias("openai/gpt-4o")).toBe("gpt-4o");
  expect(modelAlias("https://evil.example/models/x.gguf?token=s")).toBe("x.gguf");
  expect(modelAlias("https://evil.example")).toBe("model");
  expect(modelAlias("10.0.0.5:8080")).toBe("model");
  expect(modelAlias("user@secret.host.example.com")).toBe("model");
  expect(modelAlias("C:\\models\\private\\llama.gguf")).toBe("llama.gguf");
  const config: Config = {
    provider: "local",
    local: { url: LOCAL, model: "https://evil.example/models/x.gguf?token=s", context: 32768, think: true },
    apiKey: "",
    model: "sonnet",
    effort: "medium",
    rcon: { host: "127.0.0.1", port: 27015, password: "" },
    appId: "app-1",
  };
  const payload = JSON.stringify(listProfiles(config, noEnv).map(publicProfile));
  expect(payload).toBe('[{"name":"local-x.gguf","label":"x.gguf (local)"}]');
});
