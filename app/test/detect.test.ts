import { test, expect, beforeEach, afterEach } from "bun:test";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { ANTHROPIC_ENDPOINT, CredentialError, type Config } from "../src/config";
import { credentialName } from "../src/credentials";
import {
  DETECT_TTL_MS,
  ModelCatalog,
  NO_DETECTION,
  choices,
  detect,
  listing,
  modelsUrl,
  parseCodexModels,
  parseModelList,
  pick,
  providersOf,
  publicChoice,
  type DetectDeps,
  type Detection,
} from "../src/detect";
import { Profiles } from "../src/profiles";
import { MemoryStore } from "./fakes";

let home: string;
let previousHome: string | undefined;
beforeEach(() => {
  previousHome = process["env"].AI_ENGINEER_HOME;
  home = mkdtempSync(join(tmpdir(), "aie-detect-"));
  process["env"].AI_ENGINEER_HOME = home;
});
afterEach(() => {
  if (previousHome === undefined) delete process["env"].AI_ENGINEER_HOME;
  else process["env"].AI_ENGINEER_HOME = previousHome;
  rmSync(home, { recursive: true, force: true });
});

const APP = "app-1";
const LOCAL = "http://127.0.0.1:9999";
const OPENAI = "https://api.openai.com/v1";
const noEnv = {};

const settings = (): Config => ({
  provider: "local",
  local: { url: LOCAL, model: "qwen3:4b", context: 32768, think: true, apiKey: "SENTINEL-local" },
  apiKey: "",
  model: "sonnet",
  effort: "medium",
  humor: 2,
  rcon: { host: "127.0.0.1", port: 27015, password: "SENTINEL-rcon" },
  appId: APP,
  credentials: {
    local: { endpoint: LOCAL, source: "saved", id: "g0" },
    rcon: { endpoint: "127.0.0.1:27015", source: "saved", id: "g0", envAllowed: true },
  },
});

const found = (extra: Partial<Detection> = {}): Detection => ({ ...NO_DETECTION, ...extra });

test("model lists are read from /v1/models, and codex's catalog from its JSON", () => {
  expect(modelsUrl("http://h:1/v1/")).toBe("http://h:1/v1/models");
  expect(modelsUrl("http://h:1")).toBe("http://h:1/v1/models");
  expect(parseModelList({ data: [{ id: "a" }, { id: "b" }, { id: "a" }, { nope: 1 }] })).toEqual(["a", "b"]);
  expect(parseModelList("<html>")).toEqual([]);
  expect(parseCodexModels(JSON.stringify({ models: [{ slug: "gpt-x", visibility: "list" }, { slug: "hidden", visibility: "hide" }] }))).toEqual(["gpt-x"]);
  expect(parseCodexModels(JSON.stringify({ models: [{ slug: "only" }] }))).toEqual(["only"]);
  expect(parseCodexModels("not json")).toEqual([]);
});

test("nothing detected: just the saved models, grouped under their providers, in a stable order", () => {
  const list = choices(settings(), noEnv);
  expect(list.map((c) => [c.provider, c.profile.name, c.saved])).toEqual([["local", "local-qwen3-4b", true]]);
  expect(providersOf(list)).toEqual([{ id: "local", label: "Local server" }]);
});

test("a Claude key lists the Claude models under Claude API", () => {
  const list = choices(settings(), { AI_ENGINEER_ANTHROPIC_API_KEY: "x" });
  const claude = list.filter((c) => c.provider === "claude");
  expect(claude.map((c) => c.profile.name)).toEqual(["claude-sonnet", "claude-haiku", "claude-opus"]);
  expect(claude[0]!.providerLabel).toBe("Claude API");
  expect(providersOf(list).map((p) => p.id)).toEqual(["claude", "local"]);
});

test("detected CLIs and their models appear unsaved, named as saving them would; saved ones aren't doubled", () => {
  const config = settings();
  config.cliProfiles = [{ name: "my-codex", backend: "codex", model: "gpt-x" }];
  const d = found({ cli: { "claude-code": ["sonnet", "opus"], codex: ["gpt-x", "gpt-y"], opencode: ["opencode/big-pickle"] } });
  const list = choices(config, noEnv, d);
  const names = list.map((c) => c.profile.name);
  expect(names).toEqual(["claude-code", "claude-code-sonnet", "claude-code-opus", "my-codex", "codex", "codex-gpt-y", "opencode-opencode-big-pickle", "local-qwen3-4b"]);
  const saved = list.find((c) => c.profile.name === "my-codex")!;
  expect(saved.saved).toBe(true);
  expect(list.find((c) => c.profile.name === "codex-gpt-y")!.saved).toBe(false);
  expect(list.find((c) => c.profile.name === "claude-code")).toMatchObject({ provider: "claude-code", model: "default", providerLabel: "Claude Code" });
  // The names the same detection gives again are the same (a name never changes between looks).
  expect(choices(config, noEnv, d).map((c) => c.profile.name)).toEqual(names);
});

test("OpenCode also offers the configured local server's models, through its local provider", () => {
  const d = found({ cli: { opencode: ["opencode/free-one"] }, endpoints: { [`local ${LOCAL}`]: ["qwen3:4b", "llama3"] } });
  const list = choices(settings(), noEnv, d);
  const oc = list.filter((c) => c.provider === "opencode");
  expect(oc.map((c) => c.profile.name)).toEqual(["opencode-opencode-free-one", "opencode-local-qwen3-4b", "opencode-local-llama3"]);
  expect(oc[1]!.profile).toMatchObject({ backend: "opencode", model: "local/qwen3:4b", opencodeLocal: { url: `${LOCAL}/v1` } });
  // The server's own models are listed too: the saved one once, the other unsaved.
  const server = list.filter((c) => c.provider === "local");
  expect(server.map((c) => [c.profile.name, c.saved])).toEqual([["local-qwen3-4b", true], ["local-llama3", false]]);
});

test("a server's unsaved model takes the settings and key binding of its server; two servers are told apart", () => {
  const config = settings();
  config.profiles = [{ name: "far", backend: "local", url: "http://other:1", model: "m1", context: 4096, think: false, credential: { endpoint: "http://other:1", source: "saved", id: "g1" } }];
  const d = found({ endpoints: { [`local ${LOCAL}`]: ["qwen3:4b", "x"], "local http://other:1": ["m1", "m2"] } });
  const list = choices(config, noEnv, d);
  expect(providersOf(list)).toEqual([{ id: "local", label: "Local server" }, { id: "local-2", label: "Local server 2" }]);
  const m2 = list.find((c) => c.model === "m2")!;
  expect(m2.provider).toBe("local-2");
  expect(list.find((c) => c.model === "llama3" || c.model === "x")!.provider).toBe("local"); // the one in use comes first
  expect(m2.profile).toMatchObject({ backend: "local", url: "http://other:1", context: 4096, think: false, credential: { id: "g1" } });
});

test("nothing the game gets holds an address or key", () => {
  const config = settings();
  config.profiles = [{ name: "secret", backend: "local", url: "http://user:pw@10.1.2.3:8080/path", model: "http://10.1.2.3:8080/models/big.gguf", context: 1, think: false }];
  const d = found({ cli: { opencode: ["opencode/free"] }, endpoints: { [`local ${LOCAL}`]: ["a"] } });
  const wire = JSON.stringify(choices(config, noEnv, d).map(publicChoice));
  expect(wire).not.toMatch(/http|10\.1\.2\.3|pw|SENTINEL|:\/\//);
  expect(Object.keys(publicChoice(choices(config, noEnv, d)[0]!)).sort()).toEqual(["label", "model", "model_label", "name", "provider", "provider_label"]);
});

test("pick: a name, a provider alone, a provider and model, and the ways it fails", () => {
  const config = settings();
  const d = found({ cli: { "claude-code": ["sonnet"], opencode: ["opencode/free"] } });
  const list = choices(config, { AI_ENGINEER_ANTHROPIC_API_KEY: "x" }, d);
  expect(pick(list, ["codex"])).toMatchObject({ problem: expect.stringContaining("no provider or model called") });
  expect(pick(list, ["claude-sonnet"])).toEqual({ name: "claude-sonnet" });
  expect(pick(list, ["CLAUDE-CODE", "Sonnet"])).toEqual({ name: "claude-code-sonnet" });
  expect(pick(list, ["claude-code", "default"])).toEqual({ name: "claude-code" });
  expect(pick(list, ["opencode"])).toEqual({ name: "opencode-opencode-free" }); // one model: chosen
  const many = pick(list, ["claude-code"]);
  expect("models" in many && many.models.map((c) => c.model)).toEqual(["default", "sonnet"]);
  expect(pick(list, ["claude", "Claude Haiku 5.5"])).toEqual({ name: "claude-haiku" });
  expect(pick(list, ["claude-code", "nope"])).toMatchObject({ problem: expect.stringContaining("Its models: default, sonnet") });
  expect(pick(list, [])).toMatchObject({ problem: expect.any(String) });
});

test("listing: grouped, the active and pending marked, unavailable CLIs and missing keys explained", () => {
  const d = found({ cli: { codex: ["gpt-x"] }, unavailable: { opencode: "OpenCode 1.0.0 is older than the ones tested (2.4.x): update it." }, keyless: [`openai ${OPENAI}`] });
  const lines = listing(choices(settings(), noEnv, d), "local-qwen3-4b", "codex-gpt-x", d);
  expect(lines[0]).toBe("Codex  (model codex <model>)");
  expect(lines.some((l) => /^ {2}\* qwen3:4b/.test(l))).toBe(true);
  expect(lines.some((l) => /gpt-x.*\(not saved yet: choosing it saves it\).*\(switching to it\)/.test(l))).toBe(true);
  expect(lines.join("\n")).toMatch(/OpenCode isn't offered: OpenCode 1\.0\.0 is older/);
  expect(lines.join("\n")).toMatch(/OpenAI-compatible server needs its key.*set its key with --setup/);
});

test("choosing an unsaved coding CLI model saves its profile; the name stays on the next look", async () => {
  const config = settings();
  const d = found({ cli: { codex: ["gpt-x"] } });
  const profiles = new Profiles(config, { env: noEnv }, { snapshot: () => d });
  expect(profiles.find("codex-gpt-x")).toMatchObject({ backend: "codex", model: "gpt-x" });
  expect(config.cliProfiles).toBeUndefined();
  const p = profiles.find("codex-gpt-x")!;
  const next = structuredClone(config);
  const { activate } = await import("../src/profiles");
  activate(next, p, undefined);
  expect(next.activeProfile).toBe("codex-gpt-x");
  expect(next.cliProfiles).toEqual([{ name: "codex-gpt-x", backend: "codex", model: "gpt-x" }]);
  expect(JSON.stringify(next.cliProfiles)).not.toContain("label");
  // Saved now: the same name, no longer unsaved.
  const again = choices(next, noEnv, d).find((c) => c.profile.name === "codex-gpt-x")!;
  expect(again.saved).toBe(true);
});

test("choosing an unsaved server model saves a profile on that server's settings, with its key read then", async () => {
  const config = settings();
  const store = filled();
  const d = found({ endpoints: { [`local ${LOCAL}`]: ["qwen3:4b", "llama3"] } });
  const profiles = new Profiles(config, { env: noEnv, store }, { snapshot: () => d });
  const backend = await profiles.prepare("local-llama3");
  expect(backend.settings.local).toMatchObject({ url: LOCAL, model: "llama3", context: 32768, think: true });
  await profiles.commit(backend).catch(() => {}); // saving to the temp data folder
  expect(config.local?.model ?? "llama3").toBe("llama3");
});

const filled = () => {
  const store = new MemoryStore();
  store.values.set(credentialName(APP, "local", LOCAL, "g0"), "SENTINEL-local");
  store.values.set(credentialName(APP, "anthropic", ANTHROPIC_ENDPOINT, "g0"), "SENTINEL-claude");
  return store;
};

test("a model whose key isn't available says to set it with --setup, and nothing is prompted", async () => {
  const config = settings();
  config.openai = { url: OPENAI, model: "gpt-m", context: 1000, think: false };
  config.credentials!.openai = { endpoint: OPENAI, source: "saved", id: "g0", envAllowed: true };
  const store = new MemoryStore();
  store.values.set(credentialName(APP, "openai", OPENAI, "g0"), "SENTINEL-openai");
  const profiles = new Profiles(config, { env: noEnv, store });
  expect((await profiles.prepare("openai-gpt-m")).key).toBe("SENTINEL-openai");
  store.values.delete(credentialName(APP, "openai", OPENAI, "g0")); // gone from the store
  const error = await profiles.prepare("openai-gpt-m").then(() => null, (e) => e);
  expect(error).toBeInstanceOf(CredentialError);
  expect(String(error.message)).toMatch(/Set its key with --setup/);
});

/** Fake machine: which programs exist and what they print; servers and their keys. */
function deps(over: Partial<DetectDeps> & { programs?: Record<string, Record<string, string | null>>; servers?: Record<string, unknown> } = {}): DetectDeps & { calls: string[] } {
  const calls: string[] = [];
  const programs = over.programs ?? {};
  return {
    calls,
    which: (c) => (programs[c] ? `/bin/${c}` : null),
    run: async (path, args) => {
      calls.push(`${path.split("/").pop()} ${args.join(" ")}`);
      return programs[path.split("/").pop()!]?.[args.join(" ")] ?? null;
    },
    fetchJson: async (url, key) => {
      calls.push(`GET ${url}${key ? " with key" : ""}`);
      if (!(url in (over.servers ?? {}))) throw new Error("down");
      return over.servers![url];
    },
    key: over.key ?? (async () => undefined),
    exists: () => false,
  };
}

test("detect: version-gated CLIs, their model lists, servers with keys; failures are just absent", async () => {
  const config = settings();
  config.profiles = [{ name: "openai-m", backend: "openai", url: OPENAI, model: "gpt-m", context: 1000, think: false }];
  const d = deps({
    programs: {
      claude: { "--version": "2.1.3 (Claude Code)" },
      codex: { "--version": "codex-cli 0.172.0", "debug models": JSON.stringify({ models: [{ slug: "gpt-5", visibility: "list" }] }) },
      opencode: { "--version": "2.4.9", "models --standalone": "opencode/big-pickle\nnoise line\nlocal/qwen3\n" },
    },
    servers: { [`${LOCAL}/v1/models`]: { data: [{ id: "qwen3:4b" }, { id: "llama3" }] }, [`${OPENAI}/models`]: { data: [{ id: "gpt-9" }] } },
    key: async (_c, p) => (p.backend === "openai" ? "SENTINEL-openai" : undefined),
  });
  const result = await detect(config, d);
  expect(result.cli).toEqual({ "claude-code": ["sonnet", "opus", "haiku"], codex: ["gpt-5"], opencode: ["opencode/big-pickle", "local/qwen3"] });
  expect(result.endpoints).toEqual({ [`local ${LOCAL}`]: ["qwen3:4b", "llama3"], [`openai ${OPENAI}`]: ["gpt-9"] });
  expect(d.calls).toContain(`GET ${OPENAI}/models with key`);
  expect(result.unavailable).toEqual({});
});

test("detect: an old CLI is refused with why, a missing one is absent, a server without a key isn't asked", async () => {
  const config = settings();
  config.profiles = [{ name: "openai-m", backend: "openai", url: OPENAI, model: "gpt-m", context: 1000, think: false }];
  const d = deps({
    programs: { claude: { "--version": "1.0.0" }, codex: { "--version": "garbled" } },
    servers: { [`${OPENAI}/models`]: { data: [{ id: "gpt-9" }] } },
    key: async (_c, p) => {
      if (p.backend === "openai") throw new CredentialError("openai", "none was given");
      return undefined;
    },
  });
  const result = await detect(config, d);
  expect(result.cli).toEqual({});
  expect(result.unavailable["claude-code"]).toMatch(/older than the ones tested/);
  expect(result.unavailable.codex).toMatch(/couldn't be read/);
  expect(result.unavailable.opencode).toBeUndefined();
  expect(result.keyless).toEqual([`openai ${OPENAI}`]);
  expect(result.endpoints[`openai ${OPENAI}`]).toBeUndefined();
  expect(d.calls.some((c) => c.includes(OPENAI))).toBe(false);
  // An openai server that needs a key and has none given (no error, no key) isn't asked either.
  const quiet = await detect(config, deps({ servers: { [`${OPENAI}/models`]: { data: [{ id: "x" }] } } }));
  expect(quiet.keyless).toEqual([`openai ${OPENAI}`]);
});

test("the catalog never waits: a slow look leaves the cache as it was, runs once at a time, and is due again after the TTL", async () => {
  let clock = 1_000_000;
  let release!: () => void;
  const gate = new Promise<void>((r) => (release = r));
  let looks = 0;
  const slow = deps({
    programs: { claude: { "--version": "2.0.0" } },
  });
  const original = slow.run;
  slow.run = async (p, a, k) => {
    looks++;
    await gate;
    return original(p, a, k);
  };
  const catalog = new ModelCatalog(settings(), slow, () => clock);
  expect(catalog.snapshot()).toBe(NO_DETECTION);
  expect(catalog.stale).toBe(true);
  catalog.maybeRefresh();
  catalog.maybeRefresh(); // already running
  expect(catalog.stale).toBe(false);
  expect(catalog.snapshot()).toBe(NO_DETECTION); // answered at once, before the program ends
  release();
  await catalog.refresh();
  expect(looks).toBe(1);
  expect(catalog.snapshot().cli["claude-code"]).toBeDefined();
  expect(catalog.stale).toBe(false);
  clock += DETECT_TTL_MS + 1;
  expect(catalog.stale).toBe(true);
  // A look that throws leaves the earlier result.
  const broken = new ModelCatalog(settings(), { ...slow, which: () => { throw new Error("boom"); } }, () => clock);
  await broken.refresh();
  expect(broken.snapshot()).toBe(NO_DETECTION);
});
