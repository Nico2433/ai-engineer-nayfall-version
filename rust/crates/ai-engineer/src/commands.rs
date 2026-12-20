//! What the desktop window asks of the core, as plain functions on the settings (no UI types, no printing): a read-only
//! `overview` of everything a page shows, and the operations that change it, each with the same validation and the same
//! write transaction (`save_config`, one credential change at a time) as the console's `--setup` and subcommands.
use engineer_core::catalog::{Choice, Profiles, choices_found};
use engineer_core::config::*;
use engineer_core::credentials::{Env, Slot};
use engineer_core::detect::{Detection, DetectionSource};
use engineer_core::profiles::{active_name, attach, detach, materialize};
use engineer_core::settings::*;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

/// A settings file read without touching any credential (none is read, nothing is migrated or written).
pub fn load_plain(opts: &ConfigOptions) -> Result<Option<Config>, String> {
    load_config(&ConfigOptions {
        read_only: true,
        slots: Some(vec![]),
        lenient: true,
        ..opts.clone()
    })
    .map_err(|e| e.to_string())
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModelView {
    pub name: String,
    pub model: String,
    pub label: String,
    pub saved: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProviderView {
    pub id: String,
    pub label: String,
    pub models: Vec<ModelView>,
    /// Why it can't be chosen now ("needs an API key"), shown beside it.
    pub unavailable: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum KeyState {
    Saved,
    FromEnvironment,
    NotSet,
}

/// Everything the pages show, read from the settings (never a secret value, never an address with credentials).
#[derive(Clone, Debug, PartialEq)]
pub struct Overview {
    pub configured: bool,
    pub config_path: PathBuf,
    /// No model can be used yet: the first run, or an active Claude model without its key.
    pub needs_setup: bool,
    pub active_profile: String,
    pub active_provider_id: String,
    pub active_provider: String,
    pub active_model: String,
    pub providers: Vec<ProviderView>,
    pub keys: Vec<(Slot, KeyState)>,
    pub game: Option<(String, i64)>,
    pub humor: i64,
    pub effort: String,
    /// The active model's own switches (None: it has none of that kind).
    pub cheats: Option<bool>,
    pub think: Option<bool>,
    /// The local / OpenAI-compatible server in use, for its fields on Model & keys.
    pub server: Option<ServerView>,
    /// The OpenAI-compatible API as saved (also when it isn't the one in use), for its card on Model & keys.
    pub openai: Option<ServerView>,
    pub updates: UpdatePolicy,
    pub start_with_os: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ServerView {
    pub backend: Backend,
    pub local_api: LocalApi,
    pub url: String,
    pub model: String,
    pub context: i64,
    pub think: bool,
    /// OpenAI's `reasoning_effort` (low, medium, high); None: none is sent.
    pub effort: Option<String>,
}

fn key_state(config: &Config, slot: Slot, env: &Env) -> KeyState {
    match config.credentials.as_ref().and_then(|c| c.get(&slot)) {
        Some(b) if b.source == Source::Saved => KeyState::Saved,
        Some(b) if b.source == Source::Env => KeyState::FromEnvironment,
        _ if env.get(slot.env_var()).is_some_and(|v| !v.is_empty()) => KeyState::FromEnvironment,
        _ => KeyState::NotSet,
    }
}

fn group(list: &[Choice]) -> Vec<ProviderView> {
    let mut out: Vec<ProviderView> = vec![];
    for c in list {
        let model = ModelView {
            name: c.profile.name().into(),
            model: c.model.clone(),
            label: c.model_label.clone(),
            saved: c.saved,
        };
        match out.iter_mut().find(|p| p.id == c.provider) {
            Some(p) => p.models.push(model),
            None => out.push(ProviderView {
                id: c.provider.clone(),
                label: c.provider_label.clone(),
                models: vec![model],
                unavailable: None,
            }),
        }
    }
    out
}

/// The overview of the settings in `opts`, with what the background detection found.
pub fn overview(opts: &ConfigOptions, found: &Detection) -> Result<Overview, String> {
    let env = opts.env();
    let app = load_app_settings(opts);
    let Some(config) = load_plain(opts)? else {
        return Ok(Overview {
            configured: false,
            config_path: config_path(opts)?,
            needs_setup: true,
            active_profile: String::new(),
            active_provider_id: String::new(),
            active_provider: String::new(),
            active_model: String::new(),
            providers: group(&choices_found(&Config::default(), &env, found)),
            keys: vec![],
            game: None,
            humor: DEFAULT_HUMOR,
            effort: "medium".into(),
            cheats: None,
            think: None,
            server: None,
            openai: None,
            updates: app.updates,
            start_with_os: start_with_os_state(opts) == Autostart::Enabled,
        });
    };
    let list = choices_found(&config, &env, found);
    let active = active_name(&config);
    let current = list.iter().find(|c| c.profile.name() == active);
    let mut providers = group(&list);
    // Claude is always on the list: greyed, with the reason, until it has a key.
    if !providers.iter().any(|p| p.id == "claude") {
        providers.insert(
            0,
            ProviderView {
                id: "claude".into(),
                label: "Claude API".into(),
                models: vec![],
                unavailable: Some("needs an API key".into()),
            },
        );
    }
    // The OpenAI-compatible API is always on the list too: greyed until one is set up (with its key, when it needs one).
    if !providers.iter().any(|p| p.id == "openai") {
        providers.insert(
            providers
                .iter()
                .position(|p| p.id == "claude")
                .map_or(0, |i| i + 1),
            ProviderView {
                id: "openai".into(),
                label: "OpenAI-compatible API".into(),
                models: vec![],
                unavailable: Some("set it up below".into()),
            },
        );
    }
    for (kind, why) in &found.unavailable {
        if let Some(k) = CliKind::parse(kind)
            && !providers.iter().any(|p| p.id == *kind)
        {
            providers.push(ProviderView {
                id: kind.clone(),
                label: k.label().into(),
                models: vec![],
                unavailable: Some(why.clone()),
            });
        }
    }
    let keys: Vec<(Slot, KeyState)> = [Slot::Anthropic, Slot::Openai, Slot::Local, Slot::Rcon]
        .into_iter()
        .map(|s| (s, key_state(&config, s, &env)))
        .collect();
    let claude_active = current.is_some_and(|c| c.provider == "claude");
    let claude_key = keys
        .iter()
        .find(|(s, _)| *s == Slot::Anthropic)
        .map(|(_, k)| *k)
        == Some(KeyState::NotSet);
    let needs_setup = active.is_empty() || (claude_active && claude_key);
    // The switches of the active model.
    let (mut cheats, mut think, mut server) = (None, None, None);
    if let Some(c) = current {
        match &c.profile {
            engineer_core::catalog::Profile::Claude { cheats: ch, .. } => {
                cheats = Some(ch.unwrap_or(false))
            }
            engineer_core::catalog::Profile::Cli { profile, .. } => {
                cheats = Some(profile.cheats.unwrap_or(false))
            }
            engineer_core::catalog::Profile::Stored { profile, .. } => {
                cheats = Some(profile.cheats.unwrap_or(false));
                think = Some(profile.think);
                server = Some(ServerView {
                    backend: profile.backend,
                    local_api: profile.local_api,
                    url: redact_url(&profile.url),
                    model: profile.model.clone(),
                    context: profile.context,
                    think: profile.think,
                    effort: profile.effort.clone(),
                });
            }
        }
    }
    Ok(Overview {
        configured: true,
        config_path: config_path(opts)?,
        needs_setup,
        active_profile: active,
        active_provider_id: current.map(|c| c.provider.clone()).unwrap_or_default(),
        active_provider: current
            .map(|c| c.provider_label.clone())
            .unwrap_or_default(),
        active_model: current.map(|c| c.model_label.clone()).unwrap_or_default(),
        providers,
        keys,
        game: config.rcon.as_ref().map(|r| (r.host.clone(), r.port)),
        humor: config.humor.unwrap_or(DEFAULT_HUMOR).clamp(0, 3),
        effort: config.effort.clone(),
        cheats,
        think,
        server,
        openai: config.openai.as_ref().and_then(|b| {
            Some(ServerView {
                backend: Backend::Openai,
                local_api: LocalApi::default(),
                url: redact_url(b.url.as_deref()?),
                model: b.model.clone().unwrap_or_default(),
                context: b.context.unwrap_or(OPENAI_CONTEXT),
                think: b.think.unwrap_or(false),
                effort: b.effort.clone().filter(|e| is_effort(e)),
            })
        }),
        updates: app.updates,
        start_with_os: start_with_os_state(opts) == Autostart::Enabled,
    })
}

fn need(opts: &ConfigOptions) -> Result<Config, String> {
    load_plain(opts)?.ok_or_else(|| "There are no settings yet: run the setup first.".to_string())
}

fn save(
    config: &mut Config,
    opts: &ConfigOptions,
    changes: HashMap<Slot, Change>,
    allow_plaintext: bool,
) -> Result<(), String> {
    let previous = Some(config.clone());
    let save = SaveOptions {
        config: opts.clone(),
        previous,
        changes,
        allow_fallback: Some(std::sync::Arc::new(move |_| allow_plaintext)),
        ..Default::default()
    };
    save_config(config, &save).map_err(|e| e.to_string())
}

/// Edits the saved settings with `f` and writes them (behaviour switches, anything that isn't a credential).
pub fn edit_config(
    opts: &ConfigOptions,
    f: impl FnOnce(&mut Config, &Env) -> Result<String, String>,
) -> Result<String, String> {
    let mut config = need(opts)?;
    let text = f(&mut config, &opts.env())?;
    save(&mut config, opts, HashMap::new(), false)?;
    Ok(text)
}

/// Makes `name` the active model (the same preparation and commit as `model set` and the in-game switch).
pub fn choose_model(
    opts: &ConfigOptions,
    found: Rc<dyn DetectionSource>,
    name: &str,
) -> Result<String, String> {
    let config = need(opts)?;
    let profiles = Profiles::with_detection(config, opts.clone(), found);
    let backend = profiles.prepare_sync(name)?;
    profiles.commit_sync(&backend)?;
    Ok(format!("Active model: {name}"))
}

fn slot_label(slot: Slot) -> &'static str {
    match slot {
        Slot::Anthropic => "Claude",
        Slot::Openai => "OpenAI-compatible",
        Slot::Local => "local server",
        Slot::Rcon => "RCON",
    }
}

/// Saves (or, with None, removes) a credential: one change, one transaction.
pub fn set_key(
    opts: &ConfigOptions,
    slot: Slot,
    value: Option<&str>,
    allow_plaintext: bool,
) -> Result<String, String> {
    let mut config = need(opts)?;
    let change = match value.map(str::trim) {
        Some("") => return Err("No key was given; nothing changed.".into()),
        Some(v) => {
            if slot == Slot::Anthropic && !anthropic_key_shape(v) {
                return Err(
                    "That doesn't look like an Anthropic API key (they start with sk-ant-).".into(),
                );
            }
            Change::Value(v.into())
        }
        None => Change::Remove,
    };
    let removing = matches!(change, Change::Remove);
    save(
        &mut config,
        opts,
        HashMap::from([(slot, change)]),
        allow_plaintext,
    )?;
    Ok(format!(
        "The {} key was {}.",
        slot_label(slot),
        if removing { "removed" } else { "saved" }
    ))
}

/// The shape of an Anthropic key (`sk-ant-` and at least 20 more characters).
pub fn anthropic_key_shape(key: &str) -> bool {
    key.strip_prefix("sk-ant-").is_some_and(|rest| {
        rest.len() >= 20
            && rest
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    })
}

/// A local or OpenAI-compatible server and the model on it, to use.
#[derive(Clone, Debug, PartialEq)]
pub struct ServerInput {
    pub backend: Backend,
    /// None detects the API before saving a Local server.
    pub local_api: Option<LocalApi>,
    pub url: String,
    pub model: String,
    pub context: i64,
    pub think: bool,
    /// A key for a new address (None: the address's own saved key stays; a new address gets none).
    pub key: Option<String>,
    /// OpenAI-compatible only: the `reasoning_effort` to ask for (None: none).
    pub effort: Option<String>,
}

fn apply_server(
    opts: &ConfigOptions,
    config: &mut Config,
    input: &ServerInput,
    changes: &mut HashMap<Slot, Change>,
) -> Result<(), String> {
    let url = trim_url(&input.url);
    if let Some(problem) = url_problem(&url) {
        return Err(format!("That address can't be used: {problem}."));
    }
    if input.model.trim().is_empty() {
        return Err("Say which model.".into());
    }
    if input.context < 8192 {
        return Err("The engineer needs at least 8192 tokens of context.".into());
    }
    if let Some(e) = &input.effort
        && !is_effort(e)
    {
        return Err("The reasoning effort is low, medium or high (or none).".into());
    }
    let slot = input.backend.slot();
    let old_url = endpoint_of(config, slot);
    let local_api = match (input.backend, input.local_api) {
        (Backend::Openai, _) => LocalApi::default(),
        (Backend::Local, Some(api)) => api,
        (Backend::Local, None) => {
            use engineer_core::setup::Host;
            let key = model_list_key(opts, slot, &url, input.key.as_deref());
            crate::host::ConsoleHost::new().detect_local_api(&url, key.as_deref())?
        }
    };
    // The models set up before stay profiles to switch back to, each keeping its own endpoint's key binding.
    let mut kept = config.clone();
    detach(&mut kept);
    config.profiles = kept.profiles;
    let current = if input.backend == Backend::Local {
        config.local.clone()
    } else {
        config.openai.clone()
    }
    .unwrap_or_default();
    let block = LocalModel {
        local_api,
        url: Some(url.clone()),
        model: Some(input.model.trim().to_string()),
        context: Some(input.context),
        think: Some(input.think),
        cheats: if old_url.as_deref() == Some(url.as_str()) {
            current.cheats
        } else {
            Some(false)
        },
        effort: if input.backend == Backend::Openai {
            input.effort.clone()
        } else {
            None
        },
        ..Default::default()
    };
    match input.backend {
        Backend::Local => config.local = Some(block),
        Backend::Openai => config.openai = Some(block),
    }
    config.provider = Some(input.backend.as_str().into());
    if let Some(k) = input
        .key
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty())
    {
        changes.insert(slot, Change::Value(k.into()));
    } else if old_url.as_deref() != Some(url.as_str()) {
        // A key belongs to its server: a new address never gets the old one.
        changes.insert(slot, Change::Remove);
    }
    config.active_profile = None;
    materialize(config);
    attach(config);
    config.active_profile = Some(active_name(config));
    // The result must be a profile config.json would accept.
    let wire = serde_json::to_value(
        config
            .profiles
            .iter()
            .flatten()
            .find(|p| Some(&p.name) == config.active_profile.as_ref())
            .ok_or("The model wasn't saved.")?,
    )
    .map_err(|e| e.to_string())?;
    check_profile(&wire).map(|_| ())
}

/// Uses `input`'s server and model (Model & keys).
pub fn save_server(
    opts: &ConfigOptions,
    input: &ServerInput,
    allow_plaintext: bool,
) -> Result<String, String> {
    let mut config = need(opts)?;
    let mut changes = HashMap::new();
    apply_server(opts, &mut config, input, &mut changes)?;
    save(&mut config, opts, changes, allow_plaintext)?;
    let model = input.model.trim();
    let small = engineer_core::room::form_warning(input.context, input.think)
        .map(|w| format!(" {w}"))
        .unwrap_or_default();
    if let Some(local) = config
        .local
        .as_ref()
        .filter(|_| input.backend == Backend::Local)
    {
        Ok(format!(
            "Now using {model} via {}.{small}",
            local.local_api.label()
        ))
    } else {
        Ok(format!("Now using {model} on the server.{small}"))
    }
}

/// The models an OpenAI-compatible API lists, asked with `key` (typed now) or, when none is typed and `url` is the address the
/// saved key is bound to, with that key (or the one from the process's variables). Nothing is saved.
pub fn list_openai_models(
    opts: &ConfigOptions,
    url: &str,
    key: Option<&str>,
) -> Result<Vec<String>, String> {
    let url = trim_url(url);
    if let Some(problem) = url_problem(&url) {
        return Err(format!("That address can't be used: {problem}."));
    }
    let key = model_list_key(opts, Slot::Openai, &url, key).or_else(|| {
        opts.env()
            .get(Slot::Openai.env_var())
            .filter(|v| !v.is_empty())
            .map(String::from)
    });
    crate::host::ConsoleHost::new().list_openai_models(&url, key.as_deref())
}

fn model_list_key(
    opts: &ConfigOptions,
    slot: Slot,
    url: &str,
    key: Option<&str>,
) -> Option<String> {
    if let Some(typed) = key.map(str::trim).filter(|k| !k.is_empty()) {
        return Some(typed.to_string());
    }
    let saved = load_config(&ConfigOptions {
        read_only: true,
        slots: Some(vec![slot]),
        lenient: true,
        ..opts.clone()
    })
    .ok()
    .flatten()?;
    if endpoint_of(&saved, slot).as_deref() == Some(url) {
        secret_of(&saved, slot).map(|s| s.expose().to_string())
    } else {
        None
    }
}

/// List models without saving the form or sending the Local key to a different address.
pub fn list_local_models(
    opts: &ConfigOptions,
    api: LocalApi,
    url: &str,
    key: Option<&str>,
) -> Result<Vec<String>, String> {
    let url = trim_url(url);
    if let Some(problem) = url_problem(&url) {
        return Err(format!("That address can't be used: {problem}."));
    }
    let key = model_list_key(opts, Slot::Local, &url, key);
    crate::host::ConsoleHost::new().list_local_models(api, &url, key.as_deref())
}

/// The game's RCON settings. An empty password keeps the saved one for the same address.
pub fn save_game(
    opts: &ConfigOptions,
    host: &str,
    port: i64,
    password: Option<&str>,
    allow_plaintext: bool,
) -> Result<String, String> {
    let mut config = need(opts)?;
    let host = host.trim();
    if host.is_empty() {
        return Err("Give the game's address (127.0.0.1 for this computer).".into());
    }
    if !(1..=65535).contains(&port) {
        return Err("The port is a number from 1 to 65535.".into());
    }
    let mut changes = HashMap::new();
    let same = config
        .rcon
        .as_ref()
        .is_some_and(|r| r.host == host && r.port == port);
    match password.map(str::trim).filter(|p| !p.is_empty()) {
        Some(p) => {
            changes.insert(Slot::Rcon, Change::Value(p.into()));
        }
        None if !same => return Err("A new game address needs its RCON password.".into()),
        None => {}
    }
    config.rcon = Some(RconSettings {
        host: host.into(),
        port,
        password: config
            .rcon
            .as_ref()
            .map(|r| r.password.clone())
            .unwrap_or_default(),
    });
    save(&mut config, opts, changes, allow_plaintext)?;
    Ok(format!("Game connection saved ({host}:{port})."))
}

/// What the first-run wizard chose for the engineer's brain.
#[derive(Clone, Debug, PartialEq)]
pub enum Brain {
    Claude {
        key: String,
        model: String,
    },
    Server(ServerInput),
    Cli {
        kind: CliKind,
        model: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct WizardInput {
    pub brain: Brain,
    pub host: String,
    pub port: i64,
    pub password: String,
    pub humor: i64,
}

/// The wizard's last step: the settings `--setup` would have made from the same answers, written the same way.
pub fn wizard_finish(
    opts: &ConfigOptions,
    input: &WizardInput,
    saved: Option<&Config>,
    allow_plaintext: bool,
) -> Result<Config, String> {
    if !(0..=3).contains(&input.humor) {
        return Err("Humor is a number from 0 to 3.".into());
    }
    if input.host.trim().is_empty() || !(1..=65535).contains(&input.port) {
        return Err("The game's address or port isn't usable.".into());
    }
    let mut changes: HashMap<Slot, Change> = HashMap::new();
    let previous = saved.cloned();
    let mut config = Config {
        effort: previous
            .as_ref()
            .map(|p| p.effort.clone())
            .filter(|e| !e.is_empty())
            .unwrap_or("medium".into()),
        humor: Some(input.humor),
        model: previous
            .as_ref()
            .map(|p| p.model.clone())
            .filter(|m| !m.is_empty())
            .unwrap_or(DEFAULT_MODEL.into()),
        app_id: previous
            .as_ref()
            .map(|p| p.app_id.clone())
            .filter(|a| !a.is_empty())
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
        credentials: previous.as_ref().and_then(|p| p.credentials.clone()),
        profiles: previous
            .as_ref()
            .map(|p| {
                let mut k = p.clone();
                detach(&mut k);
                k.profiles
            })
            .unwrap_or_default(),
        cli_profiles: previous.as_ref().and_then(|p| p.cli_profiles.clone()),
        profile_cheats: previous.as_ref().and_then(|p| p.profile_cheats.clone()),
        provider: previous.as_ref().and_then(|p| p.provider.clone()),
        local: previous.as_ref().and_then(|p| p.local.clone()),
        openai: previous.as_ref().and_then(|p| p.openai.clone()),
        api_key: previous
            .as_ref()
            .map(|p| p.api_key.clone())
            .unwrap_or_default(),
        extra: previous
            .as_ref()
            .map(|p| p.extra.clone())
            .unwrap_or_default(),
        ..Default::default()
    };
    let mut cli_active: Option<String> = None;
    match &input.brain {
        Brain::Claude { key, model } => {
            if !anthropic_key_shape(key.trim()) {
                return Err(
                    "That doesn't look like an Anthropic API key (they start with sk-ant-).".into(),
                );
            }
            if !MODEL_INFO.iter().any(|m| m.key == model) {
                return Err("Choose sonnet, haiku or opus.".into());
            }
            config.provider = Some("anthropic".into());
            config.api_key = key.trim().into();
            config.model = model.clone();
            changes.insert(Slot::Anthropic, Change::Value(key.trim().into()));
            let cheats = config.profile_cheats.get_or_insert_with(Default::default);
            cheats.entry(format!("claude-{model}")).or_insert(false);
        }
        Brain::Server(s) => apply_server(opts, &mut config, s, &mut changes)?,
        Brain::Cli { kind, model } => {
            let mut v = serde_json::json!({"name": kind.as_str(), "backend": kind.as_str()});
            if let Some(m) = model.as_deref().filter(|m| !m.trim().is_empty()) {
                let mut m = m.trim().to_string();
                // OpenCode takes an exact provider/model: a name without a provider is looked up in its list, or refused.
                if *kind == engineer_core::config::CliKind::OpenCode
                    && !engineer_core::opencode_model::is_exact(&m)
                {
                    let listed = engineer_core::cli::resolve::resolve_cli(
                        *kind,
                        &engineer_core::cli::resolve::ResolveOptions::default(),
                    )
                    .map(|f| {
                        engineer_core::cli::resolve::opencode_listed(std::path::Path::new(&f.path))
                    })
                    .unwrap_or_default();
                    m = engineer_core::opencode_model::resolve(&m, &listed)?;
                }
                v["model"] = serde_json::json!(m);
            }
            let profile = check_cli_profile(&v)?;
            // (The same profile again: reused, as setup does.)
            let list = config.cli_profiles.get_or_insert_with(Vec::new);
            let name = match list.iter().find(|p| {
                p.backend == profile.backend
                    && p.model == profile.model
                    && p.opencode_local == profile.opencode_local
            }) {
                Some(p) => p.name.clone(),
                None => {
                    let mut name = profile.name.clone();
                    let mut i = 2;
                    while list.iter().any(|p| p.name == name) {
                        name = format!("{}-{i}", profile.name);
                        i += 1;
                    }
                    list.push(CliProfile {
                        name: name.clone(),
                        ..profile
                    });
                    name
                }
            };
            cli_active = Some(name);
        }
    }
    changes.insert(Slot::Rcon, Change::Value(input.password.trim().into()));
    if input.password.trim().is_empty() {
        return Err("Give the RCON password (Factorio's, from its settings).".into());
    }
    config.rcon = Some(RconSettings {
        host: input.host.trim().into(),
        port: input.port,
        password: input.password.trim().into(),
    });
    materialize(&mut config);
    attach(&mut config);
    config.active_profile = Some(cli_active.unwrap_or_else(|| active_name(&config)));
    save(&mut config, opts, changes, allow_plaintext)?;
    Ok(config)
}
