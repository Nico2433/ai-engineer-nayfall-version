// Runs one turn of the engineer through a coding CLI (Claude Code, Codex, OpenCode): the game's tools are served to it
// over the app's own local MCP server for the length of the run, the CLI is started headless in an empty private
// directory with per-run flags that leave it only those tools (backends.ts), and its streamed output becomes the
// engineer's words. Stopping the turn, a timeout, the app exiting or crashing all kill the CLI's whole process group.
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { CLI_COMMANDS, CLI_LABELS, TOKEN_ENV, cleanEnv, launch, parser, type CliEvent, type CliKind } from "./backends";
import { McpServer, type Lease } from "./mcp";
import { killAll, privateDir, spawnGroup } from "./proc";

/** A turn gives up after this long (a stuck CLI never holds the engineer for good). */
export const TURN_MS = 10 * 60 * 1000;

/** What went wrong with a CLI run, said so the owner can act on it. */
export class CliError extends Error {}

export type CliRun = {
  system: string;
  prompt: string;
  /** The prompt when the CLI's session has to start over (with a summary of the conversation in front). */
  freshPrompt?: string;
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
  /** The program to run instead of the CLI's usual name (tests). */
  command?: string;
  /** The MCP server to serve from (default: the app's shared one, started on first use). */
  mcp?: () => McpServer;
  env?: Record<string, string | undefined>;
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

/** Whether `text` reads like a login problem, for a pointer to the CLI's own login. */
const LOGIN = /log ?in|logged in|auth|credential|unauthori[sz]ed|\b401\b|api key/i;
const LOGIN_HINT: Record<CliKind, string> = { "claude-code": "claude", codex: "codex login", opencode: "opencode auth login" };

export class CliDriver {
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
        return await this.once({ ...run, prompt: run.freshPrompt ?? run.prompt }, undefined);
      throw error;
    }
  }

  private async once(run: CliRun, session: string | undefined): Promise<CliOutcome> {
    if (run.signal.aborted) return { session, texts: [], calls: 0 };
    const mcp = (this.options.mcp ?? sharedMcp)();
    const lease = mcp.lease({ tools: run.tools, call: run.call });
    const dir = privateDir();
    try {
      const plan = launch({
        kind: this.kind,
        model: this.options.model,
        effort: run.effort,
        system: run.system,
        prompt: run.prompt,
        session,
        dir: dir.path,
        url: mcp.url,
      });
      mkdirSync(join(dir.path, "work"));
      for (const [name, content] of Object.entries(plan.files)) {
        mkdirSync(dirname(join(dir.path, name)), { recursive: true });
        writeFileSync(join(dir.path, name), content, { mode: 0o600 });
      }
      const env = { ...cleanEnv(this.options.env ?? process.env), ...plan.env, [TOKEN_ENV]: lease.token };
      const started = performance.now();
      const group = spawnGroup(this.options.command ?? CLI_COMMANDS[this.kind], plan.args, { cwd: join(dir.path, "work"), env, stdin: plan.stdin });
      return await this.watch(run, group, started, session);
    } finally {
      lease.revoke();
      dir.remove();
    }
  }

  private async watch(run: CliRun, group: ReturnType<typeof spawnGroup>, started: number, session: string | undefined): Promise<CliOutcome> {
    const read = parser(this.kind);
    const texts: string[] = [];
    let calls = 0;
    let sessionId = session;
    let finished = null as { error?: string } | null;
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
      } else if (event.type === "violation") {
        violation ??= event.what;
        group.stop(0);
      } else if (event.type === "done") finished ??= { error: event.error };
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
        if (line) for (const event of read(line)) handle(event);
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
    const fail = (message: string, fresh = false): never => {
      throw Object.assign(new CliError(message), { fresh, session: any ? sessionId : undefined });
    };
    if (missing) fail(`${this.label} isn't installed, or ${CLI_COMMANDS[this.kind]} isn't on the PATH.`);
    if (violation) fail(`${violation}: stopped. Only the game's tools are allowed.`);
    if (timedOut) fail(`${this.label} took longer than ${Math.round((this.options.turnMs ?? TURN_MS) / 60000)} minutes and was stopped.`);
    const failure = finished?.error ?? (finished === null && code !== 0 ? stderr.trim().split("\n").slice(-3).join(" ").slice(0, 400) || `exit code ${code}` : undefined);
    if (failure !== undefined) {
      const hint = LOGIN.test(failure) ? ` Log in with \`${LOGIN_HINT[this.kind]}\` first.` : "";
      fail(`${this.label} failed: ${failure.slice(0, 400)}${hint}`, !any);
    }
    return outcome;
  }
}

type Retry = CliError & { fresh?: boolean };

/** Kills every CLI still running and removes their private directories (the exit hooks do this too). */
export const stopAll = killAll;
