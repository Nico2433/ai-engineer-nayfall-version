//! Console setup (`--setup`, and the first run): the questions, their defaults and the write transactions. All terminal and network access goes through `Host`, so tests script the answers.
use crate::config::*;
use crate::credentials::{Env, Slot};
use crate::profiles::{active_name, attach, detach, materialize};
use crate::secret::Secret;
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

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

pub type Changes = HashMap<Slot, Change>;

#[derive(Clone, Debug, PartialEq)]
pub enum KeyChoice {
    Keep,
    Remove,
    Value(Secret),
}

#[derive(Debug, PartialEq)]
pub struct KeepOption {
    /// None when the saved one stays as it is; `Env` when it's the slot's variable already authorized for this
    /// endpoint (never copied into storage); `Value` for a plaintext one still to be stored.
    pub change: Option<Change>,
    pub value: Option<Secret>,
    pub label: String,
}

/// The slot's variable may be used for `endpoint` without asking: bound to it in setup, or the default endpoint unbound.
fn env_authorized(previous: Option<&Config>, slot: Slot, endpoint: &str) -> bool {
    let binding = previous
        .and_then(|p| p.credentials.as_ref())
        .and_then(|c| c.get(&slot));
    let Some(b) = binding else {
        return endpoint == default_endpoint(slot);
    };
    if b.endpoint != endpoint || b.source == Source::None {
        return false;
    }
    b.source == Source::Env || b.env_allowed == Some(true) || endpoint == default_endpoint(slot)
}

/// What Enter keeps for a slot's credential at `endpoint`, or None when there's nothing to keep. A removed key stays
/// removed, and Enter never carries a key (saved or from a variable) over to another address.
pub fn keep_option(
    previous: Option<&Config>,
    slot: Slot,
    endpoint: &str,
    env: &Env,
) -> Option<KeepOption> {
    let same = previous.is_some_and(|p| endpoint_of(p, slot).as_deref() == Some(endpoint));
    let binding = previous
        .and_then(|p| p.credentials.as_ref())
        .and_then(|c| c.get(&slot));
    let value = previous.and_then(|p| secret_of(p, slot));
    let from_env = env
        .get(slot.env_var())
        .filter(|v| !v.is_empty())
        .map(Secret::from);
    let bound = binding.filter(|b| b.endpoint == endpoint);
    if same && bound.is_some_and(|b| b.source == Source::None) {
        return None;
    }
    if same && bound.is_some_and(|b| b.source == Source::Saved) {
        let label = if value.is_some() {
            "the saved one"
        } else {
            "the saved one, which can't be read right now"
        };
        return Some(KeepOption {
            change: None,
            value,
            label: label.into(),
        });
    }
    if env_authorized(previous, slot, endpoint)
        && let Some(e) = &from_env
        && (value.is_none() || value.as_ref() == Some(e))
    {
        return Some(KeepOption {
            change: Some(Change::Env),
            value: Some(e.clone()),
            label: format!("using {}", slot.env_var()),
        });
    }
    if same && let Some(v) = value {
        return Some(KeepOption {
            change: Some(Change::Value(v.clone())),
            value: Some(v),
            label: "the saved one".into(),
        });
    }
    None
}

/// Asks before a slot's variable is first used for an endpoint it isn't authorized for.
pub fn confirm_env(
    previous: Option<&Config>,
    slot: Slot,
    endpoint: &str,
    env: &Env,
    confirm: &mut dyn FnMut(&str) -> bool,
) -> Option<Secret> {
    let from_env = env.get(slot.env_var()).filter(|v| !v.is_empty())?;
    if env_authorized(previous, slot, endpoint) {
        return None;
    }
    confirm(&format!(
        "{} is set. Send it as the key for {}?",
        slot.env_var(),
        redact_url(endpoint)
    ))
    .then(|| Secret::from(from_env))
}

fn confirm_env_host(
    host: &mut dyn Host,
    previous: Option<&Config>,
    slot: Slot,
    endpoint: &str,
    env: &Env,
) -> Option<Secret> {
    confirm_env(previous, slot, endpoint, env, &mut |q| {
        yes_no(host, q, Some(false))
    })
}

/// Asks for a server address until it has no credentials or query in it.
fn ask_url(host: &mut dyn Host, question: &str, fallback: &str) -> String {
    loop {
        let url = trim_url(&ask(host, question, fallback));
        match url_problem(&url) {
            None => return url,
            Some(problem) => host.say(&format!("That address can't be used: {problem}.")),
        }
    }
}

/// Asks for a credential without ever showing it: Enter keeps `keep` (when there's one), "-" removes it (when
/// `removable`), anything else replaces it. With nothing to keep, Enter means none.
pub fn ask_secret(
    question: &str,
    keep: Option<&str>,
    removable: bool,
    answer: &mut dyn FnMut(&str) -> String,
) -> KeyChoice {
    let hint = match keep {
        Some(k) => format!(
            " [Enter keeps {k}{}]",
            if removable { ", - removes it" } else { "" }
        ),
        None => String::new(),
    };
    let typed = answer(&format!("{question}{hint}: ")).trim().to_string();
    if typed.is_empty() {
        return if keep.is_some() {
            KeyChoice::Keep
        } else {
            KeyChoice::Remove
        };
    }
    if typed == "-" && removable {
        return KeyChoice::Remove;
    }
    KeyChoice::Value(Secret::new(typed))
}

fn ask_secret_host(
    host: &mut dyn Host,
    question: &str,
    keep: Option<&str>,
    removable: bool,
) -> KeyChoice {
    ask_secret(question, keep, removable, &mut |q| {
        host.read_secret(q).trim().to_string()
    })
}

/// Asks for a slot's credential and records the decision in `changes`; the second value is the one to use this run.
#[allow(clippy::too_many_arguments)]
fn ask_key(
    host: &mut dyn Host,
    env: &Env,
    question: &str,
    previous: Option<&Config>,
    slot: Slot,
    endpoint: &str,
    removable: bool,
    changes: &mut Changes,
) -> (KeyChoice, Option<Secret>) {
    let offer = keep_option(previous, slot, endpoint, env);
    if offer.is_none()
        && let Some(confirmed) = confirm_env_host(host, previous, slot, endpoint, env)
    {
        changes.insert(slot, Change::Env);
        return (KeyChoice::Keep, Some(confirmed));
    }
    let choice = ask_secret_host(
        host,
        question,
        offer.as_ref().map(|o| o.label.as_str()),
        removable,
    );
    match &choice {
        KeyChoice::Keep => {
            match offer.as_ref().and_then(|o| o.change.clone()) {
                Some(c) => changes.insert(slot, c),
                None => changes.remove(&slot),
            };
            (choice, offer.and_then(|o| o.value))
        }
        KeyChoice::Remove => {
            changes.insert(slot, Change::Remove);
            (choice, None)
        }
        KeyChoice::Value(v) => {
            changes.insert(slot, Change::Value(v.clone()));
            let now = Some(v.clone());
            (choice, now)
        }
    }
}

fn ask_api_key(
    host: &mut dyn Host,
    env: &Env,
    previous: Option<&Config>,
    changes: &mut Changes,
) -> Secret {
    let first = keep_option(previous, Slot::Anthropic, ANTHROPIC_ENDPOINT, env).is_none();
    explain(
        host,
        first,
        &[
            "\nYour engineer uses Claude through your own Anthropic API key (usage is billed to your account).",
            "Create one at https://console.anthropic.com/settings/keys",
            "Tip: make it in a workspace with a spend limit, just for this app.\n",
        ],
    );
    let shape = regex::Regex::new(r"^sk-ant-[A-Za-z0-9_-]{20,}$").unwrap();
    loop {
        // The saved key was checked when it was entered, so keeping it needs no request.
        let (choice, now) = ask_key(
            host,
            env,
            "Anthropic API key",
            previous,
            Slot::Anthropic,
            ANTHROPIC_ENDPOINT,
            false,
            changes,
        );
        match choice {
            KeyChoice::Keep => return now.unwrap_or_default(),
            KeyChoice::Remove => {
                changes.remove(&Slot::Anthropic);
                continue;
            }
            KeyChoice::Value(key) => {
                if !shape.is_match(key.expose()) {
                    host.say(
                        "That doesn't look like an Anthropic API key (they start with sk-ant-).",
                    );
                    changes.remove(&Slot::Anthropic);
                    continue;
                }
                match host.check_anthropic_key(key.expose()) {
                    Ok(()) => return key,
                    Err(KeyCheck::Rejected) => {
                        host.say("Anthropic rejected that key. Check it and try again.")
                    }
                    Err(KeyCheck::Other(e)) => {
                        host.say(&format!("Couldn't check the key ({e}). Try again."))
                    }
                }
            }
        }
    }
}

fn ask_model(host: &mut dyn Host, previous: Option<&str>) -> String {
    let keys: Vec<&str> = MODELS.iter().map(|m| m.0).collect();
    let current = previous.unwrap_or(DEFAULT_MODEL);
    let start = keys
        .iter()
        .position(|k| *k == current)
        .map(|i| i + 1)
        .unwrap_or(0)
        .to_string();
    host.say("\nWhich Claude model should play? Everything the engineer does is paid for with your API key.");
    for (i, m) in MODELS.iter().enumerate() {
        host.say(&format!("  {}. {}", i + 1, m.2));
    }
    let answer = ask(
        host,
        &format!("Choose 1-{} [{start}]: ", keys.len()),
        &start,
    );
    pick(&keys, number(&answer), 1)
        .map(String::from)
        .or_else(|| previous.map(String::from))
        .unwrap_or(DEFAULT_MODEL.into())
}

fn ask_effort(host: &mut dyn Host, previous: Option<&str>) -> String {
    let levels = ["low", "medium", "high"];
    let current = previous.filter(|p| !p.is_empty());
    let start = levels
        .iter()
        .position(|l| Some(*l) == Some(current.unwrap_or("medium")))
        .map(|i| i + 1)
        .unwrap_or(0)
        .to_string();
    host.say("\nHow hard should Claude think before acting?");
    explain(
        host,
        current.is_none(),
        &["More effort makes fewer mistakes but each action costs more and takes longer."],
    );
    host.say("  1. Low  2. Medium (recommended)  3. High");
    let answer = ask(host, &format!("Choose 1-3 [{start}]: "), &start);
    pick(&levels, number(&answer), 1)
        .map(String::from)
        .or_else(|| current.map(String::from))
        .unwrap_or("medium".into())
}

#[derive(Clone, Debug, PartialEq)]
pub enum Provider {
    Api(&'static str),
    Cli(CliKind),
}

fn ask_provider(host: &mut dyn Host, previous: Option<&Config>) -> Provider {
    host.say("\nWho should play your engineer?");
    for line in [
        "  1. Claude, through your Anthropic API key (recommended)",
        "  2. A local model on this computer, through Ollama or llama.cpp's llama-server (free, much less capable)",
        "  3. Any OpenAI-compatible API (OpenAI, OpenRouter, llama.cpp, vLLM, LM Studio...)",
        "  4. Claude Code, on your own login (no API key; it uses your subscription)",
        "  5. Codex, on your own login (no API key)",
        "  6. OpenCode, on your own login (no API key)",
    ] {
        host.say(line);
    }
    let cli = previous.and_then(cli_active);
    let fallback = match (cli, previous.and_then(|p| p.provider.as_deref())) {
        (Some(c), _) => (4 + CLI_KINDS.iter().position(|k| *k == c.backend).unwrap()).to_string(),
        (None, Some("local")) => "2".into(),
        (None, Some("openai")) => "3".into(),
        _ => "1".into(),
    };
    let choice = ask(host, &format!("Choose 1-6 [{fallback}]: "), &fallback);
    match choice.as_str() {
        "2" => Provider::Api("local"),
        "3" => Provider::Api("openai"),
        _ => match pick(&CLI_KINDS, number(&choice), 4) {
            Some(k) => Provider::Cli(k),
            None => Provider::Api("anthropic"),
        },
    }
}

/// Machine-wide settings a CLI reads whatever its home is (the machine administrator's policy).
pub fn managed_settings(kind: CliKind, exists: &dyn Fn(&str) -> bool) -> Vec<String> {
    let program_data = std::env::var("ProgramData").unwrap_or_else(|_| "C:\\ProgramData".into());
    let join = |dir: &str| format!("{program_data}\\{dir}");
    let candidates: Vec<String> = match kind {
        CliKind::ClaudeCode => vec![
            "/etc/claude-code/managed-settings.json".into(),
            "/etc/claude-code/managed-settings.d".into(),
            "/etc/claude-code/managed-mcp.json".into(),
            "/etc/claude-code".into(),
            "/Library/Application Support/ClaudeCode".into(),
            join("ClaudeCode"),
            "C:\\Program Files\\ClaudeCode".into(),
        ],
        CliKind::Codex => vec!["/etc/codex".into(), join("codex")],
        CliKind::OpenCode => vec![
            "/etc/opencode".into(),
            "/Library/Application Support/opencode".into(),
            join("opencode"),
        ],
    };
    candidates.into_iter().filter(|p| exists(p)).collect()
}

struct CliChoice {
    profiles: Vec<CliProfile>,
    active: CliProfile,
}

/// A coding CLI as the engineer: its model is optional (OpenCode needs one, provider/model). Reuses the profile set up
/// before for the same CLI and model, else adds one named after the CLI.
fn ask_cli(host: &mut dyn Host, kind: CliKind, previous: Option<&Config>) -> CliChoice {
    let before: Vec<CliProfile> = previous
        .and_then(|p| p.cli_profiles.clone())
        .unwrap_or_default();
    let active_cli = previous
        .and_then(cli_active)
        .filter(|c| c.backend == kind)
        .cloned();
    let current = active_cli.or_else(|| before.iter().find(|p| p.backend == kind).cloned());
    let intro = if kind == CliKind::OpenCode {
        "\nOpenCode plays the engineer; it needs no account (its free models, or a local server, work without one).".to_string()
    } else {
        format!(
            "\n{} plays the engineer on your own login: log in with `{}` first if you haven't.",
            kind.label(),
            kind.command()
        )
    };
    explain(
        host,
        current.is_none(),
        &[
            &intro,
            "The app serves the game's tools to it over a local connection that only exists while the app runs, and leaves it",
            "no shell, files or web. Its usage counts against your subscription or account, like any other use of it.",
        ],
    );
    let command = kind.command();
    let found = host.which(command);
    match &found {
        None => host.say(&format!(
            "({command} isn't installed or isn't on the PATH yet: install it before starting.)"
        )),
        Some(path) => {
            for line in host.cli_found(kind, path) {
                host.say(&line);
            }
        }
    }
    let mut model: Option<String> = None;
    let mut opencode_local: Option<OpencodeLocal> = None;
    let cli_check = |model: Option<&str>, local: Option<&OpencodeLocal>| {
        let mut v = json!({"name": "x", "backend": kind.as_str()});
        if let Some(m) = model {
            v["model"] = json!(m);
        }
        if let Some(l) = local {
            v["opencodeLocal"] = json!({ "url": l.url });
        }
        check_cli_profile(&v).is_ok()
    };
    if kind == CliKind::OpenCode {
        host.say("\nWhich model should OpenCode use?");
        host.say("  1. One of OpenCode's free models (no account or login)");
        host.say("  2. A model on a local OpenAI-compatible server (llama-server, Ollama, LM Studio, vLLM)");
        host.say("  3. A provider you sign in to (opencode auth login). The API keys you saved in your own OpenCode are used as they are; a sign-in account (OAuth) needs one sign-in for the app.");
        let cur_model = current.as_ref().and_then(|c| c.model.clone());
        let start = if current.as_ref().is_some_and(|c| c.opencode_local.is_some()) {
            "2"
        } else if cur_model
            .as_ref()
            .is_some_and(|m| !m.starts_with("opencode/"))
        {
            "3"
        } else {
            "1"
        };
        let choice = ask(host, &format!("Choose 1-3 [{start}]: "), start);
        if choice == "2" {
            let url_start = current
                .as_ref()
                .and_then(|c| c.opencode_local.as_ref())
                .map(|l| l.url.clone())
                .unwrap_or("http://127.0.0.1:8080/v1".into());
            let url = ask_url(
                host,
                &format!(
                    "Server address, including /v1 [{}]: ",
                    redact_url(&url_start)
                ),
                &url_start,
            );
            let local_model = cur_model
                .as_ref()
                .filter(|m| m.starts_with("local/"))
                .map(|m| m[6..].to_string());
            let id = ask(
                host,
                &format!(
                    "Model name the server serves{}: ",
                    local_model
                        .as_ref()
                        .map(|m| format!(" [{m}]"))
                        .unwrap_or_default()
                ),
                &cur_model
                    .as_ref()
                    .map(|m| m.chars().skip(6).collect::<String>())
                    .unwrap_or_default(),
            );
            let m = format!("local/{id}");
            let l = OpencodeLocal {
                url: trim_url(&url),
            };
            if cli_check(Some(&m), Some(&l)) {
                host.say("(If the server wants a key, it's the key you gave for the local model at the same address.)");
                model = Some(m);
                opencode_local = Some(l);
            } else {
                host.say("That model name or address can't be used; run --setup again.");
            }
        } else {
            if choice == "3"
                && let Some(path) = &found
                && !host.opencode_signed_in(path)
            {
                host.say(
                    "OpenCode isn't signed in; only the models that need no login are listed.",
                );
            }
            let models = found
                .as_ref()
                .map(|p| host.opencode_models(p))
                .unwrap_or_default();
            let everything = models.clone();
            let free: Vec<String> = if choice == "3" {
                models
            } else {
                models
                    .into_iter()
                    .filter(|m| m.starts_with("opencode/"))
                    .collect()
            };
            if free.is_empty() {
                host.say("(Couldn't list OpenCode's models: type one as provider/model.)");
            }
            let fallback = match &cur_model {
                Some(m) if !m.starts_with("local/") => m.clone(),
                _ => free.first().cloned().unwrap_or_default(),
            };
            for (i, m) in free.iter().enumerate() {
                host.say(&format!("  {}. {m}", i + 1));
            }
            loop {
                let answer = ask(
                    host,
                    &format!(
                        "Model (number or name){}: ",
                        if fallback.is_empty() {
                            String::new()
                        } else {
                            format!(" [{fallback}]")
                        }
                    ),
                    &fallback,
                );
                let chosen = pick(&free, number(&answer), 1).unwrap_or(answer);
                // What OpenCode is given is the exact provider/model: a name without a provider is looked up in its list.
                let chosen = match crate::opencode_model::resolve(&chosen, &everything) {
                    Ok(id) => {
                        if id != chosen.trim() {
                            host.say(&format!("(OpenCode's model {chosen} is {id}.)"));
                        }
                        id
                    }
                    Err(why) => {
                        host.say(&why);
                        continue;
                    }
                };
                if !chosen.is_empty() && cli_check(Some(&chosen), None) {
                    model = Some(chosen);
                    break;
                }
                host.say("That isn't a model name (provider/model, no spaces).");
            }
        }
    } else {
        loop {
            let start = current
                .as_ref()
                .and_then(|c| c.model.clone())
                .unwrap_or_default();
            let answer = ask(
                host,
                &format!(
                    "Model (Enter for {}'s own default){}: ",
                    kind.label(),
                    if start.is_empty() {
                        String::new()
                    } else {
                        format!(" [{start}]")
                    }
                ),
                &start,
            );
            model = (!answer.is_empty()).then_some(answer);
            if model.is_none() || cli_check(model.as_deref(), None) {
                break;
            }
            host.say("That isn't a model name (no spaces).");
        }
    }
    // Administrator policy files for the CLI can't be turned off: it isn't used unless the owner accepts them.
    let managed = managed_settings(kind, &|p| host.exists(p));
    let allow_managed = if managed.is_empty() {
        false
    } else {
        let q = format!(
            "{} reads machine-wide settings ({}) that the app can't turn off and that may add tools or instructions to the engineer. Use it anyway?",
            kind.label(),
            managed.join(", ")
        );
        yes_no(
            host,
            &q,
            Some(
                current
                    .as_ref()
                    .is_some_and(|c| c.allow_managed_policy == Some(true)),
            ),
        )
    };
    let cheats = ask_cheats(
        host,
        current.as_ref().is_none_or(|c| c.cheats.is_none()),
        current.as_ref().and_then(|c| c.cheats),
        &[
            "(run_lua is arbitrary Lua: leave cheats off for a coding CLI unless you really want it.)",
        ],
    );
    let effort_question = if kind == CliKind::OpenCode {
        "Effort (OpenCode takes it as a model variant, provider/model#effort, which only some models have; none otherwise)".to_string()
    } else {
        format!("{}'s reasoning effort", kind.label())
    };
    let effort = ask_reasoning(
        host,
        &effort_question,
        current.as_ref().and_then(|c| c.effort.as_deref()),
    );
    let same = before.iter().find(|p| {
        p.backend == kind
            && p.model == model
            && p.opencode_local.as_ref().map(|l| &l.url) == opencode_local.as_ref().map(|l| &l.url)
            && (p.allow_managed_policy == Some(true)) == allow_managed
            && (p.cheats == Some(true)) == cheats
            && p.effort == effort
    });
    let mut taken: HashSet<String> = before.iter().map(|p| p.name.clone()).collect();
    taken.extend(
        previous
            .and_then(|p| p.profiles.as_ref())
            .into_iter()
            .flatten()
            .map(|p| p.name.clone()),
    );
    let active = match same {
        Some(s) => s.clone(),
        None => {
            let mut name = kind.as_str().to_string();
            let mut i = 2;
            while taken.contains(&name) {
                name = format!("{}-{i}", kind.as_str());
                i += 1;
            }
            CliProfile {
                name,
                backend: kind,
                model,
                allow_managed_policy: allow_managed.then_some(true),
                cheats: cheats.then_some(true),
                effort,
                opencode_local,
            }
        }
    };
    let profiles = if same.is_some() {
        before
    } else {
        let mut v = before;
        v.push(active.clone());
        v
    };
    CliChoice { profiles, active }
}

fn ask_local(
    host: &mut dyn Host,
    env: &Env,
    previous_config: Option<&Config>,
    changes: &mut Changes,
) -> LocalModel {
    let previous = previous_config.and_then(|c| c.local.as_ref());
    let start = previous
        .cloned()
        .unwrap_or_default()
        .with_defaults(local_defaults());
    let start_url = start.url.clone().unwrap();
    explain(
        host,
        previous.is_none(),
        &[
            "\nA local model runs free on your own computer, using Ollama (https://ollama.com) or llama.cpp's llama-server",
            "(started with --jinja, for tool calls).",
            "It plays far worse than Claude: expect more mistakes, and slow turns without a graphics card.",
        ],
    );
    host.say("");
    let url = ask_url(
        host,
        &format!("Model server address [{}]: ", redact_url(&start_url)),
        &start_url,
    );
    // A key belongs to its server: a new address never gets the old one, and nothing is sent there unconfirmed.
    let mut api_key: Option<Secret>;
    if keep_option(previous_config, Slot::Local, &url, env).is_some() {
        api_key = ask_key(
            host,
            env,
            "The server's API key",
            previous_config,
            Slot::Local,
            &url,
            true,
            changes,
        )
        .1;
    } else {
        api_key = confirm_env_host(host, previous_config, Slot::Local, &url, env);
        changes.insert(
            Slot::Local,
            if api_key.is_some() {
                Change::Env
            } else {
                Change::Remove
            },
        );
    }
    let installed = loop {
        match host.local_models(&url, api_key.as_ref().map(Secret::expose)) {
            Ok(models) => break models,
            Err(ModelsError::KeyNeeded) => {
                // llama-server started with --api-key (or LLAMA_API_KEY) wants it on every request.
                let choice = ask_secret_host(
                    host,
                    "The server asks for an API key (llama-server's --api-key or LLAMA_API_KEY). Key",
                    None,
                    false,
                );
                api_key = if let KeyChoice::Value(v) = choice {
                    Some(v)
                } else {
                    None
                };
                changes.insert(
                    Slot::Local,
                    api_key.clone().map(Change::Value).unwrap_or(Change::Remove),
                );
            }
            Err(ModelsError::Other(_)) => {
                ask(
                    host,
                    &format!(
                        "Couldn't reach a model server at {}. Start Ollama or llama-server, then press Enter to try again.",
                        redact_url(&url)
                    ),
                    "",
                );
            }
        }
    };
    if !installed.is_empty() {
        host.say("Installed models:");
        for (i, name) in installed.iter().enumerate() {
            host.say(&format!("  {}. {name}", i + 1));
        }
    } else {
        host.say("No models installed yet.");
    }
    let start_model = start.model.clone().unwrap();
    let mut model;
    loop {
        let answer = ask(
            host,
            &format!("Model (number or name) [{start_model}]: "),
            &start_model,
        );
        model = pick(&installed, number(&answer), 1).unwrap_or(answer);
        if installed.contains(&model) || installed.contains(&format!("{model}:latest")) {
            break;
        }
        host.say(&format!("{model} isn't served there. With Ollama, download it with   ollama pull {model}   (llama-server serves the model it was started with)."));
        if ask(host, "Use it anyway (after downloading)? [y/N] ", "n")
            .to_lowercase()
            .starts_with('y')
        {
            break;
        }
    }
    let detected = match host.detect_local_api(&url, api_key.as_ref().map(Secret::expose)) {
        Ok(api) => {
            host.say(&format!("Detected server API: {}.", api.label()));
            api
        }
        Err(problem) => {
            host.say(&problem);
            if url == start_url {
                start.local_api
            } else {
                LocalApi::default()
            }
        }
    };
    host.say("Server API: 1. Messages  2. Chat Completions (Enter keeps the default)");
    let default_api = match detected {
        LocalApi::Messages => "1",
        LocalApi::ChatCompletions => "2",
    };
    let local_api = loop {
        match ask(host, &format!("Server API [{default_api}]: "), default_api).as_str() {
            "1" => break LocalApi::Messages,
            "2" => break LocalApi::ChatCompletions,
            _ => host.say("Choose 1 or 2."),
        }
    };
    explain(
        host,
        previous.is_none(),
        &[
            "\nThe engineer needs at least 32K tokens of context, and 48K or more to remember well. More needs more graphics memory.",
            "Ollama defaults to 4K: raise it in its app (Settings > Context length) or with OLLAMA_CONTEXT_LENGTH.",
            "llama-server takes it with -c (e.g. -c 49152).",
        ],
    );
    let start_context = start.context.unwrap();
    let context = number(&ask(
        host,
        &format!("Context length the server runs the model with [{start_context}]: "),
        &start_context.to_string(),
    ));
    explain(
        host,
        previous.is_none(),
        &[
            "\nThinking lets the model reason before each action. It makes far fewer mistakes, but each action",
            "can take a minute or more. Without it, the engineer acts in seconds but often gets things wrong.",
            "(Some models always think.)",
        ],
    );
    let start_think = start.think.unwrap();
    let think = !ask(
        host,
        &format!(
            "Let the model think? [{}] ",
            if start_think { "Y/n" } else { "y/N" }
        ),
        if start_think { "y" } else { "n" },
    )
    .to_lowercase()
    .starts_with('n');
    if let Some(w) = crate::room::form_warning(valid_context(context, start_context), think) {
        host.say(&format!("\n{w}"));
    }
    explain(
        host,
        previous.is_none_or(|p| p.cheats.is_none()),
        &[
            "\nCheats let the engineer spawn items and run any Lua command in your game, which makes up for a",
            "small model's mistakes. Only your own requests can use them, and the map setting \"Allow cheats\" must be on.",
            "(Who else may talk to the engineer is a map setting too: Settings > Mod settings > Map, in game.)",
        ],
    );
    let cheats = yes_no(host, "Offer cheats to the model?", start.cheats);
    LocalModel {
        local_api,
        url: Some(url),
        model: Some(model),
        api_key,
        context: Some(valid_context(context, start_context)),
        think: Some(think),
        cheats: Some(cheats),
        ..Default::default()
    }
}

fn valid_context(entered: Option<f64>, fallback: i64) -> i64 {
    match entered {
        Some(c) if c.fract() == 0.0 && c >= 8192.0 => c as i64,
        _ => fallback,
    }
}

fn ask_openai(
    host: &mut dyn Host,
    env: &Env,
    previous_config: Option<&Config>,
    changes: &mut Changes,
) -> LocalModel {
    let previous = previous_config.and_then(|c| c.openai.as_ref());
    let start = previous
        .cloned()
        .unwrap_or_default()
        .with_defaults(openai_defaults());
    let start_url = start.url.clone().unwrap();
    explain(
        host,
        previous.is_none(),
        &[
            "\nAny server with OpenAI's Chat Completions API and tool calls: OpenAI, OpenRouter, or your own",
            "(llama.cpp's llama-server with --jinja, vLLM, LM Studio). Its address includes /v1.",
            "With an API key, every response is billed to that key, and automatic turns are limited like with Claude.",
        ],
    );
    host.say("");
    let url = ask_url(
        host,
        &format!("API address [{}]: ", redact_url(&start_url)),
        &start_url,
    );
    // A key belongs to its server: a new address never gets the old one.
    let keep = keep_option(previous_config, Slot::Openai, &url, env).is_some();
    let api_key = ask_key(
        host,
        env,
        if keep {
            "API key"
        } else {
            "API key (Enter for none)"
        },
        previous_config,
        Slot::Openai,
        &url,
        true,
        changes,
    )
    .1;
    let mut offered: Vec<String> =
        match host.openai_models(&url, api_key.as_ref().map(Secret::expose)) {
            Ok(m) => m,
            Err(_) => {
                host.say(&format!(
                    "Couldn't list the models at {}; type the model's name.",
                    redact_url(&url)
                ));
                vec![]
            }
        };
    offered.sort();
    if !offered.is_empty() && offered.len() <= 40 {
        for (i, name) in offered.iter().enumerate() {
            host.say(&format!("  {}. {name}", i + 1));
        }
    } else if !offered.is_empty() {
        host.say(&format!(
            "{} models available; type the name of one.",
            offered.len()
        ));
    }
    let start_model = start.model.clone().unwrap();
    let answer = ask(
        host,
        &format!("Model (number or name) [{start_model}]: "),
        &start_model,
    );
    let model = pick(&offered, number(&answer), 1).unwrap_or(answer);
    let start_context = start.context.unwrap();
    let context = number(&ask(
        host,
        &format!("Context length the model gets, in tokens [{start_context}]: "),
        &start_context.to_string(),
    ));
    explain(
        host,
        previous.is_none_or(|p| p.cheats.is_none()),
        &[
            "\nCheats let the engineer spawn items and run any Lua in your game, only on your own requests, and only",
            "when the map setting \"Allow cheats\" is on too.",
        ],
    );
    if let Some(w) = crate::room::form_warning(
        valid_context(context, start_context),
        start.think.unwrap_or(false),
    ) {
        host.say(&format!("\n{w}"));
    }
    let cheats = yes_no(host, "Offer cheats to the model?", start.cheats);
    explain(
        host,
        previous.is_none_or(|p| p.effort.is_none()),
        &[
            "\nSome models take a reasoning effort (OpenAI's reasoning_effort). Leave it at none for servers that don't.",
        ],
    );
    let effort = ask_reasoning(host, "Reasoning effort to ask for", start.effort.as_deref());
    LocalModel {
        url: Some(url),
        model: Some(model),
        api_key,
        context: Some(valid_context(context, start_context)),
        think: start.think,
        cheats: Some(cheats),
        effort,
        ..Default::default()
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

/// Factorio's config.ini for this user, if it exists.
pub fn factorio_config_path_default() -> Option<PathBuf> {
    let candidate = crate::paths::factorio_dir()
        .ok()?
        .join("config")
        .join("config.ini");
    candidate.exists().then_some(candidate)
}

/// Read the [other] local-rcon-* keys in Factorio's config.ini text.
pub fn read_rcon(ini: &str) -> Option<RconSettings> {
    let find = |key: &str| -> Option<String> {
        let re = regex::Regex::new(&format!(r"(?m)^{key}=(.+)$")).unwrap();
        // JS `.` stops at \r too? No: it doesn't match \n, \r, \u2028, \u2029; `.+` then `$` (multiline) ends at \n.
        re.captures(ini).map(|c| c[1].trim().to_string())
    };
    let socket = find("local-rcon-socket").filter(|s| !s.is_empty())?;
    let password = find("local-rcon-password").filter(|s| !s.is_empty())?;
    let at = socket.rfind(':');
    let (host, port_text) = match at {
        Some(i) => (&socket[..i], &socket[i + 1..]),
        None => ("", socket.as_str()),
    };
    let port: f64 = if port_text.trim().is_empty() {
        0.0
    } else {
        port_text.trim().parse().ok()?
    };
    (port.fract() == 0.0).then(|| RconSettings {
        host: if host.is_empty() {
            "127.0.0.1".into()
        } else {
            host.into()
        },
        port: port as i64,
        password: Secret::new(password),
    })
}

/// Set the [other] local-rcon-* keys in Factorio's config.ini text, keeping every other line and the line endings.
pub fn write_rcon(ini: &str, socket: &str, password: &str) -> String {
    let mut lines: Vec<String> = ini
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l).to_string())
        .collect();
    let mut set = |key: &str, value: &str| {
        let re = regex::Regex::new(&format!(r"^;?\s*{key}=")).unwrap();
        if let Some(i) = lines.iter().position(|l| re.is_match(l)) {
            lines[i] = format!("{key}={value}");
            return;
        }
        let section = match lines.iter().position(|l| l.trim() == "[other]") {
            Some(i) => i,
            None => {
                lines.push(String::new());
                lines.push("[other]".into());
                lines.len() - 1
            }
        };
        lines.insert(section + 1, format!("{key}={value}"));
    };
    set("local-rcon-socket", socket);
    set("local-rcon-password", password);
    lines.join(if ini.contains("\r\n") { "\r\n" } else { "\n" })
}

fn ask_rcon(
    host: &mut dyn Host,
    env: &Env,
    previous_config: Option<&Config>,
    changes: &mut Changes,
) -> RconSettings {
    let previous = previous_config.and_then(|c| c.rcon.as_ref());
    explain(
        host,
        previous.is_none(),
        &[
            "\nThe app talks to Factorio over RCON, which Factorio opens when you host a multiplayer game",
            "(Multiplayer > Host new game, or Host saved game; it can be private and just you).",
        ],
    );
    let path = host.factorio_config_path();
    let ini = path.as_ref().and_then(|p| std::fs::read_to_string(p).ok());
    let existing = ini.as_deref().and_then(read_rcon);
    if let Some(existing) = existing {
        host.say(&format!(
            "Found RCON settings in {} ({}:{}).",
            path.as_ref().unwrap().display(),
            existing.host,
            existing.port
        ));
        changes.insert(Slot::Rcon, Change::Value(existing.password.clone()));
        return existing;
    }
    if let (Some(path), Some(ini)) = (&path, &ini)
        && ask(
            host,
            "Turn on RCON in Factorio's settings for you? [Y/n] ",
            "y",
        )
        .to_lowercase()
        .starts_with('y')
    {
        while host.factorio_running() {
            ask(
                host,
                "Close Factorio completely first (it overwrites its settings when it exits), then press Enter.",
                "",
            );
        }
        let rcon = RconSettings {
            host: "127.0.0.1".into(),
            port: 27015,
            password: Secret::new(uuid::Uuid::new_v4().to_string().replace('-', "")),
        };
        match enable_rcon_in_ini(path, ini, &rcon) {
            Ok(backup) => {
                host.say(&format!("Done (backup saved as {backup})."));
                changes.insert(Slot::Rcon, Change::Value(rcon.password.clone()));
                return rcon;
            }
            // Nothing was changed that the app relies on: the details are asked for below instead.
            Err(e) => host.say(&format!(
                "Couldn't turn RCON on in {}: {e}. Enter its details by hand instead.",
                path.display()
            )),
        }
    }
    let start = previous.cloned().unwrap_or(RconSettings {
        host: "127.0.0.1".into(),
        port: 27015,
        password: Secret::default(),
    });
    host.say("\nEnter your RCON details (for a server: its --rcon-port and --rcon-password).");
    let h = ask(host, &format!("Host [{}]: ", start.host), &start.host);
    let port = number(&ask(
        host,
        &format!("Port [{}]: ", start.port),
        &start.port.to_string(),
    ));
    let port = match port {
        Some(p) if p.fract() == 0.0 => p as i64,
        _ => start.port,
    };
    let mut rcon = RconSettings {
        host: h,
        port,
        password: Secret::default(),
    };
    // The saved password is kept only for the same server.
    let probe = Config {
        rcon: Some(rcon.clone()),
        ..Default::default()
    };
    let endpoint = endpoint_of(&probe, Slot::Rcon).unwrap_or_default();
    loop {
        let (choice, now) = ask_key(
            host,
            env,
            "Password",
            previous_config,
            Slot::Rcon,
            &endpoint,
            false,
            changes,
        );
        if choice != KeyChoice::Remove {
            rcon.password = now.unwrap_or_default();
            return rcon;
        }
        changes.remove(&Slot::Rcon);
    }
}

/// Writes `rcon` into Factorio's config.ini: the original is kept first as `<config.ini>.ai-engineer-backup` (owner-only: it
/// holds the old password), then the new text replaces it whole, keeping the file's own mode. Returns the backup's path;
/// an error when either write failed (the ini is then as it was, or only the backup was added).
pub fn enable_rcon_in_ini(path: &Path, ini: &str, rcon: &RconSettings) -> Result<String, String> {
    let backup = format!("{}.ai-engineer-backup", path.display());
    crate::fsx::write_atomic(
        Path::new(&backup),
        ini.as_bytes(),
        crate::fsx::Mode::Private,
    )?;
    let text = write_rcon(
        ini,
        &format!("{}:{}", rcon.host, rcon.port),
        rcon.password.expose(),
    );
    crate::fsx::write_atomic(path, text.as_bytes(), crate::fsx::Mode::Keep)?;
    Ok(backup)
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
        let slot = match p {
            "local" => Slot::Local,
            "openai" => Slot::Openai,
            _ => Slot::Anthropic,
        };
        if secret_of(prev, slot).is_none() {
            let v = resolve_credential(prev, slot, &options.config).value;
            set_secret(prev, slot, v);
        }
    }
    let mut changes: Changes = HashMap::new();
    // The models set up before stay profiles to switch back to, each keeping its own endpoint's key binding.
    let mut kept = previous.clone();
    if let Some(k) = kept.as_mut() {
        detach(k);
    }
    // (In the order they're asked: the key first, then the model, its cheats and effort.)
    let api_key = if claude {
        ask_api_key(host, &env, previous.as_ref(), &mut changes)
    } else {
        previous
            .as_ref()
            .map(|p| p.api_key.clone())
            .unwrap_or_default()
    };
    let claude_model = if claude {
        ask_model(
            host,
            previous
                .as_ref()
                .map(|p| p.model.as_str())
                .filter(|m| !m.is_empty()),
        )
    } else {
        previous
            .as_ref()
            .map(|p| p.model.clone())
            .filter(|m| !m.is_empty())
            .unwrap_or(DEFAULT_MODEL.into())
    };
    let claude_key = format!("claude-{claude_model}");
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
    let local = if provider.as_deref() == Some("local") && cli_kind.is_none() {
        Some(ask_local(host, &env, previous.as_ref(), &mut changes))
    } else {
        previous.as_ref().and_then(|p| p.local.clone())
    };
    let openai = if provider.as_deref() == Some("openai") && cli_kind.is_none() {
        Some(ask_openai(host, &env, previous.as_ref(), &mut changes))
    } else {
        previous.as_ref().and_then(|p| p.openai.clone())
    };
    let effort = if claude {
        ask_effort(host, previous.as_ref().map(|p| p.effort.as_str()))
    } else {
        previous
            .as_ref()
            .map(|p| p.effort.clone())
            .filter(|e| !e.is_empty())
            .unwrap_or("medium".into())
    };
    let humor = ask_humor(host, previous.as_ref().and_then(|p| p.humor));
    let rcon = ask_rcon(host, &env, previous.as_ref(), &mut changes);
    let mut config = Config {
        provider,
        local,
        openai,
        api_key,
        model: claude_model,
        effort,
        humor: Some(humor),
        rcon: Some(rcon),
        app_id: previous
            .as_ref()
            .map(|p| p.app_id.clone())
            .filter(|a| !a.is_empty())
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
        credentials: previous.as_ref().and_then(|p| p.credentials.clone()),
        profiles: kept.as_ref().and_then(|k| k.profiles.clone()),
        cli_profiles: match &cli {
            Some(c) => Some(c.profiles.clone()),
            None => previous.as_ref().and_then(|p| p.cli_profiles.clone()),
        },
        profile_cheats: (!profile_cheats.is_empty()).then_some(profile_cheats),
        active_profile: cli.as_ref().map(|c| c.active.name.clone()),
        extra: previous
            .as_ref()
            .map(|p| p.extra.clone())
            .unwrap_or_default(),
    };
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
