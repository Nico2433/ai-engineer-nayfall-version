//! Saving: the file and the keys, all or nothing.
use super::*;

// ---------------------------------------------------------------------------------------------------------------------
// Saving

/// What setup decided for a credential: a new value to save, the slot's variable only (never stored), or none.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Value(Secret),
    Env,
    Remove,
}

#[derive(Clone, Default)]
pub struct SaveOptions<'a> {
    pub config: ConfigOptions,
    /// The settings before this save: their credentials are removed only after the new ones are committed.
    pub previous: Option<Config>,
    /// Per slot; a slot not listed keeps its binding (and a plaintext credential not moved yet stays as it is).
    pub changes: HashMap<Slot, Change>,
    /// For tests: the generation ids new credentials get.
    pub generation: Option<Arc<dyn Fn() -> String>>,
    /// Asked when the OS store can't take a credential: keep it in the private credentials.json instead?
    pub allow_fallback: Option<Arc<dyn Fn(Slot) -> bool + 'a>>,
}

/// Saves the settings as one change: each new credential is written under a fresh generation and read back (the OS
/// store, else the fallback file by consent), then config.json switches to them, and only after that are the
/// replaced generations removed. Any failure before config.json is in place removes the new generations and returns
/// `ConfigError::Save`: the old settings and credentials are untouched.
pub fn save_config(config: &mut Config, options: &SaveOptions<'_>) -> Result<(), ConfigError> {
    let o = &options.config;
    let creds = o.credentials().map_err(ConfigError::Save)?;
    let file = o.config_file(true).map_err(ConfigError::Save)?;
    let previous = options.previous.as_ref();
    let mut bindings: IndexMap<Slot, Binding> = config.credentials.clone().unwrap_or_default();
    let mut staged: Vec<String> = vec![];
    let mut replaced: Vec<String> = vec![];
    let fail = |why: String, staged: &[String]| -> ConfigError {
        let problems: Vec<String> = staged.iter().filter_map(|n| creds.remove(n)).collect();
        ConfigError::Save(format!(
            "Settings not saved: {why}. The old settings and credentials are unchanged.{}",
            if problems.is_empty() {
                String::new()
            } else {
                format!(
                    " An unused copy of a new credential may be left in the credential store ({}).",
                    problems.join("; ")
                )
            }
        ))
    };

    // Plaintext credentials still in config.json and not changed now: not stored anywhere else, so they stay.
    let mut plain: HashMap<Slot, Secret> = HashMap::new();
    let mut on_disk: Option<Parsed> = None;
    match std::fs::read_to_string(&file) {
        Ok(text) => match serde_json::from_str::<Value>(&text) {
            Err(_) => {
                return Err(fail(
                    "the current config.json can't be read (it isn't valid JSON)".into(),
                    &staged,
                ));
            }
            Ok(v) => match parse(v) {
                Ok(Some(p)) => on_disk = Some(p),
                _ => {
                    return Err(fail(
                        "the current config.json isn't a settings file".into(),
                        &staged,
                    ));
                }
            },
        },
        // Only a missing file is "no settings yet": anything else could hide credentials this save would lose.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => {
            return Err(fail(
                format!("the current config.json can't be read ({:?})", e.kind()),
                &staged,
            ));
        }
    }
    // Never drop a profile silently: one config.json has that can't be used stays until it's fixed by hand, and the
    // new settings' own must all be valid.
    let disk_profiles = on_disk.as_ref().and_then(|d| d.raw_profiles.clone());
    let kept = profile_problems(disk_profiles.as_ref());
    if !kept.is_empty() {
        return Err(fail(
            format!(
                "config.json has {}; fix or remove it by hand first, so it isn't lost",
                kept.join("; ")
            ),
            &staged,
        ));
    }
    let own = profile_problems(typed_to_value(&config.profiles).as_ref());
    if !own.is_empty() {
        return Err(fail(own.join("; "), &staged));
    }
    let disk_cli = on_disk.as_ref().and_then(|d| d.raw_cli.clone());
    let kept_cli = cli_problems(disk_cli.as_ref(), &[]);
    if !kept_cli.is_empty() {
        return Err(fail(
            format!(
                "config.json has {}; fix or remove it by hand first, so it isn't lost",
                kept_cli.join("; ")
            ),
            &staged,
        ));
    }
    let own_names: Vec<String> = config
        .profiles
        .iter()
        .flatten()
        .map(|p| p.name.clone())
        .collect();
    let own_cli = cli_problems(typed_to_value(&config.cli_profiles).as_ref(), &own_names);
    if !own_cli.is_empty() {
        return Err(fail(own_cli.join("; "), &staged));
    }
    // A key still only in config.json (its move to the credential store failed) is lost if its block moves to another
    // address: refused until it has been moved, so switching models or setup never drops it.
    if let Some(d) = &on_disk {
        for slot in [Slot::Local, Slot::Openai] {
            let old = endpoint_of(&d.config, slot);
            if secret_of(&d.config, slot).is_some() && old != endpoint_of(config, slot) {
                return Err(fail(
                    format!(
                        "the {} for {} is still only in config.json (it couldn't be moved to the credential store yet), and this would drop it; start the app once with the credential store available so it's moved, then try again",
                        slot.label(),
                        redact_url(old.as_deref().unwrap_or("?"))
                    ),
                    &staged,
                ));
            }
        }
        for slot in SLOTS {
            if let Some(v) = secret_of(&d.config, slot)
                && !options.changes.contains_key(&slot)
                && endpoint_of(&d.config, slot) == endpoint_of(config, slot)
            {
                plain.insert(slot, v);
            }
        }
    }

    for slot in SLOTS {
        let Some(change) = options.changes.get(&slot) else {
            continue;
        };
        let endpoint = endpoint_of(config, slot);
        let old = previous
            .and_then(|p| p.credentials.as_ref())
            .and_then(|c| c.get(&slot))
            .cloned();
        if let (Some(old), Some(prev)) = (&old, previous)
            && old.source == Source::Saved
            && !prev.app_id.is_empty()
        {
            replaced.push(credential_name(
                &prev.app_id,
                slot,
                &old.endpoint,
                old.id.as_deref(),
            ));
        }
        let Some(endpoint) = endpoint else {
            if matches!(change, Change::Value(_)) {
                return Err(fail(
                    format!("the address the {} is for can't be read", slot.label()),
                    &staged,
                ));
            }
            bindings.shift_remove(&slot);
            continue;
        };
        let value = match change {
            Change::Remove => {
                bindings.insert(slot, Binding::new(&endpoint, Source::None));
                continue;
            }
            Change::Env => {
                bindings.insert(slot, Binding::new(&endpoint, Source::Env));
                continue;
            }
            Change::Value(v) => v,
        };
        let id = options
            .generation
            .as_ref()
            .map(|g| g())
            .unwrap_or_else(new_generation);
        let name = credential_name(&config.app_id, slot, &endpoint, Some(&id));
        let put = creds.put(&name, value.expose());
        // Removed again on failure (a write that timed out may have landed), unless the name was there before this save.
        if !matches!(
            put,
            PutResult::Stored { existed: true } | PutResult::Conflict
        ) {
            staged.push(name.clone());
        }
        match &put {
            PutResult::Conflict => {
                return Err(fail(
                    format!(
                        "the credential store already has another value under the new {}'s name",
                        slot.label()
                    ),
                    &staged,
                ));
            }
            PutResult::Mismatch => {
                return Err(fail(
                    format!(
                        "the OS credential store gave back a different {} than it was given",
                        slot.label()
                    ),
                    &staged,
                ));
            }
            PutResult::Unavailable(error) => {
                if !options.allow_fallback.as_ref().is_some_and(|f| f(slot)) {
                    return Err(fail(
                        format!(
                            "the OS credential store couldn't take the {} ({error}); set {} instead, or allow the private file",
                            slot.label(),
                            slot.env_var()
                        ),
                        &staged,
                    ));
                }
                match creds.put_file(&name, value.expose()) {
                    Ok(FilePut::Conflict) => {
                        return Err(fail(
                            format!(
                                "{} already has another value under the same name",
                                creds.file.display()
                            ),
                            &staged,
                        ));
                    }
                    Ok(FilePut::Existed) => staged.retain(|n| *n != name),
                    Ok(FilePut::Stored) => {}
                    Err(e) => {
                        return Err(fail(
                            format!(
                                "the {} couldn't be written to {} ({e})",
                                slot.label(),
                                creds.file.display()
                            ),
                            &staged,
                        ));
                    }
                }
                o.warn(&format!(
                    "The OS credential store couldn't take the {} ({error}): saved in {} {}",
                    slot.label(),
                    creds.file.display(),
                    if o.is_windows() {
                        "(not encrypted, and not limited to your user on Windows)."
                    } else {
                        "(only your user can read it; not encrypted)."
                    }
                ));
            }
            PutResult::Stored { .. } => {}
        }
        // The variable may stand in only where the owner allowed it: the default endpoint, or this endpoint's earlier
        // confirmation (never one given for another address).
        let allowed = endpoint == default_endpoint(slot)
            || old.as_ref().is_some_and(|b| {
                b.endpoint == endpoint && (b.source == Source::Env || b.env_allowed == Some(true))
            });
        let mut b = Binding::new(&endpoint, Source::Saved);
        b.id = Some(id);
        if allowed {
            b.env_allowed = Some(true);
        }
        bindings.insert(slot, b);
    }

    let mut next = config.clone();
    next.credentials = (!bindings.is_empty()).then(|| bindings.clone());
    let text = match sanitized(&next, &plain) {
        Ok(v) => pretty(&v),
        Err(e) => {
            return Err(fail(
                format!("config.json couldn't be written ({e})"),
                &staged,
            ));
        }
    };
    if let Err(error) = write_private(&file, &text, &o.write) {
        if !error.renamed {
            return Err(fail(
                format!("config.json couldn't be written ({error})"),
                &staged,
            ));
        }
        // In place but maybe not durable: keep the old generations too, so either file finds its credentials.
        config.credentials = next.credentials;
        o.warn(&format!("Settings saved, but config.json couldn't be confirmed on disk ({error}); the previous credentials are kept too."));
        return Ok(());
    }
    config.credentials = next.credentials.clone();

    // Committed: now the replaced generations can go (never one the new settings or a kept profile still use).
    let mut in_use: HashSet<String> = SLOTS
        .iter()
        .filter_map(|slot| {
            let b = next.credentials.as_ref()?.get(slot)?;
            (b.source == Source::Saved)
                .then(|| credential_name(&config.app_id, *slot, &b.endpoint, b.id.as_deref()))
        })
        .collect();
    for p in next.profiles.iter().flatten() {
        if let Some(b) = p.credential.as_ref().filter(|b| b.source == Source::Saved) {
            in_use.insert(credential_name(
                &config.app_id,
                p.backend.slot(),
                &b.endpoint,
                b.id.as_deref(),
            ));
        }
    }
    for name in replaced {
        if in_use.contains(&name) {
            continue;
        }
        if let Some(problem) = creds.remove(&name) {
            o.warn(&format!("Couldn't remove an old credential ({problem})."));
        }
    }
    Ok(())
}

pub fn config_path(options: &ConfigOptions) -> Result<PathBuf, String> {
    options.config_file(false)
}

/// The settings file's path for a message: the path, or why it can't be worked out.
pub fn config_path_text(options: &ConfigOptions) -> String {
    match config_path(options) {
        Ok(p) => p.display().to_string(),
        Err(e) => e,
    }
}
