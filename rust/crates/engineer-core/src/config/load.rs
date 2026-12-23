//! Loading, and moving an older version's keys out of the file.
use super::*;

/// config.json's contents: everything but the credentials, except `plain` (ones not stored anywhere else yet).
pub(super) fn sanitized(config: &Config, plain: &HashMap<Slot, Secret>) -> Result<Value, String> {
    let mut copy = config.clone();
    for slot in SLOTS {
        set_secret(&mut copy, slot, plain.get(&slot).cloned());
    }
    if let Some(p) = &copy.profiles {
        let problems = profile_problems(typed_to_value(&Some(p.clone())).as_ref());
        if !problems.is_empty() {
            return Err(problems.join("; "));
        }
    }
    if let Some(c) = &copy.cli_profiles {
        let others: Vec<String> = copy
            .profiles
            .iter()
            .flatten()
            .map(|p| p.name.clone())
            .collect();
        let problems = cli_problems(typed_to_value(&Some(c.clone())).as_ref(), &others);
        if !problems.is_empty() {
            return Err(problems.join("; "));
        }
    }
    if copy.profiles.as_ref().is_some_and(Vec::is_empty) {
        copy.profiles = None;
    }
    if copy.cli_profiles.as_ref().is_some_and(Vec::is_empty) {
        copy.cli_profiles = None;
    }
    let mut value = serde_json::to_value(&copy).map_err(|e| e.to_string())?;
    let obj = value.as_object_mut().unwrap();
    if !plain.contains_key(&Slot::Anthropic) {
        obj.remove("apiKey");
    }
    if !plain.contains_key(&Slot::Rcon)
        && let Some(r) = obj.get_mut("rcon").and_then(Value::as_object_mut)
    {
        r.remove("password");
    }
    Ok(value)
}

pub(super) fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap()
}

/// Moves credentials an older config.json holds in plaintext: every one of them put in the OS store under a fresh
/// generation and read back, else (not on Windows) the private credentials.json; then config.json rewritten without
/// them, last. Anything that can't be mapped, a mismatch or a failed write removes what was written and leaves
/// config.json as it was; the next start tries again.
pub(super) fn migrate(
    creds: &Credentials,
    config: &mut Config,
    raw_profiles: Option<&Value>,
    raw_cli: Option<&Value>,
    options: &ConfigOptions,
) {
    let Ok(file) = options.config_file(true) else {
        return;
    };
    let legacy: Vec<Slot> = SLOTS
        .into_iter()
        .filter(|s| secret_of(config, *s).is_some())
        .collect();
    if legacy.is_empty() {
        return;
    }
    let mut written: Vec<String> = vec![];
    let keep = |why: &str, written: &[String]| {
        for name in written {
            creds.remove(name);
        }
        options.warn(&format!("{why} config.json was left as it was (its credentials still in it); this is tried again at the next start."));
    };
    let problems = profile_problems(raw_profiles);
    if !problems.is_empty() {
        return keep(
            &format!("config.json has {}.", problems.join("; ")),
            &written,
        );
    }
    let unmapped: Vec<&str> = legacy
        .iter()
        .filter(|s| endpoint_of(config, **s).is_none())
        .map(|s| s.label())
        .collect();
    if !unmapped.is_empty() {
        return keep(
            &format!(
                "The address the {} is for can't be read.",
                unmapped.join(" and ")
            ),
            &written,
        );
    }
    let mut bindings: IndexMap<Slot, Binding> = config.credentials.clone().unwrap_or_default();
    let windows = options.is_windows();
    for slot in legacy {
        let endpoint = endpoint_of(config, slot).unwrap();
        let value = secret_of(config, slot).unwrap();
        let id = new_generation();
        let name = credential_name(&config.app_id, slot, &endpoint, Some(&id));
        let put = creds.put(&name, value.expose());
        // Never undo a name this run didn't create (a write that failed may still have landed: undone too).
        if !matches!(
            put,
            PutResult::Stored { existed: true } | PutResult::Conflict
        ) {
            written.push(name.clone());
        }
        match &put {
            PutResult::Mismatch | PutResult::Conflict => {
                return keep(
                    &format!(
                        "The OS credential store gave back a different {} than it was given.",
                        slot.label()
                    ),
                    &written,
                );
            }
            PutResult::Unavailable(error) => {
                if windows {
                    return keep(
                        &format!("The OS credential store isn't available ({error})."),
                        &written,
                    );
                }
                match creds.put_file(&name, value.expose()) {
                    Ok(FilePut::Conflict) => {
                        return keep(
                            &format!(
                                "{} already has another value under the same name.",
                                creds.file.display()
                            ),
                            &written,
                        );
                    }
                    Ok(FilePut::Existed) => written.retain(|n| *n != name),
                    Ok(FilePut::Stored) => {}
                    Err(e) => {
                        return keep(
                            &format!(
                                "Couldn't keep the {} in {} ({e}).",
                                slot.label(),
                                creds.file.display()
                            ),
                            &written,
                        );
                    }
                }
                options.warn(&format!(
                    "The OS credential store isn't available ({error}): the {} moves from config.json to {} (only your user can read it; not encrypted). It moves to the store at a later start once that works.",
                    slot.label(),
                    creds.file.display()
                ));
            }
            PutResult::Stored { .. } => {}
        }
        let mut b = Binding::new(&endpoint, Source::Saved);
        b.id = Some(id);
        bindings.insert(slot, b);
    }
    // The problems `sanitized` raises (a coding CLI profile list that isn't valid) keep config.json as is.
    let names: Vec<String> = config
        .profiles
        .iter()
        .flatten()
        .map(|p| p.name.clone())
        .collect();
    let cli = cli_problems(raw_cli, &names);
    if !cli.is_empty() {
        return keep(
            &format!(
                "Couldn't rewrite config.json without its credentials ({}).",
                cli.join("; ")
            ),
            &written,
        );
    }
    let mut next = config.clone();
    next.credentials = Some(bindings.clone());
    let text = match sanitized(&next, &HashMap::new()) {
        Ok(v) => pretty(&v),
        Err(e) => {
            return keep(
                &format!("Couldn't rewrite config.json without its credentials ({e})."),
                &written,
            );
        }
    };
    if let Err(error) = write_private(&file, &text, &options.write) {
        if !error.renamed {
            return keep(
                &format!("Couldn't rewrite config.json without its credentials ({error})."),
                &written,
            );
        }
        options.warn(&format!("config.json was rewritten without its credentials, but it couldn't be confirmed on disk ({error})."));
    }
    config.credentials = Some(bindings);
}

/// Reads config.json and the credentials it needs now (the active backend's and RCON's, or `slots`), migrating an
/// older file's plaintext credentials first. `Ok(None)` when setup is needed; an error when a credential the settings
/// say exists can't be read (never treated as "no key").
pub fn load_config(options: &ConfigOptions) -> Result<Option<Config>, ConfigError> {
    let path = options
        .config_file(!options.read_only)
        .map_err(ConfigError::Invalid)?;
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Ok(None);
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return Ok(None);
    };
    let Some(mut parsed) = parse(value)? else {
        return Ok(None);
    };
    if parsed.config.app_id.is_empty() {
        return Ok(None);
    }
    // Which credentials are needed follows the active profile, a coding CLI's included (it needs no API key): so the valid
    // CLI profiles are known first.
    let wanted = options.slots.clone().unwrap_or_else(|| {
        let mut probe = parsed.config.clone();
        probe.cli_profiles = Some(
            parsed
                .raw_cli
                .as_ref()
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(|v| check_cli_profile(v).ok()).collect())
                .unwrap_or_default(),
        );
        wanted_slots(&probe)
    });
    if wanted.contains(&Slot::Rcon) && parsed.config.rcon.is_none() {
        return Ok(None);
    }
    let creds = options.credentials().map_err(ConfigError::Invalid)?;

    // Plaintext credentials an older version left: used as they are this time, moved out of the file.
    let mut values: HashMap<Slot, Option<Secret>> = HashMap::new();
    for slot in SLOTS {
        values.insert(slot, secret_of(&parsed.config, slot));
    }
    if !options.read_only {
        parsed.config.profiles = Some(valid_profiles(parsed.raw_profiles.as_ref()));
        let (rp, rc) = (parsed.raw_profiles.clone(), parsed.raw_cli.clone());
        parsed.config.cli_profiles = Some(
            rc.as_ref()
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(|v| check_cli_profile(v).ok()).collect())
                .unwrap_or_default(),
        );
        migrate(
            &creds,
            &mut parsed.config,
            rp.as_ref(),
            rc.as_ref(),
            options,
        );
    }

    let mut missing: HashMap<Slot, String> = HashMap::new();
    for &slot in &wanted {
        if values[&slot].is_some() {
            continue;
        }
        let found = resolve_slot(&creds, &parsed.config, slot, options);
        values.insert(slot, found.value);
        if let Some(m) = found.missing {
            missing.insert(slot, m);
        }
    }
    for slot in SLOTS {
        set_secret(&mut parsed.config, slot, values[&slot].clone());
    }
    normalize(&mut parsed, options);
    let config = parsed.config;

    if options.lenient {
        for slot in SLOTS {
            if let Some(m) = missing.get(&slot) {
                options.warn(&format!("Couldn't get the {} ({m}).", slot.label()));
            }
        }
        return Ok(Some(config));
    }
    let required = |slot: Slot| -> Result<bool, ConfigError> {
        if let Some(m) = missing.get(&slot) {
            return Err(ConfigError::credential(slot, m));
        }
        Ok(values[&slot].is_some())
    };
    if wanted.contains(&Slot::Rcon) && !required(Slot::Rcon)? {
        return Ok(None);
    }
    if cli_active(&config).is_some() {
        for &slot in &wanted {
            required(slot)?;
        }
        return Ok(Some(config));
    }
    let provider = active_slot(&config);
    let unusable = if provider == Slot::Anthropic {
        wanted.contains(&Slot::Anthropic) && !required(Slot::Anthropic)?
    } else {
        let block = if provider == Slot::Local {
            &config.local
        } else {
            &config.openai
        };
        !block
            .as_ref()
            .and_then(|b| b.model.as_ref())
            .is_some_and(|m| !m.is_empty())
    };
    if unusable {
        return Ok(None);
    }
    // A keyed endpoint is never quietly used without its key.
    for &slot in &wanted {
        required(slot)?;
    }
    Ok(Some(config))
}
