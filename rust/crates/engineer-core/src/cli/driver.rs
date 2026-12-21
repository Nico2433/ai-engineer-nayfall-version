//! Runs one turn of the engineer through a coding CLI (Claude Code, Codex, OpenCode): the game's tools are served to it
//! over a local MCP server for the length of the run, the CLI is started headless in an empty private directory with
//! per-run flags that leave it only those tools (backends.rs), and its streamed output becomes the engineer's words.
//! Stopping the turn, a timeout, the app exiting or crashing all kill the CLI's whole process group.
use super::backends::*;
use super::mcp::{McpServer, Tools};
use super::proc::*;
use super::resolve::project_config_here;
use crate::api::Signal;
use crate::config::{CliKind, data_dir};
use crate::fsx::{create_private_dir, ensure_private_dir, write_private};
use crate::secret::Secret;
use crate::wire;
use async_trait::async_trait;
use regex::Regex;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};
use tokio::io::AsyncReadExt;

/// A turn gives up after this long (a stuck CLI never holds the engineer for good).
pub const TURN: Duration = Duration::from_secs(10 * 60);

/// What the engineer says when OpenCode's free model hit its usage limit.
pub const RATE_LIMIT_CHAT: &str = "OpenCode's free quota is used up. Sign in to a provider for OpenCode (Model & keys, or `ai-engineer opencode login`), or use it with your local server.";

/// Added to the log line when OpenCode's free quota ran out (after what OpenCode itself said).
pub const RATE_LIMIT_HINT: &str = " OpenCode's free quota is used up. Sign in to a provider for OpenCode in Model & keys (for an API key saved in your own OpenCode nothing is needed, a sign-in account needs one sign-in for the app; console: `ai-engineer opencode login`), or use OpenCode with your local server.";

/// A run that has produced no output (and has no game tool call running) for this long is stopped. The CLIs say nothing
/// while the model works: a reasoning model sends its part only when it is complete (a long think can take a couple of
/// minutes), so 4 minutes is twice what was seen; through a local server the first prompt has to be read in full first
/// (a long one takes minutes on a slow card or a CPU), so it gets 6. Both are well under TURN.
pub const SILENCE: Duration = Duration::from_secs(4 * 60);
pub const SILENCE_LOCAL: Duration = Duration::from_secs(6 * 60);
/// After this long without output the app's log says so, and again about as often.
pub const NOTICE: Duration = Duration::from_secs(60);

/// What the engineer says in the game when its CLI failed.
pub const CHAT_FAILURE: &str = "The engineer's CLI backend failed (see the app log).";

/// The log line for a failed run: the program's own words and the app's hint, redacted and bounded together.
pub fn diagnostic(label: &str, failure: &str, hint: &str, secrets: &[String]) -> String {
    redact_with(&format!("{label} failed: {failure}{hint}"), 900, secrets)
}

/// What follows a CLI's own failure message in the log: the way out of OpenCode's used-up free quota, or the login to do.
pub fn failure_hint(kind: CliKind, limited: bool, failure: &str) -> String {
    if limited && kind == CliKind::OpenCode {
        RATE_LIMIT_HINT.to_string()
    } else if LOGIN.is_match(failure) {
        format!(" Log in with `{}` first.", login_hint(kind))
    } else {
        String::new()
    }
}

#[cfg(test)]
mod hint_tests {
    use super::*;

    #[test]
    fn the_whole_diagnostic_hint_included_is_redacted_and_bounded() {
        let token = concat!("sk", "-abcdefghijklmnopqrstuvwxyz0123456789ABCD");
        let hint = format!(
            " You are signed in to X: these models use that plan: {token}, Bearer abc.def {}",
            "z".repeat(2000)
        );
        let d = diagnostic(
            "OpenCode",
            "Free usage limit reached",
            &hint,
            &["hunter2".to_string()],
        );
        assert!(d.starts_with("OpenCode failed: Free usage limit reached"));
        assert!(!d.contains(token) && !d.contains("abc.def"), "{d}");
        assert!(d.chars().count() <= 900, "{}", d.chars().count());
        let d = diagnostic(
            "OpenCode",
            "key hunter2 refused",
            "",
            &["hunter2".to_string()],
        );
        assert!(!d.contains("hunter2"), "{d}");
    }

    #[test]
    fn opencodes_used_up_free_quota_gets_the_way_out_and_other_failures_keep_theirs() {
        let h = failure_hint(CliKind::OpenCode, true, "Free usage limit reached");
        assert!(
            h.contains("Model & keys")
                && h.contains("opencode login")
                && h.contains("local server"),
            "{h}"
        );
        assert!(!h.contains("sk-"));
        assert_eq!(failure_hint(CliKind::OpenCode, false, "boom"), "");
        assert!(failure_hint(CliKind::Codex, true, "please log in").contains("Log in with"));
    }
}

/// What went wrong with a CLI run. Its message is for the app's log only (redacted and bounded: `redact`); the game's chat
/// gets `chat` or `CHAT_FAILURE`, never what the CLI printed.
#[derive(Clone, Debug, Default)]
pub struct CliError {
    pub message: String,
    /// A fixed sentence for the game's chat, when the failure is one to say plainly (never text the CLI printed).
    pub chat: Option<String>,
    /// The session the CLI started before failing (it's still the conversation's).
    pub session: Option<String>,
    /// The session was lost: start over once with a summary.
    pub fresh: bool,
}

impl CliError {
    pub fn new(message: impl Into<String>) -> CliError {
        CliError {
            message: message.into(),
            ..Default::default()
        }
    }
}

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for CliError {}

/// Removes the actual secret values the run knows (the MCP token, a local server's key, any key-like variable of the run's
/// environment) from `text`, longest first. Done before anything is truncated, so a cut can't leave half of one.
pub fn scrub(text: &str, secrets: &[String]) -> String {
    let mut sorted: Vec<&String> = secrets.iter().filter(|s| !s.is_empty()).collect();
    sorted.sort_by_key(|s| std::cmp::Reverse(s.len()));
    let mut out = text.to_string();
    for s in sorted {
        out = out.replace(s.as_str(), "…");
    }
    out
}

/// The secret values of a run: its token, its local key, and every environment value whose name says it is one.
pub fn secret_values(
    env: &BTreeMap<String, String>,
    token: &str,
    local_key: Option<&str>,
) -> Vec<String> {
    static NAME: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)KEY|TOKEN|SECRET|PASSWORD|PASSWD|CREDENTIAL").unwrap());
    let mut out: Vec<String> = env
        .iter()
        .filter(|(k, v)| NAME.is_match(k) && !v.is_empty())
        .map(|(_, v)| v.clone())
        .collect();
    out.push(token.to_string());
    out.extend(local_key.map(String::from));
    out
}

/// `redact`, after the known secret values are removed.
pub fn redact_with(text: &str, max: usize, secrets: &[String]) -> String {
    redact(&scrub(text, secrets), max)
}

/// Text safe for the log: no long token-like strings or bearer values, the owner's home as ~, bounded.
pub fn redact(text: &str, max: usize) -> String {
    static LONG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[A-Za-z0-9+/_=-]{32,}").unwrap());
    static SPACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());
    let home = crate::paths::home_dir()
        .map(|h| h.to_string_lossy().into_owned())
        .unwrap_or_default();
    let t = if home.is_empty() {
        text.to_string()
    } else {
        text.replace(&home, "~")
    };
    let t = crate::secret::redact_secrets(&t);
    let t = LONG.replace_all(&t, "…");
    let t = SPACE.replace_all(&t, " ");
    wire::slice(t.trim(), 0, Some(max as isize))
}

/// What a run needs of the game: the tools it offers and runs, and the engineer's words.
#[async_trait(?Send)]
pub trait CliGame: Tools {
    /// A block of the engineer's words: progress while a tool call follows it, else the reply.
    async fn say(&self, text: &str, progress: bool);
    /// The first output arrived, this many seconds after the start.
    fn started(&self, _seconds: f64) {}
    /// The run ended without a word of the CLI's: it was waiting for the model this long (game tool calls not counted).
    fn waited(&self, _seconds: f64) {}
    /// A line for the app's log (never the game's chat).
    fn log(&self, _line: &str) {}
}

/// When a run last showed life, and whether a game tool call of ours is running (time spent there is the game's, not silence).
struct Activity {
    last: Cell<Instant>,
    busy: Cell<u32>,
    busy_since: Cell<Instant>,
    busy_total: Cell<Duration>,
}

impl Activity {
    fn new() -> Activity {
        Activity {
            last: Cell::new(Instant::now()),
            busy: Cell::new(0),
            busy_since: Cell::new(Instant::now()),
            busy_total: Cell::new(Duration::ZERO),
        }
    }
    fn mark(&self) {
        self.last.set(Instant::now());
    }
    /// How long nothing has come, zero while a game tool call runs.
    fn silent_for(&self) -> Duration {
        if self.busy.get() > 0 {
            Duration::ZERO
        } else {
            self.last.get().elapsed()
        }
    }
    fn begin_call(&self) {
        if self.busy.get() == 0 {
            self.busy_since.set(Instant::now());
        }
        self.busy.set(self.busy.get() + 1);
    }
    fn end_call(&self) {
        self.busy.set(self.busy.get() - 1);
        if self.busy.get() == 0 {
            self.busy_total
                .set(self.busy_total.get() + self.busy_since.get().elapsed());
        }
        self.mark();
    }
}

/// The run's game tools, with their calls counted as the game's time.
struct Tracked<'a> {
    game: &'a dyn CliGame,
    activity: Rc<Activity>,
}

#[async_trait(?Send)]
impl Tools for Tracked<'_> {
    fn tools(&self) -> Vec<serde_json::Value> {
        self.game.tools()
    }
    async fn call(
        &self,
        name: &str,
        args: &serde_json::Value,
    ) -> Result<super::mcp::McpResult, String> {
        self.activity.begin_call();
        let result = self.game.call(name, args).await;
        self.activity.end_call();
        result
    }
}

#[derive(Clone)]
pub struct CliRun<'a> {
    pub system: String,
    pub prompt: String,
    /// The prompt when the CLI's session has to start over (with a summary of the conversation in front).
    pub fresh_prompt: Option<String>,
    /// The conversation's key (the saved conversation's name): its private home and folder are kept under it.
    pub conversation: String,
    /// The CLI's session for this conversation, if it has one.
    pub session: Option<String>,
    pub effort: Option<String>,
    pub signal: &'a Signal,
    pub game: &'a dyn CliGame,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CliOutcome {
    pub session: Option<String>,
    pub texts: Vec<String>,
    pub calls: usize,
}

#[derive(Clone, Default)]
pub struct CliOptions {
    pub model: Option<String>,
    /// The program to run: its absolute path (resolve_cli), or in tests a stand-in. Default: the CLI's usual name.
    pub command: Option<String>,
    /// The profile's reasoning effort, where the CLI has a flag for it.
    pub effort: Option<String>,
    /// OpenCode through a local OpenAI-compatible server: its address and, if it wants one, its key (memory only).
    pub local: Option<LocalServer>,
    /// Where conversation homes and the OpenCode login are kept (default: `cli/` in the app's data folder).
    pub root: Option<PathBuf>,
    /// The environment the CLI's own is taken from (default: the app's); only an allowlist of it is passed on.
    pub env: Option<Vec<(String, String)>>,
    /// Added to the CLI's environment as it is (tests).
    pub extra_env: BTreeMap<String, String>,
    /// Every line the CLI prints, and no stop on a tool of its own (the tests that probe the lock-down).
    #[allow(clippy::type_complexity)]
    pub inspect: Option<Rc<dyn Fn(&str)>>,
    /// The tools and servers a CLI says it has (Claude Code's init line).
    #[allow(clippy::type_complexity)]
    pub on_inventory: Option<Rc<dyn Fn(&[String], &[String])>>,
    pub turn: Option<Duration>,
    /// How long a run may show nothing before it is stopped (default `SILENCE`, `SILENCE_LOCAL` for a local server).
    pub silence: Option<Duration>,
    /// How long before the log says it is waiting, and how often after (default `NOTICE`).
    pub notice: Option<Duration>,
    /// OpenCode: the owner's own OpenCode database, whose saved API keys (never OAuth) are lent to the app's private one at the
    /// start of each turn. None: nothing is lent (tests, a local server).
    pub owner_opencode_db: Option<PathBuf>,
}

static CATALOG: Mutex<Option<String>> = Mutex::new(None);

/// Codex's model catalog with the tools that come with a model (its file-patch tool, experimental tools, search) removed:
/// they aren't switches in its config, so the run is given this copy instead (`model_catalog_json`). Read once from
/// `codex debug models` (run in the run's own private home) and kept for the app's lifetime.
pub async fn codex_catalog(
    env: &BTreeMap<String, String>,
    cwd: &Path,
    command: &str,
) -> Result<String, CliError> {
    if let Some(c) = CATALOG.lock().unwrap().clone() {
        return Ok(c);
    }
    let mut run = match spawn_group(
        command,
        &["debug".to_string(), "models".to_string()],
        &SpawnOptions {
            cwd: cwd.into(),
            env: env.clone(),
            stdin: None,
            directory: None,
            watchdog: None,
        },
    ) {
        Ok(r) => r,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(CliError::new(
                "Codex isn't installed, or codex isn't on the PATH.",
            ));
        }
        Err(e) => return Err(CliError::new(format!("Codex couldn't be started: {e}"))),
    };
    let mut stdout = run.child.stdout.take().unwrap();
    let mut stderr = run.child.stderr.take().unwrap();
    let mut out = String::new();
    let pid = run.pid;
    let code = match tokio::time::timeout(Duration::from_secs(30), async {
        let mut sink = vec![];
        let (a, b, code) = tokio::join!(
            stdout.read_to_string(&mut out),
            stderr.read_to_end(&mut sink),
            run.exited()
        );
        let _ = (a, b);
        code
    })
    .await
    {
        Ok(code) => code,
        Err(_) => {
            kill_group(pid, true);
            None
        }
    };
    let mut catalog: serde_json::Value =
        match out.find('{').and_then(|i| wire::parse(&out[i..]).ok()) {
            Some(c) => c,
            None => {
                return Err(CliError::new(format!(
                    "Codex's model list couldn't be read (exit code {}).",
                    code.map(|c| c.to_string()).unwrap_or("null".into())
                )));
            }
        };
    let Some(models) = catalog["models"].as_array_mut().filter(|m| !m.is_empty()) else {
        return Err(CliError::new("Codex's model list was empty."));
    };
    for model in models {
        model["apply_patch_tool_type"] = serde_json::Value::Null;
        model["experimental_supported_tools"] = serde_json::json!([]);
        model["supports_search_tool"] = serde_json::json!(false);
        // 0.179 catalogs say `code_mode_only` for the gpt-6 models, which offers the model one `exec` tool (JavaScript that
        // calls the others) whatever features.code_mode says. `direct` is the plain tool list.
        model["tool_mode"] = serde_json::json!("direct");
    }
    let text = wire::stringify(&catalog);
    *CATALOG.lock().unwrap() = Some(text.clone());
    Ok(text)
}

static LOGIN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)log ?in|logged in|auth|credential|unauthori[sz]ed|(?-u:\b)401(?-u:\b)|api key")
        .unwrap()
});

fn login_hint(kind: CliKind) -> &'static str {
    match kind {
        CliKind::ClaudeCode => "claude",
        CliKind::Codex => "codex login",
        CliKind::OpenCode => "opencode auth login",
    }
}

/// The app's folder for the coding CLIs: conversation homes (`conv/<key>/<cli>/`) and OpenCode's own login (`login/opencode/`).
pub fn cli_root() -> Result<PathBuf, String> {
    Ok(data_dir(false)?.join("cli"))
}

fn key_of(conversation: &str) -> String {
    let k: String = conversation
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    if k.is_empty() { "chat".into() } else { k }
}

/// OpenCode's own home and database: the app-owned login, made once in setup, shared by every conversation.
pub fn opencode_login(root: &Path) -> (PathBuf, PathBuf) {
    let base = root.join("login").join("opencode");
    (base.join("home"), base.join("opencode.db"))
}

/// OpenCode's app-owned home as a process environment: made private to this user and checked, absolute, with the same restrictions as
/// the engineer's own runs (no project config, no Claude config discovery, no self-update) and its own database. Err: why it can't be
/// used (nothing is then run in it). The second value is the home, which is also the folder to run in.
pub fn opencode_isolated(root: &Path) -> Result<(BTreeMap<String, String>, PathBuf), String> {
    let (home, db) = opencode_login(root);
    ensure_private_dir(&home, root)
        .map_err(|e| format!("OpenCode's login folder isn't private to this user: {e}"))?;
    let home = home
        .canonicalize()
        .map_err(|e| format!("OpenCode's login folder isn't usable: {e}"))?;
    if !home.is_absolute() {
        return Err("OpenCode's login folder has no absolute path.".into());
    }
    let db = home
        .parent()
        .map(|p| p.join(db.file_name().unwrap_or_default()))
        .unwrap_or(db);
    let config = home.join("oc");
    std::fs::create_dir_all(&config)
        .map_err(|e| format!("OpenCode's config folder couldn't be made: {e}"))?;
    let extra = [
        ("OPENCODE_DB".to_string(), db.to_string_lossy().into_owned()),
        (
            "OPENCODE_CONFIG_DIR".to_string(),
            config.to_string_lossy().into_owned(),
        ),
        (
            "OPENCODE_DISABLE_PROJECT_CONFIG".to_string(),
            "1".to_string(),
        ),
        ("OPENCODE_DISABLE_CLAUDE_CODE".to_string(), "1".to_string()),
        ("OPENCODE_DISABLE_AUTOUPDATE".to_string(), "1".to_string()),
    ]
    .into();
    let env = child_env(&process_env(), &home.to_string_lossy(), false, &extra);
    Ok((env, home))
}

/// Removes a conversation's homes (every CLI's): the owner cleared the chat.
pub fn forget_conversation(conversation: &str, root: &Path) {
    let _ = std::fs::remove_dir_all(root.join("conv").join(key_of(conversation)));
}

/// Makes a folder private (0700), with the folders above it up to `root`.
fn private_tree(root: &Path, path: &Path) -> std::io::Result<()> {
    create_private_dir(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut at = path;
        while at.starts_with(root) && at != root {
            std::fs::set_permissions(at, std::fs::Permissions::from_mode(0o700))?;
            match at.parent() {
                Some(p) => at = p,
                None => break,
            }
        }
    }
    let _ = root;
    Ok(())
}

pub struct CliDriver {
    pub kind: CliKind,
    pub options: CliOptions,
    /// Times a lost session was started over with a summary (a healthy resume never counts).
    pub restarts: Cell<usize>,
    /// OpenCode said the model has no such variant (the profile's effort): runs go without one from then on.
    pub no_variant: Cell<bool>,
}

impl CliDriver {
    pub fn new(kind: CliKind, options: CliOptions) -> CliDriver {
        CliDriver {
            kind,
            options,
            restarts: Cell::new(0),
            no_variant: Cell::new(false),
        }
    }

    pub fn label(&self) -> &'static str {
        self.kind.label()
    }

    pub fn root(&self) -> Result<PathBuf, String> {
        match &self.options.root {
            Some(r) => Ok(r.clone()),
            None => cli_root(),
        }
    }

    /// Lends the owner's saved API keys to the app's own OpenCode database (see `owner_keys`). Never fails the turn: a locked or
    /// unreadable database is a line in the log.
    async fn lend_owner_keys(&self, root: &Path, owner: PathBuf, login_db: &Path) {
        let command = self
            .options
            .command
            .clone()
            .unwrap_or_else(|| self.kind.command().to_string());
        let (root, db) = (root.to_path_buf(), login_db.to_path_buf());
        let side = db.with_file_name("lent-keys.json");
        let result = tokio::task::spawn_blocking(move || {
            super::owner_keys::lend(&owner, &db, &side, || {
                // OpenCode makes its tables on first start: ask it something small in its own home.
                if let Ok((env, cwd)) = opencode_isolated(&root) {
                    let _ = super::resolve::run_stdout(
                        Path::new(&command),
                        &["auth", "list", "--format", "json", "--standalone"],
                        &env,
                        &cwd,
                        Duration::from_secs(30),
                    );
                }
            })
        })
        .await;
        if let Ok(Err(skip)) = result {
            let line = super::owner_keys::skip_line(&skip);
            if self.options.root.is_none() {
                crate::applog::append(&crate::config::ConfigOptions::default(), &line);
            }
        }
    }

    /// Runs one turn. Resolves when the CLI is done (or was stopped); Err when it failed.
    pub async fn run(&self, run: CliRun<'_>) -> Result<CliOutcome, CliError> {
        let first = self.once(&run, run.session.clone()).await;
        // OpenCode refuses a variant (`#low`) its model doesn't have: say so once, and go on without one.
        let first = match first {
            Err(e)
                if self.kind == CliKind::OpenCode
                    && !self.no_variant.get()
                    && e.message.contains("Variant unavailable")
                    && (self.options.effort.is_some() || run.effort.is_some())
                    && !run.signal.aborted() =>
            {
                self.no_variant.set(true);
                if self.options.root.is_none() {
                    crate::applog::append(
                        &crate::config::ConfigOptions::default(),
                        "OpenCode: its model has no such effort level (variant); it runs without one from now on.",
                    );
                }
                self.once(&run, run.session.clone()).await
            }
            other => other,
        };
        match first {
            Err(e) if run.session.is_some() && e.fresh && !run.signal.aborted() => {
                // A session the CLI no longer has (cleaned up, another machine): start over once, with the summary.
                self.restarts.set(self.restarts.get() + 1);
                let again = CliRun {
                    prompt: run
                        .fresh_prompt
                        .clone()
                        .unwrap_or_else(|| run.prompt.clone()),
                    ..run.clone()
                };
                self.once(&again, None).await
            }
            other => other,
        }
    }

    async fn once(
        &self,
        run: &CliRun<'_>,
        session: Option<String>,
    ) -> Result<CliOutcome, CliError> {
        if run.signal.aborted() {
            return Ok(CliOutcome {
                session,
                texts: vec![],
                calls: 0,
            });
        }
        let io = |what: &str, e: std::io::Error| {
            CliError::new(format!("{} wasn't started: {what}: {e}", self.label()))
        };
        let mcp = McpServer::bind()
            .await
            .map_err(|e| io("the local tool server", e))?;
        let dir = PrivateDir::new().map_err(|e| io("the run's private folder", e))?;
        let result = self.run_in(run, session, &mcp, &dir).await;
        dir.remove();
        result
    }

    async fn run_in(
        &self,
        run: &CliRun<'_>,
        session: Option<String>,
        mcp: &McpServer,
        dir: &PrivateDir,
    ) -> Result<CliOutcome, CliError> {
        let io = |what: &str, e: std::io::Error| {
            CliError::new(format!("{} wasn't started: {what}: {e}", self.label()))
        };
        let root = self
            .root()
            .map_err(|e| io("its folder", std::io::Error::other(e)))?;
        // The conversation's home and folder stay between turns (so the CLI's own session resumes); only its login is linked in.
        let base = root
            .join("conv")
            .join(key_of(&run.conversation))
            .join(self.kind.as_str());
        let (home, work) = (base.join("home"), base.join("work"));
        private_tree(&root, &home).map_err(|e| io("its home", e))?;
        private_tree(&root, &work).map_err(|e| io("its folder", e))?;
        if let Some(stray) = project_config_here(&work) {
            return Err(CliError::new(format!(
                "{} wasn't started: {} (project configuration or instructions it would load) is in the folder it runs in or above it.",
                self.label(),
                stray.display()
            )));
        }
        // Whatever OpenCode is given is an exact provider/model: a bare name is refused here too (catalog resolves it first).
        if self.kind == CliKind::OpenCode
            && let Some(m) = self.options.model.as_deref()
            && !crate::opencode_model::is_exact(m)
        {
            return Err(CliError::new(format!(
                "OpenCode wasn't started: its model \"{m}\" isn't written as provider/model (`opencode models` lists them); choose it again in setup."
            )));
        }
        let (_, login_db) = opencode_login(&root);
        // OpenCode's own login lives beside this database: its folder must be private to this user, or it doesn't run.
        if self.kind == CliKind::OpenCode
            && let Some(parent) = login_db.parent()
        {
            ensure_private_dir(parent, &root).map_err(|e| io("its login folder", e))?;
        }
        if self.kind == CliKind::OpenCode
            && let Some(owner) = self.options.owner_opencode_db.clone()
        {
            self.lend_owner_keys(&root, owner, &login_db).await;
        }
        let home_s = home.to_string_lossy().into_owned();
        let plan = launch(&RunSpec {
            kind: self.kind,
            model: self.options.model.clone(),
            effort: if self.kind == CliKind::OpenCode && self.no_variant.get() {
                None
            } else {
                self.options.effort.clone().or_else(|| run.effort.clone())
            },
            system: run.system.clone(),
            prompt: run.prompt.clone(),
            session: session.clone(),
            dir: dir.path.to_string_lossy().into_owned(),
            home: home_s.clone(),
            opencode_db: (self.kind == CliKind::OpenCode)
                .then(|| login_db.to_string_lossy().into_owned()),
            local: if self.kind == CliKind::OpenCode {
                self.options.local.clone()
            } else {
                None
            },
            url: mcp.url(),
        });
        for sub in HOME_DIRS {
            private_tree(&root, &home.join(sub)).map_err(|e| io("its home", e))?;
        }
        for (name, content) in &plan.files {
            let at = dir.path.join(name);
            if let Some(parent) = at.parent() {
                std::fs::create_dir_all(parent).map_err(|e| io("its files", e))?;
            }
            write_private(&at, content).map_err(|e| io("its files", e))?;
        }
        for (name, target) in &plan.links {
            let at = home.join(name);
            if let Some(parent) = at.parent() {
                private_tree(&root, parent).map_err(|e| io("its login", e))?;
            }
            if std::fs::symlink_metadata(&at).is_ok() {
                let _ = std::fs::remove_file(&at);
            }
            #[cfg(unix)]
            std::os::unix::fs::symlink(target, &at).map_err(|e| io("its login", e))?;
            #[cfg(windows)]
            std::os::windows::fs::symlink_file(target, &at).map_err(|e| io("its login", e))?;
        }
        let mut extra = plan.env.clone();
        extra.extend(self.options.extra_env.clone());
        extra.insert(TOKEN_ENV.to_string(), mcp.token.expose().to_string());
        let base_env = self.options.env.clone().unwrap_or_else(process_env);
        let env = child_env(&base_env, &home_s, plan.keyring, &extra);
        let env_for_secrets = env.clone();
        let command = self
            .options
            .command
            .clone()
            .unwrap_or_else(|| self.kind.command().to_string());
        if plan.catalog {
            let catalog = codex_catalog(&env, &work, &command).await?;
            write_private(&dir.path.join("models.json"), &catalog)
                .map_err(|e| io("its model list", e))?;
        }
        let started = Instant::now();
        let group = match spawn_group(
            &command,
            &plan.args,
            &SpawnOptions {
                cwd: work.clone(),
                env,
                stdin: plan.stdin.clone(),
                directory: Some(dir.path.clone()),
                watchdog: None,
            },
        ) {
            Ok(g) => g,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(CliError::new(format!(
                    "{} isn't installed, or {} isn't on the PATH.",
                    self.label(),
                    self.kind.command()
                )));
            }
            Err(e) => {
                return Err(CliError::new(redact(
                    &format!("{} couldn't be started: {e}", self.label()),
                    500,
                )));
            }
        };
        // The run's tool server is polled alongside the watch and goes with it.
        let activity = Rc::new(Activity::new());
        let tracked = Tracked {
            game: run.game,
            activity: activity.clone(),
        };
        let serving = mcp.serve(&tracked);
        tokio::pin!(serving);
        let secrets = secret_values(
            &env_for_secrets,
            mcp.token.expose(),
            self.options
                .local
                .as_ref()
                .and_then(|l| l.key.as_ref().map(Secret::expose)),
        );
        let watching = self.watch(run, group, started, session, secrets, &activity);
        tokio::pin!(watching);
        tokio::select! {
            _ = &mut serving => unreachable!("the tool server never finishes"),
            r = &mut watching => r,
        }
    }

    async fn watch(
        &self,
        run: &CliRun<'_>,
        mut group: Group,
        started: Instant,
        session: Option<String>,
        secrets: Vec<String>,
        activity: &Rc<Activity>,
    ) -> Result<CliOutcome, CliError> {
        let pid = group.pid;
        let mut stdout = group.child.stdout.take().unwrap();
        let mut stderr_pipe = group.child.stderr.take().unwrap();
        let turn = self.options.turn.unwrap_or(TURN);
        let mut w = Watch {
            driver: self,
            run,
            texts: vec![],
            calls: 0,
            session_id: session.clone(),
            finished: None,
            violation: None,
            any: false,
            held: None,
            started,
            pid,
            activity: activity.clone(),
            retrying: None,
        };
        let silence = self
            .options
            .silence
            .unwrap_or(if self.options.local.is_some() {
                SILENCE_LOCAL
            } else {
                SILENCE
            });
        let notice = self.options.notice.unwrap_or(NOTICE);
        let mut ticker = tokio::time::interval(
            (silence.min(notice) / 4).clamp(Duration::from_millis(10), Duration::from_secs(1)),
        );
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut silenced: Option<Duration> = None;
        let mut last_notice: Option<Instant> = None;
        let (mut out_open, mut err_open) = (true, true);
        let mut exit: Option<Option<i32>> = None;
        let mut buffer: Vec<u8> = vec![];
        let mut stderr_tail = String::new();
        let (mut out_chunk, mut err_chunk) = ([0u8; 8192], [0u8; 4096]);
        let mut timed_out = false;
        let mut stop_sent = false;
        // Once the CLI has exited its group is killed; a descendant that somehow still holds a pipe open must not hold
        // the turn up: the pipes get this long to drain.
        let mut drain_until: Option<tokio::time::Instant> = None;
        let timer = tokio::time::sleep(turn);
        tokio::pin!(timer);
        while out_open || err_open || exit.is_none() {
            tokio::select! {
                n = stdout.read(&mut out_chunk), if out_open => match n {
                    Ok(n) if n > 0 => {
                        buffer.extend_from_slice(&out_chunk[..n]);
                        while let Some(at) = buffer.iter().position(|b| *b == b'\n') {
                            let line: Vec<u8> = buffer.drain(..=at).collect();
                            let line = String::from_utf8_lossy(&line).trim().to_string();
                            if !line.is_empty() {
                                w.line(&line).await;
                            }
                        }
                    }
                    _ => out_open = false,
                },
                n = stderr_pipe.read(&mut err_chunk), if err_open => match n {
                    Ok(n) if n > 0 => {
                        // The known secret values go first, then the tail is cut: a cut can't leave half of one.
                        stderr_tail.push_str(&String::from_utf8_lossy(&err_chunk[..n]));
                        stderr_tail = scrub(&stderr_tail, &secrets);
                        let chars: Vec<char> = stderr_tail.chars().collect();
                        if chars.len() > 1500 {
                            stderr_tail = chars[chars.len() - 1500..].iter().collect();
                        }
                    }
                    _ => err_open = false,
                },
                code = group.exited(), if exit.is_none() => {
                    exit = Some(code);
                    drain_until = Some(tokio::time::Instant::now() + Duration::from_secs(2));
                },
                _ = tokio::time::sleep_until(drain_until.unwrap_or_else(tokio::time::Instant::now)), if drain_until.is_some() && (out_open || err_open) => {
                    out_open = false;
                    err_open = false;
                },
                _ = run.signal.cancelled(), if !stop_sent => {
                    stop_sent = true;
                    stop_pid(pid, Duration::from_secs(2));
                }
                _ = ticker.tick(), if !timed_out && !stop_sent && silenced.is_none() => {
                    let silent = w.activity.silent_for();
                    if silent >= silence {
                        silenced = Some(silent);
                        stop_pid(pid, Duration::from_secs(2));
                    } else if silent >= notice
                        && last_notice.is_none_or(|t| t.elapsed() >= notice)
                    {
                        last_notice = Some(Instant::now());
                        let why = w
                            .retrying
                            .as_ref()
                            .map(|r| format!(": it is retrying, {r}"))
                            .unwrap_or_default();
                        run.game.log(&redact_with(
                            &format!(
                                "{} has shown nothing for {}; waiting for the model{why}",
                                self.label(),
                                since(silent)
                            ),
                            400,
                            &secrets,
                        ));
                    }
                }
                _ = &mut timer, if !timed_out => {
                    timed_out = true;
                    stop_pid(pid, Duration::from_secs(2));
                }
            }
        }
        let code = exit.unwrap_or(None);
        let tail = String::from_utf8_lossy(&buffer).trim().to_string();
        if !tail.is_empty() {
            w.line(&tail).await;
        }
        let stopped = run.signal.aborted();
        // The time spent waiting for the model, said once when nothing of its came (a first output says its own).
        if let Some(silent) = silenced.filter(|_| w.any) {
            run.game.waited(silent.as_secs_f64());
        } else if !w.any {
            let waited = started
                .elapsed()
                .saturating_sub(w.activity.busy_total.get());
            run.game.waited(waited.as_secs_f64());
        }
        // The last words are the reply, unless the run was cut off.
        if let Some(held) = w.held.take() {
            if !stopped {
                run.game.say(&held, false).await;
            }
            w.texts.push(held);
        }
        let outcome = CliOutcome {
            session: w.session_id.clone(),
            texts: w.texts.clone(),
            calls: w.calls,
        };
        if stopped {
            return Ok(outcome);
        }
        let label = self.label();
        let fail = |message: String, fresh: bool, chat: Option<String>| -> CliError {
            CliError {
                message: redact_with(&message, 500, &secrets),
                fresh: fresh && chat.is_none(),
                session: w.any.then(|| w.session_id.clone()).flatten(),
                chat,
            }
        };
        if let Some(v) = &w.violation {
            return Err(fail(
                format!(
                    "{v}: stopped. Only the game's tools are allowed. (Treat this as an alarm: the CLI's lock-down didn't hold.)"
                ),
                false,
                None,
            ));
        }
        if let Some(silent) = silenced {
            let why = w
                .retrying
                .as_ref()
                .map(|r| format!(" It was retrying: {r}."))
                .unwrap_or_default();
            return Err(fail(
                format!(
                    "{label} showed nothing for {} and was stopped.{why}",
                    since(silent)
                ),
                false,
                Some(format!(
                    "{label} stopped answering, so I stopped it. Try again in a moment; if it keeps happening, check its model or provider (see the app log)."
                )),
            ));
        }
        if timed_out {
            return Err(fail(
                format!(
                    "{label} took longer than {} minutes and was stopped.",
                    (turn.as_secs_f64() / 60.0).round() as i64
                ),
                false,
                None,
            ));
        }
        let failure: Option<String> = match &w.finished {
            Some((Some(e), _)) => Some(e.clone()),
            Some((None, _)) => None,
            None if code != Some(0) => {
                let cleaned = scrub(&stderr_tail, &secrets);
                let lines: Vec<&str> = cleaned.trim().split('\n').collect();
                let last: String = lines[lines.len().saturating_sub(3)..].join(" ");
                let short = wire::slice(&last, 0, Some(400));
                Some(if short.is_empty() {
                    format!(
                        "exit code {}",
                        code.map(|c| c.to_string()).unwrap_or("null".into())
                    )
                } else {
                    short
                })
            }
            None => None,
        };
        if let Some(failure) = failure {
            let limited = w.finished.as_ref().and_then(|f| f.1).unwrap_or(false);
            let mut hint = failure_hint(self.kind, limited, &failure);
            if limited && self.kind == CliKind::OpenCode {
                // Which models use the plan the app is signed in to (asked in OpenCode's own home, off the async thread).
                let program = self
                    .options
                    .command
                    .clone()
                    .unwrap_or_else(|| "opencode".into());
                let root = self.root().ok();
                let plan = tokio::task::spawn_blocking(move || {
                    let (env, cwd) = opencode_isolated(&root?).ok()?;
                    super::resolve::opencode_plan(Path::new(&program), &env, &cwd)
                })
                .await
                .ok()
                .flatten();
                if let Some(p) = plan {
                    hint.push_str(&super::resolve::plan_sentence(&p));
                }
            }
            let chat =
                (limited && self.kind == CliKind::OpenCode).then(|| RATE_LIMIT_CHAT.to_string());
            // (The whole diagnostic is redacted and bounded together: the hint's own words come from the machine too.)
            return Err(fail(
                diagnostic(label, &failure, &hint, &secrets),
                !w.any,
                chat,
            ));
        }
        Ok(outcome)
    }
}

/// "2 minutes 5 seconds" for the log.
fn since(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 60 {
        format!("{} min {} s", s / 60, s % 60)
    } else {
        format!("{s} s")
    }
}

/// What the reading of one run has seen so far.
struct Watch<'a, 'b> {
    driver: &'a CliDriver,
    run: &'a CliRun<'b>,
    texts: Vec<String>,
    calls: usize,
    session_id: Option<String>,
    finished: Option<(Option<String>, Option<bool>)>,
    violation: Option<String>,
    any: bool,
    /// The last block of words waits until the next event says whether a tool call follows it.
    held: Option<String>,
    started: Instant,
    pid: u32,
    activity: Rc<Activity>,
    /// Why the CLI's provider last failed, while it retries.
    retrying: Option<String>,
}

impl Watch<'_, '_> {
    async fn line(&mut self, line: &str) {
        if let Some(inspect) = &self.driver.options.inspect {
            inspect(line);
        }
        for event in parse_line(self.driver.kind, line) {
            self.handle(event).await;
        }
    }

    async fn handle(&mut self, event: CliEvent) {
        let inspecting = self.driver.options.inspect.is_some();
        let seen_output = matches!(event, CliEvent::Text(_) | CliEvent::Tool(_));
        // (A session id rides on every line of some CLIs, a retry's too: not life either.)
        if matches!(
            event,
            CliEvent::Text(_)
                | CliEvent::Tool(_)
                | CliEvent::Inventory { .. }
                | CliEvent::Done { .. }
        ) {
            self.activity.mark();
            self.retrying = None;
        }
        // A retry is the CLI waiting for its provider: not life, but its reason.
        match event {
            CliEvent::Retry(why) => self.retrying = Some(why),
            CliEvent::Session(id) => self.session_id = Some(id),
            CliEvent::Text(text) => {
                if let Some(held) = self.held.take() {
                    self.run.game.say(&held, true).await;
                    self.texts.push(held);
                }
                self.held = Some(text.trim().to_string());
            }
            CliEvent::Tool(_) => {
                self.calls += 1;
                if let Some(held) = self.held.take() {
                    self.run.game.say(&held, true).await;
                    self.texts.push(held);
                }
            }
            CliEvent::Inventory { names, servers } => {
                // The CLI's own account of its tools: a tool or server that isn't the game's is an alarm.
                if let Some(f) = &self.driver.options.on_inventory {
                    f(&names, &servers);
                }
                let kind = self.driver.kind;
                let strange: Vec<String> = names
                    .iter()
                    .filter(|n| game_tool(kind, n, None).is_none())
                    .cloned()
                    .chain(servers.iter().filter(|n| n.as_str() != SERVER).cloned())
                    .collect();
                if !strange.is_empty() && !inspecting {
                    self.violation.get_or_insert_with(|| {
                        format!(
                            "{} offers tools of its own ({})",
                            self.driver.label(),
                            strange
                                .iter()
                                .take(5)
                                .cloned()
                                .collect::<Vec<_>>()
                                .join(", ")
                        )
                    });
                    stop_pid(self.pid, Duration::ZERO);
                }
            }
            CliEvent::Violation(what) => {
                if !inspecting {
                    self.violation.get_or_insert(what);
                    stop_pid(self.pid, Duration::ZERO);
                }
            }
            CliEvent::Done { error, limited } => {
                self.finished.get_or_insert((error, limited));
            }
        }
        if seen_output {
            if !self.any {
                self.run.game.started(self.started.elapsed().as_secs_f64());
            }
            self.any = true;
        }
    }
}

#[async_trait(?Send)]
impl crate::agent::CliHandle for CliDriver {
    fn kind(&self) -> &str {
        self.kind.as_str()
    }
    async fn run(&self, run: CliRun<'_>) -> Result<CliOutcome, CliError> {
        CliDriver::run(self, run).await
    }
    fn forget(&self, conversation: &str) {
        if let Ok(root) = self.root() {
            forget_conversation(conversation, &root);
        }
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}
