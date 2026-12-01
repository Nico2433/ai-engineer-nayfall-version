// End-to-end smoke test of the real app (app/src/main.ts) against a disposable test server.
// Usage: bun run smoke:app
//
// A temporary AI_ENGINEER_HOME holds a legacy config.json (plaintext local.apiKey and rcon.password, provider local);
// AI_ENGINEER_NO_KEYRING=1 keeps the real keyring out of it, so the start-up migration goes to the 0600 fallback
// credentials.json there. The app runs under a pseudo-terminal (`script`) so its `model` command works.
// The engineer is paired as the test owner (test_spawn with the app's id), a message is sent with test_message,
// and the reply, the terminal's `model` list and the in-game `/ai model` list (test_model) are checked; then that
// config.json ended up secret-free and credentials.json is 0600.
//
// The local server is only sent requests, never started or reconfigured: SMOKE_LOCAL_URL (default
// http://127.0.0.1:8080). Its key: SMOKE_LOCAL_KEY_FROM, a config.json read only for `local.apiKey` (default the owner's
// ~/.config/ai-engineer/config.json; "none" for a server without a key). Keys are never printed. Without a reachable
// model the reply check is skipped (and said so).
import { strict as assert } from "node:assert";
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import { ROOT, startServer } from "./factorio";

const URL_ = (process.env.SMOKE_LOCAL_URL ?? "http://127.0.0.1:8080").replace(/\/+$/, "");
const keyFrom = process.env.SMOKE_LOCAL_KEY_FROM ?? join(homedir(), ".config", "ai-engineer", "config.json");
let key = "";
if (keyFrom !== "none") {
  try {
    const k = JSON.parse(readFileSync(keyFrom, "utf8"))?.local?.apiKey;
    if (typeof k === "string") key = k;
  } catch {
    console.log(`(no key read from ${keyFrom})`);
  }
}

// The model the server reports (a request only).
let model = "";
let context = 32768;
try {
  const r = await fetch(`${URL_}/v1/models`, { headers: key ? { authorization: `Bearer ${key}` } : {}, signal: AbortSignal.timeout(5000) });
  if (r.ok) model = String(((await r.json()) as any)?.data?.[0]?.id ?? "");
  else console.log(`(the local server answered ${r.status} to /v1/models: the model part is skipped)`);
} catch {
  console.log("(no local server reachable: the model part is skipped)");
}
try {
  const c = JSON.parse(readFileSync(keyFrom, "utf8"))?.local?.context;
  if (typeof c === "number" && c >= 8192) context = c;
} catch {}

const server = await startServer();
const rconPassword = (server.rcon as any).options.password as string;
const rconPort = (server.rcon as any).options.port as number;
const home = mkdtempSync(join(tmpdir(), "aie-smoke-"));
const appId = `smoke-${crypto.randomUUID()}`;
const secrets = [key, rconPassword].filter((s) => s.length >= 4);
const redact = (text: string) => secrets.reduce((t, s) => t.split(s).join("<redacted>"), text);
const results: string[] = [];
const ok = (what: string) => {
  results.push(`ok: ${what}`);
  console.log(`  ok: ${what}`);
};

let app: ReturnType<typeof spawn> | undefined;
try {
  writeFileSync(
    join(home, "config.json"),
    JSON.stringify(
      {
        provider: "local",
        local: { url: URL_, model: model || "smoke-model", context, think: false, ...(key ? { apiKey: key } : {}) },
        apiKey: "",
        model: "sonnet",
        effort: "medium",
        humor: 1,
        rcon: { host: "127.0.0.1", port: rconPort, password: rconPassword },
        appId,
      },
      null,
      2,
    ),
    { mode: 0o600 },
  );

  // The app's own environment: no inherited AI_ENGINEER_* keys, the temporary home, no keyring.
  const env: Record<string, string> = {};
  for (const [k, v] of Object.entries(process.env)) if (v !== undefined && !k.startsWith("AI_ENGINEER_")) env[k] = v;
  Object.assign(env, { AI_ENGINEER_HOME: home, AI_ENGINEER_NO_KEYRING: "1" });
  const command = `bun ${JSON.stringify(join(ROOT, "app", "src", "main.ts"))}`;
  app = spawn("script", ["-qfec", command, "/dev/null"], { env, stdio: ["pipe", "pipe", "pipe"], cwd: ROOT, detached: true });
  let output = "";
  const take = (chunk: Buffer) => {
    const text = redact(chunk.toString()).replace(/\r/g, "");
    output += text;
    process.stdout.write(text.replace(/^/gm, "  app| "));
  };
  app.stdout!.on("data", take);
  app.stderr!.on("data", take);
  const seen = (re: RegExp, what: string, seconds: number) =>
    server.until(what, seconds, async () => re.test(output) || (app!.exitCode !== null ? Promise.reject(new Error(`the app exited: ${what}`)) : false), 250);
  const aie = async (op: string, payload: Record<string, unknown> = {}) =>
    JSON.parse(await server.rcon.command("/aie " + JSON.stringify({ op, app: appId, ...payload })));

  // Pairing: the app asks for a code; the test owner takes it (no player can type /ai-pair headless).
  await seen(/\/ai-pair \d{6}/, "the pairing code", 60);
  assert.ok((await aie("test_spawn", { position: { x: 0, y: 0 } })).ok);
  await seen(/Paired with/, "pairing", 30);
  ok("paired");

  // The models are published to the game: /ai model lists the profile.
  const listed = await server.until("the in-game model list", 30, async () => {
    const answer = String((await aie("test_model", { as: 0 })).answer ?? "");
    return /\(active\)/.test(answer) ? answer : null;
  });
  console.log(redact(listed).replace(/^/gm, "  game| "));
  const profile = /^\s+(\S+): .*\(active\)/m.exec(listed)?.[1];
  assert.ok(profile && profile.startsWith("local-"), "the active profile is listed in game");
  ok(`/ai model in game lists ${profile} (active)`);

  // The terminal's `model` lists it too.
  app.stdin!.write("model\n");
  await seen(new RegExp(`\\*\\s+${profile.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}\\b`), "the terminal's model list", 15);
  ok("`model` on the terminal lists the profile, marked active");

  // A message, and the model's reply.
  if (model) {
    assert.ok((await aie("test_message", { text: "Hi! Just say hello back in a few words; don't use any tools." })).ok);
    await seen(/engineer: \S/, "the engineer's reply", 300);
    ok("a message got a reply from the local model");
  } else {
    results.push("skipped: message and reply (no local model reachable)");
  }

  // Credentials: config.json secret-free, the fallback file private.
  const config = readFileSync(join(home, "config.json"), "utf8");
  assert.ok(!secrets.some((s) => config.includes(s)), "config.json holds no key or password");
  assert.ok(!/"apiKey"\s*:\s*"[^"]/.test(config) && !/"password"\s*:\s*"[^"]/.test(config), "no populated key fields");
  ok("config.json is secret-free");
  const file = join(home, "credentials.json");
  assert.ok(existsSync(file), "credentials.json exists (keyring off)");
  assert.equal(statSync(file).mode & 0o777, 0o600, "credentials.json is 0600");
  const stored = readFileSync(file, "utf8");
  assert.ok(secrets.every((s) => stored.includes(s)), "the migrated credentials are in it");
  ok("credentials.json is 0600 and holds the migrated credentials");
  console.log("\nSMOKE TEST PASSED");
} catch (error) {
  console.log(`\nSMOKE TEST FAILED: ${redact(error instanceof Error ? error.message : String(error))}`);
  process.exitCode = 1;
} finally {
  // The whole group: `script` and the app under it.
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
  for (const line of results) console.log(line);
}
