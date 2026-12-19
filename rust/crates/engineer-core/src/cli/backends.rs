//! How each coding CLI is run headless with only the game's tools, and how its streamed JSON is read. Every run is
//! locked down by per-run flags and environment (never by writing into the CLI's own settings):
//!   Claude Code: --tools "" (no built-in tools), --strict-mcp-config with our own --mcp-config, permission mode dontAsk
//!     with --allowedTools for the game server only, no settings files (--setting-sources ""), no slash commands.
//!   Codex: --ignore-user-config (so none of the user's MCP servers, hooks or profiles), read-only sandbox, approvals
//!     never, shell/unified-exec/apply-patch/web search/image tools off, the game server alone.
//!   OpenCode: a private XDG_CONFIG_HOME (the user's global config, plugins and MCP servers aren't read), project config
//!     off, one agent whose permissions deny everything but the game server's tools.
use crate::config::{CliKind, home_dir};
use crate::secret::Secret;
use crate::wire;
use regex::Regex;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::LazyLock;

/// The MCP server's name in every CLI.
pub const SERVER: &str = "factorio";
/// The environment variable the bearer token travels in (so it's in no file and no argument).
pub const TOKEN_ENV: &str = "FACTORIO_MCP_TOKEN";
/// The environment variable a local server's key travels in (never written in a config).
pub const LOCAL_KEY_ENV: &str = "FACTORIO_LOCAL_KEY";

#[derive(Clone, Debug, Default)]
pub struct LocalServer {
    pub url: String,
    pub key: Option<Secret>,
    /// The model's context and the most it writes in one reply, in tokens, when the app knows them (the same server's
    /// local profile): declared to OpenCode so it compacts its own session. None: nothing is declared.
    pub limits: Option<(i64, i64)>,
}

#[derive(Clone, Debug)]
pub struct RunSpec {
    pub kind: CliKind,
    pub model: Option<String>,
    pub effort: Option<String>,
    /// The engineer's system prompt.
    pub system: String,
    /// This turn's input.
    pub prompt: String,
    /// The CLI's own session to continue, when this conversation has one.
    pub session: Option<String>,
    /// The run's private directory (deleted after the run): its per-run files (MCP config, prompt) are in it.
    pub dir: String,
    /// The conversation's private home for this CLI (kept between turns so its own session can be resumed).
    pub home: String,
    /// OpenCode: the app-owned database holding its own login and sessions (never the owner's).
    pub opencode_db: Option<String>,
    /// OpenCode through a local OpenAI-compatible server.
    pub local: Option<LocalServer>,
    pub url: String,
}

#[derive(Clone, Debug, Default)]
pub struct Launch {
    pub args: Vec<String>,
    /// Variables added to the environment (the token is added by the driver).
    pub env: BTreeMap<String, String>,
    /// Files to write in the private directory before starting: path relative to it, and contents.
    pub files: Vec<(String, String)>,
    /// Symlinks to make in the conversation's home (path relative to it -> the real file): only the CLI's login, linked
    /// so a token it refreshes is written back to the real file.
    pub links: Vec<(String, PathBuf)>,
    /// Codex: the driver writes `models.json` (codex_catalog) before the run.
    pub catalog: bool,
    /// Whether the CLI may need the desktop's keyring (its login isn't in a file we linked).
    pub keyring: bool,
    /// The input to send on stdin.
    pub stdin: Option<String>,
    /// The session id this run uses when it's known in advance (Claude Code).
    pub session: Option<String>,
}

/// The built-in tools Claude Code could offer; `--tools ""` removes them and this list denies them again.
const CLAUDE_BUILTIN: [&str; 20] = [
    "Bash",
    "BashOutput",
    "KillShell",
    "Edit",
    "Write",
    "Read",
    "Glob",
    "Grep",
    "NotebookEdit",
    "WebFetch",
    "WebSearch",
    "Task",
    "Agent",
    "TodoWrite",
    "Skill",
    "SlashCommand",
    "ExitPlanMode",
    "PowerShell",
    "Monitor",
    "ToolSearch",
];

fn tool_prefix(kind: CliKind) -> String {
    match kind {
        CliKind::ClaudeCode => format!("mcp__{SERVER}__"),
        CliKind::Codex => String::new(),
        CliKind::OpenCode => format!("{SERVER}_"),
    }
}

/// The bare tool name of a tool call as the CLI reports it, or None when it isn't one of the game server's.
pub fn game_tool(kind: CliKind, name: &str, server: Option<&str>) -> Option<String> {
    if kind == CliKind::Codex {
        return (server == Some(SERVER)).then(|| name.to_string());
    }
    name.strip_prefix(tool_prefix(kind).as_str())
        .map(String::from)
}

fn toml(value: &str) -> String {
    wire::stringify(&json!(value))
}

fn args(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

pub fn launch(spec: &RunSpec) -> Launch {
    match spec.kind {
        CliKind::ClaudeCode => {
            let session = spec
                .session
                .clone()
                .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
            let login = login_of(spec.kind, spec);
            let mcp = wire::stringify(
                &json!({"mcpServers": {SERVER: {"type": "http", "url": spec.url, "headers": {"Authorization": format!("Bearer ${{{TOKEN_ENV}}}")}}}}),
            );
            let mut a = args(&[
                "-p",
                "--output-format",
                "stream-json",
                "--verbose",
                "--system-prompt",
            ]);
            a.push(spec.system.clone());
            a.extend(args(&[
                "--system-prompt-snapshot",
                "off",
                "--tools",
                "",
                "--strict-mcp-config",
                "--mcp-config",
            ]));
            a.push(format!("{}/mcp.json", spec.dir));
            a.extend(args(&["--allowedTools"]));
            a.push(format!("mcp__{SERVER}"));
            a.push("--disallowedTools".into());
            a.push(CLAUDE_BUILTIN.join(","));
            a.extend(args(&[
                "--permission-mode",
                "dontAsk",
                "--permission-prompts",
                "none",
                "--setting-sources",
                "",
                "--disable-slash-commands",
                "--no-chrome",
            ]));
            a.push(
                if spec.session.is_some() {
                    "--resume"
                } else {
                    "--session-id"
                }
                .into(),
            );
            a.push(session.clone());
            if let Some(m) = &spec.model {
                a.extend(["--model".into(), m.clone()]);
            }
            if let Some(e) = &spec.effort {
                a.extend(["--effort".into(), e.clone()]);
            }
            let mut env = BTreeMap::new();
            env.insert(
                "CLAUDE_CONFIG_DIR".to_string(),
                format!("{}/.claude", spec.home),
            );
            env.extend(login.env);
            Launch {
                args: a,
                env,
                files: vec![("mcp.json".into(), mcp)],
                links: login.links,
                keyring: login.keyring,
                stdin: Some(spec.prompt.clone()),
                session: Some(session),
                ..Default::default()
            }
        }
        CliKind::Codex => {
            let login = login_of(spec.kind, spec);
            let mut config = vec![
                format!("approval_policy={}", toml("never")),
                format!("sandbox_mode={}", toml("read-only")),
                format!("mcp_servers.{SERVER}.url={}", toml(&spec.url)),
                format!(
                    "mcp_servers.{SERVER}.bearer_token_env_var={}",
                    toml(TOKEN_ENV)
                ),
                format!(
                    "mcp_servers.{SERVER}.default_tools_approval_mode={}",
                    toml("approve")
                ),
                format!(
                    "model_instructions_file={}",
                    toml(&format!("{}/system.md", spec.dir))
                ),
                format!("web_search={}", toml("disabled")),
            ];
            // Everything else Codex can offer, off. Its built-in file-patch tool comes from the model catalog, not a
            // switch: a copy of the catalog without it (made by the driver, see codex_catalog) is used.
            for off in [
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
                "features.code_mode=false",
                "features.code_mode_only=false",
                "features.js_repl=false",
                "features.multi_agent=false",
                "features.multi_agent_v2=false",
                "features.collab=false",
                "features.memory_tool=false",
                "features.undo=false",
                "agents.enabled=false",
            ] {
                config.push(off.into());
            }
            config.push(format!(
                "model_catalog_json={}",
                toml(&format!("{}/models.json", spec.dir))
            ));
            for off in [
                "skills.include_instructions=false",
                "skills.bundled.enabled=false",
                "include_collaboration_mode_instructions=false",
                "tools.experimental_request_user_input.enabled=false",
            ] {
                config.push(off.into());
            }
            if let Some(e) = &spec.effort {
                config.push(format!("model_reasoning_effort={}", toml(e)));
            }
            let mut a = args(&["exec"]);
            if spec.session.is_some() {
                a.push("resume".into());
            }
            a.extend(args(&[
                "--json",
                "--ignore-user-config",
                "--ignore-rules",
                "--skip-git-repo-check",
            ]));
            for c in config {
                a.extend(["-c".into(), c]);
            }
            if let Some(m) = &spec.model {
                a.extend(["-m".into(), m.clone()]);
            }
            if let Some(s) = &spec.session {
                a.push(s.clone());
            }
            a.push("-".into());
            let mut env = BTreeMap::new();
            env.insert("CODEX_HOME".to_string(), format!("{}/codex", spec.home));
            env.extend(login.env);
            Launch {
                args: a,
                env,
                files: vec![("system.md".into(), spec.system.clone())],
                catalog: true,
                links: login.links,
                keyring: login.keyring,
                stdin: Some(spec.prompt.clone()),
                ..Default::default()
            }
        }
        CliKind::OpenCode => {
            // `read` is offered on a path that doesn't exist, so every read is refused: OpenCode's free gateway refuses
            // ("Free usage limit reached") a request whose tools include none of OpenCode's own, and with everything
            // denied but the game's tools that is exactly what the model's request looks like.
            let permissions = json!([
                {"action": "*", "resource": "*", "effect": "deny"},
                {"action": format!("{SERVER}_*"), "resource": "*", "effect": "allow"},
                {"action": "read", "resource": READ_SENTINEL, "effect": "allow"},
            ]);
            // Static: OPENCODE_CONFIG_CONTENT is expanded for {file:…} and {env:…} before it's read, so nothing derived from
            // the game or the conversation may go in it. The engineer's prompt is the body of an agent file, read as plain
            // text. (A local server's provider has only the address and model id from setup, validated there.)
            let model_id = spec
                .local
                .as_ref()
                .and(spec.model.as_deref())
                .and_then(|m| m.strip_prefix("local/"));
            let mut config = serde_json::Map::new();
            config.insert("update".into(), json!("disable"));
            config.insert("snapshots".into(), json!(false));
            config.insert("default_agent".into(), json!("engineer"));
            config.insert("permissions".into(), permissions.clone());
            if let (Some(local), Some(id)) = (&spec.local, model_id) {
                let mut provider = serde_json::Map::new();
                provider.insert("name".into(), json!("Local"));
                if local.key.is_some() {
                    provider.insert("env".into(), json!([LOCAL_KEY_ENV]));
                }
                provider.insert(
                    "package".into(),
                    json!("@opencode/ai/providers/openai-compatible"),
                );
                provider.insert("settings".into(), json!({"baseURL": local.url}));
                // OpenCode needs both fields together, and compacts by itself only for a model whose limits it knows.
                let model = match local.limits {
                    Some((context, output)) => {
                        json!({"limit": {"context": context, "output": output}})
                    }
                    None => json!({}),
                };
                provider.insert("models".into(), json!({id: model}));
                config.insert("providers".into(), json!({"local": provider}));
            }
            config.insert(
                "agents".into(),
                json!({"engineer": {"mode": "primary", "permissions": permissions}}),
            );
            config.insert(
                "mcp".into(),
                json!({"servers": {SERVER: {"type": "remote", "url": spec.url, "oauth": false, "headers": {"Authorization": format!("Bearer {{env:{TOKEN_ENV}}}")}, "codemode": false, "protocol": "legacy"}}}),
            );
            let login = login_of(spec.kind, spec);
            let mut a = args(&[
                "run",
                "--standalone",
                "--agent",
                "engineer",
                "--format",
                "json",
                "--archived",
            ]);
            if let Some(s) = &spec.session {
                a.extend(["--session".into(), s.clone()]);
            }
            // (OpenCode has no effort flag: its model reference takes a variant, provider/model#variant.)
            if let Some(m) = &spec.model {
                a.push("--model".into());
                a.push(match &spec.effort {
                    Some(e) => format!("{m}#{e}"),
                    None => m.clone(),
                });
            }
            let mut env = BTreeMap::new();
            env.insert(
                "OPENCODE_CONFIG_CONTENT".to_string(),
                wire::stringify(&Value::Object(config)),
            );
            env.insert(
                "OPENCODE_CONFIG_DIR".to_string(),
                format!("{}/oc", spec.dir),
            );
            env.insert("OPENCODE_DISABLE_PROJECT_CONFIG".to_string(), "1".into());
            env.insert("OPENCODE_DISABLE_CLAUDE_CODE".to_string(), "1".into());
            env.insert("OPENCODE_DISABLE_AUTOUPDATE".to_string(), "1".into());
            if let Some(key) = spec.local.as_ref().and_then(|l| l.key.clone()) {
                env.insert(LOCAL_KEY_ENV.to_string(), key.expose().to_string());
            }
            env.extend(login.env);
            Launch {
                args: a,
                env,
                files: vec![(
                    "oc/agents/engineer.md".into(),
                    format!(
                        "---\ndescription: The engineer\nmode: primary\n---\n\n{}\n",
                        spec.system
                    ),
                )],
                links: login.links,
                keyring: login.keyring,
                stdin: Some(spec.prompt.clone()),
                ..Default::default()
            }
        }
    }
}

struct Login {
    links: Vec<(String, PathBuf)>,
    keyring: bool,
    env: BTreeMap<String, String>,
}

/// The only thing of the owner's a CLI gets into its private home: its login, for Claude Code and Codex. A file is linked
/// (not copied, so a refreshed token goes back to the real file); where the login isn't in a file (the desktop's keyring),
/// the CLI is let reach it. OpenCode never gets the owner's: it uses an app-owned database with a login of its own.
fn login_of(kind: CliKind, spec: &RunSpec) -> Login {
    let mut links = vec![];
    let mut env = BTreeMap::new();
    let mut found = false;
    let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let mut link = |to: &str, from: Option<PathBuf>| {
        if let Some(from) = from.filter(|f| f.exists()) {
            links.push((to.to_string(), from));
            found = true;
        }
    };
    match kind {
        CliKind::ClaudeCode => link(
            ".claude/.credentials.json",
            var("CLAUDE_CONFIG_DIR")
                .map(PathBuf::from)
                .or_else(|| home_dir().ok().map(|h| h.join(".claude")))
                .map(|d| d.join(".credentials.json")),
        ),
        CliKind::Codex => link(
            "codex/auth.json",
            var("CODEX_HOME")
                .map(PathBuf::from)
                .or_else(|| home_dir().ok().map(|h| h.join(".codex")))
                .map(|d| d.join("auth.json")),
        ),
        CliKind::OpenCode => {
            if let Some(db) = &spec.opencode_db {
                env.insert("OPENCODE_DB".to_string(), db.clone());
            }
            found = true;
        }
    }
    Login {
        links,
        keyring: !found,
        env,
    }
}

static ALLOWED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(PATH|LANG|LANGUAGE|LC_[A-Z_]+|TERM|TZ|COLORTERM|(HTTPS?|ALL|NO)_PROXY|(https?|all|no)_proxy|SSL_CERT_(FILE|DIR)|NODE_EXTRA_CA_CERTS|REQUESTS_CA_BUNDLE|SystemRoot|SYSTEMROOT|windir|ComSpec|PATHEXT)$").unwrap()
});
/// Only when its login is in the desktop's keyring.
static KEYRING: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(DBUS_SESSION_BUS_ADDRESS|XDG_RUNTIME_DIR)$").unwrap());

/// The environment a CLI is started with: an allowlist from the app's own (path, locale, terminal, proxies and
/// certificates; the desktop session's keyring variables only when its login needs them), then a private home for
/// everything it would read or write (HOME and the XDG directories, in the conversation's private home), then `extra`.
pub fn child_env(
    base: &[(String, String)],
    home: &str,
    keyring: bool,
    extra: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for (k, v) in base {
        if ALLOWED.is_match(k) || (keyring && KEYRING.is_match(k)) {
            out.insert(k.clone(), v.clone());
        }
    }
    for (k, v) in [
        ("HOME", home.to_string()),
        ("USERPROFILE", home.to_string()),
        ("APPDATA", format!("{home}/AppData/Roaming")),
        ("LOCALAPPDATA", format!("{home}/AppData/Local")),
        ("XDG_CONFIG_HOME", format!("{home}/.config")),
        ("XDG_DATA_HOME", format!("{home}/.local/share")),
        ("XDG_STATE_HOME", format!("{home}/.local/state")),
        ("XDG_CACHE_HOME", format!("{home}/.cache")),
        ("TMPDIR", format!("{home}/.tmp")),
        ("TEMP", format!("{home}/.tmp")),
        ("TMP", format!("{home}/.tmp")),
    ] {
        out.insert(k.to_string(), v);
    }
    out.extend(extra.iter().map(|(k, v)| (k.clone(), v.clone())));
    out
}

/// The owner's own environment as pairs (what `child_env` filters).
pub fn process_env() -> Vec<(String, String)> {
    std::env::vars().collect()
}

/// Directories to make in a private home (what the CLIs expect in it).
pub const HOME_DIRS: [&str; 5] = [".config", ".local/share", ".local/state", ".cache", ".tmp"];

/// One thing a CLI's output told us.
#[derive(Clone, Debug, PartialEq)]
pub enum CliEvent {
    Session(String),
    /// A block of the engineer's words.
    Text(String),
    /// A tool of the game server was called (name as the game knows it).
    Tool(String),
    /// The CLI used something that isn't a game tool: the run is stopped.
    Violation(String),
    /// The tools the CLI says it has (Claude Code's init line): anything that isn't a game tool is a violation.
    Inventory {
        names: Vec<String>,
        servers: Vec<String>,
    },
    /// The CLI says its provider failed and it will try again: why (it is still waiting for the model; no output).
    Retry(String),
    Done {
        error: Option<String>,
        limited: Option<bool>,
    },
}

fn s(v: &Value) -> String {
    match v {
        Value::String(t) => t.clone(),
        other => wire::display(Some(other)),
    }
}

fn nonblank(v: &Value) -> Option<&str> {
    v.as_str().filter(|t| !t.trim().is_empty())
}

/// Reads one CLI's output line by line. A line that isn't JSON is ignored.
pub fn parse_line(kind: CliKind, line: &str) -> Vec<CliEvent> {
    let Ok(e) = wire::parse(line) else {
        return vec![];
    };
    if !e.is_object() {
        return vec![];
    }
    match kind {
        CliKind::ClaudeCode => claude_events(&e),
        CliKind::Codex => codex_events(&e),
        CliKind::OpenCode => opencode_events(&e),
    }
}

fn claude_events(e: &Value) -> Vec<CliEvent> {
    let mut out = vec![];
    if e["type"] == "system"
        && e["subtype"] == "init"
        && let Some(id) = e["session_id"].as_str()
    {
        out.push(CliEvent::Session(id.into()));
        if let Some(tools) = e["tools"].as_array() {
            let servers = e["mcp_servers"]
                .as_array()
                .map(|a| a.iter().map(|x| s(&x["name"])).collect())
                .unwrap_or_default();
            out.push(CliEvent::Inventory {
                names: tools.iter().map(s).collect(),
                servers,
            });
        }
    }
    if e["type"] == "assistant"
        && let Some(blocks) = e["message"]["content"].as_array()
    {
        for block in blocks {
            if block["type"] == "text"
                && let Some(t) = nonblank(&block["text"])
            {
                out.push(CliEvent::Text(t.into()));
            } else if block["type"] == "tool_use" {
                let name = s(&block["name"]);
                out.push(match game_tool(CliKind::ClaudeCode, &name, None) {
                    Some(n) => CliEvent::Tool(n),
                    None => CliEvent::Violation(format!("Claude Code used its own tool {name}")),
                });
            }
        }
    }
    // (Documented: `system/api_retry`, one before each retry of a failed API request.)
    if e["type"] == "system" && e["subtype"] == "api_retry" {
        let status = e["error_status"]
            .as_i64()
            .map(|s| format!(" ({s})"))
            .unwrap_or_default();
        out.push(CliEvent::Retry(format!(
            "{}{status}, attempt {} of {}",
            s(&e["error"]),
            e["attempt"],
            e["max_retries"]
        )));
    }
    if e["type"] == "result" {
        if let Some(id) = e["session_id"].as_str() {
            out.push(CliEvent::Session(id.into()));
        }
        let error = e["is_error"].as_bool().unwrap_or(false).then(|| {
            let r = s(&e["result"]);
            if !r.is_empty() && r != "null" {
                r
            } else if let Some(sub) = e["subtype"].as_str().filter(|x| !x.is_empty()) {
                sub.into()
            } else {
                "Claude Code failed".into()
            }
        });
        out.push(CliEvent::Done {
            error,
            limited: None,
        });
    }
    out
}

fn codex_events(e: &Value) -> Vec<CliEvent> {
    let mut out = vec![];
    if e["type"] == "thread.started"
        && let Some(id) = e["thread_id"].as_str()
    {
        out.push(CliEvent::Session(id.into()));
    }
    let item = &e["item"];
    let kind = e["type"].as_str().unwrap_or("");
    if item.is_object() && (kind == "item.started" || kind == "item.completed") {
        let item_type = item["type"].as_str().unwrap_or("");
        if item_type == "agent_message"
            && kind == "item.completed"
            && let Some(t) = nonblank(&item["text"])
        {
            out.push(CliEvent::Text(t.into()));
        } else if item_type == "mcp_tool_call" && kind == "item.started" {
            let (tool, server) = (s(&item["tool"]), s(&item["server"]));
            out.push(match game_tool(CliKind::Codex, &tool, Some(&server)) {
                Some(n) => CliEvent::Tool(n),
                None => CliEvent::Violation(format!("Codex called {server}/{tool}")),
            });
        } else if item_type == "tool_call" {
            // Codex 0.178 reports a raw tool attempt as `tool_call {tool}` (no server, no input): an MCP tool is the
            // namespace and name joined, `mcp__<server>__<tool>`. A call that also has a typed `mcp_tool_call` item
            // is only that one; a bare one is counted when it completes (an unanswered one, started at the turn's
            // end, did nothing). `update_plan` only records a to-do list. Anything else (its code-mode `exec`, a
            // shell, an image tool, a sleep) isn't the game's.
            let tool = s(&item["tool"]);
            match tool.strip_prefix(format!("mcp__{SERVER}__").as_str()) {
                Some(name) if !name.is_empty() => {
                    if kind == "item.completed" {
                        out.push(CliEvent::Tool(name.to_string()));
                    }
                }
                _ if tool == "update_plan" => {}
                _ => out.push(CliEvent::Violation(format!(
                    "Codex started its own tool_call {tool}"
                ))),
            }
        } else if ![
            "agent_message",
            "reasoning",
            "error",
            "mcp_tool_call",
            "todo_list",
        ]
        .contains(&item_type)
        {
            // Anything else (a command, a file change, a search, an agent) isn't the game's.
            out.push(CliEvent::Violation(format!(
                "Codex started its own {}",
                s(&item["type"])
            )));
        }
    }
    if kind == "turn.completed" {
        out.push(CliEvent::Done {
            error: None,
            limited: None,
        });
    }
    if kind == "turn.failed" {
        let m = e["error"]["message"]
            .as_str()
            .map(String::from)
            .unwrap_or_else(|| "Codex failed".into());
        out.push(CliEvent::Done {
            error: Some(m),
            limited: None,
        });
    }
    // (An "error" event is followed by turn.failed.)
    out
}

/// The only path OpenCode's `read` is allowed on: it names nothing, so the tool is offered and never works.
const READ_SENTINEL: &str = "/aie-no-such-folder/*";

static LIMIT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)limit|rate").unwrap());

fn opencode_events(e: &Value) -> Vec<CliEvent> {
    let mut out = vec![];
    if let Some(id) = e["sessionID"].as_str() {
        out.push(CliEvent::Session(id.into()));
    }
    let part = &e["part"];
    let kind = e["type"].as_str().unwrap_or("");
    if kind == "text"
        && let Some(t) = nonblank(&part["text"])
    {
        out.push(CliEvent::Text(t.into()));
    }
    if kind == "tool_use" {
        let name = s(&part["tool"]);
        match game_tool(CliKind::OpenCode, &name, None) {
            Some(n) => out.push(CliEvent::Tool(n)),
            // The offered-but-refused `read` (see READ_SENTINEL): only a call that failed is harmless.
            None if name == "read" && part["state"]["status"] == "error" => {}
            None => out.push(CliEvent::Violation(format!(
                "OpenCode used its own tool {name}"
            ))),
        }
    }
    // Its own retries with a backoff (a rate limit, an overloaded provider), said as they happen: seen with a local stand-in
    // answering 429 and 503 (OpenCode 2.6.4): {type:"retry", attempt, nextRetryAt, error:{type, message, status, retryAfterMs?}}.
    if kind == "retry" {
        let error = &e["error"];
        let status = error["status"]
            .as_i64()
            .map(|s| format!(" ({s})"))
            .unwrap_or_default();
        let wait = e["nextRetryAt"]
            .as_i64()
            .zip(e["timestamp"].as_i64())
            .map(|(next, now)| format!(", next try in {}s", ((next - now).max(0) + 500) / 1000))
            .unwrap_or_default();
        out.push(CliEvent::Retry(format!(
            "{}{status}: {}, attempt {}{wait}",
            s(&error["type"]),
            s(&error["message"]),
            e["attempt"]
        )));
    }
    if kind == "step_finish" && part["reason"] != "tool-calls" {
        out.push(CliEvent::Done {
            error: None,
            limited: None,
        });
    }
    if kind == "error" {
        // A free model's usage limit (or a 429) is said plainly: the owner can pick another model in setup.
        let limited = LIMIT.is_match(&s(&e["error"]["type"])) || e["error"]["status"] == 429;
        let message = e["error"]["message"]
            .as_str()
            .map(String::from)
            .or_else(|| e["error"]["type"].as_str().map(String::from))
            .unwrap_or_else(|| "OpenCode failed".into());
        out.push(CliEvent::Done {
            error: Some(message),
            limited: Some(limited),
        });
    }
    out
}
