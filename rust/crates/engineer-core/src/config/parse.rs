//! `config.json` read into settings: defaults filled in and each key looked up.
use super::*;

// ---------------------------------------------------------------------------------------------------------------------
// Reading

/// config.json's text as the settings plus the raw profile lists (which `normalize` checks entry by entry).
pub(super) struct Parsed {
    pub(super) config: Config,
    pub(super) raw_profiles: Option<Value>,
    pub(super) raw_cli: Option<Value>,
    pub(super) raw_cheats: Option<Value>,
}

pub(super) fn parse(value: Value) -> Result<Option<Parsed>, ConfigError> {
    let Value::Object(mut map) = value else {
        return Ok(None);
    };
    let raw_profiles = map.remove("profiles");
    let raw_cli = map.remove("cliProfiles");
    let raw_cheats = map.remove("profileCheats");
    let config: Config = serde_json::from_value(Value::Object(map)).map_err(|e| {
        ConfigError::Invalid(format!(
            "config.json can't be read as settings ({e}); fix it by hand or move it away"
        ))
    })?;
    Ok(Some(Parsed {
        config,
        raw_profiles,
        raw_cli,
        raw_cheats,
    }))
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

pub(super) fn normalize(p: &mut Parsed, options: &ConfigOptions) {
    let config = &mut p.config;
    if let Some(l) = config.local.take() {
        config.local = Some(l.with_defaults(local_defaults()));
    }
    if let Some(o) = config.openai.take() {
        config.openai = Some(o.with_defaults(openai_defaults()));
    }
    if !MODEL_KEYS.contains(&config.model.as_str()) {
        config.model = DEFAULT_MODEL.into();
    }
    if config.effort.is_empty() {
        config.effort = "medium".into();
    }
    if !config.humor.is_some_and(|h| (0..4).contains(&h)) {
        config.humor = Some(DEFAULT_HUMOR);
    }
    if let Some(raw) = &p.raw_cheats {
        let known: Vec<String> = MODEL_KEYS.iter().map(|k| format!("claude-{k}")).collect();
        let clean: IndexMap<String, bool> = raw
            .as_object()
            .map(|o| {
                o.iter()
                    .filter(|(k, _)| known.contains(k))
                    .filter_map(|(k, v)| v.as_bool().map(|b| (k.clone(), b)))
                    .collect()
            })
            .unwrap_or_default();
        config.profile_cheats = (!clean.is_empty()).then_some(clean);
    }
    for problem in profile_problems(p.raw_profiles.as_ref()) {
        options.warn(&format!("{problem}. It's left out until config.json is fixed; settings can't be saved until then."));
    }
    let profiles = valid_profiles(p.raw_profiles.as_ref());
    let names: Vec<String> = profiles.iter().map(|p| p.name.clone()).collect();
    config.profiles = (!profiles.is_empty()).then_some(profiles);
    for problem in cli_problems(p.raw_cli.as_ref(), &names) {
        options.warn(&format!("{problem}. It's left out until config.json is fixed; settings can't be saved until then."));
    }
    let mut cli_names: HashSet<String> = names.into_iter().collect();
    let clis = valid_cli_profiles(p.raw_cli.as_ref(), &mut cli_names);
    config.cli_profiles = (!clis.is_empty()).then_some(clis);
}

/// A credential's lookup result: its value, or why the settings expect one that couldn't be read.
#[derive(Debug, Default, Clone)]
pub struct Found {
    pub value: Option<Secret>,
    pub missing: Option<String>,
}

pub(super) fn resolve_slot(
    creds: &Credentials,
    config: &Config,
    slot: Slot,
    options: &ConfigOptions,
) -> Found {
    let Some(endpoint) = endpoint_of(config, slot) else {
        return Found::default();
    };
    let binding = config.credentials.as_ref().and_then(|c| c.get(&slot));
    let Some(binding) = binding else {
        let env = creds.from_env(slot);
        if env.is_none() || endpoint == default_endpoint(slot) {
            return Found {
                value: env,
                missing: None,
            };
        }
        options.warn(&format!(
            "{} is set but isn't used for {} until you confirm it {where_}.",
            slot.env_var(),
            redact_url(&endpoint),
            where_ = crate::failure::Front::current().settings()
        ));
        return Found::default();
    };
    let missing = |m: String| Found {
        value: None,
        missing: Some(m),
    };
    if binding.source == Source::None {
        return Found::default();
    }
    if binding.endpoint != endpoint {
        return missing(format!(
            "it was set up for {}, and the address is now {}; give one for the new address {where_}",
            redact_url(&binding.endpoint),
            redact_url(&endpoint),
            where_ = crate::failure::Front::current().settings()
        ));
    }
    if binding.source == Source::Env {
        return match creds.from_env(slot) {
            Some(v) => Found {
                value: Some(v),
                missing: None,
            },
            None => missing(format!("{} isn't set", slot.env_var())),
        };
    }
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
            where_ = crate::failure::Front::current().settings()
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
