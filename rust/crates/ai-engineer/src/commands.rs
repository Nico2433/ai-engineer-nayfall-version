//! What the desktop window asks of the core, as plain functions on the settings (no UI types, no printing): a read-only
//! `overview` of everything a page shows, and the operations that change it, each with the same validation and the same
//! write transaction (`save_config`, one credential change at a time) as the console's `--setup` and subcommands.
use engineer_core::catalog::{Choice, Profiles, choices_found};
use engineer_core::config::*;
use engineer_core::credentials::{Env, Slot};
use engineer_core::detect::{Detection, DetectionSource};
use engineer_core::profiles::{active_name, attach, detach, materialize};
use engineer_core::settings::*;
use engineer_core::settings::{EffortChoice, effort_choice};
use engineer_core::setup::settings_from;
use std::collections::HashMap;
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
    /// What can be chosen for its reasoning effort.
    pub effort: EffortChoice,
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
    /// No model can be used yet: the first run, or an active Claude model without its key.
    pub needs_setup: bool,
    pub active_profile: String,
    pub active_provider_id: String,
    pub active_provider: String,
    pub active_model: String,
    pub providers: Vec<ProviderView>,
    pub keys: Vec<(Slot, KeyState)>,
    pub game: Option<(String, i64)>,
    pub manner: Manner,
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

impl Overview {
    /// What is shown while nothing is known of the settings.
    pub fn empty() -> Overview {
        Overview {
            configured: false,
            needs_setup: false,
            active_profile: String::new(),
            active_provider_id: String::new(),
            active_provider: String::new(),
            active_model: String::new(),
            providers: vec![],
            keys: vec![],
            game: None,
            manner: Manner::new("medium", Some(DEFAULT_HUMOR)),
            cheats: None,
            think: None,
            server: None,
            openai: None,
            updates: UpdatePolicy::default(),
            start_with_os: false,
        }
    }
}

/// What the window shows of a key: where a start would look for it (`key_place`). Nothing is read from the credential store:
/// an overview is made on the thread that plays, and a keyring may be locked or not answer.
fn key_state(config: &Config, slot: Slot, env: &Env) -> KeyState {
    match key_place(config, slot, env) {
        Place::Store(..) => KeyState::Saved,
        Place::Variable(_) => KeyState::FromEnvironment,
        Place::Nowhere | Place::Unconfirmed(_) | Place::Missing(_) => KeyState::NotSet,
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
            effort: effort_choice(&c.profile),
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
            needs_setup: true,
            providers: group(&choices_found(&Config::default(), &env, found)),
            updates: app.updates,
            start_with_os: start_with_os_state(opts) == Autostart::Enabled,
            ..Overview::empty()
        });
    };
    let list = choices_found(&config, &env, found);
    let active = active_name(&config);
    let current = list.iter().find(|c| c.profile.name() == active);
    let mut providers = group(&list);
    // Claude and the OpenAI-compatible API are always on the list: greyed, with the reason, until one is set up.
    let mut at = 0;
    for row in &API_PROVIDERS {
        let Some(why) = row.missing else {
            continue;
        };
        if let Some(i) = providers.iter().position(|p| p.id == row.name) {
            at = i + 1;
            continue;
        }
        providers.insert(
            at,
            ProviderView {
                id: row.name.into(),
                label: row.label.into(),
                models: vec![],
                unavailable: Some(why.into()),
            },
        );
        at += 1;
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
        manner: config.manner.clone(),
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
    ApiProvider::by_slot(slot).map_or("RCON", |p| p.short)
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

/// A local or OpenAI-compatible server and the model on it, to use.
#[derive(Clone, Debug, PartialEq)]
pub struct ServerInput {
    pub backend: Backend,
    /// None detects the API before saving a Local server.
    pub local_api: Option<LocalApi>,
    pub url: String,
    pub model: String,
    pub context: i64,
    /// None: the chosen model's own saved switch (one never set up starts as a new profile of its kind does).
    pub think: Option<bool>,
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
    if let Some(problem) = context_problem(input.context) {
        return Err(problem);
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
    // The switches go with the model, not with whichever one the form replaces.
    let own = engineer_core::profiles::saved_model(config, input.backend, &url, &input.model);
    let defaults = match input.backend {
        Backend::Local => engineer_core::config::local_defaults(),
        Backend::Openai => engineer_core::config::openai_defaults(),
    };
    let think = (input.think)
        .or(own.as_ref().map(|p| p.think))
        .or(defaults.think);
    // The models set up before stay profiles to switch back to, each keeping its own endpoint's key binding.
    let mut kept = config.clone();
    detach(&mut kept);
    config.profiles = kept.profiles;
    let block = LocalModel {
        local_api,
        url: Some(url.clone()),
        model: Some(input.model.trim().to_string()),
        context: Some(input.context),
        think,
        cheats: Some(own.and_then(|p| p.cheats).unwrap_or(false)),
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
    let block = match input.backend {
        Backend::Local => config.local.as_ref(),
        Backend::Openai => config.openai.as_ref(),
    };
    let think = block.and_then(|b| b.think) == Some(true);
    let small = engineer_core::room::form_warning(input.context, think)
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
    let key = model_list_key(opts, Slot::Openai, &url, key).or_else(|| env_key(opts, &url).ok()?);
    crate::host::ConsoleHost::new().list_openai_models(&url, key.as_deref())
}

/// The variable's key, when it may go to `url` without asking (setup's rule, which the console asks past). Err: it is set
/// and isn't this address's.
fn env_key(opts: &ConfigOptions, url: &str) -> Result<Option<String>, ()> {
    let env = opts.env();
    let Some(value) = env.get(Slot::Openai.env_var()).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    let previous = load_plain(opts).map_err(drop)?;
    let mut asked = false;
    engineer_core::setup::confirm_env(previous.as_ref(), Slot::Openai, url, &env, &mut |_| {
        asked = true;
        false
    });
    if asked {
        Err(())
    } else {
        Ok(Some(value.to_string()))
    }
}

/// What the window says beside a list asked without the variable's key, when that key is there and was kept back.
pub fn env_key_withheld(opts: &ConfigOptions, url: &str, key: Option<&str>) -> Option<String> {
    let url = trim_url(url);
    if url_problem(&url).is_some() || model_list_key(opts, Slot::Openai, &url, key).is_some() {
        return None;
    }
    env_key(opts, &url).is_err().then(|| {
        format!(
            "{} is set but wasn't sent: it isn't the key for this address. If it should be, type the key here, or confirm it with `ai-engineer --setup`.",
            Slot::Openai.env_var()
        )
    })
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
    /// The level chosen for the model ("default": nothing is sent); None: not asked, so what it has stays.
    pub effort: Option<String>,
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
    let mut config = settings_from(saved);
    config.manner.humor = Some(input.humor);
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
            if let Some(e) = &input.effort {
                let name = format!("claude-{model}");
                let by_name = config.profile_effort.get_or_insert_with(Default::default);
                if e == "default" {
                    by_name.shift_remove(&name);
                } else {
                    by_name.insert(name, e.clone());
                }
            }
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
                        &engineer_core::cli::resolve::ResolveOptions {
                            path: opts.cli_path.clone(),
                            ..Default::default()
                        },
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
                    let mut new = CliProfile {
                        name: name.clone(),
                        ..profile
                    };
                    // (What was kept by name while it was only detected.)
                    let kept = config.profile_effort.as_mut();
                    if let Some(e) = kept.and_then(|k| k.shift_remove(&name)) {
                        new.set_level(Some(&e));
                    }
                    list.push(new);
                    name
                }
            };
            if let Some(e) = &input.effort
                && let Some(p) = list.iter_mut().find(|p| p.name == name)
            {
                p.set_level(Some(e.as_str()).filter(|e| *e != "default"));
            }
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
