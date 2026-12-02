import { afterEach, beforeEach, expect, test } from "bun:test";
import { chmodSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Agent } from "../src/agent";
import { ANTHROPIC_ENDPOINT, cliProblems, loadConfig, saveConfig, type Config } from "../src/config";
import { credentialName } from "../src/credentials";
import { activeName, createBackend, listProfiles, Profiles, publicProfile } from "../src/profiles";
import { AUTO_TURNS, Runner } from "../src/runner";
import { MemoryStore, FakeGame } from "./fakes";
import { CATALOG } from "./tool-catalog";

let home: string;
let bin: string;
let previous: Record<string, string | undefined> = {};
beforeEach(() => {
  previous = { home: process.env.AI_ENGINEER_HOME, path: process.env.PATH };
  home = mkdtempSync(join(tmpdir(), "aie-cliprof-"));
  bin = mkdtempSync(join(tmpdir(), "aie-clibin-"));
  process.env.AI_ENGINEER_HOME = home;
  // A PATH with stand-ins for the three programs (never run here: only looked for).
  // (Their version, and for OpenCode whether its own login exists: what the app asks them.)
  const versions = { claude: "2.1.332 (Claude Code)", codex: "codex-cli 0.172.0", opencode: "opencode v2.4.2" };
  for (const [name, version] of Object.entries(versions)) {
    writeFileSync(join(bin, name), `#!/bin/sh\ncase "$1" in --version) echo "${version}";; auth) echo "Anthropic  Anthropic  stored";; esac\n`);
    chmodSync(join(bin, name), 0o755);
  }
  process.env.PATH = `${bin}:${process.env.PATH}`;
});
afterEach(() => {
  if (previous.home === undefined) delete process.env.AI_ENGINEER_HOME;
  else process.env.AI_ENGINEER_HOME = previous.home;
  process.env.PATH = previous.path;
  rmSync(home, { recursive: true, force: true });
  rmSync(bin, { recursive: true, force: true });
});

const APP = "app-cli";
/** An owner with only a coding CLI set up: no API key anywhere. */
const only = (): Config => ({
  apiKey: "",
  model: "sonnet",
  effort: "medium",
  humor: 2,
  rcon: { host: "127.0.0.1", port: 27015, password: "SENTINEL-rcon" },
  appId: APP,
  cliProfiles: [{ name: "claude-code", backend: "claude-code" }, { name: "codex", backend: "codex", model: "gpt-x" }, { name: "opencode", backend: "opencode", model: "anthropic/claude-haiku-5-5" }],
  activeProfile: "codex",
});

test("coding CLIs are profiles: named, labelled without addresses, active by name, no Claude listed without a key", () => {
  const config = only();
  const list = listProfiles(config, {});
  expect(list.map((p) => p.name)).toEqual(["claude-code", "codex", "opencode"]);
  expect(list.map(publicProfile)).toEqual([
    { name: "claude-code", label: "Claude Code (coding CLI)" },
    { name: "codex", label: "Codex (gpt-x) (coding CLI)" },
    { name: "opencode", label: "OpenCode (claude-haiku-5-5) (coding CLI)" },
  ]);
  expect(activeName(config)).toBe("codex");
  // With a Claude key too, the Claude models are listed first and the CLI stays active.
  expect(listProfiles(config, { AI_ENGINEER_ANTHROPIC_API_KEY: "k" }).map((p) => p.name)).toEqual(["claude-sonnet", "claude-haiku", "claude-opus", "claude-code", "codex", "opencode"]);
});

test("a CLI profile's backend has a driver, no key and plain settings; the program must exist and OpenCode needs a model", () => {
  const list = listProfiles(only(), {});
  const codex = createBackend(list[1]!, undefined, only());
  expect(codex.cli?.kind).toBe("codex");
  expect(codex.cli?.model).toBe("gpt-x");
  expect(codex.settings.provider).toBe("cli");
  expect(codex.family).toBe("plain");
  expect(() => createBackend({ name: "oc", label: "x", backend: "opencode" }, undefined, only())).toThrow("needs a model");
  // OpenCode needs no login: its free models and local servers work without an account (its database and home are the
  // app's own, never the owner's).
  const oc = createBackend(list[2]!, undefined, only());
  expect(oc.cli?.kind).toBe("opencode");
  // The program is run by its absolute path, from then on.
  expect(codex.cli?.options.command).toBe(join(bin, "codex"));
  process.env.PATH = "/nonexistent";
  expect(() => createBackend(list[0]!, undefined, only())).toThrow("isn't installed");
});

test("cheats are never offered to a CLI backend, whatever the map allows", () => {
  const dir = mkdtempSync(join(tmpdir(), "aie-clicheat-"));
  const backend = createBackend(listProfiles(only(), {})[1]!, undefined, only());
  const agent = new Agent(backend.api, backend.settings, dir, "s", CATALOG, undefined, backend.cli);
  agent.setMapCheats(true);
  expect(agent.cheats).toBe(false);
  expect(agent.usesCli).toBe(true);
  expect(agent.paid).toBe(false);
  expect(agent.local).toBeUndefined();
  rmSync(dir, { recursive: true });
});

test("profile checks: names, backends and models of CLI profiles", () => {
  expect(cliProblems([{ name: "codex", backend: "codex" }, { name: "x", backend: "opencode", model: "a/b#high" }])).toEqual([]);
  expect(cliProblems([{ name: "Bad Name", backend: "codex" }])[0]).toContain("name");
  expect(cliProblems([{ name: "a", backend: "gemini" }])[0]).toContain("backend");
  expect(cliProblems([{ name: "a", backend: "codex", model: "two words" }])[0]).toContain("model");
  expect(cliProblems([{ name: "a", backend: "codex" }, { name: "a", backend: "codex" }])[0]).toContain("same name");
  expect(cliProblems([{ name: "local-x", backend: "codex" }], ["local-x"])[0]).toContain("same name");
  expect(cliProblems([{ name: "claude-sonnet", backend: "codex" }])[0]).toContain("name");
  expect(cliProblems("nope")[0]).toContain("isn't a list");
});

test("switching to a CLI saves only its name (the API settings stay for switching back) and the app starts without any API key", async () => {
  const store = new MemoryStore();
  store.values.set(credentialName(APP, "rcon", "127.0.0.1:27015", "g0"), "SENTINEL-rcon");
  store.values.set(credentialName(APP, "anthropic", ANTHROPIC_ENDPOINT, "g0"), "SENTINEL-claude");
  const config: Config = {
    ...only(),
    activeProfile: undefined,
    provider: "anthropic",
    apiKey: "SENTINEL-claude",
    credentials: {
      anthropic: { endpoint: ANTHROPIC_ENDPOINT, source: "saved", id: "g0", envAllowed: true },
      rcon: { endpoint: "127.0.0.1:27015", source: "saved", id: "g0", envAllowed: true },
    },
  };
  const options = { store, env: {}, warn: () => {} };
  await saveConfig(config, options);
  const profiles = new Profiles(config, options);
  expect(profiles.active).toBe("claude-sonnet");
  const backend = await profiles.prepare("claude-code");
  expect(backend.key).toBeUndefined();
  await profiles.commit(backend);
  expect(profiles.active).toBe("claude-code");
  const file = readFileSync(join(home, "config.json"), "utf8");
  const saved = JSON.parse(file);
  expect(saved.activeProfile).toBe("claude-code");
  expect(saved.provider).toBe("anthropic");
  expect(file).not.toContain("SENTINEL");
  // Restart with the Claude key gone: a CLI needs none, only RCON's password.
  store.values.delete(credentialName(APP, "anthropic", ANTHROPIC_ENDPOINT, "g0"));
  const loaded = (await loadConfig({ store, env: {}, warn: () => {} }))!;
  expect(loaded.activeProfile).toBe("claude-code");
  expect(new Profiles(loaded, options).active).toBe("claude-code");
  // Back to Claude (its key present again) makes Claude the active one again.
  store.values.set(credentialName(APP, "anthropic", ANTHROPIC_ENDPOINT, "g0"), "SENTINEL-claude");
  const again = (await loadConfig({ store, env: {}, warn: () => {}, slots: ["anthropic", "rcon"] }))!;
  const back = new Profiles(again, options);
  await back.commit(await back.prepare("claude-sonnet"));
  expect(back.active).toBe("claude-sonnet");
});

test("a hand-edited, invalid CLI profile is left out with a warning and never silently dropped by a save", async () => {
  const store = new MemoryStore();
  store.values.set(credentialName(APP, "rcon", "127.0.0.1:27015", "g0"), "SENTINEL-rcon");
  const config: Config = { ...only(), activeProfile: undefined, credentials: { rcon: { endpoint: "127.0.0.1:27015", source: "saved", id: "g0", envAllowed: true } } };
  await saveConfig(config, { store, env: {}, warn: () => {} });
  const path = join(home, "config.json");
  const onDisk = JSON.parse(readFileSync(path, "utf8"));
  onDisk.cliProfiles.push({ name: "broken", backend: "gemini" });
  writeFileSync(path, JSON.stringify(onDisk));
  const warnings: string[] = [];
  const loaded = (await loadConfig({ store, env: {}, warn: (l) => warnings.push(l), slots: ["rcon"] }))!;
  expect(loaded.cliProfiles?.map((p) => p.name)).toEqual(["claude-code", "codex", "opencode"]);
  expect(warnings.join("\n")).toContain('coding CLI profile "broken"');
  await expect(saveConfig(loaded, { store, env: {}, warn: () => {} })).rejects.toThrow("fix or remove it by hand");
});

test("a coding CLI's automatic turns are limited per owner message, with no cost shown", async () => {
  const dir = mkdtempSync(join(tmpdir(), "aie-clirun-"));
  const game = new FakeGame();
  // A driver that answers instantly without a program: only its limits are looked at here.
  const turns: string[] = [];
  const cli = { kind: "claude-code", model: undefined, run: async (run: { prompt: string }) => (turns.push(run.prompt), { session: "s1", texts: ["ok"], calls: 0 }) } as never;
  const agent = new Agent({} as never, { provider: "cli", model: "opus", effort: "medium" }, dir, "s", CATALOG, undefined, cli);
  const runner = new Runner(game.asGame(), agent);
  try {
    await runner.tick();
    game.push("message", { text: "mine iron" });
    await runner.tick();
    await runner.idle();
    expect(turns).toHaveLength(1);
    for (let i = 0; i < AUTO_TURNS + 3; i++) {
      game.push("job_done", { job: "x", result: {} });
      await runner.tick();
      await runner.idle();
    }
    expect(turns).toHaveLength(1 + AUTO_TURNS);
    // The next tick says it paused (about the CLI's quota, not API costs).
    expect(game.said.at(-1)!.text).toContain("coding CLI");
    // No dollar amounts in the status.
    expect(game.statuses.every((s) => !s.includes("$"))).toBe(true);
  } finally {
    rmSync(dir, { recursive: true });
  }
});

test("a CLI's failure text never reaches the game's chat: a fixed message there, the redacted excerpt in the app's log", async () => {
  const dir = mkdtempSync(join(tmpdir(), "aie-clifail-"));
  const game = new FakeGame();
  const { CliError, CHAT_FAILURE } = await import("../src/cli/driver");
  const cli = { kind: "codex", model: undefined, run: async () => { throw new CliError("Codex failed: INTERNAL-STDERR-DETAIL"); } } as never;
  const agent = new Agent({} as never, { provider: "cli", model: "opus", effort: "medium" }, dir, "s", CATALOG, undefined, cli);
  const logs: string[] = [];
  const runner = new Runner(game.asGame(), agent, (line) => logs.push(line));
  try {
    await runner.tick();
    game.push("message", { text: "hi" });
    await runner.tick();
    await runner.idle();
    expect(game.said.map((s) => s.text)).toEqual([CHAT_FAILURE]);
    expect(game.logged.join("\n")).not.toContain("INTERNAL-STDERR-DETAIL");
    expect(logs.join("\n")).toContain("INTERNAL-STDERR-DETAIL");
  } finally {
    rmSync(dir, { recursive: true });
  }
});

test("machine-wide settings of a CLI (its administrator's policy) are reported at activation", () => {
  const root = mkdtempSync(join(tmpdir(), "aie-managed-"));
  const { managedSettings } = require("../src/cli/backends");
  // (The real directories only exist on some machines: this checks the shape of the answer.)
  expect(Array.isArray(managedSettings("claude-code"))).toBe(true);
  rmSync(root, { recursive: true });
});

test("a CLI profile is refused when its version is too old or the machine has policy files, unless allowed", () => {
  const list = listProfiles({ ...only(), cliProfiles: [{ name: "claude-code", backend: "claude-code" }, { name: "claude-ok", backend: "claude-code", allowManagedPolicy: true }] }, {});
  writeFileSync(join(bin, "claude"), '#!/bin/sh\necho "1.0.3 (Claude Code)"\n');
  const one = list.find((p) => p.name === "claude-code")!;
  expect(() => createBackend(one, undefined, only())).toThrow("older");
  writeFileSync(join(bin, "claude"), '#!/bin/sh\necho "not a version"\n');
  expect(() => createBackend(one, undefined, only())).toThrow("couldn't be read");
  expect(cliProblems([{ name: "a", backend: "codex", allowManagedPolicy: true }])).toEqual([]);
  expect(cliProblems([{ name: "a", backend: "codex", allowManagedPolicy: false }])[0]).toContain("allowManagedPolicy");
});

test("OpenCode through a local server: validated profile, the key from the credential store only for the same address", async () => {
  expect(cliProblems([{ name: "oc", backend: "opencode", model: "local/qwen3:4b", opencodeLocal: { url: "http://127.0.0.1:8080/v1/" } }])).toEqual([]);
  expect(cliProblems([{ name: "oc", backend: "opencode", model: "anthropic/x", opencodeLocal: { url: "http://127.0.0.1:8080/v1" } }])[0]).toContain("local/");
  expect(cliProblems([{ name: "oc", backend: "opencode", model: "local/x", opencodeLocal: { url: "http://u:p@h/v1" } }])[0]).toContain("address");
  expect(cliProblems([{ name: "oc", backend: "opencode", model: "local/x", opencodeLocal: { url: "http://h/v1?key=1" } }])[0]).toContain("address");
  expect(cliProblems([{ name: "oc", backend: "codex", model: "local/x", opencodeLocal: { url: "http://h/v1" } }])[0]).toContain("OpenCode");
  expect(cliProblems([{ name: "oc", backend: "opencode", model: "local/bad id", opencodeLocal: { url: "http://h/v1" } }])[0]).toContain("model");
  const { profileKey } = await import("../src/profiles");
  const store = new MemoryStore();
  store.values.set(credentialName(APP, "local", "http://127.0.0.1:8080", "g0"), "SENTINEL-llama");
  const config: Config = {
    ...only(),
    provider: "local",
    local: { url: "http://127.0.0.1:8080", model: "q", context: 32768, think: true },
    credentials: { local: { endpoint: "http://127.0.0.1:8080", source: "saved", id: "g0" } },
    cliProfiles: [
      { name: "oc-llama", backend: "opencode", model: "local/q", opencodeLocal: { url: "http://127.0.0.1:8080/v1" } },
      { name: "oc-other", backend: "opencode", model: "local/q", opencodeLocal: { url: "http://127.0.0.1:9999/v1" } },
      { name: "oc-free", backend: "opencode", model: "opencode/big-pickle-free" },
    ],
  };
  const list = listProfiles(config, {});
  const by = (name: string) => list.find((p) => p.name === name)!;
  expect(await profileKey(config, by("oc-llama"), { store, env: {}, warn: () => {} })).toBe("SENTINEL-llama");
  // Another address never gets that key; a free model has none.
  expect(await profileKey(config, by("oc-other"), { store, env: {}, warn: () => {} })).toBeUndefined();
  expect(await profileKey(config, by("oc-free"), { store, env: {}, warn: () => {} })).toBeUndefined();
  const backend = createBackend(by("oc-llama"), "SENTINEL-llama", config);
  expect(backend.cli?.options.local).toEqual({ url: "http://127.0.0.1:8080/v1", key: "SENTINEL-llama" });
});

test("a rate-limited free OpenCode model is said plainly in the game, other failures with a fixed message", async () => {
  const dir = mkdtempSync(join(tmpdir(), "aie-clilimit-"));
  const game = new FakeGame();
  const { CliError, RATE_LIMIT_CHAT } = await import("../src/cli/driver");
  const cli = { kind: "opencode", model: "opencode/x-free", run: async () => { throw Object.assign(new CliError("OpenCode failed: Free usage limit reached"), { chat: RATE_LIMIT_CHAT }); } } as never;
  const agent = new Agent({} as never, { provider: "cli", model: "opus", effort: "medium" }, dir, "s", CATALOG, undefined, cli);
  const runner = new Runner(game.asGame(), agent);
  try {
    await runner.tick();
    game.push("message", { text: "hi" });
    await runner.tick();
    await runner.idle();
    expect(game.said.map((s) => s.text)).toEqual(["OpenCode's free model is rate-limited; pick another model with --setup."]);
  } finally {
    rmSync(dir, { recursive: true });
  }
});
