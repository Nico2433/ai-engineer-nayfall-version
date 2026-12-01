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

test("profiles with unusable addresses or unknown names are dropped; only known fields are kept and saved", async () => {
  const store = new MemoryStore();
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
      profiles: [
        { name: "local-userinfo", backend: "local", url: "http://user:pw@127.0.0.1:1", model: "m" },
        { name: "local-query", backend: "local", url: "http://127.0.0.1:1/?key=SENTINEL-q", model: "m" },
        { name: "local-ftp", backend: "local", url: "ftp://127.0.0.1", model: "m" },
        { name: "claude-sonnet", backend: "local", url: OTHER, model: "m" },
        { name: "Bad Name", backend: "local", url: OTHER, model: "m" },
        { name: "local-ok", backend: "local", url: OTHER + "/", model: "ok", context: 8192, think: false, apiKey: "SENTINEL-key", extra: { x: 1 }, credential: { endpoint: OTHER, source: "saved", id: "g1", junk: 1 } },
      ],
    }),
  );
  const config = (await loadConfig({ store, env: noEnv }))!;
  expect(config.profiles).toEqual([
    { name: "local-ok", backend: "local", url: OTHER, model: "ok", context: 8192, think: false, credential: { endpoint: OTHER, source: "saved", id: "g1" } },
  ]);
  // Whatever is put on a profile in memory, config.json gets only its fields.
  (config.profiles![0] as Record<string, unknown>).apiKey = "SENTINEL-memory";
  await saveConfig(config, { store, env: noEnv });
  const disk = readFileSync(configFile(), "utf8");
  expect(disk).not.toContain("SENTINEL");
  expect(disk).not.toContain("extra");
  expect(disk).not.toContain("junk");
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
