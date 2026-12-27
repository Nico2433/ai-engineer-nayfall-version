//! `config.json` read into settings: defaults filled in and each key looked up.
use super::*;

// ---------------------------------------------------------------------------------------------------------------------
// Reading

/// config.json as the settings, and as it is written (`normalize` checks its profile lists entry by entry).
pub(super) struct Parsed {
    pub(super) config: Config,
    pub(super) raw: Value,
}

/// The settings file as it is on disk. None only when there is none: one that can't be read or understood is an error that names
/// it, for the owner to fix.
pub(super) fn read_disk(
    options: &ConfigOptions,
    create: bool,
) -> Result<Option<Parsed>, ConfigError> {
    let path = options.config_file(create).map_err(ConfigError::Invalid)?;
    let wrong = |what: String| {
        let path = path.display();
        ConfigError::Invalid(format!("{path} {what}; fix it by hand or move it away"))
    };
    let Some(text) = crate::fsx::read_kept(&path).map_err(ConfigError::Invalid)? else {
        return Ok(None);
    };
    let raw: Value =
        serde_json::from_str(&text).map_err(|e| wrong(format!("isn't valid JSON ({e})")))?;
    parse(raw).map(Some).map_err(wrong)
}

fn parse(raw: Value) -> Result<Parsed, String> {
    let Some(mut map) = raw.as_object().cloned() else {
        return Err("isn't a settings file".into());
    };
    for list in [
        "profiles",
        "cliProfiles",
        "profileCheats",
        "profileEffort",
        "connections",
    ] {
        map.remove(list);
    }
    let config: Config = serde_json::from_value(Value::Object(map))
        .map_err(|e| format!("can't be read as settings ({e})"))?;
    if let Some(p) = config.provider.as_deref()
        && ApiProvider::by_id(p).is_none()
    {
        return Err(format!(
            "has the provider {p:?}, which this version of the app doesn't know (a newer version of the app may have written it)"
        ));
    }
    Ok(Parsed { config, raw })
}

pub(super) fn valid_profiles(raw: Option<&Value>) -> Vec<StoredProfile> {
    let mut names = HashSet::new();
    raw.and_then(Value::as_array)
        .map(|a| a.as_slice())
        .unwrap_or(&[])
        .iter()
        .filter_map(|p| check_profile(p).ok())
        .filter(|c| names.insert(c.name.clone()))
        .collect()
}

/// The cheats setting of each Claude model this version knows.
pub(super) fn known_cheats(raw: Option<&Value>) -> IndexMap<String, bool> {
    let known = |k: &str| {
        k.strip_prefix("claude-")
            .is_some_and(|m| MODEL_KEYS.contains(&m))
    };
    raw.and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter(|(k, _)| known(k))
        .filter_map(|(k, v)| Some((k.clone(), v.as_bool()?)))
        .collect()
}

/// The effort levels saved by profile name.
pub(super) fn known_effort(raw: Option<&Value>) -> IndexMap<String, String> {
    raw.and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
        .filter(|(_, v)| crate::effort::is_level(v))
        .collect()
}

/// Once, for a file from before the effort was each model's (0.2.80): the general one goes to the models it applied to until
/// now and that have none of their own, so nobody's engineer plays differently: Claude's, Claude Code's and Codex's, the
/// saved ones and those an engineer's own choice names without their ever having been saved.
fn carry_effort(config: &mut Config, options: &ConfigOptions) {
    let general = config.manner.effort.clone();
    let mut by_name = config.profile_effort.take().unwrap_or_default();
    for model in MODEL_KEYS {
        by_name
            .entry(format!("claude-{model}"))
            .or_insert_with(|| general.clone());
    }
    let of_cli = [CliKind::ClaudeCode, CliKind::Codex];
    for p in config.cli_profiles.iter_mut().flatten() {
        if of_cli.contains(&p.backend) && p.level().is_none() {
            p.set_level(Some(&general));
        }
    }
    let conversations = options.dir(false).ok().map(|d| d.join("conversations"));
    let chosen = conversations.and_then(|d| std::fs::read_dir(d).ok());
    for file in chosen.into_iter().flatten().flatten() {
        let path = file.path();
        if path.extension().is_none_or(|e| e != "model") {
            continue;
        }
        let Ok(name) = std::fs::read_to_string(&path) else {
            continue;
        };
        let name = name.trim();
        let saved = config.cli_profiles.iter().flatten().any(|p| p.name == name);
        let takes = of_cli.iter().any(|k| {
            name.strip_prefix(k.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))
        });
        if takes && !saved {
            by_name
                .entry(name.to_string())
                .or_insert_with(|| general.clone());
        }
    }
    config.profile_effort = Some(by_name);
}

pub(super) fn normalize(p: &mut Parsed, options: &ConfigOptions) {
    let config = &mut p.config;
    if let Some(l) = config.local.take() {
        config.local = Some(l.with_defaults(local_defaults()));
    }
    if let Some(o) = config.openai.take() {
        config.openai = Some(o.with_defaults(openai_defaults()));
    }
    if !MODEL_KEYS.contains(&config.model.as_str()) {
        if !config.model.is_empty() {
            options.warn(&format!(
                "config.json has the Claude model {:?}, which this version of the app doesn't know: {DEFAULT_MODEL} stands in for it.",
                config.model
            ));
        }
        config.model = DEFAULT_MODEL.into();
    }
    if config.manner.effort.is_empty() {
        config.manner.effort = "medium".into();
    }
    if !config.manner.humor.is_some_and(|h| (0..4).contains(&h)) {
        config.manner.humor = Some(DEFAULT_HUMOR);
    }
    let cheats = known_cheats(p.raw.get("profileCheats"));
    config.profile_cheats = (!cheats.is_empty()).then_some(cheats);
    for problem in profile_problems(p.raw.get("profiles")) {
        options.warn(&format!("{problem}. It's left out until config.json is fixed; settings can't be saved until then."));
    }
    let profiles = valid_profiles(p.raw.get("profiles"));
    let names: Vec<String> = profiles.iter().map(|p| p.name.clone()).collect();
    config.profiles = (!profiles.is_empty()).then_some(profiles);
    for problem in cli_problems(p.raw.get("cliProfiles"), &names) {
        options.warn(&format!("{problem}. It's left out until config.json is fixed; settings can't be saved until then."));
    }
    let mut cli_names: HashSet<String> = names.into_iter().collect();
    let clis = valid_cli_profiles(p.raw.get("cliProfiles"), &mut cli_names);
    config.cli_profiles = (!clis.is_empty()).then_some(clis);
    let efforts = known_effort(p.raw.get("profileEffort"));
    config.profile_effort = (!efforts.is_empty()).then_some(efforts);
    if config.effort_per_model != Some(true) {
        carry_effort(config, options);
        config.effort_per_model = Some(true);
    }
    crate::connections::read(config, p.raw.get("connections"));
}

/// A credential's lookup result: its value, or why the settings expect one that couldn't be read.
#[derive(Debug, Default, Clone)]
pub struct Found {
    pub value: Option<Secret>,
    pub missing: Option<String>,
}

/// Where a start looks for a slot's key: settled by the settings, the address and the variable alone.
pub enum Place<'a> {
    /// Nowhere: there is no address for it, none is wanted, or it was removed.
    Nowhere,
    /// The variable is set, and nobody confirmed it for this address.
    Unconfirmed(String),
    /// The settings expect one that isn't there: why.
    Missing(String),
    /// The variable's value.
    Variable(Secret),
    /// The credential store (or its fallback file), for this address.
    Store(&'a Binding, String),
}

/// The half of `resolve_credential` that reads no store: a window can ask it as often as it draws, and an OS keyring that is
/// locked or doesn't answer is never asked.
pub fn key_place<'a>(config: &'a Config, slot: Slot, env: &Env) -> Place<'a> {
    let Some(endpoint) = endpoint_of(config, slot) else {
        return Place::Nowhere;
    };
    let variable = env.get(slot.env_var()).filter(|v| !v.is_empty());
    let variable = variable.map(Secret::from);
    let Some(binding) = config.credentials.as_ref().and_then(|c| c.get(&slot)) else {
        return match variable {
            None => Place::Nowhere,
            Some(v) if endpoint == default_endpoint(slot) => Place::Variable(v),
            Some(_) => Place::Unconfirmed(endpoint),
        };
    };
    if binding.source == Source::None {
        return Place::Nowhere;
    }
    if binding.endpoint != endpoint {
        return Place::Missing(format!(
            "it was set up for {}, and the address is now {}; give one for the new address {where_}",
            redact_url(&binding.endpoint),
            redact_url(&endpoint),
            where_ = crate::failure::Front::current().key_settings(slot)
        ));
    }
    if binding.source == Source::Env {
        return match variable {
            Some(v) => Place::Variable(v),
            None => Place::Missing(format!("{} isn't set", slot.env_var())),
        };
    }
    Place::Store(binding, endpoint)
}

pub(super) fn resolve_slot(
    creds: &Credentials,
    config: &Config,
    slot: Slot,
    options: &ConfigOptions,
) -> Found {
    let missing = |m: String| Found {
        value: None,
        missing: Some(m),
    };
    let (binding, endpoint) = match key_place(config, slot, &options.env()) {
        Place::Nowhere => return Found::default(),
        Place::Unconfirmed(endpoint) => {
            options.warn(&format!(
                "{} is set but isn't used for {} until you confirm it {where_}.",
                slot.env_var(),
                redact_url(&endpoint),
                where_ = crate::failure::Front::current().key_settings(slot)
            ));
            return Found::default();
        }
        Place::Missing(why) => return missing(why),
        Place::Variable(value) => {
            return Found {
                value: Some(value),
                missing: None,
            };
        }
        Place::Store(binding, endpoint) => (binding, endpoint),
    };
    let name = credential_name(&config.app_id, slot, &endpoint, binding.id.as_deref());
    let found = creds.resolve(
        &name,
        slot,
        binding.env_allowed == Some(true) || endpoint == default_endpoint(slot),
    );
    let file = creds.file.display();
    if found.conflict {
        return missing(format!(
            "the credential store and {file} hold different ones; choose one {where_}",
            where_ = crate::failure::Front::current().key_settings(slot)
        ));
    }
    let Some(value) = found.value.clone() else {
        return missing(found.store_error.or(found.file_error).unwrap_or_else(|| {
            format!("not in the credential store, {} or {file}", slot.env_var())
        }));
    };
    if found.from == Some(Src::File) {
        // Same name, same value: safe to write even if an earlier attempt half-landed.
        if !options.read_only
            && found.store_error.is_none()
            && matches!(creds.put(&name, value.expose()), PutResult::Stored { .. })
        {
            let _ = creds.drop_file(&name);
            return Found {
                value: Some(value),
                missing: None,
            };
        }
        options.warn(&format!(
            "The {} is read from {file} (not encrypted): the OS credential store isn't available.",
            slot.label()
        ));
    }
    Found {
        value: Some(value),
        missing: None,
    }
}

/// Reads one more credential when it's needed (an inactive backend, at a switch or in setup).
pub fn resolve_credential(config: &Config, slot: Slot, options: &ConfigOptions) -> Found {
    match options.credentials() {
        Ok(creds) => resolve_slot(&creds, config, slot, options),
        Err(e) => Found {
            value: None,
            missing: Some(e),
        },
    }
}

/// Makes sure the active backend's key and the RCON password are there before the app starts. Errors when one the
/// settings expect can't be read, or a required one is missing.
pub fn ensure_usable(config: &mut Config, options: &ConfigOptions) -> Result<(), ConfigError> {
    let creds = options.credentials().map_err(ConfigError::Invalid)?;
    for slot in wanted_slots(config) {
        if secret_of(config, slot).is_some() {
            continue;
        }
        let found = resolve_slot(&creds, config, slot, options);
        if let Some(m) = found.missing {
            return Err(ConfigError::credential(slot, &m));
        }
        if let Some(v) = found.value {
            set_secret(config, slot, Some(v));
        } else if slot == Slot::Anthropic || slot == Slot::Rcon {
            return Err(ConfigError::credential(slot, "none was given"));
        }
    }
    Ok(())
}

/// The saved coding CLI profiles that hold up, a name used once only (and not one of `taken`).
pub(super) fn valid_cli_profiles(
    raw: Option<&Value>,
    taken: &mut HashSet<String>,
) -> Vec<CliProfile> {
    let saved = raw.and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    saved
        .iter()
        .filter_map(|v| check_cli_profile(v).ok())
        .filter(|c| taken.insert(c.name.clone()))
        .collect()
}
