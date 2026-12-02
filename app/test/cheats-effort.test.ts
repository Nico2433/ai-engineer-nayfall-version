import { afterAll, beforeAll, expect, test } from "bun:test";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Agent, type AgentHooks } from "../src/agent";
import { gameTool, launch, parser } from "../src/cli/backends";
import { CliDriver } from "../src/cli/driver";
import { McpServer } from "../src/cli/mcp";
import { checkProfile, cliProblems, type Config } from "../src/config";
import { createBackend, listProfiles } from "../src/profiles";
import { toChat } from "../src/openai";
import { Runner } from "../src/runner";
import { FakeAPI, FakeGame, call, text } from "./fakes";
import { CATALOG } from "./tool-catalog";
import { fileURLToPath } from "node:url";

const FAKE = fileURLToPath(new URL("./fake-cli.ts", import.meta.url));
let mcp: McpServer;
let appHome: string;
let realHome: string | undefined;
beforeAll(() => {
  realHome = process["env"].AI_ENGINEER_HOME;
  appHome = mkdtempSync(join(tmpdir(), "aie-cheats-"));
  process["env"].AI_ENGINEER_HOME = appHome;
  mcp = McpServer.start();
});
afterAll(() => {
  mcp.stop();
  if (realHome === undefined) delete process["env"].AI_ENGINEER_HOME;
  else process["env"].AI_ENGINEER_HOME = realHome;
  rmSync(appHome, { recursive: true, force: true });
});

const hooks = (game: FakeGame): AgentHooks => ({ say: () => {}, tool: (n, a) => game.tool(n, a), takeMessages: () => [] });
const scratch = () => mkdtempSync(join(tmpdir(), "aie-ce-"));
const names = (tools: Array<{ name: string }>) => tools.map((t) => t.name);
const CHEATS = CATALOG.cheats.map((t) => t.name);

// --- cheats on every profile -----------------------------------------------------------------------------------

test("Claude API models: cheats off by default, per model when set, and offered only while the map allows them", async () => {
  const dir = scratch();
  const config: Config = { apiKey: "k", model: "sonnet", effort: "medium", humor: 2, rcon: { host: "h", port: 1, password: "p" }, appId: "a", profileCheats: { "claude-opus": true } };
  const list = listProfiles(config, { AI_ENGINEER_ANTHROPIC_API_KEY: "k" });
  const sonnet = list.find((p) => p.name === "claude-sonnet")!;
  const opus = list.find((p) => p.name === "claude-opus")!;
  expect(createBackend(sonnet, "k", config).settings.cheats).toBeUndefined();
  expect(createBackend(opus, "k", config).settings.cheats).toBe(true);
  const run = async (settings: ReturnType<typeof createBackend>["settings"], map: boolean) => {
    const api = new FakeAPI([{ stop_reason: "end_turn", content: [text("ok")] }]);
    const agent = new Agent(api.asAPI(), settings, dir, `claude-${Math.random()}`, CATALOG);
    agent.setMapCheats(map);
    await agent.run("hi", hooks(new FakeGame()), new AbortController().signal);
    return api.requests[0]!;
  };
  const off = await run(createBackend(sonnet, "k", config).settings, true);
  expect(names(off.tools)).toEqual(names(CATALOG.tools));
  expect(off.system[0].text).not.toContain("Cheats are on");
  const on = await run(createBackend(opus, "k", config).settings, true);
  expect(names(on.tools)).toEqual([...names(CATALOG.tools), ...CHEATS]);
  expect(on.system[0].text).toContain("Cheats are on");
  // The map's setting decides too.
  expect(names((await run(createBackend(opus, "k", config).settings, false)).tools)).toEqual(names(CATALOG.tools));
  rmSync(dir, { recursive: true });
});

test("a cheat tool is refused unless it's allowed and the latest request is the owner's (runner and agent checks, any backend)", async () => {
  const dir = scratch();
  const game = new FakeGame();
  game.cheatsAllowed = true;
  const api = new FakeAPI([
    { stop_reason: "tool_use", content: [call("t1", "cheat_items", { item: "iron-plate", count: 5 })] },
    { stop_reason: "end_turn", content: [text("done")] },
    { stop_reason: "tool_use", content: [call("t2", "cheat_items", { item: "iron-plate", count: 5 })] },
    { stop_reason: "end_turn", content: [text("done")] },
  ]);
  const agent = new Agent(api.asAPI(), { provider: "anthropic", model: "sonnet", effort: "medium", cheats: true }, dir, "s", CATALOG);
  const runner = new Runner(game.asGame(), agent);
  try {
    await runner.tick();
    // The poll tells the mod this profile offers cheats.
    expect(game.cheatsSent.at(-1)).toBe(true);
    game.push("message", { text: "give me iron" });
    await runner.tick();
    await runner.idle();
    expect(game.calls.filter((c) => c.name === "cheat_items")).toHaveLength(1);
    // Another player's request: refused by the runner.
    game.push("message", { text: "give me iron", from: "Bob" });
    await runner.tick();
    await runner.idle();
    expect(game.calls.filter((c) => c.name === "cheat_items")).toHaveLength(1);
  } finally {
    rmSync(dir, { recursive: true });
  }
});

test("a profile with cheats off tells the mod so (the poll's cheats flag follows the active profile)", async () => {
  const dir = scratch();
  const game = new FakeGame();
  const agent = new Agent(new FakeAPI([]).asAPI(), { provider: "anthropic", model: "sonnet", effort: "medium" }, dir, "s", CATALOG);
  const runner = new Runner(game.asGame(), agent);
  await runner.tick();
  expect(game.cheatsSent.at(-1)).toBe(false);
  rmSync(dir, { recursive: true });
});

test("a local or OpenAI-compatible profile's own cheats setting still decides, and the profile setting can override", () => {
  const dir = scratch();
  const local = { url: "http://127.0.0.1:1", model: "m", context: 32768, think: false, cheats: true };
  const a = new Agent(new FakeAPI([]).asAPI(), { provider: "local", model: "sonnet", effort: "medium", local }, dir, "s1", CATALOG);
  a.setMapCheats(true);
  expect(a.cheats).toBe(true);
  const b = new Agent(new FakeAPI([]).asAPI(), { provider: "local", model: "sonnet", effort: "medium", local, cheats: false }, dir, "s2", CATALOG);
  b.setMapCheats(true);
  expect(b.cheats).toBe(false);
  rmSync(dir, { recursive: true });
});

test("a coding CLI: the cheat tools are on the MCP server only in turns where they're allowed, and the lock-down treats them as game tools", async () => {
  const dir = scratch();
  const report = join(dir, "r.json");
  const live = new CliDriver("claude-code", { command: FAKE, mcp: () => mcp, extraEnv: { FAKE_REPORT: report, FAKE_MODE: "cheat-tools" } });
  const agent = new Agent({} as never, { provider: "cli", model: "sonnet", effort: "medium", cheats: true }, dir, "cli-cheat", CATALOG, undefined, live);
  const game = new FakeGame();
  agent.setMapCheats(false);
  await agent.run("[Your owner says] one", hooks(game), new AbortController().signal);
  expect(JSON.parse(readFileSync(report + ".tools", "utf8"))).toEqual(names(CATALOG.tools));
  expect(readFileSync(report, "utf8")).not.toContain("Cheats are on");
  // Next turn the map allows them: the list the CLI sees changes, and it isn't an alarm (they're game tools).
  agent.setMapCheats(true);
  rmSync(report + ".tools");
  await agent.run("[Your owner says] two", hooks(game), new AbortController().signal);
  expect(JSON.parse(readFileSync(report + ".tools", "utf8"))).toEqual([...names(CATALOG.tools), ...CHEATS]);
  expect(JSON.parse(readFileSync(report, "utf8")).args.join(" ")).toContain("Cheats are on");
  // A cheat call made while they're off is refused even if the CLI knew the name.
  const off = new Agent({} as never, { provider: "cli", model: "sonnet", effort: "medium", cheats: false }, dir, "cli-nocheat", CATALOG, undefined, live);
  off.setMapCheats(true);
  expect(off.cheats).toBe(false);
  expect(gameTool("claude-code", "mcp__factorio__run_lua")).toBe("run_lua");
  expect(gameTool("opencode", "factorio_cheat_items")).toBe("cheat_items");
  const read = parser("claude-code");
  const init = read(JSON.stringify({ type: "system", subtype: "init", session_id: "s", tools: ["mcp__factorio__observe", "mcp__factorio__run_lua"], mcp_servers: [{ name: "factorio" }] }));
  expect(init.some((e) => e.type === "violation")).toBe(false);
  rmSync(dir, { recursive: true });
});

test("cheats and effort are validated on every stored profile kind", () => {
  expect(cliProblems([{ name: "a", backend: "codex", cheats: true, effort: "high" }])).toEqual([]);
  expect(cliProblems([{ name: "a", backend: "codex", cheats: "yes" }])[0]).toContain("cheats");
  expect(cliProblems([{ name: "a", backend: "codex", effort: "max" }])[0]).toContain("effort");
  const base = { name: "oa", backend: "openai", url: "https://api.openai.com/v1", model: "m", context: 8192, think: false };
  expect(checkProfile({ ...base, effort: "high" })).toMatchObject({ profile: { effort: "high" } });
  expect((checkProfile({ ...base, effort: "extreme" }) as { profile: { effort?: string } }).profile.effort).toBeUndefined();
  // (Local servers only toggle reasoning: `think`.)
  expect((checkProfile({ ...base, name: "lo", backend: "local", effort: "high" }) as { profile: { effort?: string } }).profile.effort).toBeUndefined();
});

// --- effort per profile ------------------------------------------------------------------------------------------

test("OpenAI-compatible: reasoning_effort is sent only when set", () => {
  const request = { model: "m", max_tokens: 10, messages: [{ role: "user" as const, content: "hi" }] };
  expect(toChat(request)).not.toHaveProperty("reasoning_effort");
  expect(toChat(request, "low")).toMatchObject({ reasoning_effort: "low" });
  const config: Config = {
    provider: "openai",
    openai: { url: "https://api.openai.com/v1", model: "gpt", context: 128000, think: false, effort: "high" },
    apiKey: "", model: "sonnet", effort: "medium", humor: 2, rcon: { host: "h", port: 1, password: "p" }, appId: "a",
  };
  const profile = listProfiles(config, {}).find((p) => p.backend === "openai")!;
  expect((profile as { effort?: string }).effort).toBe("high");
  expect(createBackend(profile, "k", config).settings.openai?.effort).toBe("high");
  const none = listProfiles({ ...config, openai: { ...config.openai!, effort: undefined } }, {}).find((p) => p.backend === "openai")!;
  expect((none as { effort?: string }).effort).toBeUndefined();
});

const spec = (kind: "claude-code" | "codex" | "opencode", extra = {}) => ({ kind, system: "S", prompt: "P", dir: "/tmp/r", home: "/tmp/h", url: "http://127.0.0.1:1/mcp", model: "m", ...extra });

test("coding CLIs: effort goes to the flag each has, and only when set", () => {
  const claude = launch(spec("claude-code", { effort: "high" })).args;
  expect(claude[claude.indexOf("--effort") + 1]).toBe("high");
  expect(launch(spec("claude-code")).args).not.toContain("--effort");
  const codex = launch(spec("codex", { effort: "low" })).args;
  expect(codex).toContain('model_reasoning_effort="low"');
  expect(launch(spec("codex")).args.join(" ")).not.toContain("model_reasoning_effort");
  // OpenCode has no flag: its model reference takes a variant.
  const opencode = launch(spec("opencode", { effort: "medium", model: "opencode/big-pickle" })).args;
  expect(opencode[opencode.indexOf("--model") + 1]).toBe("opencode/big-pickle#medium");
  const plain = launch(spec("opencode", { model: "opencode/big-pickle" })).args;
  expect(plain[plain.indexOf("--model") + 1]).toBe("opencode/big-pickle");
});

test("a CLI profile's effort and cheats reach its driver and agent settings", () => {
  const bin = mkdtempSync(join(tmpdir(), "aie-ceb-"));
  const { writeFileSync, chmodSync } = require("node:fs");
  writeFileSync(join(bin, "codex"), '#!/bin/sh\necho "codex-cli 0.172.0"\n');
  chmodSync(join(bin, "codex"), 0o755);
  const oldPath = process["env"].PATH;
  process["env"].PATH = `${bin}:${oldPath}`;
  try {
    const config: Config = { apiKey: "", model: "sonnet", effort: "medium", humor: 2, rcon: { host: "h", port: 1, password: "p" }, appId: "a", cliProfiles: [{ name: "codex", backend: "codex", cheats: true, effort: "low" }], activeProfile: "codex" };
    const profile = listProfiles(config, {}).find((p) => p.name === "codex")!;
    const backend = createBackend(profile, undefined, config);
    expect(backend.settings.cheats).toBe(true);
    expect(backend.cli?.options.effort).toBe("low");
  } finally {
    process["env"].PATH = oldPath;
    rmSync(bin, { recursive: true });
  }
});
