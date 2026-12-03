// End-to-end smoke of the Rust app with a coding CLI as the engineer, against a disposable Factorio test server.
// Usage: SMOKE_CLI=codex|claude-code bun scripts/smoke-cli.ts     (default codex; build first: cargo build -p ai-engineer)
// Run it under a memory cap, and only when no other Factorio test server runs:
//   systemd-run --user --scope -p MemoryMax=4G -p MemorySwapMax=0 bun scripts/smoke-cli.ts
// A temporary AI_ENGINEER_HOME holds a config.json whose active profile is the CLI (no API key anywhere); the CLI runs on the
// owner's own login (one tiny request). The engineer is paired as the test owner, a message is sent with test_message, and
// the reply must come back as the engineer's words (a CLI failure would be the fixed message in the game instead).
// Only fixed pass/fail lines are printed.
import { strict as assert } from "node:assert";
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { ROOT, startServer } from "./factorio";

const vars = process.env;
const kind = vars.SMOKE_CLI ?? "codex";
if (!["codex", "claude-code"].includes(kind)) throw new Error("SMOKE_CLI is codex or claude-code");
const bin = vars.AIE_APP_BIN ?? vars.RUST_APP_BIN ?? join(ROOT, "rust", "target", "debug", "ai-engineer");
if (!existsSync(bin)) {
  console.log(`SMOKE TEST SKIPPED: no Rust binary at ${bin} (cargo build -p ai-engineer in rust/).`);
  process.exit(0);
}
const running = await new Promise<boolean>((resolve) => {
  const timer = setTimeout(() => resolve(false), 1000);
  Bun.connect({
    hostname: "127.0.0.1",
    port: 47613,
    socket: {
      data(socket, data) {
        clearTimeout(timer);
        resolve(data.toString().startsWith("ai-engineer"));
        socket.end();
      },
      close: () => (clearTimeout(timer), resolve(false)),
      connectError: () => (clearTimeout(timer), resolve(false)),
      error: () => (clearTimeout(timer), resolve(false)),
    },
  }).catch(() => (clearTimeout(timer), resolve(false)));
});
if (running) {
  console.log("SMOKE TEST SKIPPED: another copy of AI Engineer is running (port 47613 is taken).");
  process.exit(0);
}

const server = await startServer();
const rconPassword = (server.rcon as any).options.password as string;
const rconPort = (server.rcon as any).options.port as number;
const home = mkdtempSync(join(tmpdir(), "aie-smoke-cli-"));
const appId = `smoke-${crypto.randomUUID()}`;
let step = "start";
let app: ReturnType<typeof spawn> | undefined;
let debugOutput = "";
try {
  writeFileSync(
    join(home, "config.json"),
    JSON.stringify(
      {
        apiKey: "",
        model: "sonnet",
        effort: "medium",
        humor: 1,
        rcon: { host: "127.0.0.1", port: rconPort, password: rconPassword },
        appId,
        cliProfiles: [{ name: kind, backend: kind }],
        activeProfile: kind,
      },
      null,
      2,
    ),
    { mode: 0o600 },
  );
  const env: Record<string, string> = {};
  for (const [k, v] of Object.entries(vars)) if (v !== undefined && !/^(AI_ENGINEER_|ANTHROPIC_|OPENAI_|LLAMA_|OLLAMA_|SMOKE_)/.test(k)) env[k] = v;
  Object.assign(env, { AI_ENGINEER_HOME: home, AI_ENGINEER_NO_KEYRING: "1" });
  app = spawn("script", ["-qfec", JSON.stringify(bin), "/dev/null"], { env, stdio: ["pipe", "pipe", "pipe"], cwd: ROOT, detached: true });
  let output = "";
  const take = (chunk: Buffer) => {
    output = (output + chunk.toString().replace(/\r/g, "")).slice(-200000);
    debugOutput = output;
  };
  app.stdout!.on("data", take);
  app.stderr!.on("data", take);
  const seen = (re: RegExp, what: string, seconds: number) =>
    server.until(what, seconds, async () => re.test(output) || (app!.exitCode !== null ? Promise.reject(new Error("the app exited")) : false), 250);
  const aie = async (op: string, payload: Record<string, unknown> = {}) =>
    JSON.parse(await server.rcon.command("/aie " + JSON.stringify({ op, app: appId, ...payload })));

  step = "pairing";
  await seen(/\/ai-pair \d{6}/, "the pairing code", 90);
  assert.ok((await aie("test_spawn", { position: { x: 0, y: 0 } })).ok);
  await seen(/Paired with/, "pairing", 30);
  console.log("  ok: paired, with a coding CLI as the engineer");

  step = "a reply through the CLI";
  assert.ok((await aie("test_message", { text: "Hi! Just say hello back in a few words; don't use any tools." })).ok);
  await seen(/engineer: \S/, "the engineer's reply", 240);
  assert.ok(!/CLI backend failed/.test(output), "the game didn't get the CLI failure message");
  console.log("  ok: a message got a reply through the CLI");
  console.log("\nSMOKE TEST PASSED");
} catch {
  console.log(`\nSMOKE TEST FAILED at: ${step}`);
  // SMOKE_DEBUG=1 shows the app's own log lines (locally, to find out why): they hold no key, but may name paths.
  if (vars.SMOKE_DEBUG === "1") console.log(debugOutput.split("\n").slice(-25).join("\n"));
  process.exitCode = 1;
} finally {
  const group = (signal: NodeJS.Signals) => {
    try {
      if (app?.pid) process.kill(-app.pid, signal);
    } catch {}
  };
  if (app && app.exitCode === null) {
    group("SIGTERM");
    await new Promise((resolve) => setTimeout(resolve, 1500));
    if (app.exitCode === null) group("SIGKILL");
  }
  await server.stop();
  rmSync(home, { recursive: true, force: true });
}
