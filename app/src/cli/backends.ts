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
import { existsSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";

export type CliKind = "claude-code" | "codex" | "opencode";
export const CLI_KINDS: readonly CliKind[] = ["claude-code", "codex", "opencode"];

export const CLI_LABELS: Record<CliKind, string> = { "claude-code": "Claude Code", codex: "Codex", opencode: "OpenCode" };
/** The program each one is started as. */
export const CLI_COMMANDS: Record<CliKind, string> = { "claude-code": "claude", codex: "codex", opencode: "opencode" };

/** The MCP server's name in every CLI. */
export const SERVER = "factorio";
/** The environment variable the bearer token travels in (so it's in no file and no argument). */
export const TOKEN_ENV = "FACTORIO_MCP_TOKEN";
/** The environment variable a local server's key travels in (never written in a config). */
export const LOCAL_KEY_ENV = "FACTORIO_LOCAL_KEY";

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
  /** The run's private directory (deleted after the run): its per-run files (MCP config, prompt) are in it. */
  dir: string;
  /** The conversation's private home for this CLI (kept between turns so its own session can be resumed). */
  home: string;
  /** OpenCode: the app-owned database holding its own login and sessions (never the owner's). */
  opencodeDb?: string;
  /** OpenCode through a local OpenAI-compatible server: its address, and whether its key is in `LOCAL_KEY_ENV`. */
  local?: { url: string; key?: string };
  url: string;
};

export type Launch = {
  args: string[];
  /** Variables added to the environment (the token is added by the driver). */
  env: Record<string, string>;
  /** Files to write in the private directory before starting: path relative to it, and contents. */
  files: Record<string, string>;
  /**
   * Symlinks to make in the private directory (path relative to it -> the real file): only the CLI's login, linked so a
   * token it refreshes is written back to the real file.
   */
  links: Record<string, string>;
  /** Codex: the driver writes `models.json` (codexCatalog) before the run. */
  catalog?: boolean;
  /** Whether the CLI may need the desktop's keyring (its login isn't in a file we linked). */
  keyring: boolean;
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
      const login = loginOf("claude-code", spec);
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
        env: { CLAUDE_CONFIG_DIR: `${spec.home}/.claude`, ...login.env },
        files: { "mcp.json": mcp },
        links: login.links,
        keyring: login.keyring,
        stdin: spec.prompt,
        session,
      };
    }
    case "codex": {
      const login = loginOf("codex", spec);
      const config = [
        `approval_policy=${toml("never")}`,
        `sandbox_mode=${toml("read-only")}`,
        `mcp_servers.${SERVER}.url=${toml(spec.url)}`,
        `mcp_servers.${SERVER}.bearer_token_env_var=${toml(TOKEN_ENV)}`,
        `mcp_servers.${SERVER}.default_tools_approval_mode=${toml("approve")}`,
        `model_instructions_file=${toml(`${spec.dir}/system.md`)}`,
        `web_search=${toml("disabled")}`,
        // Everything else Codex can offer, off (checked with `codex debug prompt-input` and a real run: see test:cli).
        "features.view_image=false",
        "features.shell_tool=false",
        "features.unified_exec=false",
        "features.image_generation=false",
        "features.plugins=false",
        "features.apps=false",
        "features.hooks=false",
        "features.memories=false",
        "features.sleep_tool=false",
        "features.computer_use=false",
        "features.browser_use=false",
        "features.goals=false",
        "agents.enabled=false",
        // Its built-in file-patch tool comes from the model catalog, not a switch: a copy of the catalog without it (made by
        // the driver, see codexCatalog) is used.
        `model_catalog_json=${toml(`${spec.dir}/models.json`)}`,
        "skills.include_instructions=false",
        "skills.bundled.enabled=false",
        "include_collaboration_mode_instructions=false",
        "tools.experimental_request_user_input.enabled=false",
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
        env: { CODEX_HOME: `${spec.home}/codex`, ...login.env },
        files: { "system.md": spec.system },
        catalog: true,
        links: login.links,
        keyring: login.keyring,
        stdin: spec.prompt,
      };
    }
    case "opencode": {
      const permissions = [
        { action: "*", resource: "*", effect: "deny" },
        { action: `${SERVER}_*`, resource: "*", effect: "allow" },
      ];
      // Static: OPENCODE_CONFIG_CONTENT is expanded for {file:…} and {env:…} before it's read, so nothing derived from the
      // game or the conversation may go in it. The engineer's prompt is the body of an agent file, read as plain text.
      // (A local server's provider has only the address and model id from setup, validated there.)
      const modelId = spec.local && spec.model?.startsWith("local/") ? spec.model.slice(6) : undefined;
      const providers = spec.local && modelId
        ? {
            providers: {
              local: {
                name: "Local",
                ...(spec.local.key ? { env: [LOCAL_KEY_ENV] } : {}),
                package: "@opencode/ai/providers/openai-compatible",
                settings: { baseURL: spec.local.url },
                models: { [modelId]: {} },
              },
            },
          }
        : {};
      const config = {
        update: "disable",
        snapshots: false,
        default_agent: "engineer",
        permissions,
        ...providers,
        agents: { engineer: { mode: "primary", permissions } },
        mcp: {
          servers: {
            [SERVER]: { type: "remote", url: spec.url, oauth: false, headers: { Authorization: `Bearer {env:${TOKEN_ENV}}` }, codemode: false, protocol: "legacy" },
          },
        },
      };
      const login = loginOf("opencode", spec);
      return {
        args: [
          "run", "--standalone", "--agent", "engineer", "--format", "json", "--archived",
          ...(spec.session ? ["--session", spec.session] : []),
          // (OpenCode has no effort flag: its model reference takes a variant, provider/model#variant, which only some models define.)
          ...(spec.model ? ["--model", spec.effort ? `${spec.model}#${spec.effort}` : spec.model] : []),
        ],
        env: {
          OPENCODE_CONFIG_CONTENT: JSON.stringify(config),
          OPENCODE_CONFIG_DIR: `${spec.dir}/oc`,
          OPENCODE_DISABLE_PROJECT_CONFIG: "1",
          OPENCODE_DISABLE_CLAUDE_CODE: "1",
          OPENCODE_DISABLE_AUTOUPDATE: "1",
          ...(spec.local?.key ? { [LOCAL_KEY_ENV]: spec.local.key } : {}),
          ...login.env,
        },
        files: { "oc/agents/engineer.md": `---\ndescription: The engineer\nmode: primary\n---\n\n${spec.system}\n` },
        links: login.links,
        keyring: login.keyring,
        stdin: spec.prompt,
      };
    }
  }
}

/**
 * Machine-wide settings a CLI reads whatever its home is (the machine administrator's policy: they can't be removed
 * from here). Returns the ones that exist, to warn about at activation.
 */
export function managedSettings(kind: CliKind, exists: (path: string) => boolean = existsSync): string[] {
  const programData = process["env"].ProgramData || "C:\\ProgramData";
  const candidates: Record<CliKind, string[]> = {
    "claude-code": ["/etc/claude-code/managed-settings.json", "/etc/claude-code/managed-settings.d", "/etc/claude-code/managed-mcp.json", "/etc/claude-code", "/Library/Application Support/ClaudeCode", join(programData, "ClaudeCode"), "C:\\Program Files\\ClaudeCode"],
    codex: ["/etc/codex", join(programData, "codex")],
    opencode: ["/etc/opencode", "/Library/Application Support/opencode", join(programData, "opencode")],
  };
  return candidates[kind].filter((path) => exists(path));
}

/**
 * The only thing of the owner's a CLI gets into its private home: its login, for Claude Code and Codex. A file is linked
 * (not copied, so a refreshed token goes back to the real file); where the login isn't in a file (the desktop's keyring),
 * the CLI is let reach it. OpenCode never gets the owner's: it uses an app-owned database with a login of its own
 * (`opencodeDb`, made once in setup), since its database also holds the owner's integrations and remote config.
 * Link paths are relative to the home.
 */
function loginOf(kind: CliKind, spec: Pick<RunSpec, "opencodeDb">): { links: Record<string, string>; keyring: boolean; env: Record<string, string> } {
  const links: Record<string, string> = {};
  const env: Record<string, string> = {};
  let found = false;
  const link = (to: string, from: string) => {
    if (existsSync(from)) {
      links[to] = from;
      found = true;
    }
  };
  if (kind === "claude-code") link(".claude/.credentials.json", join(process["env"].CLAUDE_CONFIG_DIR || join(homedir(), ".claude"), ".credentials.json"));
  else if (kind === "codex") link("codex/auth.json", join(process["env"].CODEX_HOME || join(homedir(), ".codex"), "auth.json"));
  else {
    if (spec.opencodeDb) env.OPENCODE_DB = spec.opencodeDb;
    found = true;
  }
  return { links, keyring: !found, env };
}

/** What a CLI is told of the owner's environment (everything else is left out). */
const ALLOWED = /^(PATH|LANG|LANGUAGE|LC_[A-Z_]+|TERM|TZ|COLORTERM|(HTTPS?|ALL|NO)_PROXY|(https?|all|no)_proxy|SSL_CERT_(FILE|DIR)|NODE_EXTRA_CA_CERTS|REQUESTS_CA_BUNDLE|SystemRoot|SYSTEMROOT|windir|ComSpec|PATHEXT)$/;
/** Only when its login is in the desktop's keyring. */
const KEYRING = /^(DBUS_SESSION_BUS_ADDRESS|XDG_RUNTIME_DIR)$/;

/**
 * The environment a CLI is started with: an allowlist from the app's own (path, locale, terminal, proxies and
 * certificates; the desktop session's keyring variables only when its login needs them), then a private home for
 * everything it would read or write (HOME and the XDG directories, in the run's private directory), then `extra`.
 */
export function childEnv(base: Record<string, string | undefined>, home: string, keyring: boolean, extra: Record<string, string>): Record<string, string> {
  const out: Record<string, string> = {};
  for (const [key, value] of Object.entries(base)) if (value !== undefined && (ALLOWED.test(key) || (keyring && KEYRING.test(key)))) out[key] = value;
  Object.assign(out, {
    HOME: home,
    USERPROFILE: home,
    APPDATA: `${home}/AppData/Roaming`,
    LOCALAPPDATA: `${home}/AppData/Local`,
    XDG_CONFIG_HOME: `${home}/.config`,
    XDG_DATA_HOME: `${home}/.local/share`,
    XDG_STATE_HOME: `${home}/.local/state`,
    XDG_CACHE_HOME: `${home}/.cache`,
    TMPDIR: `${home}/.tmp`,
    TEMP: `${home}/.tmp`,
    TMP: `${home}/.tmp`,
  });
  return { ...out, ...extra };
}

/** Directories to make in a private home (what the CLIs expect in it). */
export const HOME_DIRS = [".config", ".local/share", ".local/state", ".cache", ".tmp"];

/** One thing a CLI's output told us. */
export type CliEvent =
  | { type: "session"; id: string }
  /** A block of the engineer's words. */
  | { type: "text"; text: string }
  /** A tool of the game server was called (name as the game knows it). */
  | { type: "tool"; name: string }
  /** The CLI used something that isn't a game tool: the run is stopped. */
  | { type: "violation"; what: string }
  /** The tools the CLI says it has (Claude Code's init line): anything that isn't a game tool is a violation. */
  | { type: "inventory"; names: string[]; servers: string[] }
  | { type: "done"; error?: string; limited?: boolean };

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
  if (e.type === "system" && e.subtype === "init" && typeof e.session_id === "string") {
    out.push({ type: "session", id: e.session_id });
    if (Array.isArray(e.tools)) {
      const servers = Array.isArray(e.mcp_servers) ? e.mcp_servers.map((s: { name?: unknown }) => String(s?.name)) : [];
      out.push({ type: "inventory", names: e.tools.map(String), servers });
    }
  }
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
    } else if (!["agent_message", "reasoning", "error", "mcp_tool_call"].includes(item.type)) {
      // Anything else (a command, a file change, a search, its code-mode `exec`, an agent) isn't the game's.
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
  if (e.type === "error") {
    // A free model's usage limit (or a 429) is said plainly: the owner can pick another model in setup.
    const limited = /limit|rate/i.test(String(e.error?.type)) || e.error?.status === 429;
    out.push({ type: "done", error: String(e.error?.message ?? e.error?.type ?? "OpenCode failed"), limited });
  }
  return out;
}
