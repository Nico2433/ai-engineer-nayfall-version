import { test, expect, beforeEach, afterEach } from "bun:test";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import Anthropic from "@anthropic-ai/sdk";
import { ANTHROPIC_ENDPOINT, CredentialError, saveConfig, type Config } from "../src/config";
import { credentialName } from "../src/credentials";
import { activeName, attach, createBackend, detach, listProfiles, materialize, Profiles, publicProfile } from "../src/profiles";
import { MemoryStore } from "./fakes";

// A temp data folder and an in-memory store: never the real keyring or the owner's config.
let home: string;
let previousHome: string | undefined;
beforeEach(() => {
  previousHome = process.env.AI_ENGINEER_HOME;
  home = mkdtempSync(join(tmpdir(), "aie-profiles-"));
  process.env.AI_ENGINEER_HOME = home;
});
afterEach(() => {
  if (previousHome === undefined) delete process.env.AI_ENGINEER_HOME;
  else process.env.AI_ENGINEER_HOME = previousHome;
  rmSync(home, { recursive: true, force: true });
});

const APP = "app-1";
const LOCAL = "http://127.0.0.1:9999";
const OTHER = "http://127.0.0.1:9998";
const OPENAI = "https://api.openai.com/v1";
const noEnv = {};

/** Settings as loadConfig gives them: the active backend's key in memory, every slot bound to generation g0. */
const settings = (): Config => ({
  provider: "local",
  local: { url: LOCAL, model: "qwen3:4b", context: 32768, think: true, apiKey: "SENTINEL-local" },
  openai: { url: OPENAI, model: "gpt-5-mini", context: 128000, think: false },
  apiKey: "",
  model: "sonnet",
  effort: "medium",
  humor: 2,
  rcon: { host: "127.0.0.1", port: 27015, password: "SENTINEL-rcon" },
  appId: APP,
  credentials: {
    anthropic: { endpoint: ANTHROPIC_ENDPOINT, source: "saved", id: "g0", envAllowed: true },
    local: { endpoint: LOCAL, source: "saved", id: "g0" },
    openai: { endpoint: OPENAI, source: "saved", id: "g0", envAllowed: true },
    rcon: { endpoint: "127.0.0.1:27015", source: "saved", id: "g0", envAllowed: true },
  },
});
const filled = () => {
  const store = new MemoryStore();
  store.values.set(credentialName(APP, "anthropic", ANTHROPIC_ENDPOINT, "g0"), "SENTINEL-claude");
  store.values.set(credentialName(APP, "local", LOCAL, "g0"), "SENTINEL-local");
  store.values.set(credentialName(APP, "openai", OPENAI, "g0"), "SENTINEL-openai");
  store.values.set(credentialName(APP, "rcon", "127.0.0.1:27015", "g0"), "SENTINEL-rcon");
  return store;
};

test("the legacy selection is a profile and stays active; Claude models are listed when keyed", () => {
  const config = settings();
  expect(listProfiles(config, noEnv).map((p) => p.name)).toEqual(["claude-sonnet", "claude-haiku", "claude-opus", "local-qwen3-4b", "openai-gpt-5-mini"]);
  expect(activeName(config)).toBe("local-qwen3-4b");
  // Listing changes nothing and reads no key.
  expect(config.profiles).toBeUndefined();
  config.provider = "anthropic";
  config.model = "haiku";
  expect(activeName(config)).toBe("claude-haiku");
});

test("no Claude key: no Claude profiles, and Claude can't be built without one", async () => {
  const config = settings();
  delete config.credentials!.anthropic;
  expect(listProfiles(config, noEnv).some((p) => p.backend === "anthropic")).toBe(false);
  // Its variable counts as a key for the default endpoint.
  expect(listProfiles(config, { AI_ENGINEER_ANTHROPIC_API_KEY: "x" }).some((p) => p.backend === "anthropic")).toBe(true);
  // A removed key isn't a key.
  config.credentials!.anthropic = { endpoint: ANTHROPIC_ENDPOINT, source: "none" };
  expect(listProfiles(config, { AI_ENGINEER_ANTHROPIC_API_KEY: "x" }).some((p) => p.backend === "anthropic")).toBe(false);
  expect(() => createBackend({ name: "claude-sonnet", label: "Claude", backend: "anthropic", model: "sonnet" }, undefined, config)).toThrow(CredentialError);
});

test("the same model name on two backends, and on two servers, gets unique names that stay", () => {
  const config = settings();
  config.openai!.model = "qwen3:4b";
  config.profiles = [{ name: "local-qwen3-4b", backend: "local", url: OTHER, model: "qwen3:4b", context: 16384, think: true }];
  const names = listProfiles(config, noEnv).filter((p) => p.backend !== "anthropic").map((p) => p.name);
  expect(names).toEqual(["local-qwen3-4b", "local-qwen3-4b-2", "openai-qwen3-4b"]);
  materialize(config);
  expect(config.profiles.map((p) => p.name)).toEqual(names);
  // Named once: the same names on the next start, whatever order.
  config.profiles.reverse();
  expect(listProfiles(config, noEnv).filter((p) => p.backend !== "anthropic").map((p) => p.name).sort()).toEqual(names);
  expect(activeName(config)).toBe("local-qwen3-4b-2");
});

test("the public projection is the name and label only", () => {
  const config = settings();
  config.profiles = [{ name: "openai-other", backend: "openai", url: "https://user.example/v1", model: "m", context: 8192, think: false, credential: { endpoint: "https://user.example/v1", source: "saved", id: "g9" } }];
  const payload = listProfiles(config, noEnv).map(publicProfile);
  expect(payload).toEqual([
    { name: "claude-sonnet", label: "Claude Sonnet 5.5" },
    { name: "claude-haiku", label: "Claude Haiku 5.5" },
    { name: "claude-opus", label: "Claude Opus 5.5" },
    { name: "openai-other", label: "m (OpenAI-compatible API)" },
    { name: "local-qwen3-4b", label: "qwen3:4b (local)" },
    { name: "openai-gpt-5-mini", label: "gpt-5-mini (OpenAI-compatible API)" },
  ]);
  const json = JSON.stringify(payload);
  for (const secret of ["http", "example", "g9", "SENTINEL", "127.0.0.1"]) expect(json).not.toContain(secret);
});

test("each backend gets its adapter, with paid/free, context, effort and cheats", () => {
  const base = { effort: "high" as const, humor: 1 as const, model: "sonnet" as const };
  const claude = createBackend({ name: "claude-opus", label: "Claude Opus 5.5", backend: "anthropic", model: "opus" }, "SENTINEL-claude", base);
  expect(claude.api).toBeInstanceOf(Anthropic);
  expect((claude.api as unknown as Anthropic).baseURL).toBe(ANTHROPIC_ENDPOINT);
  expect(claude.family).toBe("claude");
  expect(claude.settings).toEqual({ provider: "anthropic", model: "opus", effort: "high", humor: 1 });

  const local = createBackend({ name: "local-q", label: "q", backend: "local", url: LOCAL + "/", model: "q", context: 32768, think: false, cheats: true }, undefined, base);
  expect(local.api).toBeInstanceOf(Anthropic);
  expect((local.api as unknown as Anthropic).baseURL).toBe(LOCAL);
  expect((local.api as unknown as Anthropic).apiKey).toBe("ollama"); // keyless: a dummy key
  expect(local.family).toBe("plain");
  expect(local.settings).toEqual({ provider: "local", model: "sonnet", effort: "high", humor: 1, local: { url: LOCAL, model: "q", context: 32768, think: false, cheats: true } });

  const openai = createBackend({ name: "openai-m", label: "m", backend: "openai", url: OPENAI, model: "m", context: 128000, think: false }, "SENTINEL-openai", base);
  expect(openai.api).not.toBeInstanceOf(Anthropic);
  expect(openai.settings.openai).toEqual({ url: OPENAI, model: "m", context: 128000, think: false, apiKey: "SENTINEL-openai" });
});

test("an inactive profile's key is read only when it's prepared; a keyed one never runs keyless", async () => {
  const store = filled();
  const profiles = new Profiles(settings(), { store, env: noEnv });
  profiles.list();
  expect(store.touched).toEqual([]);
  const openai = await profiles.prepare("openai-gpt-5-mini");
  expect(openai.settings.openai?.apiKey).toBe("SENTINEL-openai");
  expect(store.touched).toEqual([credentialName(APP, "openai", OPENAI, "g0")]);
  // The active one's key is already in memory.
  expect((await profiles.prepare("local-qwen3-4b")).settings.local?.apiKey).toBe("SENTINEL-local");
  expect(store.touched.length).toBe(1);

  // The key went missing from the store: an error, not a free model.
  store.values.delete(credentialName(APP, "openai", OPENAI, "g0"));
  await expect(profiles.prepare("openai-gpt-5-mini")).rejects.toBeInstanceOf(CredentialError);
  await expect(profiles.prepare("nope")).rejects.toThrow('no model called "nope"');
});

test("a keyless local server needs no credential", async () => {
  const config = settings();
  config.profiles = [{ name: "local-free", backend: "local", url: OTHER, model: "free", context: 32768, think: true }];
  const store = filled();
  const backend = await new Profiles(config, { store, env: noEnv }).prepare("local-free");
  expect(backend.settings.local?.apiKey).toBeUndefined();
  expect((backend.api as unknown as Anthropic).apiKey).toBe("ollama");
});

test("switching saves the active profile without secrets; the old model keeps its own key binding", async () => {
  const store = filled();
  const config = settings();
  const profiles = new Profiles(config, { store, env: noEnv });
  await profiles.commit(await profiles.prepare("openai-gpt-5-mini"));
  const disk = readFileSync(join(home, "config.json"), "utf8");
  expect(disk).not.toContain("SENTINEL");
  const saved = JSON.parse(disk);
  expect(saved.activeProfile).toBe("openai-gpt-5-mini");
  expect(saved.provider).toBe("openai");
  expect(saved.local.url).toBe(LOCAL); // the local block stays: its endpoint and binding didn't change
  expect(config.openai?.apiKey).toBe("SENTINEL-openai");
  expect(profiles.active).toBe("openai-gpt-5-mini");

  // Now a local model on another server: the first one's binding moves onto its profile.
  config.profiles!.push({ name: "local-other", backend: "local", url: OTHER, model: "other", context: 16384, think: true });
  await profiles.commit(await profiles.prepare("local-other"));
  expect(config.local?.url).toBe(OTHER);
  expect(config.credentials?.local).toBeUndefined();
  expect(config.profiles!.find((p) => p.name === "local-qwen3-4b")?.credential).toEqual({ endpoint: LOCAL, source: "saved", id: "g0" });
  // And back: its key read from the store again, its binding back in use.
  await profiles.commit(await profiles.prepare("local-qwen3-4b"));
  expect(config.local).toEqual({ url: LOCAL, model: "qwen3:4b", context: 32768, think: true, apiKey: "SENTINEL-local" });
  expect(config.credentials?.local).toEqual({ endpoint: LOCAL, source: "saved", id: "g0" });
  expect(config.profiles!.find((p) => p.name === "local-qwen3-4b")?.credential).toBeUndefined();
  expect(readFileSync(join(home, "config.json"), "utf8")).not.toContain("SENTINEL");
});

test("setup adds a model on a new server without dropping the old one or its key", async () => {
  const store = filled();
  const previous = settings();
  const kept = structuredClone(previous);
  detach(kept);
  const config: Config = { ...structuredClone(previous), local: { url: OTHER, model: "new", context: 32768, think: true }, profiles: kept.profiles };
  materialize(config);
  attach(config);
  await saveConfig(config, { store, env: noEnv, previous, changes: { local: { value: "SENTINEL-new" } }, generation: () => "g1" });
  expect(config.profiles!.map((p) => p.name)).toEqual(["local-qwen3-4b", "openai-gpt-5-mini", "local-new"]);
  expect(config.profiles![0]!.credential).toEqual({ endpoint: LOCAL, source: "saved", id: "g0" });
  // The old server's key is still there for its profile; the new one is bound to the new address.
  expect(store.values.get(credentialName(APP, "local", LOCAL, "g0"))).toBe("SENTINEL-local");
  expect(config.credentials?.local).toEqual({ endpoint: OTHER, source: "saved", id: "g1" });
  const profiles = new Profiles(config, { store, env: noEnv });
  expect((await profiles.prepare("local-qwen3-4b")).settings.local?.apiKey).toBe("SENTINEL-local");
});
