// Runs one turn of the engineer through a coding CLI (Claude Code, Codex, OpenCode): the game's tools are served to it
// over the app's own local MCP server for the length of the run, the CLI is started headless in an empty private
// directory with per-run flags that leave it only those tools (backends.ts), and its streamed output becomes the
// engineer's words. Stopping the turn, a timeout, the app exiting or crashing all kill the CLI's whole process group.
import { chmodSync, lstatSync, mkdirSync, rmSync, symlinkSync, unlinkSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join } from "node:path";
import { CLI_COMMANDS, CLI_LABELS, HOME_DIRS, SERVER, TOKEN_ENV, childEnv, gameTool, launch, parser, type CliEvent, type CliKind } from "./backends";
import { McpServer, type Lease } from "./mcp";
import { dataDir } from "../config";
import { projectConfigAbove } from "./resolve";
import { killAll, privateDir, spawnGroup } from "./proc";

/** A turn gives up after this long (a stuck CLI never holds the engineer for good). */
export const TURN_MS = 10 * 60 * 1000;

/**
 * What went wrong with a CLI run. Its message is for the app's log only (redacted and bounded: `redact`); the game's chat
 * gets `CHAT_FAILURE`, never what the CLI printed.
 */
export class CliError extends Error {
  /** A fixed sentence for the game's chat, when the failure is one to say plainly (never text the CLI printed). */
  chat?: string;
}

/** What the engineer says when OpenCode's free model hit its usage limit. */
export const RATE_LIMIT_CHAT = "OpenCode's free model is rate-limited; pick another model with --setup.";

/** What the engineer says in the game when its CLI failed. */
export const CHAT_FAILURE = "The engineer's CLI backend failed (see the app log).";

/** Text safe for the log: no long token-like strings or bearer values, the owner's home as ~, bounded. */
export function redact(text: string, max = 400): string {
  return text
    .replaceAll(homedir(), "~")
    .replace(/Bearer\s+\S+/gi, "Bearer …")
    .replace(/\b(sk|ghp|gho|xox[a-z])[-_][\w-]{8,}/g, "…")
    .replace(/[A-Za-z0-9+/_=-]{32,}/g, "…")
    .replace(/\s+/g, " ")
    .trim()
    .slice(0, max);
}

export type CliRun = {
  system: string;
  prompt: string;
  /** The prompt when the CLI's session has to start over (with a summary of the conversation in front). */
  freshPrompt?: string;
  /** The conversation's key (the saved conversation's name): its private home and folder are kept under it between turns. */
  conversation: string;
  /** The CLI's session for this conversation, if it has one. */
  session?: string;
  effort?: "low" | "medium" | "high";
  signal: AbortSignal;
  tools: Lease["tools"];
  call: Lease["call"];
  /** A block of the engineer's words: progress while a tool call follows it, else the reply. */
  say: (text: string, progress: boolean) => Promise<unknown> | unknown;
  /** The first output arrived, this many seconds after the start. */
  started?: (seconds: number) => void;
};

export type CliOutcome = { session?: string; texts: string[]; calls: number };

export type CliOptions = {
  model?: string;
  /** The program to run: its absolute path (resolveCli), or in tests a stand-in. Default: the CLI's usual name. */
  command?: string;
  /** The profile's reasoning effort, where the CLI has a flag for it. */
  effort?: "low" | "medium" | "high";
  /** OpenCode through a local OpenAI-compatible server: its address and, if it wants one, its key (kept in memory only). */
  local?: { url: string; key?: string };
  /** Where conversation homes and the OpenCode login are kept (default: `cli/` in the app's data folder). */
  root?: string;
  /** The MCP server to serve from (default: the app's shared one, started on first use). */
  mcp?: () => McpServer;
  /** The environment the CLI's own is taken from (default: the app's); only an allowlist of it is passed on. */
  env?: Record<string, string | undefined>;
  /** Added to the CLI's environment as it is (tests). */
  extraEnv?: Record<string, string>;
  /** Every line the CLI prints, and no stop on a tool of its own (the tests that probe the lock-down). */
  inspect?: (line: string) => void;
  /** The tools and servers a CLI says it has (Claude Code's init line). */
  onInventory?: (names: string[], servers: string[]) => void;
  turnMs?: number;
};

let shared: McpServer | null = null;
/** The app's one MCP server: started on first use, stopped when the app exits. */
export function sharedMcp(): McpServer {
  if (!shared) {
    shared = McpServer.start();
    process.on("exit", () => shared?.stop());
  }
  return shared;
}

let catalogCache: string | undefined;
/**
 * Codex's model catalog with the tools that come with a model (its file-patch tool, experimental tools, search) removed:
 * they aren't switches in its config, so the run is given this copy instead (`model_catalog_json`). Read once from
 * `codex debug models` (run in the run's own private home) and kept for the app's lifetime.
 */
export async function codexCatalog(env: Record<string, string>, cwd: string, command = "codex"): Promise<string> {
  if (catalogCache) return catalogCache;
  const run = spawnGroup(command, ["debug", "models"], { cwd, env });
  let out = "";
  run.child.stdout!.setEncoding("utf8").on("data", (c: string) => (out += c));
  run.child.stderr!.resume();
  let missing = false;
  run.child.once("error", (error) => (missing = (error as NodeJS.ErrnoException).code === "ENOENT"));
  const timer = setTimeout(() => run.stop(0), 30_000);
  const code = await run.exited;
  clearTimeout(timer);
  if (missing) throw new CliError("Codex isn't installed, or codex isn't on the PATH.");
  let catalog: { models?: Array<Record<string, unknown>> };
  try {
    catalog = JSON.parse(out.slice(out.indexOf("{")));
  } catch {
    throw new CliError(`Codex's model list couldn't be read (exit code ${code}).`);
  }
  if (!Array.isArray(catalog.models) || !catalog.models.length) throw new CliError("Codex's model list was empty.");
  for (const model of catalog.models) {
    model.apply_patch_tool_type = null;
    model.experimental_supported_tools = [];
    model.supports_search_tool = false;
  }
  return (catalogCache = JSON.stringify(catalog));
}

/** Whether `text` reads like a login problem, for a pointer to the CLI's own login. */
const LOGIN = /log ?in|logged in|auth|credential|unauthori[sz]ed|\b401\b|api key/i;
const LOGIN_HINT: Record<CliKind, string> = { "claude-code": "claude", codex: "codex login", opencode: "opencode auth login" };

/** The app's folder for the coding CLIs: conversation homes (`conv/<key>/<cli>/`) and OpenCode's own login (`login/opencode/`). */
export const cliRoot = () => join(dataDir(), "cli");
const keyOf = (conversation: string) => conversation.replace(/[^\w-]/g, "") || "chat";

/** Makes a folder private (0700), with the folders above it up to `root`. */
function privateTree(root: string, path: string) {
  mkdirSync(path, { recursive: true, mode: 0o700 });
  for (let at = path; at.startsWith(root) && at !== root; at = dirname(at)) chmodSync(at, 0o700);
}

/** OpenCode's own home and database: the app-owned login, made once in setup, shared by every conversation. */
export function opencodeLogin(root = cliRoot()): { home: string; db: string } {
  const home = join(root, "login", "opencode", "home");
  return { home, db: join(root, "login", "opencode", "opencode.db") };
}

/** Removes a conversation's homes (every CLI's): the owner cleared the chat. */
export function forgetConversation(conversation: string, root = cliRoot()) {
  rmSync(join(root, "conv", keyOf(conversation)), { recursive: true, force: true });
}

export class CliDriver {
  /** Times a lost session was started over with a summary (a healthy resume never counts). */
  restarts = 0;

  constructor(
    readonly kind: CliKind,
    readonly options: CliOptions = {},
  ) {}

  get label(): string {
    return CLI_LABELS[this.kind];
  }

  get model(): string | undefined {
    return this.options.model;
  }

  /** Runs one turn. Resolves when the CLI is done (or was stopped); throws CliError when it failed. */
  async run(run: CliRun): Promise<CliOutcome> {
    try {
      return await this.once(run, run.session);
    } catch (error) {
      // A session the CLI no longer has (cleaned up, another machine): start over once, with the summary.
      if (run.session && error instanceof CliError && (error as Retry).fresh && !run.signal.aborted)
        return (this.restarts++, await this.once({ ...run, prompt: run.freshPrompt ?? run.prompt }, undefined));
      throw error;
    }
  }

  private async once(run: CliRun, session: string | undefined): Promise<CliOutcome> {
    if (run.signal.aborted) return { session, texts: [], calls: 0 };
    let lease: ReturnType<McpServer["lease"]> | undefined;
    let dir: ReturnType<typeof privateDir> | undefined;
    try {
      const mcp = (this.options.mcp ?? sharedMcp)();
      lease = mcp.lease({ tools: run.tools, call: run.call });
      dir = privateDir();
      const root = this.options.root ?? cliRoot();
      // The conversation's home and folder stay between turns (so the CLI's own session resumes); only its login is linked in.
      const base = join(root, "conv", keyOf(run.conversation), this.kind);
      const home = join(base, "home");
      const work = join(base, "work");
      privateTree(root, home);
      privateTree(root, work);
      const stray = projectConfigAbove(work);
      if (stray) throw new CliError(`${this.label} wasn't started: ${stray} (project configuration or instructions it would load) is in the folder it runs in or above it.`);
      const login = opencodeLogin(root);
      const plan = launch({
        kind: this.kind,
        model: this.options.model,
        effort: this.options.effort ?? run.effort,
        system: run.system,
        prompt: run.prompt,
        session,
        dir: dir.path,
        home,
        opencodeDb: this.kind === "opencode" ? login.db : undefined,
        local: this.kind === "opencode" ? this.options.local : undefined,
        url: mcp.url,
      });
      for (const sub of HOME_DIRS) privateTree(root, join(home, sub));
      for (const [name, content] of Object.entries(plan.files)) {
        mkdirSync(dirname(join(dir.path, name)), { recursive: true });
        writeFileSync(join(dir.path, name), content, { mode: 0o600 });
      }
      for (const [name, target] of Object.entries(plan.links)) {
        const at = join(home, name);
        privateTree(root, dirname(at));
        try {
          lstatSync(at);
          unlinkSync(at);
        } catch {}
        symlinkSync(target, at);
      }
      const env = childEnv(this.options.env ?? process["env"], home, plan.keyring, { ...plan.env, ...this.options.extraEnv, [TOKEN_ENV]: lease.token });
      if (plan.catalog) writeFileSync(join(dir.path, "models.json"), await codexCatalog(env, work, this.options.command), { mode: 0o600 });
      const started = performance.now();
      const group = spawnGroup(this.options.command ?? CLI_COMMANDS[this.kind], plan.args, { cwd: work, env, stdin: plan.stdin, directory: dir.path });
      return await this.watch(run, group, started, session);
    } finally {
      lease?.revoke();
      dir?.remove();
    }
  }

  private async watch(run: CliRun, group: ReturnType<typeof spawnGroup>, started: number, session: string | undefined): Promise<CliOutcome> {
    const read = parser(this.kind);
    const texts: string[] = [];
    let calls = 0;
    let sessionId = session;
    let finished = null as { error?: string; limited?: boolean } | null;
    let violation: string | null = null;
    let timedOut = false;
    let any = false;
    let stderr = "";
    let missing = false;
    // The last block of words waits until the next event says whether a tool call follows it.
    let held: string | null = null;
    let chain: Promise<unknown> = Promise.resolve();
    const speak = (text: string, progress: boolean) => {
      chain = chain.then(() => run.say(text, progress)).catch(() => {});
    };
    const handle = (event: CliEvent) => {
      if (event.type === "session") sessionId = event.id;
      else if (event.type === "text") {
        if (held !== null) {
          speak(held, true);
          texts.push(held);
        }
        held = event.text.trim();
      } else if (event.type === "tool") {
        calls++;
        if (held !== null) {
          speak(held, true);
          texts.push(held);
          held = null;
        }
      } else if (event.type === "inventory") {
        // The CLI's own account of its tools: a tool or server that isn't the game's is an alarm.
        this.options.onInventory?.(event.names, event.servers);
        const strange = [...event.names.filter((n) => gameTool(this.kind, n) === null), ...event.servers.filter((n) => n !== SERVER)];
        if (strange.length && !this.options.inspect) {
          violation ??= `${this.label} offers tools of its own (${strange.slice(0, 5).join(", ")})`;
          group.stop(0);
        }
      } else if (event.type === "violation") {
        if (!this.options.inspect) {
          violation ??= event.what;
          group.stop(0);
        }
      } else if (event.type === "done") finished ??= { error: event.error, limited: event.limited };
      if (event.type === "text" || event.type === "tool") {
        if (!any) run.started?.((performance.now() - started) / 1000);
        any = true;
      }
    };
    let buffer = "";
    const feed = (chunk: string) => {
      buffer += chunk;
      let at: number;
      while ((at = buffer.indexOf("\n")) >= 0) {
        const line = buffer.slice(0, at).trim();
        buffer = buffer.slice(at + 1);
        if (line) {
          this.options.inspect?.(line);
          for (const event of read(line)) handle(event);
        }
      }
    };
    group.child.stdout!.setEncoding("utf8").on("data", feed);
    group.child.stderr!.setEncoding("utf8").on("data", (chunk: string) => (stderr = (stderr + chunk).slice(-1500)));
    group.child.once("error", (error) => {
      missing = (error as NodeJS.ErrnoException).code === "ENOENT";
      stderr = error.message;
    });
    const onAbort = () => group.stop();
    run.signal.addEventListener("abort", onAbort, { once: true });
    const timer = setTimeout(() => {
      timedOut = true;
      group.stop();
    }, this.options.turnMs ?? TURN_MS);
    let code: number | null;
    try {
      code = await group.exited;
    } finally {
      clearTimeout(timer);
      run.signal.removeEventListener("abort", onAbort);
    }
    if (buffer.trim()) for (const event of read(buffer.trim())) handle(event);
    const stopped = run.signal.aborted;
    // The last words are the reply, unless the run was cut off.
    if (held !== null) {
      if (!stopped) speak(held, false);
      texts.push(held);
    }
    await chain;
    const outcome = { session: sessionId, texts, calls };
    if (stopped) return outcome;
    const fail = (message: string, fresh = false, chat?: string): never => {
      throw Object.assign(new CliError(redact(message, 500)), { fresh: fresh && !chat, session: any ? sessionId : undefined, chat });
    };
    if (missing) fail(`${this.label} isn't installed, or ${CLI_COMMANDS[this.kind]} isn't on the PATH.`);
    if (violation) fail(`${violation}: stopped. Only the game's tools are allowed. (Treat this as an alarm: the CLI's lock-down didn't hold.)`);
    if (timedOut) fail(`${this.label} took longer than ${Math.round((this.options.turnMs ?? TURN_MS) / 60000)} minutes and was stopped.`);
    const failure = finished?.error ?? (finished === null && code !== 0 ? stderr.trim().split("\n").slice(-3).join(" ").slice(0, 400) || `exit code ${code}` : undefined);
    if (failure !== undefined) {
      const hint = LOGIN.test(failure) ? ` Log in with \`${LOGIN_HINT[this.kind]}\` first.` : "";
      fail(`${this.label} failed: ${redact(failure)}${hint}`, !any, finished?.limited && this.kind === "opencode" ? RATE_LIMIT_CHAT : undefined);
    }
    return outcome;
  }
}

type Retry = CliError & { fresh?: boolean };

/** Kills every CLI still running and removes their private directories (the exit hooks do this too). */
export const stopAll = killAll;
