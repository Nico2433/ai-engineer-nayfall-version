import { afterAll, beforeAll, expect, test } from "bun:test";
import { existsSync, lstatSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { spawn } from "node:child_process";
import { Agent, type AgentHooks } from "../src/agent";
import { childEnv, launch, parser, TOKEN_ENV, type CliKind } from "../src/cli/backends";
import { CliDriver, CliError, redact } from "../src/cli/driver";
import { McpServer } from "../src/cli/mcp";
import { killAll, privateDir, removeStale, running } from "../src/cli/proc";
import { FakeGame } from "./fakes";
import { CATALOG } from "./tool-catalog";

const FAKE = join(import.meta.dir, "fake-cli.ts");
let mcp: McpServer;
beforeAll(() => void (mcp = McpServer.start()));
afterAll(() => mcp.stop());

const tools = CATALOG.tools;
const alive = (pid: number) => {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
};
async function until(check: () => boolean, ms = 8000) {
  const end = Date.now() + ms;
  while (!check() && Date.now() < end) await Bun.sleep(50);
  return check();
}
const scratch = () => mkdtempSync(join(tmpdir(), "aie-clitest-"));
/** Entries of the temp directory that belong to a CLI run. */
const leftovers = () => readdirSync(tmpdir()).filter((n) => n.startsWith("ai-engineer-cli-"));

const post = (token: string | null, body: unknown, headers: Record<string, string> = {}) =>
  fetch(mcp.url, { method: "POST", headers: { "content-type": "application/json", ...(token ? { authorization: `Bearer ${token}` } : {}), ...headers }, body: JSON.stringify(body) });

// --- the MCP server ---------------------------------------------------------------------------------------------

test("MCP: a missing, wrong or revoked token is refused; a foreign Origin or path is not served", async () => {
  const calls: string[] = [];
  const lease = mcp.lease({ tools, call: async (name) => (calls.push(name), { text: "ok" }) });
  const list = { jsonrpc: "2.0", id: 1, method: "tools/list" };
  expect((await post(null, list)).status).toBe(401);
  expect((await post("wrong", list)).status).toBe(401);
  expect((await post(lease.token.slice(0, -1), list)).status).toBe(401);
  expect((await post(lease.token, list, { origin: "http://evil.example" })).status).toBe(404);
  expect((await fetch(mcp.url.replace("/mcp", "/other"), { method: "POST", headers: { authorization: `Bearer ${lease.token}` }, body: "{}" })).status).toBe(404);
  expect((await fetch(mcp.url, { headers: { authorization: `Bearer ${lease.token}` } })).status).toBe(405);
  expect((await post(lease.token, list)).status).toBe(200);
  lease.revoke();
  expect((await post(lease.token, list)).status).toBe(401);
  expect(calls).toEqual([]);
});

test("MCP: lists exactly the leased tools and runs a call through the lease", async () => {
  const seen: Array<[string, unknown]> = [];
  const lease = mcp.lease({ tools, call: async (name, args) => (seen.push([name, args]), { text: `result of ${name}` }) });
  const init = (await (await post(lease.token, { jsonrpc: "2.0", id: 1, method: "initialize", params: { protocolVersion: "2025-06-18" } })).json()) as any;
  expect(init.result.protocolVersion).toBe("2025-06-18");
  expect((await post(lease.token, { jsonrpc: "2.0", method: "notifications/initialized" })).status).toBe(202);
  const listed = (await (await post(lease.token, { jsonrpc: "2.0", id: 2, method: "tools/list" })).json()) as any;
  expect(listed.result.tools.map((t: { name: string }) => t.name)).toEqual(tools.map((t) => t.name));
  expect(listed.result.tools.every((t: any) => t.inputSchema && t.description)).toBe(true);
  const called = (await (await post(lease.token, { jsonrpc: "2.0", id: 3, method: "tools/call", params: { name: "observe", arguments: { radius: 8 } } })).json()) as any;
  expect(called.result.content).toEqual([{ type: "text", text: "result of observe" }]);
  expect(seen).toEqual([["observe", { radius: 8 }]]);
  // A tool that isn't leased (a cheat, a shell) can't be called.
  const unknown = (await (await post(lease.token, { jsonrpc: "2.0", id: 4, method: "tools/call", params: { name: "run_lua", arguments: {} } })).json()) as any;
  expect(unknown.error.code).toBe(-32602);
  expect(seen.length).toBe(1);
  lease.revoke();
});

test("MCP: a failing tool is an error result, not a crashed server", async () => {
  const lease = mcp.lease({ tools, call: async () => { throw new Error("rcon down"); } });
  const answer = (await (await post(lease.token, { jsonrpc: "2.0", id: 3, method: "tools/call", params: { name: "observe", arguments: {} } })).json()) as any;
  expect(answer.result.isError).toBe(true);
  expect(answer.result.content[0].text).toContain("rcon down");
  lease.revoke();
});

// --- what each CLI is started with ------------------------------------------------------------------------------

const spec = (kind: CliKind, extra = {}) => ({ kind, system: "SYSTEM PROMPT", prompt: "PROMPT", dir: "/tmp/private", url: "http://127.0.0.1:1234/mcp", ...extra });

test("Claude Code is started with no built-in tools, only our MCP config, no settings files and the game server allowed", () => {
  const plan = launch(spec("claude-code", { model: "opus", effort: "high" }));
  const a = plan.args;
  const after = (flag: string) => a[a.indexOf(flag) + 1];
  expect(after("--tools")).toBe("");
  expect(a).toContain("--strict-mcp-config");
  expect(after("--mcp-config")).toBe("/tmp/private/mcp.json");
  expect(after("--allowedTools")).toBe("mcp__factorio");
  expect(after("--disallowedTools")).toContain("Bash");
  expect(after("--permission-mode")).toBe("dontAsk");
  expect(after("--permission-prompts")).toBe("none");
  expect(after("--setting-sources")).toBe("");
  expect(a).toContain("--disable-slash-commands");
  expect(after("--system-prompt")).toBe("SYSTEM PROMPT");
  expect(after("--system-prompt-snapshot")).toBe("off");
  expect(after("--model")).toBe("opus");
  expect(after("--effort")).toBe("high");
  expect(a).toContain("--session-id");
  expect(plan.stdin).toBe("PROMPT");
  const mcp = JSON.parse(plan.files["mcp.json"]!);
  expect(Object.keys(mcp.mcpServers)).toEqual(["factorio"]);
  // The token is in neither the file nor an argument: only the variable's name.
  expect(JSON.stringify(plan)).not.toMatch(/Bearer [0-9a-f]{20}/);
  expect(mcp.mcpServers.factorio.headers.Authorization).toBe("Bearer ${FACTORIO_MCP_TOKEN}");
});

test("a resumed Claude Code run names its session; Codex and OpenCode too", () => {
  expect(launch(spec("claude-code", { session: "abc" })).args).toEqual(expect.arrayContaining(["--resume", "abc"]));
  expect(launch(spec("claude-code", { session: "abc" })).args).not.toContain("--session-id");
  const codex = launch(spec("codex", { session: "thread-1" })).args;
  expect(codex.slice(0, 3)).toEqual(["exec", "resume", "--json"]);
  expect(codex).toContain("thread-1");
  expect(codex.at(-1)).toBe("-");
  expect(launch(spec("codex")).args.slice(0, 2)).toEqual(["exec", "--json"]);
  expect(launch(spec("opencode", { session: "ses_1" })).args).toEqual(expect.arrayContaining(["--session", "ses_1"]));
});

test("Codex is started with the user's config ignored, a read-only sandbox, no approvals and its shell and other tools off", () => {
  const plan = launch(spec("codex", { model: "gpt-x" }));
  const a = plan.args;
  for (const flag of ["--ignore-user-config", "--ignore-rules", "--skip-git-repo-check", "--json"]) expect(a).toContain(flag);
  const config = a.flatMap((x, i) => (a[i - 1] === "-c" ? [x] : []));
  expect(config).toEqual(
    expect.arrayContaining([
      'approval_policy="never"',
      'sandbox_mode="read-only"',
      'mcp_servers.factorio.url="http://127.0.0.1:1234/mcp"',
      'mcp_servers.factorio.bearer_token_env_var="FACTORIO_MCP_TOKEN"',
      'web_search="disabled"',
      "features.shell_tool=false",
      "features.unified_exec=false",
      "features.view_image=false",
      "agents.enabled=false",
      "skills.include_instructions=false",
      "skills.bundled.enabled=false",
      "tools.experimental_request_user_input.enabled=false",
      'model_instructions_file="/tmp/private/system.md"',
    ]),
  );
  expect(a[a.indexOf("-m") + 1]).toBe("gpt-x");
  // No other MCP server is named anywhere.
  expect(config.filter((c) => c.startsWith("mcp_servers.") && !c.startsWith("mcp_servers.factorio."))).toEqual([]);
  expect(plan.files["system.md"]).toBe("SYSTEM PROMPT");
  expect(plan.env.CODEX_HOME).toBe("/tmp/private/home/codex");
  expect(JSON.stringify(plan)).not.toMatch(/Bearer|[0-9a-f]{40}/);
});

test("OpenCode gets a static config (nothing from the game), an agent file read as text, the prompt on stdin, a private home", () => {
  const plan = launch(spec("opencode", { model: "anthropic/claude-haiku-5-5", system: "WORLD {file:/etc/passwd} {env:HOME}", prompt: "PROMPT {file:/etc/hostname}" }));
  expect(plan.env.OPENCODE_DISABLE_PROJECT_CONFIG).toBe("1");
  expect(plan.env.OPENCODE_CONFIG_DIR).toBe("/tmp/private/oc");
  const config = JSON.parse(plan.env.OPENCODE_CONFIG_CONTENT!);
  // The config is expanded for {file:} and {env:} before it's read: none of the system prompt or the turn may be in it.
  expect(plan.env.OPENCODE_CONFIG_CONTENT).not.toContain("WORLD");
  expect(plan.env.OPENCODE_CONFIG_CONTENT).not.toContain("PROMPT");
  expect(Object.keys(config.mcp.servers)).toEqual(["factorio"]);
  expect(config.mcp.servers.factorio.headers.Authorization).toBe("Bearer {env:FACTORIO_MCP_TOKEN}");
  expect(config.permissions).toEqual([
    { action: "*", resource: "*", effect: "deny" },
    { action: "factorio_*", resource: "*", effect: "allow" },
  ]);
  expect(config.agents.engineer.permissions).toEqual(config.permissions);
  expect(plan.files["oc/agents/engineer.md"]).toContain("WORLD {file:/etc/passwd} {env:HOME}");
  expect(plan.args).toEqual(expect.arrayContaining(["--standalone", "--agent", "engineer", "--archived", "--format", "json", "--model", "anthropic/claude-haiku-5-5"]));
  // The turn goes on stdin, never in the arguments.
  expect(plan.stdin).toBe("PROMPT {file:/etc/hostname}");
  expect(JSON.stringify(plan.args)).not.toContain("PROMPT");
});

test("the CLI's environment is an allowlist plus a private home: nothing else of the owner's gets through", () => {
  const base = { PATH: "/bin", LANG: "C", LC_ALL: "C", TERM: "xterm", HOME: "/real", XDG_CONFIG_HOME: "/real/.config", AI_ENGINEER_RCON_PASSWORD: "x", ANTHROPIC_API_KEY: "y", OPENAI_API_KEY: "z", OPENCODE: "1", GITHUB_TOKEN: "t", SSH_AUTH_SOCK: "/s", DBUS_SESSION_BUS_ADDRESS: "unix:x", XDG_RUNTIME_DIR: "/run/u", HTTPS_PROXY: "http://p", [TOKEN_ENV]: "old" };
  const env = childEnv(base, "/tmp/run", false, { [TOKEN_ENV]: "new", CODEX_HOME: "/tmp/run/home/codex" });
  expect(Object.keys(env).sort()).toEqual(
    ["APPDATA", "CODEX_HOME", "FACTORIO_MCP_TOKEN", "HOME", "HTTPS_PROXY", "LANG", "LC_ALL", "LOCALAPPDATA", "PATH", "TEMP", "TERM", "TMP", "TMPDIR", "USERPROFILE", "XDG_CACHE_HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_STATE_HOME"].sort(),
  );
  expect(env.HOME).toBe("/tmp/run/home");
  expect(env.XDG_CONFIG_HOME).toBe("/tmp/run/home/.config");
  expect(env[TOKEN_ENV]).toBe("new");
  // The desktop session's keyring only when the login needs it.
  expect(childEnv(base, "/tmp/run", true, {}).DBUS_SESSION_BUS_ADDRESS).toBe("unix:x");
});

test("only the CLI's login is linked into its private home, and a refreshed token goes back to the real file", async () => {
  const real = scratch();
  writeFileSync(join(real, "auth.json"), "LOGIN-1");
  const dirs: string[] = [];
  const live = new CliDriver("codex", { command: FAKE, mcp: () => mcp });
  void live;
  const run = privateDir();
  mkdirSync(join(run.path, "home/codex"), { recursive: true });
  symlinkSync(join(real, "auth.json"), join(run.path, "home/codex/auth.json"));
  // A write through the link lands in the real file; removing the run removes the link, not the file.
  writeFileSync(join(run.path, "home/codex/auth.json"), "LOGIN-2");
  expect(readFileSync(join(real, "auth.json"), "utf8")).toBe("LOGIN-2");
  expect(lstatSync(join(run.path, "home/codex/auth.json")).isSymbolicLink()).toBe(true);
  run.remove();
  expect(existsSync(run.path)).toBe(false);
  expect(readFileSync(join(real, "auth.json"), "utf8")).toBe("LOGIN-2");
  void dirs;
  rmSync(real, { recursive: true });
});

test("a run's home is private: the CLI's HOME and XDG variables point into it, with nothing but the login linked", async () => {
  const dir = scratch();
  const report = join(dir, "r.json");
  let seen: any;
  await driver({ FAKE_REPORT: report }).run(
    base({
      call: async () => {
        seen = JSON.parse(readFileSync(report, "utf8"));
        const root = seen.cwd.replace(/\/work$/, "");
        seen.home = readdirSync(join(root, "home")).sort();
        return { text: "{}" };
      },
    }),
  );
  expect(seen.env).toEqual(expect.arrayContaining(["HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_STATE_HOME", "XDG_CACHE_HOME", "FACTORIO_MCP_TOKEN"]));
  expect(seen.home).toEqual([".cache", ".config", ".local", ".tmp"].concat(seen.home.includes(".claude") ? [".claude"] : []).sort());
  // The owner's other variables never reached it (the test process has these).
  expect(seen.env).not.toContain("SSH_AUTH_SOCK");
  expect(seen.env.filter((k: string) => /KEY|TOKEN|SECRET|PASSWORD/.test(k))).toEqual(["FACTORIO_MCP_TOKEN"]);
  rmSync(dir, { recursive: true });
});

test("redact: tokens, bearer values and the owner's home are removed and the text is bounded", () => {
  const home = require("node:os").homedir();
  const out = redact(`failed at ${home}/.codex/auth.json Bearer abcdef123456 key ${"a1b2c3d4".repeat(8)} sk-ant-abcdefghijk ${"x".repeat(900)}`);
  expect(out).not.toContain(home);
  expect(out).toContain("~/.codex/auth.json");
  expect(out).not.toMatch(/abcdef123456|a1b2c3d4a1b2|sk-ant/);
  expect(out.length).toBeLessThanOrEqual(400);
});

test("stale run directories of dead apps are removed (links not followed); live apps' and unmarked ones stay", () => {
  const root = mkdtempSync(join(tmpdir(), "aie-stale-"));
  const target = join(root, "login.json");
  writeFileSync(target, "LOGIN");
  const make = (name: string, marker?: string) => {
    const dir = join(root, `ai-engineer-cli-${name}`);
    mkdirSync(join(dir, "home"), { recursive: true });
    symlinkSync(target, join(dir, "home/auth.json"));
    if (marker !== undefined) writeFileSync(join(dir, ".owner"), marker);
    return dir;
  };
  const dead = make("dead", "999999999");
  const mine = make("mine", String(process.pid));
  const other = make("none");
  const live = spawn("sleep", ["30"], { stdio: "ignore" });
  const alive = make("alive", String(live.pid));
  expect(removeStale(root)).toBe(1);
  expect(existsSync(dead)).toBe(false);
  expect([mine, other, alive].map(existsSync)).toEqual([true, true, true]);
  expect(readFileSync(target, "utf8")).toBe("LOGIN");
  live.kill();
  rmSync(root, { recursive: true });
});

// --- reading each CLI's output ----------------------------------------------------------------------------------

test("stream parsing: Claude Code", () => {
  const read = parser("claude-code");
  expect(read(JSON.stringify({ type: "system", subtype: "init", session_id: "s1" }))).toEqual([{ type: "session", id: "s1" }]);
  expect(read(JSON.stringify({ type: "assistant", message: { content: [{ type: "thinking", thinking: "" }] } }))).toEqual([]);
  expect(read(JSON.stringify({ type: "assistant", message: { content: [{ type: "text", text: "hi" }, { type: "tool_use", name: "mcp__factorio__observe", input: {} }] } }))).toEqual([
    { type: "text", text: "hi" },
    { type: "tool", name: "observe" },
  ]);
  expect(read(JSON.stringify({ type: "assistant", message: { content: [{ type: "tool_use", name: "Bash", input: {} }] } }))[0]).toMatchObject({ type: "violation" });
  expect(read(JSON.stringify({ type: "result", is_error: false, result: "x", session_id: "s1" }))).toEqual([{ type: "session", id: "s1" }, { type: "done" }]);
  expect(read(JSON.stringify({ type: "result", is_error: true, result: "Not logged in" }))).toEqual([{ type: "done", error: "Not logged in" }]);
  expect(read("not json")).toEqual([]);
});

test("stream parsing: Codex", () => {
  const read = parser("codex");
  expect(read(JSON.stringify({ type: "thread.started", thread_id: "t1" }))).toEqual([{ type: "session", id: "t1" }]);
  expect(read(JSON.stringify({ type: "item.started", item: { type: "mcp_tool_call", server: "factorio", tool: "observe" } }))).toEqual([{ type: "tool", name: "observe" }]);
  expect(read(JSON.stringify({ type: "item.completed", item: { type: "mcp_tool_call", server: "factorio", tool: "observe" } }))).toEqual([]);
  expect(read(JSON.stringify({ type: "item.started", item: { type: "mcp_tool_call", server: "other", tool: "x" } }))[0]).toMatchObject({ type: "violation" });
  expect(read(JSON.stringify({ type: "item.started", item: { type: "command_execution", command: "ls" } }))[0]).toMatchObject({ type: "violation" });
  expect(read(JSON.stringify({ type: "item.completed", item: { type: "agent_message", text: "hello" } }))).toEqual([{ type: "text", text: "hello" }]);
  expect(read(JSON.stringify({ type: "turn.completed" }))).toEqual([{ type: "done" }]);
  expect(read(JSON.stringify({ type: "turn.failed", error: { message: "nope" } }))).toEqual([{ type: "done", error: "nope" }]);
});

test("stream parsing: OpenCode", () => {
  const read = parser("opencode");
  const base = { sessionID: "ses_1" };
  expect(read(JSON.stringify({ ...base, type: "step_start", part: {} }))).toEqual([{ type: "session", id: "ses_1" }]);
  expect(read(JSON.stringify({ ...base, type: "tool_use", part: { tool: "factorio_observe" } }))).toEqual([{ type: "session", id: "ses_1" }, { type: "tool", name: "observe" }]);
  expect(read(JSON.stringify({ ...base, type: "tool_use", part: { tool: "bash" } }))[1]).toMatchObject({ type: "violation" });
  expect(read(JSON.stringify({ ...base, type: "text", part: { text: "hi" } }))[1]).toEqual({ type: "text", text: "hi" });
  expect(read(JSON.stringify({ ...base, type: "step_finish", part: { reason: "tool-calls" } }))).toEqual([{ type: "session", id: "ses_1" }]);
  expect(read(JSON.stringify({ ...base, type: "step_finish", part: { reason: "stop" } }))[1]).toEqual({ type: "done" });
  expect(read(JSON.stringify({ ...base, type: "error", error: { message: "limit" } }))[1]).toEqual({ type: "done", error: "limit" });
});

// --- the driver, against a fake CLI -----------------------------------------------------------------------------

function driver(env: Record<string, string> = {}, options = {}) {
  return new CliDriver("claude-code", { command: FAKE, mcp: () => mcp, extraEnv: env, ...options });
}
const base = (over: object = {}) => ({
  system: "SYS",
  prompt: "[Your owner says] hello",
  signal: new AbortController().signal,
  tools,
  call: async () => ({ text: "{}" }),
  say: () => {},
  ...over,
});

test("a run: the tool call reaches the game, words become progress then the reply, nothing is left behind", async () => {
  const before = leftovers();
  const dir = scratch();
  const report = join(dir, "report.json");
  const game = new FakeGame();
  game.handlers.observe = async () => ({ ok: true, result: { position: { x: 1, y: 2 }, note: "FAKE-OBSERVE" } });
  const said: Array<[string, boolean]> = [];
  const started: number[] = [];
  const outcome = await driver({ FAKE_REPORT: report }).run(
    base({
      call: async (name: string, args: unknown) => {
        const r = await game.tool(name, args);
        return { text: JSON.stringify(r.ok ? r.result : r.error) };
      },
      say: (text: string, progress: boolean) => void said.push([text, progress]),
      started: (s: number) => void started.push(s),
    }),
  );
  expect(game.calls).toEqual([{ name: "observe", args: {} }]);
  expect(said).toEqual([["Let me look around.", true], ["Done: [Your owner says] hello", false]]);
  expect(outcome.texts).toHaveLength(2);
  expect(outcome.calls).toBe(1);
  expect(started).toHaveLength(1);
  expect(outcome.session).toBeTruthy();
  const seen = JSON.parse(readFileSync(report, "utf8"));
  // The tool list the CLI got is the game's tools and nothing else; the result came back to it.
  expect(JSON.parse(readFileSync(report + ".tools", "utf8"))).toEqual(tools.map((t) => t.name));
  expect(readFileSync(report + ".results", "utf8")).toContain("FAKE-OBSERVE");
  // Its config names one server; the token traveled in the environment.
  expect(Object.keys(seen.config.mcpServers)).toEqual(["factorio"]);
  expect(seen.env).toContain(TOKEN_ENV);
  expect(seen.env.filter((k: string) => k.startsWith("AI_ENGINEER_"))).toEqual([]);
  // It ran in an empty private directory under the system temp dir, now gone together with its files.
  expect(seen.cwd.startsWith(join(tmpdir(), "ai-engineer-cli-"))).toBe(true);
  expect(existsSync(seen.cwd)).toBe(false);
  expect(leftovers()).toEqual(before);
  expect(running()).toBe(0);
  expect(mcp.leased).toBe(0);
  rmSync(dir, { recursive: true });
});

test("a run: the private directory is 0700 and holds only the CLI's own per-run files", async () => {
  const dir = scratch();
  const report = join(dir, "r.json");
  // Inspect while the CLI is running.
  let mode = 0;
  let entries: string[] = [];
  await driver({ FAKE_REPORT: report }).run(
    base({
      call: async () => {
        const seen = JSON.parse(readFileSync(report, "utf8"));
        const root = seen.cwd.replace(/\/work$/, "");
        mode = require("node:fs").statSync(root).mode & 0o777;
        entries = readdirSync(root).sort();
        expect(readdirSync(seen.cwd)).toEqual([]);
        return { text: "{}" };
      },
    }),
  );
  expect(mode).toBe(0o700);
  expect(entries).toEqual([".owner", "home", "mcp.json", "work"]);
  rmSync(dir, { recursive: true });
});

test("Stop kills the CLI and the helper it started, and a revoked lease serves nothing", async () => {
  const dir = scratch();
  const pids = join(dir, "pids");
  writeFileSync(pids, "");
  const abort = new AbortController();
  const run = driver({ FAKE_MODE: "hang", FAKE_PIDS: pids }).run(base({ signal: abort.signal }));
  expect(await until(() => readFileSync(pids, "utf8").trim().split("\n").length === 1 && readFileSync(pids, "utf8").includes(" "))).toBe(true);
  const [cli, helper] = readFileSync(pids, "utf8").trim().split(" ").slice(0, 2).map(Number) as [number, number];
  expect(alive(cli) && alive(helper)).toBe(true);
  abort.abort();
  const outcome = await run;
  expect(outcome.texts).toEqual([]);
  expect(await until(() => !alive(cli) && !alive(helper))).toBe(true);
  expect(running()).toBe(0);
  expect(mcp.leased).toBe(0);
  rmSync(dir, { recursive: true });
});

test("the app exiting kills the CLI's whole group (killAll, as the exit hooks do)", async () => {
  const dir = scratch();
  const pids = join(dir, "pids");
  writeFileSync(pids, "");
  const run = driver({ FAKE_MODE: "hang", FAKE_PIDS: pids }).run(base()).catch((e) => e);
  expect(await until(() => readFileSync(pids, "utf8").includes(" "))).toBe(true);
  const [cli, helper] = readFileSync(pids, "utf8").trim().split(" ").slice(0, 2).map(Number) as [number, number];
  killAll();
  expect(await until(() => !alive(cli) && !alive(helper))).toBe(true);
  expect(await run).toBeInstanceOf(CliError);
  rmSync(dir, { recursive: true });
});

test("the app being killed outright (no handler can run) still ends the CLI: the watchdog", async () => {
  const dir = scratch();
  const pids = join(dir, "pids");
  writeFileSync(pids, "");
  // An "app" of its own that starts a CLI and is then SIGKILLed.
  const script = join(dir, "app.ts");
  writeFileSync(
    script,
    `import { McpServer } from ${JSON.stringify(join(import.meta.dir, "../src/cli/mcp"))};
import { CliDriver } from ${JSON.stringify(join(import.meta.dir, "../src/cli/driver"))};
const mcp = McpServer.start();
new CliDriver("claude-code", { command: ${JSON.stringify(FAKE)}, mcp: () => mcp, extraEnv: { FAKE_MODE: "hang", FAKE_PIDS: ${JSON.stringify(pids)} } })
  .run({ system: "s", prompt: "p", signal: new AbortController().signal, tools: [], call: async () => ({ text: "" }), say: () => {} }).catch(() => {});
await Bun.sleep(300000);`,
  );
  const app = spawn("bun", [script], { stdio: "ignore" });
  expect(await until(() => readFileSync(pids, "utf8").includes(" "))).toBe(true);
  const [cli, helper] = readFileSync(pids, "utf8").trim().split(" ").slice(0, 2).map(Number) as [number, number];
  const runDir = readFileSync(pids, "utf8").trim().split(" ")[2]!.replace(/\/work$/, "");
  expect(existsSync(runDir)).toBe(true);
  app.kill("SIGKILL");
  expect(await until(() => !alive(cli) && !alive(helper), 10000)).toBe(true);
  // The watchdog also removes the run's directory.
  expect(await until(() => !existsSync(runDir), 10000)).toBe(true);
  rmSync(dir, { recursive: true });
  for (const n of leftovers()) rmSync(join(tmpdir(), n), { recursive: true, force: true });
});

test("a CLI that uses a tool of its own is stopped and the run fails", async () => {
  const dir = scratch();
  const pids = join(dir, "pids");
  const error = await driver({ FAKE_MODE: "shell" }).run(base()).catch((e) => e);
  expect(error).toBeInstanceOf(CliError);
  expect(error.message).toContain("Bash");
  expect(running()).toBe(0);
  rmSync(dir, { recursive: true });
  void pids;
});

test("a CLI whose own account of its tools has anything but the game's is an alarm: stopped, the run fails", async () => {
  const error = await driver({ FAKE_MODE: "strange-tools" }).run(base()).catch((e) => e);
  expect(error).toBeInstanceOf(CliError);
  expect(error.message).toContain("offers tools of its own");
  expect(error.message).toContain("Bash");
  expect(running()).toBe(0);
});

test("a CLI that fails says why, with a pointer to its login when that's the problem", async () => {
  const error = await driver({ FAKE_MODE: "crash" }).run(base()).catch((e) => e);
  expect(error).toBeInstanceOf(CliError);
  expect(error.message).toContain("Not logged in");
  expect(error.message).toContain("claude");
  const missing = await new CliDriver("codex", { command: "/nonexistent/codex", mcp: () => mcp }).run(base()).catch((e) => e);
  expect(missing.message).toContain("isn't installed");
});

test("a run that takes too long is stopped", async () => {
  const error = await driver({ FAKE_MODE: "silent" }, { turnMs: 400 }).run(base()).catch((e) => e);
  expect(error).toBeInstanceOf(CliError);
  expect(error.message).toContain("longer than");
  expect(running()).toBe(0);
});

test("a resume the CLI can't find starts over once, with the summary", async () => {
  const dir = scratch();
  const report = join(dir, "r.json");
  const outcome = await driver({ FAKE_MODE: "resume-missing", FAKE_REPORT: report }).run(base({ session: "gone", prompt: "NEW", freshPrompt: "SUMMARY\nNEW" }));
  const seen = JSON.parse(readFileSync(report, "utf8"));
  expect(seen.args).toContain("--session-id");
  expect(seen.prompt).toBe("SUMMARY\nNEW");
  expect(outcome.session).toBe(seen.session);
  rmSync(dir, { recursive: true });
});

// --- through the agent ------------------------------------------------------------------------------------------

function agentSetup(env: Record<string, string> = {}) {
  const dir = scratch();
  const cli = driver(env);
  const make = () => new Agent({} as never, { provider: "cli", model: "opus", effort: "medium" }, dir, "s", CATALOG, undefined, cli);
  return { dir, cli, make, cleanup: () => rmSync(dir, { recursive: true }) };
}
function hooks(game: FakeGame, said: Array<[string, boolean]> = [], more: Partial<AgentHooks> = {}): AgentHooks {
  return { say: (t, p) => void said.push([t, p]), tool: (n, a) => game.tool(n, a), takeMessages: () => [], ...more };
}

test("the agent: a CLI turn's tool call goes through the game hook, the session is kept per conversation and resumed after a restart", async () => {
  const { dir, make, cleanup } = agentSetup();
  const report = join(dir, "r.json");
  const first = agentSetup({ FAKE_REPORT: report });
  const game = new FakeGame();
  const said: Array<[string, boolean]> = [];
  const agent = new Agent({} as never, { provider: "cli", model: "opus", effort: "medium" }, first.dir, "s", CATALOG, undefined, first.cli);
  await agent.run("[Your owner says] hello", hooks(game, said), new AbortController().signal, { spoken: ["[Your owner says] hello"] });
  expect(game.calls).toEqual([{ name: "observe", args: {} }]);
  expect(said.at(-1)).toEqual(["Done: [Your owner says] hello", false]);
  const firstSeen = JSON.parse(readFileSync(report, "utf8"));
  expect(firstSeen.args).toContain("--session-id");
  // The conversation file keeps the input and the final words, and the CLI's session id.
  const saved = JSON.parse(readFileSync(join(first.dir, "s.json"), "utf8"));
  expect(saved.format).toBe("plain");
  expect(saved.messages.map((m: any) => m.role)).toEqual(["user", "assistant"]);
  expect(saved.cliSessions).toEqual({ "claude-code": firstSeen.session });
  // A restarted app resumes that session instead of starting a new one, and sends no summary.
  const again = new Agent({} as never, { provider: "cli", model: "opus", effort: "medium" }, first.dir, "s", CATALOG, undefined, first.cli);
  await again.run("[Your owner says] again", hooks(game), new AbortController().signal);
  const secondSeen = JSON.parse(readFileSync(report, "utf8"));
  expect(secondSeen.args).toEqual(expect.arrayContaining(["--resume", firstSeen.session]));
  expect(secondSeen.prompt).toBe("[Your owner says] again");
  // A new conversation (the owner cleared the chat) starts a new session.
  again.reset();
  expect(JSON.parse(readFileSync(join(first.dir, "s.json"), "utf8")).cliSessions).toBeUndefined();
  await again.run("[Your owner says] fresh", hooks(game), new AbortController().signal);
  expect(JSON.parse(readFileSync(report, "utf8")).args).toContain("--session-id");
  first.cleanup();
  cleanup();
  void make;
});

test("the agent: a CLI starting its first session after a switch is told the earlier conversation as a summary", async () => {
  const { dir, cli, cleanup } = agentSetup();
  const report = join(dir, "r.json");
  const live = new CliDriver("claude-code", { command: FAKE, mcp: () => mcp, extraEnv: { FAKE_REPORT: report } });
  const agent = new Agent({} as never, { provider: "local", model: "opus", effort: "medium", local: { url: "http://x", model: "m", context: 32768, think: false } }, dir, "s", CATALOG);
  // (Earlier turns written by another backend: a request and a reply.)
  const history = (agent as any).messages as unknown[];
  history.push({ role: "user", content: [{ type: "text", text: "[Your owner says] build a furnace" }] }, { role: "assistant", content: [{ type: "text", text: "Furnace placed." }] });
  (agent as any).spoken.push({ at: 0, text: "[Your owner says] build a furnace" });
  agent.switchBackend({} as never, { provider: "cli", model: "opus", effort: "medium" }, live);
  await agent.run("[Your owner says] what next?", hooks(new FakeGame()), new AbortController().signal, { spoken: ["[Your owner says] what next?"] });
  const seen = JSON.parse(readFileSync(report, "utf8"));
  expect(seen.prompt).toContain("[Prior conversation]");
  expect(seen.prompt).toContain("build a furnace");
  expect(seen.prompt).toContain("Furnace placed.");
  expect(seen.prompt.endsWith("[Your owner says] what next?")).toBe(true);
  void cli;
  cleanup();
});

test("the agent: tools are checked like a model's calls (bad input refused, one job per turn, cheats never offered)", async () => {
  const { dir, cli, cleanup } = agentSetup({ FAKE_MODE: "two-jobs", FAKE_REPORT: "" });
  const game = new FakeGame();
  const report = join(dir, "r.json");
  const live = new CliDriver("claude-code", { command: FAKE, mcp: () => mcp, extraEnv: { FAKE_MODE: "two-jobs", FAKE_REPORT: report } });
  const agent = new Agent({} as never, { provider: "cli", model: "opus", effort: "medium" }, dir, "s", CATALOG, undefined, live);
  await agent.run("[Your owner says] go", hooks(game), new AbortController().signal);
  // Only the first walk_to reached the game; the second was refused.
  expect(game.calls.map((c) => c.name)).toEqual(["walk_to"]);
  const results = readFileSync(report + ".results", "utf8").trim().split("\n").map((l) => JSON.parse(l));
  expect(results[0].content[0].text).toContain("Job started");
  expect(results[1].isError).toBe(true);
  expect(results[1].content[0].text).toContain("only one runs at a time");
  // The tool list is the catalog without cheats.
  expect(JSON.parse(readFileSync(report + ".tools", "utf8"))).toEqual(CATALOG.tools.map((t) => t.name));
  expect(agent.cheats).toBe(false);
  expect(agent.paid).toBe(false);
  expect(agent.metered).toBe(true);
  void cli;
  cleanup();
});

test("the agent: messages that arrive during a CLI turn ride along with the next tool result", async () => {
  const { dir, cleanup } = agentSetup();
  const report = join(dir, "r.json");
  const live = new CliDriver("claude-code", { command: FAKE, mcp: () => mcp, extraEnv: { FAKE_REPORT: report } });
  const agent = new Agent({} as never, { provider: "cli", model: "opus", effort: "medium" }, dir, "s", CATALOG, undefined, live);
  let taken = false;
  await agent.run("[Your owner says] go", hooks(new FakeGame(), [], { takeMessages: () => (taken ? [] : ((taken = true), ["[Your owner says] and stop at the lake"])) }), new AbortController().signal);
  expect(readFileSync(report + ".results", "utf8")).toContain("[New message: the current request] [Your owner says] and stop at the lake");
  cleanup();
});
