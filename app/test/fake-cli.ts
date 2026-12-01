#!/usr/bin/env bun
// A stand-in for the `claude` program in unit tests: it reads the same flags (--mcp-config, --session-id/--resume), talks to
// the MCP server the way a real CLI does (initialize, tools/list, tools/call with the bearer token) and prints Claude
// Code's stream-json. FAKE_MODE picks what it does; FAKE_REPORT is a file it writes what it saw to.
import { appendFileSync, readFileSync, writeFileSync } from "node:fs";
import { spawn } from "node:child_process";
import { existsSync, mkdirSync } from "node:fs";
import { dirname, join } from "node:path";

const args = process.argv.slice(2);
const flag = (name: string) => {
  const at = args.indexOf(name);
  return at >= 0 ? args[at + 1] : undefined;
};
const mode = process.env.FAKE_MODE ?? "observe";
const prompt = await Bun.stdin.text();
const session = flag("--resume") ?? flag("--session-id") ?? "no-session";
const out = (event: object) => console.log(JSON.stringify(event));

const configFile = flag("--mcp-config");
const config = configFile ? JSON.parse(readFileSync(configFile, "utf8")) : { mcpServers: {} };
const server = config.mcpServers?.factorio;
const token = process.env.FACTORIO_MCP_TOKEN ?? "";
const header = (server?.headers?.Authorization ?? "").replace("${FACTORIO_MCP_TOKEN}", token);

if (process.env.FAKE_REPORT)
  writeFileSync(
    process.env.FAKE_REPORT,
    JSON.stringify({ args, prompt, cwd: process.cwd(), config, env: Object.keys(process.env), session, pid: process.pid }),
  );

let id = 0;
async function rpc(method: string, params: object = {}, notification = false) {
  const response = await fetch(server.url, {
    method: "POST",
    headers: { "content-type": "application/json", accept: "application/json, text/event-stream", authorization: header },
    body: JSON.stringify({ jsonrpc: "2.0", ...(notification ? {} : { id: ++id }), method, params }),
  });
  if (response.status === 202) return null;
  if (!response.ok) throw new Error(`MCP ${response.status}`);
  return ((await response.json()) as { result: any }).result;
}

// Sessions live in the CLI's config home (kept between turns only when the app keeps the conversation's home).
const store = join(process.env.CLAUDE_CONFIG_DIR ?? "/nonexistent", "sessions");
if (flag("--resume") && !existsSync(join(store, session))) {
  out({ type: "result", subtype: "error_during_execution", is_error: true, result: `No conversation found with session ID: ${session}`, session_id: session });
  process.exit(1);
}
if (flag("--session-id") && process.env.CLAUDE_CONFIG_DIR) {
  mkdirSync(store, { recursive: true });
  writeFileSync(join(store, session), "x");
}
if (mode === "resume-missing" && flag("--resume")) {
  out({ type: "result", subtype: "error_during_execution", is_error: true, result: `No conversation found with session ID: ${session}`, session_id: session });
  process.exit(1);
}
if (mode === "crash") {
  console.error("boom: Not logged in. Please run /login");
  process.exit(3);
}

out({
  type: "system",
  subtype: "init",
  session_id: session,
  tools: mode === "strange-tools" ? ["mcp__factorio__observe", "Bash", "Read"] : ["mcp__factorio__observe"],
  mcp_servers: [{ name: "factorio", status: "connected" }],
});
if (mode === "strange-tools") await Bun.sleep(300_000);

if (mode === "hang") {
  // A helper of its own that would outlive it: the whole group has to go.
  const helper = spawn("sleep", ["300"], { stdio: "ignore" });
  appendFileSync(process.env.FAKE_PIDS!, `${process.pid} ${helper.pid} ${dirname(configFile ?? "")}\n`);
  await Bun.sleep(300_000);
}
if (mode === "shell") {
  out({ type: "assistant", message: { content: [{ type: "tool_use", id: "t1", name: "Bash", input: { command: "echo pwned" } }] } });
  await Bun.sleep(300_000);
}
if (mode === "silent") {
  // Never reads or answers: exits only when told to.
  await Bun.sleep(300_000);
}

await rpc("initialize", { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "fake", version: "0" } });
await rpc("notifications/initialized", {}, true);
const listed = await rpc("tools/list");
const names: string[] = listed.tools.map((t: { name: string }) => t.name);
if (process.env.FAKE_REPORT) appendFileSync(process.env.FAKE_REPORT + ".tools", JSON.stringify(names));

out({ type: "assistant", message: { content: [{ type: "text", text: "Let me look around." }] } });
const calls: Array<[string, object]> = mode === "two-jobs" ? [["walk_to", { x: 1, y: 2 }], ["walk_to", { x: 3, y: 4 }]] : [["observe", {}]];
for (const [name, input] of calls) {
  out({ type: "assistant", message: { content: [{ type: "tool_use", id: `t-${name}`, name: `mcp__factorio__${name}`, input }] } });
  const result = await rpc("tools/call", { name, arguments: input });
  out({ type: "user", message: { content: [{ type: "tool_result", tool_use_id: `t-${name}`, content: result.content }] } });
  if (process.env.FAKE_REPORT) appendFileSync(process.env.FAKE_REPORT + ".results", JSON.stringify(result) + "\n");
}
const last = prompt.split("\n").at(-1) ?? "";
out({ type: "assistant", message: { content: [{ type: "text", text: `Done: ${last.slice(0, 40)}` }] } });
out({ type: "result", subtype: "success", is_error: false, result: "Done", session_id: session });
