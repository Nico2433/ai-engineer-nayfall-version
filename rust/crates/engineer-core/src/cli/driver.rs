//! Runs one turn of the engineer through a coding CLI (Claude Code, Codex, OpenCode): the game's tools are served to it
//! over a local MCP server for the length of the run, the CLI is started headless in an empty private directory with
//! per-run flags that leave it only those tools (backends.rs), and its streamed output becomes the engineer's words.
//! Stopping the turn, a timeout, the app exiting or crashing all kill the CLI's whole process group.
use super::backends::*;
use super::events::*;
use super::mcp::{McpServer, Tools};
use super::proc::*;
use super::resolve::project_config_here;
use crate::api::Signal;
use crate::config::{CliKind, data_dir};
use crate::failure::{FailureKind, classify};
use crate::fsx::{ensure_private_dir, write_private};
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

mod activity;
mod homes;
mod watch;
pub use activity::*;
pub use homes::*;
use watch::*;

/// A turn gives up after this long (a stuck CLI never holds the engineer for good).
pub const TURN: Duration = Duration::from_secs(10 * 60);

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
pub fn failure_hint(cli: CliKind, kind: FailureKind) -> String {
    if kind == FailureKind::FreeLimit {
        RATE_LIMIT_HINT.to_string()
    } else if kind == FailureKind::Key {
        format!(" Log in with `{}` first.", login_hint(cli))
    } else {
        String::new()
    }
}

#[cfg(test)]
mod hint_tests;

/// What went wrong with a CLI run. Its message is for the app's log only (redacted and bounded: `redact`); the game's chat
/// gets the words of its kind (failure.rs), never what the CLI printed.
#[derive(Clone, Debug, Default)]
pub struct CliError {
    pub message: String,
    pub kind: FailureKind,
    /// Which CLI, once it ran.
    pub cli: Option<CliKind>,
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
    /// The profile's reasoning effort, where the CLI has a flag for it: sent if the model takes it (`effort::decide`).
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

pub struct CliDriver {
    pub kind: CliKind,
    pub options: CliOptions,
    /// Times a lost session was started over with a summary (a healthy resume never counts).
    pub restarts: Cell<usize>,
    /// OpenCode said the model has no such variant (the profile's effort): runs go without one from then on.
    pub no_variant: Cell<bool>,
    /// The last line said of the effort not being sent.
    effort_said: std::cell::RefCell<Option<String>>,
}

impl CliDriver {
    pub fn new(kind: CliKind, options: CliOptions) -> CliDriver {
        CliDriver {
            kind,
            options,
            restarts: Cell::new(0),
            no_variant: Cell::new(false),
            effort_said: Default::default(),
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
                    let _ = super::auth::auth_list_output(Path::new(&command), &env, &cwd);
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
                    && self.options.effort.is_some()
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

    /// The level this turn's run is given: decided each turn, as a CLI's list may have changed since.
    fn effort(&self) -> Option<String> {
        let model = self.options.model.as_deref().unwrap_or("");
        let sent = crate::effort::decide(self.kind.as_str(), model, self.options.effort.as_deref());
        if sent.line != self.effort_said.replace(sent.line.clone())
            && let Some(line) = &sent.line
            && self.options.root.is_none()
        {
            crate::applog::append(&crate::config::ConfigOptions::default(), line);
        }
        sent.level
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
        // What the CLI unpacked to run (OpenCode: about 22 MB) isn't kept with the conversation's home.
        if let Ok(root) = self.root() {
            empty_temporary(&run.conversation, self.kind, &root);
        }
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
        ensure_private_dir(&home, &root).map_err(|e| io("its home", e))?;
        ensure_private_dir(&work, &root).map_err(|e| io("its folder", e))?;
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
                self.effort()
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
            ensure_private_dir(&home.join(sub), &root).map_err(|e| io("its home", e))?;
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
                ensure_private_dir(parent, &root).map_err(|e| io("its login", e))?;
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
            failing: FailureKind::Other,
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
        let fail = |message: String, kind: FailureKind| -> CliError {
            CliError {
                message: redact_with(&message, 500, &secrets),
                // Nothing came of it and it isn't the provider's no: its session may be gone, or have grown too long.
                fresh: !w.any
                    && silenced.is_none()
                    && matches!(kind, FailureKind::Other | FailureKind::TooLong),
                session: w.any.then(|| w.session_id.clone()).flatten(),
                kind,
                cli: Some(self.kind),
            }
        };
        if let Some(v) = &w.violation {
            return Err(fail(
                format!(
                    "{v}: stopped. Only the game's tools are allowed. (Treat this as an alarm: the CLI's lock-down didn't hold.)"
                ),
                FailureKind::Other,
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
                FailureKind::Unreachable,
            ));
        }
        if timed_out {
            return Err(fail(
                format!(
                    "{label} took longer than {} minutes and was stopped.",
                    (turn.as_secs_f64() / 60.0).round() as i64
                ),
                FailureKind::Other,
            ));
        }
        let failure: Option<(FailureKind, String)> = match &w.finished {
            Some(failed) => failed.clone(),
            None if code != Some(0) => {
                let cleaned = scrub(&stderr_tail, &secrets);
                let lines: Vec<&str> = cleaned.trim().split('\n').collect();
                let last: String = lines[lines.len().saturating_sub(3)..].join(" ");
                let short = wire::slice(&last, 0, Some(400));
                let words = if short.is_empty() {
                    format!(
                        "exit code {}",
                        code.map(|c| c.to_string()).unwrap_or("null".into())
                    )
                } else {
                    short
                };
                Some((classify(None, &[], &words), words))
            }
            None => None,
        };
        if let Some((said, failure)) = failure {
            // (Its own code first: the words are only read for want of one.)
            let kind = match w.failing {
                FailureKind::Other => said,
                coded => coded,
            };
            let mut hint = failure_hint(self.kind, kind);
            if kind == FailureKind::FreeLimit {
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
            // (The whole diagnostic is redacted and bounded together: the hint's own words come from the machine too.)
            return Err(fail(diagnostic(label, &failure, &hint, &secrets), kind));
        }
        Ok(outcome)
    }
}

/// A coding CLI that plays the engineer instead of the API.
#[async_trait(?Send)]
pub trait CliHandle {
    fn kind(&self) -> &str;
    /// Runs one turn; Err when the CLI failed.
    async fn run(&self, run: CliRun<'_>) -> Result<CliOutcome, CliError>;
    /// Removes the CLI's private homes of a conversation (the owner cleared the chat).
    fn forget(&self, conversation: &str);
    /// The concrete driver (tests look at how it was configured).
    fn as_any(&self) -> &dyn std::any::Any;
}

#[async_trait(?Send)]
impl CliHandle for CliDriver {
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
