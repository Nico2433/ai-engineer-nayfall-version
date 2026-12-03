// End-to-end smoke test of the real app (app/src/main.ts) against a disposable test server.
// Usage: bun run smoke:app            the Bun app
//        bun run smoke:rust           the Rust app instead (AIE_APP=rust, RUST_APP=1 or --rust; AIE_APP_BIN or RUST_APP_BIN, default
//                                     rust/target/debug/ai-engineer: build it first with `cargo build -p ai-engineer`)
// Either needs port 47613 free (one copy of the app per computer): if another copy is running the test is skipped.
//
// A temporary AI_ENGINEER_HOME holds a legacy config.json (plaintext local.apiKey and rcon.password, provider local);
// AI_ENGINEER_NO_KEYRING=1 keeps the real keyring out of it, so the start-up migration goes to the 0600 fallback
// credentials.json there. The app runs under a pseudo-terminal (`script`) so its `model` command works.
// The engineer is paired as the test owner (test_spawn with the app's id), a message is sent with test_message,
// and the reply, the terminal's `model` list and the in-game `/ai model` list (test_model) are checked; then that
// config.json ended up secret-free and credentials.json is 0600.
//
// The local server is only sent requests, never started or reconfigured: SMOKE_LOCAL_URL (default
// http://127.0.0.1:8080). Its key: SMOKE_LOCAL_KEY_FROM, a config.json read only for `local.url`/`local.apiKey` (default
// the owner's ~/.config/ai-engineer/config.json; "none" for a server without a key), used only when that `local.url` is
// exactly the URL contacted (else the model part is skipped). The app's output stays in memory: only fixed pass/fail
// lines are printed (no keys, server answers or profile names). Without a reachable model the reply check is skipped.
import { strict as assert } from "node:assert";
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import { ROOT, startServer } from "./factorio";

const vars = process.env;
const rust = vars.RUST_APP === "1" || vars.AIE_APP === "rust" || process.argv.includes("--rust");
const rustBin = vars.AIE_APP_BIN ?? vars.RUST_APP_BIN ?? join(ROOT, "rust", "target", "debug", process.platform === "win32" ? "ai-engineer.exe" : "ai-engineer");

// One copy of the app per computer: its port answers with a greeting while another copy runs.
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
  console.log("SMOKE TEST SKIPPED: another copy of AI Engineer is running (port 47613 is taken); close it and run again.");
  process.exit(0);
}
if (rust && !existsSync(rustBin)) {
  console.log(`SMOKE TEST SKIPPED: no Rust binary at ${rustBin} (cargo build -p ai-engineer in rust/).`);
  process.exit(0);
}
// SMOKE_FAKE_MODEL=1: a model server of this script's own (no key, one fixed reply) stands in for the owner's, so the
// message and reply path runs anywhere. Same server for the Bun and the Rust app: what one's parser accepts the other's must.
const fakeModel =
  vars.SMOKE_FAKE_MODEL === "1"
    ? Bun.serve({
        hostname: "127.0.0.1",
        port: 0,
        async fetch(request) {
          const path = new URL(request.url).pathname;
          if (path === "/v1/models") return Response.json({ data: [{ id: "fake-model" }] });
          if (path !== "/v1/messages") return new Response("not found", { status: 404 });
          const send = (event: string, data: unknown) => `event: ${event}\ndata: ${JSON.stringify(data)}\n\n`;
          const body = [
            send("message_start", { type: "message_start", message: { id: "msg_fake", type: "message", role: "assistant", model: "fake-model", content: [], stop_reason: null, stop_sequence: null, usage: { input_tokens: 10, output_tokens: 1 } } }),
            send("content_block_start", { type: "content_block_start", index: 0, content_block: { type: "text", text: "" } }),
            send("content_block_delta", { type: "content_block_delta", index: 0, delta: { type: "text_delta", text: "Hello from " } }),
            send("content_block_delta", { type: "content_block_delta", index: 0, delta: { type: "text_delta", text: "the fake model." } }),
            send("content_block_stop", { type: "content_block_stop", index: 0 }),
            send("message_delta", { type: "message_delta", delta: { stop_reason: "end_turn", stop_sequence: null }, usage: { output_tokens: 6 } }),
            send("message_stop", { type: "message_stop" }),
          ].join("");
          return new Response(body, { headers: { "content-type": "text/event-stream" } });
        },
      })
    : undefined;
const URL_ = fakeModel ? `http://127.0.0.1:${fakeModel.port}` : (vars.SMOKE_LOCAL_URL ?? "http://127.0.0.1:8080").replace(/\/+$/, "");
const keyFrom = fakeModel ? "none" : (vars.SMOKE_LOCAL_KEY_FROM ?? join(homedir(), ".config", "ai-engineer", "config.json"));
let key = "";
let context = 32768;
// Whether the model part runs: the key file's server must be the one contacted (a key is never sent elsewhere).
let useModel = true;
if (keyFrom !== "none") {
  let local: any;
  try {
    local = JSON.parse(readFileSync(keyFrom, "utf8"))?.local;
  } catch {}
  const configured = typeof local?.url === "string" ? local.url.replace(/\/+$/, "") : "";
  if (configured !== URL_) {
    useModel = false;
    console.log("(the key file's local server isn't the one contacted: the model part is skipped)");
  } else {
    if (typeof local.apiKey === "string") key = local.apiKey;
    if (typeof local.context === "number" && local.context >= 8192) context = local.context;
  }
}

// The model the server reports (a request only; its answer is never printed).
let model = "";
if (useModel) {
  try {
    const r = await fetch(`${URL_}/v1/models`, { headers: key ? { authorization: `Bearer ${key}` } : {}, signal: AbortSignal.timeout(5000) });
    if (r.ok) model = String(((await r.json()) as any)?.data?.[0]?.id ?? "");
    // (A 401/403: the server wants a key this script can't read, as when the owner's key binding is the environment's only;
    // the in-game and terminal lists don't depend on it, only the reply check does.)
    if (!model) console.log(`(the local server listed no model${r.ok ? "" : ` (HTTP ${r.status}: it may need a key this script can't read)`}: the model part is skipped)`);
  } catch {
    console.log("(no local server reachable: the model part is skipped)");
  }
}
if (!model) key = "";

const server = await startServer();
const rconPassword = (server.rcon as any).options.password as string;
const rconPort = (server.rcon as any).options.port as number;
const home = mkdtempSync(join(tmpdir(), "aie-smoke-"));
const appId = `smoke-${crypto.randomUUID()}`;
const secrets = [key, rconPassword].filter((s) => s.length >= 4);
const results: string[] = [];
/** The step running, named in a failure (fixed text only). */
let step = "start";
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

  // The app's own environment: no inherited app or provider variables (keys, tokens, headers, base URLs), the
  // temporary home, no keyring.
  const env: Record<string, string> = {};
  for (const [k, v] of Object.entries(vars))
    if (v !== undefined && !/^(AI_ENGINEER_|ANTHROPIC_|OPENAI_|LLAMA_|OLLAMA_)/.test(k)) env[k] = v;
  Object.assign(env, { AI_ENGINEER_HOME: home, AI_ENGINEER_NO_KEYRING: "1" });
  const command = rust ? JSON.stringify(rustBin) : `bun ${JSON.stringify(join(ROOT, "app", "src", "main.ts"))}`;
  app = spawn("script", ["-qfec", command, "/dev/null"], { env, stdio: ["pipe", "pipe", "pipe"], cwd: ROOT, detached: true });
  // Kept in memory only, never printed or written.
  let output = "";
  const take = (chunk: Buffer) => {
    output = (output + chunk.toString().replace(/\r/g, "")).slice(-200000);
  };
  app.stdout!.on("data", take);
  app.stderr!.on("data", take);
  const seen = (re: RegExp, what: string, seconds: number) =>
    server.until(what, seconds, async () => re.test(output) || (app!.exitCode !== null ? Promise.reject(new Error("the app exited")) : false), 250);
  const aie = async (op: string, payload: Record<string, unknown> = {}) =>
    JSON.parse(await server.rcon.command("/aie " + JSON.stringify({ op, app: appId, ...payload })));

  // Pairing: the app asks for a code; the test owner takes it (no player can type /ai-pair headless).
  step = "pairing";
  await seen(/\/ai-pair \d{6}/, "the pairing code", 60);
  assert.ok((await aie("test_spawn", { position: { x: 0, y: 0 } })).ok);
  await seen(/Paired with/, "pairing", 30);
  ok("paired");

  // The models are published to the game: /ai model lists the profile.
  step = "the in-game model list";
  const listed = await server.until("the in-game model list", 30, async () => {
    const answer = String((await aie("test_model", { as: 0 })).answer ?? "");
    return /\(active\)/.test(answer) ? answer : null;
  });
  // Protocol 6: the list is grouped by provider ("Local server (local)", then "  <model>: <label> (active)"), the models shown by
  // their short id, never by profile name or address. The active entry sits under the local server's heading.
  const lines = listed.split("\n");
  const at = lines.findIndex((l) => /^\s+\S+: .*\(active\)/.test(l));
  const profile = /^\s+(\S+): /.exec(lines[at] ?? "")?.[1];
  const heading = lines.slice(0, at).reverse().find((l) => /^\S/.test(l));
  assert.ok(profile && /^Local server \(local\)$/.test(heading ?? ""), "the active model is listed in game, under its provider");
  assert.ok(!/https?:|:\/\/|127\.0\.0\.1/.test(listed), "no address in the game's list");
  ok("/ai model in game: grouped by provider, the active model listed: yes (active)");

  // The terminal's `model` lists it too, under its provider, the active one starred.
  step = "the terminal's model list";
  app.stdin!.write("model\n");
  await seen(new RegExp(`Local server\\s+\\(model local <model>\\)[\\s\\S]*?\\*\\s+${profile.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}\\b`), "the terminal's model list", 15);
  ok("`model` on the terminal: grouped, the active model listed: yes (marked active)");

  // A message, and the model's reply.
  if (model) {
    step = "a reply from the local model";
    assert.ok((await aie("test_message", { text: "Hi! Just say hello back in a few words; don't use any tools." })).ok);
    await seen(/engineer: \S/, "the engineer's reply", 300);
    ok("a message got a reply from the local model");
  } else {
    results.push("skipped: message and reply (no usable local model)");
  }

  // Credentials: config.json secret-free, the fallback file private.
  step = "config.json secret-free";
  const config = readFileSync(join(home, "config.json"), "utf8");
  assert.ok(!secrets.some((s) => config.includes(s)), "config.json holds no key or password");
  assert.ok(!/"apiKey"\s*:\s*"[^"]/.test(config) && !/"password"\s*:\s*"[^"]/.test(config), "no populated key fields");
  ok("config.json is secret-free");
  step = "credentials.json 0600";
  const file = join(home, "credentials.json");
  assert.ok(existsSync(file), "credentials.json exists (keyring off)");
  assert.equal(statSync(file).mode & 0o777, 0o600, "credentials.json is 0600");
  const stored = readFileSync(file, "utf8");
  assert.ok(secrets.every((s) => stored.includes(s)), "the migrated credentials are in it");
  ok("credentials.json is 0600 and holds the migrated credentials");
  console.log("\nSMOKE TEST PASSED");
} catch {
  // (Only the step: an error's text may quote the app's output or the server's answers.)
  console.log(`\nSMOKE TEST FAILED at: ${step}`);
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
  fakeModel?.stop(true);
  rmSync(home, { recursive: true, force: true });
  for (const line of results) console.log(line);
}
