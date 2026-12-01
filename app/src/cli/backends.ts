// How each coding CLI is run headless with only the game's tools, and how its streamed JSON is read. Every run is
// locked down by per-run flags and environment (never by writing into the CLI's own settings), checked against each
// CLI's own `--help` and by a real run that asks it to execute a shell command:
//   Claude Code: --tools "" (no built-in tools), --strict-mcp-config with our own --mcp-config, permission mode dontAsk
//     with --allowedTools for the game server only, no settings files (--setting-sources ""), no slash commands.
//   Codex: --ignore-user-config (so none of the user's MCP servers, hooks or profiles), read-only sandbox, approvals
//     never, shell/unified-exec/apply-patch/web search/image tools off, the game server alone.
//   OpenCode: a private XDG_CONFIG_HOME (the user's global config, plugins and MCP servers aren't read), project config
//     off, one agent whose permissions deny everything but the game server's tools.
import { randomUUID } from "node:crypto";

export type CliKind = "claude-code" | "codex" | "opencode";
export const CLI_KINDS: readonly CliKind[] = ["claude-code", "codex", "opencode"];

export const CLI_LABELS: Record<CliKind, string> = { "claude-code": "Claude Code", codex: "Codex", opencode: "OpenCode" };
/** The program each one is started as. */
export const CLI_COMMANDS: Record<CliKind, string> = { "claude-code": "claude", codex: "codex", opencode: "opencode" };

/** The MCP server's name in every CLI. */
export const SERVER = "factorio";
/** The environment variable the bearer token travels in (so it's in no file and no argument). */
export const TOKEN_ENV = "FACTORIO_MCP_TOKEN";

export type RunSpec = {
  kind: CliKind;
  model?: string;
  effort?: "low" | "medium" | "high";
  /** The engineer's system prompt. */
  system: string;
  /** This turn's input. */
  prompt: string;
  /** The CLI's own session to continue, when this conversation has one. */
  session?: string;
  /** The private directory: the CLI runs in `<dir>/work`; its per-run files are in `dir`. */
  dir: string;
  url: string;
};

export type Launch = {
  args: string[];
  /** Variables added to the environment (the token is added by the driver). */
  env: Record<string, string>;
  /** Files to write in the private directory before starting: path relative to it, and contents. */
  files: Record<string, string>;
  /** The input to send on stdin (undefined: none). */
  stdin?: string;
  /** The session id this run uses when it's known in advance (Claude Code). */
  session?: string;
};

/** The built-in tools Claude Code could offer; `--tools ""` removes them and this list denies them again. */
const CLAUDE_BUILTIN = [
  "Bash", "BashOutput", "KillShell", "Edit", "Write", "Read", "Glob", "Grep", "NotebookEdit", "WebFetch", "WebSearch",
  "Task", "Agent", "TodoWrite", "Skill", "SlashCommand", "ExitPlanMode", "PowerShell", "Monitor", "ToolSearch",
];

/** The strings that name a tool of the game server in each CLI. */
export const toolPrefix: Record<CliKind, string> = { "claude-code": `mcp__${SERVER}__`, codex: "", opencode: `${SERVER}_` };

/** The bare tool name of a tool call as the CLI reports it, or null when it isn't one of the game server's. */
export function gameTool(kind: CliKind, name: string, server?: string): string | null {
  if (kind === "codex") return server === SERVER ? name : null;
  const prefix = toolPrefix[kind];
  return name.startsWith(prefix) ? name.slice(prefix.length) : null;
}

const toml = (value: string) => JSON.stringify(value);

export function launch(spec: RunSpec): Launch {
  switch (spec.kind) {
    case "claude-code": {
      const session = spec.session ?? randomUUID();
      const mcp = JSON.stringify({ mcpServers: { [SERVER]: { type: "http", url: spec.url, headers: { Authorization: `Bearer \${${TOKEN_ENV}}` } } } });
      return {
        args: [
          "-p", "--output-format", "stream-json", "--verbose",
          "--system-prompt", spec.system, "--system-prompt-snapshot", "off",
          "--tools", "",
          "--strict-mcp-config", "--mcp-config", `${spec.dir}/mcp.json`,
          "--allowedTools", `mcp__${SERVER}`,
          "--disallowedTools", CLAUDE_BUILTIN.join(","),
          "--permission-mode", "dontAsk", "--permission-prompts", "none",
          "--setting-sources", "", "--disable-slash-commands", "--no-chrome",
          ...(spec.session ? ["--resume", session] : ["--session-id", session]),
          ...(spec.model ? ["--model", spec.model] : []),
          ...(spec.effort ? ["--effort", spec.effort] : []),
        ],
        env: {},
        files: { "mcp.json": mcp },
        stdin: spec.prompt,
        session,
      };
    }
    case "codex": {
      const config = [
        `approval_policy=${toml("never")}`,
        `sandbox_mode=${toml("read-only")}`,
        `mcp_servers.${SERVER}.url=${toml(spec.url)}`,
        `mcp_servers.${SERVER}.bearer_token_env_var=${toml(TOKEN_ENV)}`,
        `mcp_servers.${SERVER}.default_tools_approval_mode=${toml("approve")}`,
        `model_instructions_file=${toml(`${spec.dir}/system.md`)}`,
        `web_search=${toml("disabled")}`,
        "include_apply_patch_tool=false",
        "features.shell_tool=false",
        "features.unified_exec=false",
        "features.image_generation=false",
        "features.plugins=false",
        "features.apps=false",
        "features.hooks=false",
        "features.memories=false",
        ...(spec.effort ? [`model_reasoning_effort=${toml(spec.effort)}`] : []),
      ].flatMap((c) => ["-c", c]);
      return {
        args: [
          "exec", ...(spec.session ? ["resume"] : []),
          "--json", "--ignore-user-config", "--ignore-rules", "--skip-git-repo-check",
          ...config,
          ...(spec.model ? ["-m", spec.model] : []),
          ...(spec.session ? [spec.session] : []),
          "-",
        ],
        env: {},
        files: { "system.md": spec.system },
        stdin: spec.prompt,
      };
    }
    case "opencode": {
      const permissions = [
        { action: "*", resource: "*", effect: "deny" },
        { action: `${SERVER}_*`, resource: "*", effect: "allow" },
      ];
      const config = {
        update: "disable",
        snapshots: false,
        default_agent: "engineer",
        permissions,
        agents: { engineer: { mode: "primary", system: spec.system, permissions } },
        mcp: {
          servers: {
            [SERVER]: { type: "remote", url: spec.url, oauth: false, headers: { Authorization: `Bearer {env:${TOKEN_ENV}}` }, codemode: false, protocol: "legacy" },
          },
        },
      };
      return {
        args: [
          "run", "--standalone", "--agent", "engineer", "--format", "json", "--archived",
          ...(spec.session ? ["--session", spec.session] : []),
          ...(spec.model ? ["--model", spec.model] : []),
          spec.prompt,
        ],
        env: {
          OPENCODE_CONFIG_CONTENT: JSON.stringify(config),
          // The user's global config (and with it their other MCP servers, plugins, agents) isn't read: it's looked up here.
          XDG_CONFIG_HOME: `${spec.dir}/xdg`,
          OPENCODE_DISABLE_PROJECT_CONFIG: "1",
          OPENCODE_DISABLE_CLAUDE_CODE: "1",
          OPENCODE_DISABLE_AUTOUPDATE: "1",
        },
        files: { "xdg/.keep": "" },
      };
    }
  }
}

/** The environment a CLI is started with: the app's own, without the app's private variables and OpenCode's session ones. */
export function cleanEnv(base: Record<string, string | undefined>): Record<string, string> {
  const out: Record<string, string> = {};
  for (const [key, value] of Object.entries(base)) {
    if (value === undefined) continue;
    if (key.startsWith("AI_ENGINEER_") || key.startsWith("OPENCODE") || key === TOKEN_ENV) continue;
    out[key] = value;
  }
  return out;
}

/** One thing a CLI's output told us. */
export type CliEvent =
  | { type: "session"; id: string }
  /** A block of the engineer's words. */
  | { type: "text"; text: string }
  /** A tool of the game server was called (name as the game knows it). */
  | { type: "tool"; name: string }
  /** The CLI used something that isn't a game tool: the run is stopped. */
  | { type: "violation"; what: string }
  | { type: "done"; error?: string };

/** Reads one CLI's output line by line. A line that isn't JSON is ignored. */
export function parser(kind: CliKind): (line: string) => CliEvent[] {
  return (line) => {
    let e: any;
    try {
      e = JSON.parse(line);
    } catch {
      return [];
    }
    if (!e || typeof e !== "object") return [];
    switch (kind) {
      case "claude-code":
        return claudeEvents(e);
      case "codex":
        return codexEvents(e);
      case "opencode":
        return opencodeEvents(e);
    }
  };
}

function claudeEvents(e: any): CliEvent[] {
  const out: CliEvent[] = [];
  if (e.type === "system" && e.subtype === "init" && typeof e.session_id === "string") out.push({ type: "session", id: e.session_id });
  if (e.type === "assistant" && Array.isArray(e.message?.content)) {
    for (const block of e.message.content) {
      if (block.type === "text" && typeof block.text === "string" && block.text.trim()) out.push({ type: "text", text: block.text });
      else if (block.type === "tool_use") {
        const name = gameTool("claude-code", String(block.name));
        out.push(name ? { type: "tool", name } : { type: "violation", what: `Claude Code used its own tool ${String(block.name)}` });
      }
    }
  }
  if (e.type === "result") {
    if (typeof e.session_id === "string") out.push({ type: "session", id: e.session_id });
    out.push({ type: "done", ...(e.is_error ? { error: String(e.result || e.subtype || "Claude Code failed") } : {}) });
  }
  return out;
}

function codexEvents(e: any): CliEvent[] {
  const out: CliEvent[] = [];
  if (e.type === "thread.started" && typeof e.thread_id === "string") out.push({ type: "session", id: e.thread_id });
  const item = e.item;
  if (item && (e.type === "item.started" || e.type === "item.completed")) {
    if (item.type === "agent_message" && e.type === "item.completed" && typeof item.text === "string" && item.text.trim()) out.push({ type: "text", text: item.text });
    else if (item.type === "mcp_tool_call" && e.type === "item.started") {
      const name = gameTool("codex", String(item.tool), String(item.server));
      out.push(name ? { type: "tool", name } : { type: "violation", what: `Codex called ${String(item.server)}/${String(item.tool)}` });
    } else if (item.type === "command_execution" || item.type === "file_change" || item.type === "web_search") {
      out.push({ type: "violation", what: `Codex started its own ${String(item.type)}` });
    }
  }
  if (e.type === "turn.completed") out.push({ type: "done" });
  if (e.type === "turn.failed") out.push({ type: "done", error: String(e.error?.message ?? "Codex failed") });
  // (An "error" event is followed by turn.failed.)
  return out;
}

function opencodeEvents(e: any): CliEvent[] {
  const out: CliEvent[] = [];
  if (typeof e.sessionID === "string") out.push({ type: "session", id: e.sessionID });
  const part = e.part;
  if (e.type === "text" && typeof part?.text === "string" && part.text.trim()) out.push({ type: "text", text: part.text });
  if (e.type === "tool_use") {
    const name = gameTool("opencode", String(part?.tool));
    out.push(name ? { type: "tool", name } : { type: "violation", what: `OpenCode used its own tool ${String(part?.tool)}` });
  }
  if (e.type === "step_finish" && part?.reason !== "tool-calls") out.push({ type: "done" });
  if (e.type === "error") out.push({ type: "done", error: String(e.error?.message ?? e.error?.type ?? "OpenCode failed") });
  return out;
}
