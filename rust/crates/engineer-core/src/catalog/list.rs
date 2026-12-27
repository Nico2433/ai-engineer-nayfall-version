//! The models the owner can choose, saved and detected, and picking one by words.
use super::*;
pub use crate::opencode_model::opencode_free;

/// A profile the owner can run: a Claude model, a stored local/OpenAI-compatible model, or a coding CLI.
#[derive(Clone, Debug, PartialEq)]
pub enum Profile {
    Claude {
        name: String,
        label: String,
        model: String,
        cheats: Option<bool>,
        /// Its own effort level (`Config::profile_effort`).
        effort: Option<String>,
    },
    Stored {
        profile: StoredProfile,
        label: String,
    },
    Cli {
        profile: CliProfile,
        label: String,
    },
}

impl Profile {
    pub fn name(&self) -> &str {
        match self {
            Profile::Claude { name, .. } => name,
            Profile::Stored { profile, .. } => &profile.name,
            Profile::Cli { profile, .. } => &profile.name,
        }
    }
    /// What the profile is, apart from its name: provider, address and model (a coding CLI: program, model and local server).
    pub fn identity(&self) -> String {
        match self {
            Profile::Claude { model, .. } => format!("claude|{model}"),
            Profile::Stored { profile, .. } => format!(
                "stored|{}|{}|{}",
                profile.backend.as_str(),
                trim_url(&profile.url),
                profile.model
            ),
            Profile::Cli { profile, .. } => format!(
                "cli|{}|{}|{}",
                profile.backend.as_str(),
                profile.model.as_deref().unwrap_or(""),
                profile
                    .opencode_local
                    .as_ref()
                    .map(|l| l.url.as_str())
                    .unwrap_or("")
            ),
        }
    }

    pub(super) fn renamed(mut self, name: String) -> Profile {
        match &mut self {
            Profile::Claude { name: n, .. } => *n = name,
            Profile::Stored { profile, .. } => profile.name = name,
            Profile::Cli { profile, .. } => profile.name = name,
        }
        self
    }

    pub fn label(&self) -> &str {
        match self {
            Profile::Claude { label, .. }
            | Profile::Stored { label, .. }
            | Profile::Cli { label, .. } => label,
        }
    }
}

pub(super) fn claude_keyed(config: &Config, env: &Env) -> bool {
    if secret_of(config, Slot::Anthropic).is_some() {
        return true;
    }
    if let Some(b) = config
        .credentials
        .as_ref()
        .and_then(|c| c.get(&Slot::Anthropic))
    {
        return b.source != Source::None && b.endpoint == ANTHROPIC_ENDPOINT;
    }
    env.get(Slot::Anthropic.env_var())
        .is_some_and(|v| !v.is_empty())
}

/// Every profile, in a stable order: the Claude models (only with a Claude key, or the active one), then the stored and
/// in-use local and OpenAI-compatible models, then the coding CLIs. Doesn't change `config` and reads no key.
pub fn list_profiles(config: &Config, env: &Env) -> Vec<Profile> {
    let mut copy = config.clone();
    materialize(&mut copy);
    let mut out: Vec<Profile> = MODEL_INFO
        .iter()
        .filter(|m| claude_keyed(config, env) || (is_claude(config) && config.model == m.key))
        .map(|m| {
            let name = claude_name(m.key);
            let label = m.label.split(" (").next().unwrap_or(m.label).to_string();
            Profile::Claude {
                effort: config
                    .profile_effort
                    .as_ref()
                    .and_then(|e| e.get(&name))
                    .cloned(),
                cheats: config
                    .profile_cheats
                    .as_ref()
                    .and_then(|c| c.get(&name))
                    .copied(),
                name,
                label,
                model: m.key.into(),
            }
        })
        .collect();
    out.extend(copy.profiles.iter().flatten().map(|p| Profile::Stored {
        label: label_of(p.backend, &p.model),
        profile: p.clone(),
    }));
    out.extend(config.cli_profiles.iter().flatten().map(|p| Profile::Cli {
        label: crate::profiles::cli_label(p),
        profile: p.clone(),
    }));
    out
}

/// What the owner sees of a model: its profile, its provider and its own name.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub profile: Profile,
    pub provider: String,
    pub provider_label: String,
    /// The short id typed after the provider (`/ai model codex gpt-5`).
    pub model: String,
    pub model_label: String,
    pub saved: bool,
}

/// The id a name is judged by: the model's own id, or when it is an address or a token (kept app-side) its opaque key, which is
/// already a hash of it and so already exact.
pub(super) fn id_for_name(id: &str) -> String {
    let safe = safe_model(id);
    if safe.raw { safe.key } else { id.to_string() }
}

pub(super) fn free_quota_label(label: String, kind: CliKind, id: &str) -> String {
    if kind == CliKind::OpenCode && opencode_free(id) {
        format!("{label} (free quota)")
    } else {
        label
    }
}

pub(super) fn shown_model(id: &str) -> String {
    if token_like(id) {
        safe_model(id).label
    } else {
        model_alias(id)
    }
}

/// The saved models only (nothing detected).
pub fn choices(config: &Config, env: &Env) -> Vec<Choice> {
    choices_found(config, env, &Detection::default())
}

/// Every model the owner can choose, grouped by provider: the saved profiles first (always, found or not), then the
/// detected ones not saved yet (named as saving them would name them, so choosing one makes exactly that profile).
/// Doesn't change `config` and reads no key.
pub fn choices_found(config: &Config, env: &Env, found: &Detection) -> Vec<Choice> {
    choices_with_legacy(config, env, found).0
}

/// `choices_found`, and for each detected profile that isn't saved the name the app before the identity-based names gave it
/// (`legacy`, its readable base) beside its current one: what a dropdown held before an update called it.
pub fn choices_with_legacy(
    config: &Config,
    env: &Env,
    found: &Detection,
) -> (Vec<Choice>, Vec<(String, String)>) {
    let mut legacy: Vec<(String, String)> = vec![];
    let mut seen: HashSet<String> = HashSet::new();
    let saved = list_profiles(config, env);
    let mut copy = config.clone();
    materialize(&mut copy);
    let stored: Vec<StoredProfile> = copy.profiles.clone().unwrap_or_default();
    // Servers in order of first appearance: local, local-2, openai…
    let mut servers: Vec<String> = vec![];
    let mut server_of = |backend: Backend, url: &str| {
        let key = endpoint_key(backend, url);
        if !servers.contains(&key) {
            servers.push(key.clone());
        }
        key
    };
    // (The server in use is the first of its kind: local, then local-2…)
    for backend in [Backend::Local, Backend::Openai] {
        let block = if backend == Backend::Local {
            config.local.as_ref()
        } else {
            config.openai.as_ref()
        };
        if let (Some(url), true) = (
            endpoint_of(config, backend.slot()),
            block.is_some_and(|b| b.model.as_ref().is_some_and(|m| !m.is_empty())),
        ) {
            server_of(backend, &url);
        }
    }
    for p in &stored {
        server_of(p.backend, &p.url);
    }
    for key in found.endpoints.keys() {
        if !servers.contains(key) {
            servers.push(key.clone());
        }
    }
    let engine_address = |key: &str| {
        let url = key.strip_prefix("local ")?;
        LOCAL_ENGINES
            .iter()
            .find(|(address, _, _)| server_identity(address) == url)
            .map(|(address, _, _)| *address)
    };
    let server_id = |key: &str| -> (String, String) {
        let backend = key.split(' ').next().unwrap_or("");
        if engine_address(key).is_some() {
            let local = ApiProvider::of_server(Backend::Local);
            return (local.name.into(), local.label.into());
        }
        let same: Vec<&String> = servers
            .iter()
            .filter(|s| s.starts_with(&format!("{backend} ")) && engine_address(s).is_none())
            .collect();
        let n = same
            .iter()
            .position(|s| s.as_str() == key)
            .map(|i| i + 1)
            .unwrap_or(1);
        let id = if n > 1 {
            format!("{backend}-{n}")
        } else {
            backend.to_string()
        };
        let kind = if backend == "local" {
            Backend::Local
        } else {
            Backend::Openai
        };
        let label = format!(
            "{}{}",
            ApiProvider::of_server(kind).label,
            if n > 1 {
                format!(" {n}")
            } else {
                String::new()
            }
        );
        (id, label)
    };
    let model_names = |key: &str, model: &str| {
        let shown = shown_model(model);
        let Some(url) = engine_address(key) else {
            return (shown.clone(), shown);
        };
        let address = url.trim_start_matches("http://");
        let label = found.local_engines.get(key).copied().unwrap_or(address);
        (format!("{address}: {shown}"), format!("{label}: {shown}"))
    };
    // The saved profile a server's detected models are made from: one at the address that answered, else its first.
    let server_profile = |key: &str| {
        let same = || {
            stored
                .iter()
                .filter(move |p| endpoint_key(p.backend, &p.url) == key)
        };
        let answered = found.asked.get(key);
        same()
            .find(|p| Some(&trim_url(&p.url)) == answered)
            .or_else(|| same().next())
    };
    let mut out: Vec<Choice> = vec![];
    for p in &saved {
        match p {
            Profile::Claude { model, label, .. } => out.push(Choice {
                profile: p.clone(),
                provider: API_PROVIDERS[0].name.into(),
                provider_label: API_PROVIDERS[0].label.into(),
                model: model.clone(),
                model_label: label.clone(),
                saved: true,
            }),
            Profile::Cli { profile, .. } => {
                let (key, label) = match &profile.model {
                    Some(m) => {
                        let s = safe_model(m);
                        (s.key, free_quota_label(s.label, profile.backend, m))
                    }
                    None => ("default".to_string(), "default".to_string()),
                };
                out.push(Choice {
                    profile: p.clone(),
                    provider: profile.backend.as_str().into(),
                    provider_label: profile.backend.label().into(),
                    model: key,
                    model_label: label,
                    saved: true,
                });
            }
            Profile::Stored { profile, .. } => {
                let key = endpoint_key(profile.backend, &profile.url);
                let (id, label) = server_id(&key);
                let (model, model_label) = model_names(&key, &profile.model);
                out.push(Choice {
                    profile: p.clone(),
                    provider: id,
                    provider_label: label,
                    model,
                    model_label,
                    saved: true,
                });
            }
        }
    }
    let mut taken: HashSet<String> = saved.iter().map(|p| p.name().to_string()).collect();
    taken.extend(MODEL_INFO.iter().map(|m| format!("claude-{}", m.key)));

    // Detected, not saved: a coding CLI's models.
    let has_cli = |kind: CliKind, model: &Option<String>, local: &Option<String>| {
        saved.iter().any(|p| match p {
            Profile::Cli { profile, .. } => {
                profile.backend == kind
                    && &profile.model == model
                    && &profile.opencode_local.as_ref().map(|l| l.url.clone()) == local
            }
            _ => false,
        })
    };
    struct Offer {
        model: Option<String>,
        local: Option<String>,
        label: String,
    }
    for kind in CLI_KINDS {
        let Some(ids) = found.cli.get(kind.as_str()) else {
            continue;
        };
        let mut offers: Vec<Offer> = vec![];
        if kind != CliKind::OpenCode {
            offers.push(Offer {
                model: None,
                local: None,
                label: "default".into(),
            });
        }
        for id in ids {
            offers.push(Offer {
                model: Some(id.clone()),
                local: None,
                label: free_quota_label(safe_model(id).label, kind, id),
            });
        }
        if kind == CliKind::OpenCode {
            // The configured local servers, through OpenCode's own `local` provider.
            for (key, models) in &found.endpoints {
                if !key.starts_with("local ") {
                    continue;
                }
                // (The address as the owner saved it, not the server's identity.)
                let Some(address) = server_profile(key).map(|p| trim_url(&p.url)) else {
                    continue;
                };
                let base = crate::openai::api_base(&address);
                for id in models {
                    offers.push(Offer {
                        model: Some(format!("local/{id}")),
                        local: Some(base.clone()),
                        label: format!("{} (local server)", shown_model(id)),
                    });
                }
            }
        }
        for o in offers {
            if has_cli(kind, &o.model, &o.local) {
                continue;
            }
            let safe = o.model.as_ref().map(|m| {
                safe_model(if o.local.is_some() {
                    &m["local/".len()..]
                } else {
                    m
                })
            });
            let base = format!(
                "{}{}",
                kind.as_str(),
                safe.as_ref()
                    .map(|s| format!(
                        "-{}{}",
                        if o.local.is_some() { "local-" } else { "" },
                        slug(&s.key)
                    ))
                    .unwrap_or_default()
            );
            let identity = format!(
                "cli|{}|{}|{}",
                kind.as_str(),
                o.model.as_deref().unwrap_or(""),
                o.local.as_deref().unwrap_or("")
            );
            // (Exact only when the model's own id is already its slug; a CLI's default has no id and is its plain name.)
            let raw_id: String = match &o.model {
                Some(m) if o.local.is_some() => m["local/".len()..].to_string(),
                Some(m) => m.clone(),
                None => base.clone(),
            };
            // (The same program and model listed twice is one profile.)
            if !seen.insert(identity.clone()) {
                continue;
            }
            let name = if o.local.is_some() {
                endpoint_detected_name(&base, &identity, &mut taken.clone())
            } else {
                detected_name(&base, &id_for_name(&raw_id), &identity, &mut taken.clone())
            };
            // (Only a name that stood for one program and model is an old name; one that lived on an address never is.)
            if o.local.is_none() {
                legacy.push((base.clone(), name.clone()));
            }
            let mut candidate = serde_json::json!({"name": name, "backend": kind.as_str()});
            if let Some(m) = &o.model {
                candidate["model"] = serde_json::json!(m);
            }
            if let Some(l) = &o.local {
                candidate["opencodeLocal"] = serde_json::json!({"url": l});
            }
            // (Only a profile config.json would accept is advertised; allowManagedPolicy is never added: a CLI with
            // machine-wide settings isn't offered at all, see detect.)
            let Ok(profile) = check_cli_profile(&candidate) else {
                continue;
            };
            taken.insert(profile.name.clone());
            // (One detected and never saved: its level is kept by name until it is saved.)
            let mut profile = profile;
            if let Some(e) = config
                .profile_effort
                .as_ref()
                .and_then(|e| e.get(&profile.name))
            {
                profile.set_level(Some(e));
            }
            out.push(Choice {
                provider: kind.as_str().into(),
                provider_label: kind.label().into(),
                model: safe.map(|s| s.key).unwrap_or_else(|| "default".into()),
                model_label: o.label,
                saved: false,
                profile: Profile::Cli {
                    label: crate::profiles::cli_label(&profile),
                    profile,
                },
            });
        }
    }

    // Reuse each configured server's settings. A newly found engine starts with keyless local defaults.
    for key in &servers {
        let Some(ids) = found.endpoints.get(key) else {
            continue;
        };
        let template = server_profile(key);
        let discovered_url = engine_address(key).filter(|_| found.local_engines.contains_key(key));
        if template.is_none() && discovered_url.is_none() {
            continue;
        }
        let backend = template.map_or(Backend::Local, |p| p.backend);
        let url = template.map(|p| p.url.as_str()).or(discovered_url).unwrap();
        let (id, label) = server_id(key);
        for model in ids {
            if stored
                .iter()
                .any(|p| &endpoint_key(p.backend, &p.url) == key && &p.model == model)
            {
                continue;
            }
            let safe = safe_model(model);
            let base = format!(
                "{}-{}",
                backend.as_str(),
                slug(&if token_like(model) {
                    safe.key
                } else {
                    model_alias(model)
                })
            );
            let identity = format!("stored|{}|{}|{model}", backend.as_str(), trim_url(url));
            if !seen.insert(identity.clone()) {
                continue;
            }
            let name = endpoint_detected_name(&base, &identity, &mut taken.clone());
            let mut candidate = match template {
                Some(p) => serde_json::to_value(p).unwrap_or_default(),
                None => serde_json::json!({"backend": backend.as_str(), "url": url}),
            };
            candidate["name"] = serde_json::json!(name);
            candidate["model"] = serde_json::json!(model);
            candidate["cheats"] = serde_json::Value::Null;
            let Ok(profile) = check_profile(&candidate) else {
                continue;
            };
            taken.insert(profile.name.clone());
            let (model, model_label) = model_names(key, model);
            out.push(Choice {
                provider: id.clone(),
                provider_label: label.clone(),
                model,
                model_label,
                saved: false,
                profile: Profile::Stored {
                    label: label_of(profile.backend, &profile.model),
                    profile,
                },
            });
        }
    }

    // Claude, then the coding CLIs, then the local servers, then the rest.
    let rank = |c: &Choice| match CLI_KINDS.iter().position(|k| k.as_str() == c.provider) {
        _ if c.provider == "claude" => 0,
        Some(i) => 1 + i,
        None if c.provider.starts_with("local") => 1 + CLI_KINDS.len(),
        None => 2 + CLI_KINDS.len(),
    };
    // The game caps each provider's list. Give each endpoint under Local one slot before
    // a single server's long model list can use up the remaining slots.
    let mut represented = HashSet::new();
    let mut indexed: Vec<_> = out
        .into_iter()
        .enumerate()
        .map(|(i, c)| {
            let first = c.provider == "local"
                && matches!(&c.profile, Profile::Stored { profile, .. }
                    if represented.insert(trim_url(&profile.url)));
            (i, first, c)
        })
        .collect();
    indexed.sort_by(|(ia, first_a, a), (ib, first_b, b)| {
        rank(a).cmp(&rank(b)).then_with(|| {
            if a.provider == b.provider {
                first_b.cmp(first_a).then_with(|| ia.cmp(ib))
            } else {
                a.provider.cmp(&b.provider)
            }
        })
    });
    (indexed.into_iter().map(|(_, _, c)| c).collect(), legacy)
}

/// The providers of a choice list, in order: id and label.
pub fn providers_of(list: &[Choice]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![];
    for c in list {
        if !out.iter().any(|(id, _)| *id == c.provider) {
            out.push((c.provider.clone(), c.provider_label.clone()));
        }
    }
    out
}

pub fn public_choice(c: &Choice) -> CatalogEntry {
    CatalogEntry {
        name: c.profile.name().into(),
        label: c.profile.label().into(),
        provider: Some(c.provider.clone()),
        provider_label: Some(c.provider_label.clone()),
        model: Some(c.model.clone()),
        model_label: Some(c.model_label.clone()),
    }
}

#[derive(Debug, PartialEq)]
pub enum Picked {
    Name(String),
    Models {
        models: Vec<Choice>,
        provider: String,
    },
    Problem(String),
}

/// What `/ai model <provider> [model]` (and the terminal's) means: a profile name, else a provider and optionally a model
/// of it (its short id or label, any case).
pub fn pick(list: &[Choice], words: &[&str]) -> Picked {
    let words: Vec<&str> = words
        .iter()
        .map(|w| w.trim())
        .filter(|w| !w.is_empty())
        .collect();
    let Some((first, rest)) = words.split_first() else {
        return Picked::Problem("Say which model.".into());
    };
    let want = first.to_lowercase();
    let providers = providers_of(list);
    let provider = providers
        .iter()
        .find(|(id, label)| id.to_lowercase() == want || label.to_lowercase() == want);
    // A provider's id wins over a profile of the same name.
    if provider.is_none()
        && rest.is_empty()
        && let Some(c) = list
            .iter()
            .find(|c| c.profile.name().to_lowercase() == want)
    {
        return Picked::Name(c.profile.name().into());
    }
    let Some((pid, plabel)) = provider else {
        return Picked::Problem(format!(
            "There's no provider or model called \"{first}\". Choose a provider: {}.",
            providers
                .iter()
                .map(|(id, _)| id.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    };
    let inside: Vec<Choice> = list
        .iter()
        .filter(|c| &c.provider == pid)
        .cloned()
        .collect();
    if rest.is_empty() {
        return if inside.len() == 1 {
            Picked::Name(inside[0].profile.name().into())
        } else {
            Picked::Models {
                models: inside,
                provider: pid.clone(),
            }
        };
    }
    let text = rest.join(" ").to_lowercase();
    match inside.iter().find(|c| {
        c.model.to_lowercase() == text
            || c.model_label.to_lowercase() == text
            || c.profile.name().to_lowercase() == text
    }) {
        Some(c) => Picked::Name(c.profile.name().into()),
        None => Picked::Problem(format!(
            "{plabel} has no model called \"{}\". Its models: {}.",
            rest.join(" "),
            inside
                .iter()
                .map(|c| c.model.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

/// The terminal's (and `model`'s) listing: models grouped under their providers, `*` the active one.
pub fn listing(list: &[Choice], active: &str, pending: Option<&str>) -> Vec<String> {
    listing_found(list, active, pending, &Detection::default())
}

/// The listing with a note on each unavailable CLI and each server whose key is missing.
pub fn listing_found(
    list: &[Choice],
    active: &str,
    pending: Option<&str>,
    found: &Detection,
) -> Vec<String> {
    let mut lines = vec![];
    for (id, label) in providers_of(list) {
        lines.push(format!("{label}  (model {id} <model>)"));
        for c in list.iter().filter(|x| x.provider == id) {
            lines.push(format!(
                "  {} {:<28} {}{}{}",
                if c.profile.name() == active { "*" } else { " " },
                c.model,
                c.model_label,
                if c.saved {
                    ""
                } else {
                    "  (not saved yet: choosing it saves it)"
                },
                if Some(c.profile.name()) == pending {
                    "  (switching to it)"
                } else {
                    ""
                }
            ));
        }
    }
    for (kind, why) in &found.unavailable {
        let label = CliKind::parse(kind)
            .map(|k| k.label())
            .unwrap_or(kind.as_str());
        lines.push(format!("{label} isn't offered: {why}"));
    }
    for key in &found.keyless {
        let (who, slot) = if key.starts_with("openai") {
            ("An OpenAI-compatible server", Slot::Openai)
        } else {
            ("A local server", Slot::Local)
        };
        lines.push(format!(
            "{who} needs its key to list its models: set its key {}.",
            crate::failure::Front::current().key_settings(slot)
        ));
    }
    lines
}
