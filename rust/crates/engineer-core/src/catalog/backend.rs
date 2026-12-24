//! A profile made into the backend that runs, and made active.
use super::*;

// ---------------------------------------------------------------------------------------------------------------------
// Keys, backends, activation

pub(super) fn binding_of(config: &Config, p: &StoredProfile) -> Option<Binding> {
    if Some(trim_url(&p.url)) == endpoint_of(config, p.backend.slot()) {
        config
            .credentials
            .as_ref()
            .and_then(|c| c.get(&p.backend.slot()))
            .cloned()
    } else {
        p.credential.clone()
    }
}

/// The settings with `p` as its backend's block and binding: what the credentials module resolves a key from.
pub(super) fn as_active(config: &Config, p: &StoredProfile, api_key: Option<&str>) -> Config {
    let block = p.block(api_key);
    let mut next = config.clone();
    let mut credentials = next.credentials.take().unwrap_or_default();
    match binding_of(config, p) {
        Some(b) => {
            credentials.insert(p.backend.slot(), b);
        }
        None => {
            credentials.shift_remove(&p.backend.slot());
        }
    }
    next.credentials = Some(credentials);
    next.provider = Some(p.backend.as_str().into());
    match p.backend {
        Backend::Local => next.local = Some(block),
        Backend::Openai => next.openai = Some(block),
    }
    next
}

/// Whether `url` is the server of the local model the config describes.
pub(super) fn same_server(config: &Config, url: &str) -> bool {
    endpoint_of(config, Slot::Local).is_some_and(|e| server_identity(&e) == server_identity(url))
}

/// Whether the local model's key may go to `url`: its own address as written (a trailing `/v1` doesn't matter), never
/// another name of the same machine.
pub(super) fn key_address(config: &Config, url: &str) -> bool {
    let same = |a: &str| trim_url(a).trim_end_matches("/v1").to_string();
    endpoint_of(config, Slot::Local).is_some_and(|e| same(&e) == same(url))
}

/// A server block's key stays with the address it was read for.
pub(super) fn keep_key(next: &mut Option<LocalModel>, held: &Option<LocalModel>) {
    if let (Some(n), Some(h)) = (next.as_mut(), held.as_ref())
        && n.url == h.url
    {
        n.api_key = h.api_key.clone();
    }
}

/// What taking the saved settings changed: the active profile's name now, the names of the profiles whose settings differ, and the
/// humor and effort as they are now.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedChange {
    pub active: String,
    pub changed: Vec<String>,
    pub manner: Manner,
}

/// The context and reply size of the local model `model` (its id on the server) at `url`, only when the config states
/// that model's context: another model on the same server may have another context.
pub(super) fn local_limits(config: &Config, url: &str, model: &str) -> Option<(i64, i64)> {
    let local = config
        .local
        .as_ref()
        .filter(|l| same_server(config, url) && l.model.as_deref() == Some(model))?;
    let context = local.context.filter(|c| *c > 0)?;
    Some((
        context,
        crate::agent::local_output_tokens(context, local.think != Some(false)),
    ))
}

/// The slot whose credential a profile is called with, when it takes one (a coding CLI only through the local model's own server).
pub(super) fn key_slot(config: &Config, p: &Profile) -> Option<Slot> {
    match p {
        Profile::Claude { .. } => Some(Slot::Anthropic),
        Profile::Stored { profile, .. } => Some(profile.backend.slot()),
        Profile::Cli { profile, .. } => profile
            .opencode_local
            .as_ref()
            .filter(|l| profile.backend == CliKind::OpenCode && key_address(config, &l.url))
            .map(|_| Slot::Local),
    }
}

/// A profile's key: the one in memory when it's the active one's, else read now from the credentials module under its
/// endpoint's binding. Errors when the settings expect one that can't be read, or Claude has none. `None`: no key.
pub fn profile_key(
    config: &Config,
    p: &Profile,
    options: &ConfigOptions,
) -> Result<Option<String>, ConfigError> {
    match p {
        // A coding CLI is on its own login (or none); only OpenCode through a local server may need that server's key,
        // read from the credential store when it's the same address the local model's key is bound to.
        Profile::Cli { profile, .. } => {
            let Some(local) = profile
                .opencode_local
                .as_ref()
                .filter(|_| profile.backend == CliKind::OpenCode)
            else {
                return Ok(None);
            };
            if !key_address(config, &local.url) {
                return Ok(None);
            }
            if let Some(k) = secret_of(config, Slot::Local) {
                return Ok(Some(k.expose().to_string()));
            }
            let found = resolve_credential(config, Slot::Local, options);
            match found.missing {
                Some(m) => Err(ConfigError::credential(Slot::Local, &m)),
                None => Ok(found.value.map(|v| v.expose().to_string())),
            }
        }
        Profile::Claude { .. } => {
            let key = match secret_of(config, Slot::Anthropic) {
                Some(k) => Some(k),
                None => resolve_credential(config, Slot::Anthropic, options).value,
            };
            key.map(|k| Some(k.expose().to_string()))
                .ok_or_else(|| ConfigError::credential(Slot::Anthropic, "none was given"))
        }
        Profile::Stored { profile, .. } => {
            let slot = profile.backend.slot();
            if endpoint_of(config, slot).as_deref() == Some(trim_url(&profile.url).as_str())
                && let Some(k) = secret_of(config, slot)
            {
                return Ok(Some(k.expose().to_string()));
            }
            let found = resolve_credential(&as_active(config, profile, None), slot, options);
            match found.missing {
                Some(m) => Err(ConfigError::credential(slot, &m)),
                None => Ok(found.value.map(|v| v.expose().to_string())),
            }
        }
    }
}

/// For a coding CLI there's no Messages API: the agent never calls it.
pub(super) struct NoApi;

#[async_trait(?Send)]
impl MessagesApi for NoApi {
    async fn create(
        &self,
        _request: &serde_json::Value,
        _signal: &crate::api::Signal,
    ) -> Result<serde_json::Value, crate::api::ApiError> {
        Err(crate::api::ApiError::Other(
            "A coding CLI has no Messages API.".into(),
        ))
    }
}

/// The client and settings for a profile: Claude through Anthropic's API (the key only ever sent to api.anthropic.com),
/// a local server through its Messages API (a dummy key when it needs none), an OpenAI-compatible server through the
/// Chat Completions translation.
pub fn create_backend(p: &Profile, key: Option<&str>, base: &Config) -> Result<Ready, String> {
    create_backend_in(p, key, base, None)
}

/// `create_backend`, looking for coding CLIs on `path` (default: the process's PATH).
pub fn create_backend_in(
    p: &Profile,
    key: Option<&str>,
    base: &Config,
    path: Option<&str>,
) -> Result<Ready, String> {
    build_backend(p, key, base, find_cli(p, path)?)
}

/// A coding CLI found and accepted, and the model it is to run.
pub(super) struct FoundCli {
    program: crate::cli::resolve::Resolved,
    model: Option<String>,
    note: Option<String>,
}

/// The program of a coding CLI's profile (None for the others). It runs the program, so it may take a minute.
pub(super) fn find_cli(p: &Profile, path: Option<&str>) -> Result<Option<FoundCli>, String> {
    let Profile::Cli { profile, .. } = p else {
        return Ok(None);
    };
    // Fail closed: the program (by its absolute path), a version the lock-down was tested with, no administrator
    // policy unless the owner allowed it, and for OpenCode a model (provider/model).
    let found = crate::cli::resolve::resolve_cli(
        profile.backend,
        &crate::cli::resolve::ResolveOptions {
            allow_managed_policy: profile.allow_managed_policy.unwrap_or(false),
            path: path.map(String::from),
            ..Default::default()
        },
    )?;
    if profile.backend == CliKind::OpenCode && profile.model.is_none() {
        return Err("OpenCode needs a model, as provider/model (opencode models lists them): add \"model\" to its profile in config.json.".into());
    }
    // A model that isn't provider/model (a display name typed in setup, an older config) is resolved against what OpenCode
    // lists, or refused: it is never handed to OpenCode as it is.
    let mut note = None;
    let model = match (&profile.backend, &profile.model) {
        (CliKind::OpenCode, Some(m)) if !crate::opencode_model::is_exact(m) => {
            let id = crate::opencode_model::resolve(
                m,
                &crate::cli::resolve::opencode_listed(std::path::Path::new(&found.path)),
            )?;
            note = Some(format!(
                "OpenCode's model \"{m}\" is now {id} (OpenCode takes provider/model); write it so in config.json or choose it again in setup."
            ));
            Some(id)
        }
        (_, m) => m.clone(),
    };
    Ok(Some(FoundCli {
        program: found,
        model,
        note,
    }))
}

/// The backend of a profile whose key and program (a coding CLI's) were looked up.
pub(super) fn build_backend(
    p: &Profile,
    key: Option<&str>,
    base: &Config,
    cli: Option<FoundCli>,
) -> Result<Ready, String> {
    let shared = |settings: AgentConfig, api: Rc<dyn MessagesApi>| Ready {
        name: p.name().into(),
        label: p.label().into(),
        family: format_of(settings.provider.as_deref()),
        api,
        settings,
        cli: None,
        notice: None,
        key: key.map(String::from),
    };
    match p {
        Profile::Cli { profile, .. } => {
            let FoundCli {
                program: found,
                model,
                note,
            } = cli.ok_or("The coding CLI wasn't looked for")?;
            let driver = crate::cli::driver::CliDriver::new(
                profile.backend,
                crate::cli::driver::CliOptions {
                    model: model.clone(),
                    command: Some(found.path.clone()),
                    effort: profile.effort.clone(),
                    local: profile.opencode_local.as_ref().map(|l| {
                        crate::cli::backends::LocalServer {
                            url: l.url.clone(),
                            key: key.map(Secret::from),
                            limits: model
                                .as_deref()
                                .and_then(|m| m.strip_prefix("local/"))
                                .and_then(|m| local_limits(base, &l.url, m)),
                        }
                    }),
                    // The owner's saved OpenCode API keys are lent to the app's own OpenCode (a local server needs none).
                    owner_opencode_db: (profile.backend == CliKind::OpenCode
                        && profile.opencode_local.is_none())
                    .then(|| crate::cli::owner_keys::owner_db(&crate::cli::backends::process_env()))
                    .flatten(),
                    ..Default::default()
                },
            );
            let settings = AgentConfig {
                provider: Some("cli".into()),
                model: base.model.clone(),
                manner: base.manner.clone(),
                cheats: profile.cheats.filter(|c| *c),
                ..Default::default()
            };
            let mut ready = shared(settings, Rc::new(NoApi));
            ready.cli = Some(Rc::new(driver));
            let mut notes = found.warnings.clone();
            notes.extend(note);
            ready.notice = (!notes.is_empty()).then(|| notes.join(" "));
            Ok(ready)
        }
        Profile::Claude { model, cheats, .. } => {
            let key = key.ok_or("The Anthropic API key isn't available")?;
            // Pinned: the key is only ever sent to Anthropic, whatever ANTHROPIC_BASE_URL says.
            let api: Rc<dyn MessagesApi> = Rc::new(AnthropicApi {
                base_url: ANTHROPIC_ENDPOINT.into(),
                api_key: key.into(),
                retry: Default::default(),
                timeout: crate::http::IDLE_LIMIT,
            });
            let settings = AgentConfig {
                provider: Some("anthropic".into()),
                model: model.clone(),
                manner: base.manner.clone(),
                cheats: cheats.filter(|c| *c),
                ..Default::default()
            };
            Ok(shared(settings, api))
        }
        Profile::Stored { profile, .. } => {
            let block = profile.block(key);
            let url = block.url.clone().unwrap();
            let (api, local, openai): (
                Rc<dyn MessagesApi>,
                Option<LocalModel>,
                Option<LocalModel>,
            ) = match profile.backend {
                Backend::Openai => (
                    Rc::new(OpenAiApi::new(&url, key, profile.effort.as_deref())),
                    None,
                    Some(block),
                ),
                Backend::Local => {
                    let api: Rc<dyn MessagesApi> = match profile.local_api {
                        LocalApi::Messages => Rc::new(AnthropicApi::local(&url, key)),
                        LocalApi::ChatCompletions => Rc::new(OpenAiApi::local(&url, key)),
                    };
                    (api, Some(block), None)
                }
            };
            let settings = AgentConfig {
                provider: Some(profile.backend.as_str().into()),
                model: base.model.clone(),
                manner: base.manner.clone(),
                local,
                openai,
                cheats: None,
            };
            Ok(shared(settings, api))
        }
    }
}

/// Makes `p` the active profile in `config` (in memory): its backend's block and binding become the ones in use, and the
/// block it replaces stays a profile with its own binding.
pub fn activate(config: &mut Config, p: &Profile, key: Option<&str>) {
    config.active_profile = Some(p.name().into());
    match p {
        // A coding CLI is only named: the API settings stay as they were, for switching back.
        Profile::Cli { profile, .. } => {
            let saved = config.cli_profiles.get_or_insert_with(Vec::new);
            if !saved.iter().any(|s| s.name == profile.name) {
                saved.push(profile.clone());
            }
        }
        Profile::Claude { model, .. } => {
            config.provider = Some("anthropic".into());
            config.model = model.clone();
            if let Some(k) = key {
                config.api_key = k.into();
            }
        }
        Profile::Stored { profile: p, .. } => {
            materialize(config);
            let slot = p.backend.slot();
            // Every profile on the endpoint in use keeps that endpoint's binding as its own.
            let current = endpoint_of(config, slot);
            let binding = config
                .credentials
                .as_ref()
                .and_then(|c| c.get(&slot))
                .cloned();
            for s in config.profiles.iter_mut().flatten() {
                if s.backend == p.backend
                    && Some(trim_url(&s.url)) == current
                    && binding
                        .as_ref()
                        .is_some_and(|b| Some(&b.endpoint) == current.as_ref())
                {
                    s.credential = binding.clone();
                }
            }
            let stored = config.profiles.get_or_insert_with(Vec::new);
            let target = match stored.iter().find(|s| s.name == p.name) {
                Some(t) => t.clone(),
                None => {
                    stored.push(p.clone());
                    p.clone()
                }
            };
            let next = as_active(config, &target, key);
            config.provider = Some(p.backend.as_str().into());
            match p.backend {
                Backend::Local => config.local = next.local,
                Backend::Openai => config.openai = next.openai,
            }
            config.credentials = next.credentials.filter(|c| !c.is_empty());
            attach(config);
        }
    }
}
