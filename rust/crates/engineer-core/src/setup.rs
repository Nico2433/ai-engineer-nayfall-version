//! Console setup (`--setup`, and the first run): the questions, their defaults and the write transactions. All terminal and network access goes through `Host`, so tests script the answers.
use crate::config::*;
use crate::credentials::{Env, Slot};
use crate::profiles::{active_name, attach, claude_name, detach, materialize};
use crate::secret::Secret;
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

mod cli;
mod keys;
mod rcon;
mod server;
pub use cli::*;
pub use keys::*;
pub use rcon::*;
use server::*;

/// The local server asked for an API key (or rejected the one given).
#[derive(Debug)]
pub enum ModelsError {
    KeyNeeded,
    Other(String),
}

/// Why a key check failed: Anthropic rejected it, or the check itself didn't work.
#[derive(Debug)]
pub enum KeyCheck {
    Rejected,
    Other(String),
}

/// Everything setup needs from the outside world.
pub trait Host {
    /// One line typed by the owner after `question` (empty at end of input).
    fn read_line(&mut self, question: &str) -> String;
    /// A secret (an API key, the RCON password) typed by the owner: never echoed where the host can avoid it. Hosts that
    /// can't hide input fall back to a plain line.
    fn read_secret(&mut self, question: &str) -> String {
        self.read_line(question)
    }
    fn say(&mut self, line: &str);
    /// A command on the PATH.
    fn which(&self, command: &str) -> Option<String>;
    fn factorio_config_path(&self) -> Option<PathBuf>;
    fn factorio_running(&self) -> bool;
    fn exists(&self, path: &str) -> bool {
        std::path::Path::new(path).exists()
    }
    /// A new Anthropic key checked with `models.list`.
    fn check_anthropic_key(&self, key: &str) -> Result<(), KeyCheck>;
    /// Ollama's `/api/tags`, else the OpenAI-style `/v1/models`.
    fn local_models(&self, url: &str, api_key: Option<&str>) -> Result<Vec<String>, ModelsError>;
    /// Identifies the local server's inference API without submitting a generation request.
    fn detect_local_api(&self, _url: &str, _api_key: Option<&str>) -> Result<LocalApi, String> {
        Err("The server API could not be detected.".into())
    }
    /// `{url}/models` of an OpenAI-compatible server.
    fn openai_models(&self, url: &str, api_key: Option<&str>) -> Result<Vec<String>, String>;
    /// Lines about a coding CLI found on the PATH (version, warnings).
    fn cli_found(&self, _kind: CliKind, _path: &str) -> Vec<String> {
        vec![]
    }
    fn opencode_models(&self, _path: &str) -> Vec<String> {
        vec![]
    }
    fn opencode_signed_in(&self, _path: &str) -> bool {
        false
    }
}

fn ask(host: &mut dyn Host, question: &str, fallback: &str) -> String {
    let answer = host.read_line(question).trim().to_string();
    if answer.is_empty() {
        fallback.to_string()
    } else {
        answer
    }
}

/// JavaScript's `Number(text)` for the answers setup reads (NaN is `None`).
fn number(text: &str) -> Option<f64> {
    let t = text.trim();
    if t.is_empty() {
        return Some(0.0);
    }
    t.parse::<f64>().ok().filter(|n| n.is_finite())
}

/// `items[n - offset]` when `n` is a whole number in range.
fn pick<T: Clone>(items: &[T], n: Option<f64>, offset: i64) -> Option<T> {
    let n = n?;
    if n.fract() != 0.0 {
        return None;
    }
    let i = n as i64 - offset;
    (i >= 0).then(|| items.get(i as usize).cloned()).flatten()
}

fn explain(host: &mut dyn Host, first: bool, lines: &[&str]) {
    if first {
        for l in lines {
            host.say(l);
        }
    }
}

fn yes_no(host: &mut dyn Host, question: &str, current: Option<bool>) -> bool {
    let cur = current == Some(true);
    ask(
        host,
        &format!("{question} [{}] ", if cur { "Y/n" } else { "y/N" }),
        if cur { "y" } else { "n" },
    )
    .to_lowercase()
    .starts_with('y')
}

/// The cheats question every profile gets (off unless the owner says yes).
fn ask_cheats(host: &mut dyn Host, first: bool, current: Option<bool>, extra: &[&str]) -> bool {
    let mut lines = vec![
        "\nCheats let the engineer spawn items and run any Lua in your game (run_lua can do anything the game's scripts can).",
        "Only your own requests can use them, and the map setting \"Allow cheats\" must be on too.",
    ];
    lines.extend_from_slice(extra);
    explain(host, first, &lines);
    yes_no(host, "Offer cheats to this model?", current)
}

/// The reasoning-effort question where a backend takes one: Enter keeps the answer, "none" sends nothing.
fn ask_reasoning(host: &mut dyn Host, question: &str, current: Option<&str>) -> Option<String> {
    let answer = ask(
        host,
        &format!(
            "{question} (none/low/medium/high) [{}]: ",
            current.unwrap_or("none")
        ),
        current.unwrap_or("none"),
    )
    .to_lowercase();
    if is_effort(&answer) {
        Some(answer)
    } else if answer == "none" {
        None
    } else {
        current.map(String::from)
    }
}

fn ask_humor(host: &mut dyn Host, previous: Option<i64>) -> i64 {
    let start = previous.unwrap_or(DEFAULT_HUMOR);
    host.say("\nHow much of a sense of humor should your engineer have?");
    explain(
        host,
        previous.is_none(),
        &[
            "(Stranded on an alien planet, a little company helps. It never jokes instead of working, and replies stay short.)",
        ],
    );
    for (level, label) in HUMOR_LABELS.iter().enumerate() {
        host.say(&format!("  {level}. {label}"));
    }
    let choice = number(&ask(
        host,
        &format!("Choose 0-3 [{start}]: "),
        &start.to_string(),
    ));
    match choice {
        Some(c) if c.fract() == 0.0 && (0.0..4.0).contains(&c) => c as i64,
        _ => start,
    }
}

/// The settings a setup starts from, the console's and the window's: the previous ones whole (unknown fields too), with what
/// every settings file needs filled in, the models set up before kept as profiles to switch back to (each with its own
/// endpoint's key binding) and no model chosen yet. A setup then changes only what was asked.
pub fn settings_from(previous: Option<&Config>) -> Config {
    let mut config = previous.cloned().unwrap_or_default();
    let mut kept = config.clone();
    detach(&mut kept);
    config.profiles = kept.profiles;
    config.active_profile = None;
    if config.manner.effort.is_empty() {
        config.manner.effort = "medium".into();
    }
    if config.model.is_empty() {
        config.model = DEFAULT_MODEL.into();
    }
    if config.app_id.is_empty() {
        config.app_id = uuid::Uuid::new_v4().to_string();
    }
    config
}

/// Asks every setting, run at each start: the first time with explanations, after that with the last answers as
/// defaults, so Enter through them keeps everything. Saves with the same write transactions as `save_config`.
pub fn run_setup(
    host: &mut dyn Host,
    saved: Option<&Config>,
    options: &SaveOptions<'_>,
) -> Result<Config, ConfigError> {
    let env = options.config.env();
    host.say(if saved.is_some() {
        "=== AI Engineer settings (press Enter to keep each one) ==="
    } else {
        "=== AI Engineer setup ==="
    });
    let mut previous: Option<Config> = saved.cloned();
    let chosen = ask_provider(host, previous.as_ref());
    let cli_kind = if let Provider::Cli(k) = chosen {
        Some(k)
    } else {
        None
    };
    // A coding CLI isn't an API provider: the API settings stay as they were (for switching back).
    let provider: Option<String> = match chosen {
        Provider::Cli(_) => previous.as_ref().and_then(|p| p.provider.clone()),
        Provider::Api(p) => Some(p.to_string()),
    };
    let claude = provider.as_deref() == Some("anthropic") && cli_kind.is_none();
    let cli = cli_kind.map(|k| ask_cli(host, k, previous.as_ref()));
    // The chosen backend's key, read only now if it was inactive.
    if let (Some(prev), Some(p), None) = (previous.as_mut(), provider.as_deref(), cli_kind) {
        let slot = crate::config::ProviderKind::of(Some(p)).slot();
        if secret_of(prev, slot).is_none() {
            let v = resolve_credential(prev, slot, &options.config).value;
            set_secret(prev, slot, v);
        }
    }
    let mut changes: Changes = HashMap::new();
    // (In the order they're asked: the key first, then the model, its cheats and effort.)
    let mut config = settings_from(previous.as_ref());
    config.provider = provider.clone();
    if claude {
        config.api_key = ask_api_key(host, &env, previous.as_ref(), &mut changes);
        config.model = ask_model(
            host,
            previous
                .as_ref()
                .map(|p| p.model.as_str())
                .filter(|m| !m.is_empty()),
        );
    }
    let claude_key = format!("claude-{}", config.model);
    let mut profile_cheats = previous
        .as_ref()
        .and_then(|p| p.profile_cheats.clone())
        .unwrap_or_default();
    if claude {
        let current = previous
            .as_ref()
            .and_then(|p| p.profile_cheats.as_ref())
            .and_then(|c| c.get(&claude_key))
            .copied();
        let answer = ask_cheats(host, current.is_none(), current, &[]);
        profile_cheats.insert(claude_key, answer);
    }
    if provider.as_deref() == Some("local") && cli_kind.is_none() {
        config.local = Some(ask_local(host, &env, previous.as_ref(), &mut changes));
    }
    if provider.as_deref() == Some("openai") && cli_kind.is_none() {
        config.openai = Some(ask_openai(host, &env, previous.as_ref(), &mut changes));
    }
    if claude {
        let name = claude_name(&config.model);
        let by_name = config.profile_effort.get_or_insert_with(Default::default);
        let current = by_name.get(&name).cloned();
        let question = "\nClaude's reasoning effort (more is slower and costs more); none: the model's default";
        match ask_reasoning(host, question, current.as_deref()) {
            Some(effort) => {
                by_name.insert(name, effort.clone());
                // (0.2.79 reads the general one.)
                config.manner.effort = effort;
            }
            None => {
                by_name.shift_remove(&name);
            }
        }
        if by_name.is_empty() {
            config.profile_effort = None;
        }
    }
    config.manner.humor = Some(ask_humor(
        host,
        previous.as_ref().and_then(|p| p.manner.humor),
    ));
    config.rcon = Some(ask_rcon(host, &env, previous.as_ref(), &mut changes));
    if let Some(c) = &cli {
        config.cli_profiles = Some(c.profiles.clone());
        config.active_profile = Some(c.active.name.clone());
    }
    config.profile_cheats = (!profile_cheats.is_empty()).then_some(profile_cheats);
    if config.cli_profiles.as_ref().is_some_and(Vec::is_empty) {
        config.cli_profiles = None;
    }
    materialize(&mut config);
    attach(&mut config);
    config.active_profile = Some(active_name(&config));
    let windows = options.config.is_windows();
    // Plaintext only when the owner agrees to it: asked (through the host) only when the store can't take a value.
    let cell = std::cell::RefCell::new(host);
    let mut save = options.clone();
    save.previous = previous.clone();
    save.changes = changes;
    #[allow(clippy::arc_with_non_send_sync)]
    let consent = std::sync::Arc::new(|slot| ask_fallback(&mut **cell.borrow_mut(), slot, windows));
    save.allow_fallback = Some(consent);
    save_config(&mut config, &save)?;
    cell.borrow_mut().say(if previous.is_some() {
        "\nSettings saved.\n"
    } else {
        "\nSettings saved. Start or host your game, then keep this app running while you play.\n"
    });
    Ok(config)
}

/// The question the console asks before keeping a credential in the private file.
pub fn fallback_question(slot: Slot, windows: bool) -> String {
    format!(
        "The OS credential store isn't available. Save the {} in a file instead? It isn't encrypted{}",
        slot.label(),
        if windows {
            ", and on Windows it isn't limited to your user."
        } else {
            " (only your user can read it)."
        }
    )
}

/// Asks the fallback question through `host`; the console wires this into `SaveOptions::allow_fallback`.
pub fn ask_fallback(host: &mut dyn Host, slot: Slot, windows: bool) -> bool {
    yes_no(host, &fallback_question(slot, windows), Some(false))
}
