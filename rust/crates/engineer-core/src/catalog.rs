//! The models the owner can choose from and switching between them, from the saved settings (what is installed on the
//! machine is `detect`'s). `Profiles` builds the runner's `ProfileSwitcher`.
use crate::agent::{AgentConfig, format_of};
use crate::anthropic::AnthropicApi;
use crate::api::MessagesApi;
use crate::config::*;
use crate::credentials::{Env, Slot};
use crate::detect::{Detection, LOCAL_ENGINES};
use crate::openai::OpenAiApi;
use crate::profiles::{
    active_name, attach, claude_name, detected_name, endpoint_detected_name, is_claude, label_of,
    materialize, model_alias, safe_model, slug, token_like, unique_name,
};
use crate::runner::{Backend as Ready, CatalogEntry, ProfileSwitcher};
use crate::secret::Secret;
use async_trait::async_trait;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// A profile the owner can run: a Claude model, a stored local/OpenAI-compatible model, or a coding CLI.
#[derive(Clone, Debug, PartialEq)]
pub enum Profile {
    Claude {
        name: String,
        label: String,
        model: String,
        cheats: Option<bool>,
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

    fn renamed(mut self, name: String) -> Profile {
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

fn claude_keyed(config: &Config, env: &Env) -> bool {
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
            let label = regex::Regex::new(r" \(.*\)$")
                .unwrap()
                .replace(m.label, "")
                .into_owned();
            Profile::Claude {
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

const PROVIDER_ORDER: [&str; 4] = ["claude", "claude-code", "codex", "opencode"];

/// An OpenCode model that runs on the free quota every anonymous user shares (it runs out; a signed-in plan's models don't
/// use it): the ids ending in `-free`, and OpenCode's own `big-pickle`.
pub fn opencode_free(id: &str) -> bool {
    let (provider, model) = id.split_once('/').unwrap_or(("opencode", id));
    provider == "opencode" && (model.ends_with("-free") || model == "big-pickle")
}

/// The id a name is judged by: the model's own id, or when it is an address or a token (kept app-side) its opaque key, which is
/// already a hash of it and so already exact.
fn id_for_name(id: &str) -> String {
    let safe = safe_model(id);
    if safe.raw { safe.key } else { id.to_string() }
}

fn free_quota_label(label: String, kind: CliKind, id: &str) -> String {
    if kind == CliKind::OpenCode && opencode_free(id) {
        format!("{label} (free quota)")
    } else {
        label
    }
}

fn shown_model(id: &str) -> String {
    if token_like(id) {
        safe_model(id).label
    } else {
        model_alias(id)
    }
}

fn endpoint_key(backend: Backend, url: &str) -> String {
    format!("{} {}", backend.as_str(), trim_url(url))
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
            .find(|(address, _, _)| *address == url)
            .map(|(address, _, _)| *address)
    };
    let server_id = |key: &str| -> (String, String) {
        let backend = key.split(' ').next().unwrap_or("");
        if engine_address(key).is_some() {
            return ("local".into(), "Local server".into());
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
        let label = format!(
            "{}{}",
            if backend == "local" {
                "Local server"
            } else {
                "OpenAI-compatible API"
            },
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
    let mut out: Vec<Choice> = vec![];
    for p in &saved {
        match p {
            Profile::Claude { model, label, .. } => out.push(Choice {
                profile: p.clone(),
                provider: "claude".into(),
                provider_label: "Claude API".into(),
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
                let Some(address) = key.strip_prefix("local ") else {
                    continue;
                };
                if !stored
                    .iter()
                    .any(|p| &endpoint_key(p.backend, &p.url) == key)
                {
                    continue;
                }
                let base = if address.ends_with("/v1") {
                    address.to_string()
                } else {
                    format!("{address}/v1")
                };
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
        let template = stored
            .iter()
            .find(|p| &endpoint_key(p.backend, &p.url) == key);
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

    let rank = |c: &Choice| {
        PROVIDER_ORDER
            .iter()
            .position(|p| *p == c.provider)
            .unwrap_or(
                PROVIDER_ORDER.len()
                    + if c.provider.starts_with("local") {
                        0
                    } else {
                        1
                    },
            )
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
        lines.push(format!(
            "{} needs its key to list its models: set its key with --setup.",
            if key.starts_with("openai") {
                "An OpenAI-compatible server"
            } else {
                "A local server"
            }
        ));
    }
    lines
}

// ---------------------------------------------------------------------------------------------------------------------
// Keys, backends, activation

fn binding_of(config: &Config, p: &StoredProfile) -> Option<Binding> {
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
fn as_active(config: &Config, p: &StoredProfile, api_key: Option<&str>) -> Config {
    let block = LocalModel {
        local_api: p.local_api,
        url: Some(trim_url(&p.url)),
        model: Some(p.model.clone()),
        context: Some(p.context),
        think: Some(p.think),
        cheats: p.cheats,
        effort: p.effort.clone(),
        api_key: api_key.map(Secret::from),
        ..Default::default()
    };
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

/// Whether `url` is the address of the local model the config describes (a trailing `/v1` doesn't matter).
fn same_server(config: &Config, url: &str) -> bool {
    let same = |a: &str| trim_url(a).trim_end_matches("/v1").to_string();
    endpoint_of(config, Slot::Local).is_some_and(|e| same(&e) == same(url))
}

/// A server block's key stays with the address it was read for.
fn keep_key(next: &mut Option<LocalModel>, held: &Option<LocalModel>) {
    if let (Some(n), Some(h)) = (next.as_mut(), held.as_ref())
        && n.url == h.url
    {
        n.api_key = h.api_key.clone();
    }
}

/// What taking the saved settings changed: the active profile's name now and the names of the profiles whose settings differ.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedChange {
    pub active: String,
    pub changed: Vec<String>,
}

/// The context and reply size of the local model `model` (its id on the server) at `url`, only when the config states
/// that model's context: another model on the same server may have another context.
fn local_limits(config: &Config, url: &str, model: &str) -> Option<(i64, i64)> {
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
fn key_slot(config: &Config, p: &Profile) -> Option<Slot> {
    match p {
        Profile::Claude { .. } => Some(Slot::Anthropic),
        Profile::Stored { profile, .. } => Some(profile.backend.slot()),
        Profile::Cli { profile, .. } => profile
            .opencode_local
            .as_ref()
            .filter(|l| profile.backend == CliKind::OpenCode && same_server(config, &l.url))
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
            if !same_server(config, &local.url) {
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
struct NoApi;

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
            let mut opencode_note = None;
            let model = match (&profile.backend, &profile.model) {
                (CliKind::OpenCode, Some(m)) if !crate::opencode_model::is_exact(m) => {
                    let id = crate::opencode_model::resolve(
                        m,
                        &crate::cli::resolve::opencode_listed(std::path::Path::new(&found.path)),
                    )?;
                    opencode_note = Some(format!(
                        "OpenCode's model \"{m}\" is now {id} (OpenCode takes provider/model); write it so in config.json or choose it again in setup."
                    ));
                    Some(id)
                }
                (_, m) => m.clone(),
            };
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
                effort: base.effort.clone(),
                humor: base.humor,
                cheats: profile.cheats.filter(|c| *c),
                ..Default::default()
            };
            let mut ready = shared(settings, Rc::new(NoApi));
            ready.cli = Some(Rc::new(driver));
            let mut notes = found.warnings.clone();
            notes.extend(opencode_note);
            ready.notice = (!notes.is_empty()).then(|| notes.join(" "));
            Ok(ready)
        }
        Profile::Claude { model, cheats, .. } => {
            let key = key.ok_or("The Anthropic API key isn't available")?;
            // Pinned: the key is only ever sent to Anthropic, whatever ANTHROPIC_BASE_URL says.
            let api: Rc<dyn MessagesApi> = Rc::new(AnthropicApi {
                base_url: ANTHROPIC_ENDPOINT.into(),
                api_key: key.into(),
                max_retries: 3,
                timeout: std::time::Duration::from_secs(600),
            });
            let settings = AgentConfig {
                provider: Some("anthropic".into()),
                model: model.clone(),
                effort: base.effort.clone(),
                humor: base.humor,
                cheats: cheats.filter(|c| *c),
                ..Default::default()
            };
            Ok(shared(settings, api))
        }
        Profile::Stored { profile, .. } => {
            let block = LocalModel {
                local_api: profile.local_api,
                url: Some(trim_url(&profile.url)),
                model: Some(profile.model.clone()),
                context: Some(profile.context),
                think: Some(profile.think),
                cheats: profile.cheats,
                effort: profile.effort.clone(),
                api_key: key.map(Secret::from),
                ..Default::default()
            };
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
                effort: base.effort.clone(),
                humor: base.humor,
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

/// The profiles of the settings in use, and switching between them: `prepare` reads the key and builds the backend
/// (nothing is changed or saved), `commit` saves the choice in config.json (no secrets).
pub struct Profiles {
    pub config: RefCell<Config>,
    pub options: ConfigOptions,
    /// The cached detection (detect.rs): the providers and models found on this machine appear beside the saved
    /// profiles, and choosing one saves it as a profile. Without it only the saved ones are listed.
    pub found: Option<Rc<dyn crate::detect::DetectionSource>>,
    /// The profiles `choices` listed (what the game was shown), by name: made by the app from its own settings and detection, never
    /// from the game's text. A name the game was shown stays switchable for a while when a look at the machine no longer lists it,
    /// after the profile is checked again (`find_shown`).
    shown: RefCell<HashMap<String, (Profile, u64)>>,
    /// Rounds of `choices` so far (the age of what `shown` holds).
    round: std::cell::Cell<u64>,
    /// The exact profile each `prepare_sync` used, for the `commit_sync` of that backend: a switch is prepared and committed as
    /// one profile, even if the names move between the two.
    pinned: RefCell<HashMap<String, Profile>>,
    /// Profiles a merge of the saved settings changed, until `reload_saved` reports them.
    unreported: RefCell<Vec<String>>,
    /// The merge changed something (the active profile may have moved).
    changed_active: std::cell::Cell<bool>,
}

/// The most profiles remembered.
const SHOWN_MAX: usize = 600;

impl Profiles {
    pub fn new(config: Config, options: ConfigOptions) -> Rc<Profiles> {
        Rc::new(Profiles {
            config: RefCell::new(config),
            options,
            found: None,
            shown: RefCell::new(HashMap::new()),
            round: std::cell::Cell::new(0),
            pinned: RefCell::new(HashMap::new()),
            unreported: RefCell::new(vec![]),
            changed_active: std::cell::Cell::new(false),
        })
    }

    pub fn with_detection(
        config: Config,
        options: ConfigOptions,
        found: Rc<dyn crate::detect::DetectionSource>,
    ) -> Rc<Profiles> {
        Rc::new(Profiles {
            config: RefCell::new(config),
            options,
            found: Some(found),
            shown: RefCell::new(HashMap::new()),
            round: std::cell::Cell::new(0),
            pinned: RefCell::new(HashMap::new()),
            unreported: RefCell::new(vec![]),
            changed_active: std::cell::Cell::new(false),
        })
    }

    pub fn list(&self) -> Vec<Profile> {
        let saved = list_profiles(&self.config.borrow(), &self.options.env());
        if self.found.is_none() {
            return saved;
        }
        let names: HashSet<String> = saved.iter().map(|p| p.name().to_string()).collect();
        let mut out = saved;
        out.extend(
            self.choices()
                .into_iter()
                .filter(|c| !names.contains(c.profile.name()))
                .map(|c| c.profile),
        );
        out
    }

    /// Every model grouped by provider: the saved profiles and the detected ones not saved yet.
    pub fn choices(&self) -> Vec<Choice> {
        let found = match &self.found {
            Some(f) => {
                f.maybe_refresh();
                f.snapshot()
            }
            None => Rc::new(Detection::default()),
        };
        let list = choices_found(&self.config.borrow(), &self.options.env(), &found);
        {
            let round = self.round.get() + 1;
            self.round.set(round);
            let mut shown = self.shown.borrow_mut();
            // The list just shown is always kept; room is made, if needed, from what only an earlier list had (the oldest first),
            // counting what is really new (a name already held is replaced, not added).
            let new = list
                .iter()
                .filter(|c| !shown.contains_key(c.profile.name()))
                .count();
            if shown.len() + new > SHOWN_MAX {
                let current: HashSet<&str> = list.iter().map(|c| c.profile.name()).collect();
                let pinned = self.pinned.borrow();
                let mut old: Vec<(u64, String)> = shown
                    .iter()
                    .filter(|(n, _)| !current.contains(n.as_str()) && !pinned.contains_key(*n))
                    .map(|(n, (_, seen))| (*seen, n.clone()))
                    .collect();
                old.sort();
                let over = (shown.len() + new).saturating_sub(SHOWN_MAX);
                for (_, name) in old.into_iter().take(over) {
                    shown.remove(&name);
                }
            }
            for c in &list {
                shown.insert(c.profile.name().to_string(), (c.profile.clone(), round));
            }
        }
        list
    }

    /// The detection in use (what the terminal's listing notes).
    pub fn detection(&self) -> Rc<Detection> {
        self.found
            .as_ref()
            .map(|f| f.snapshot())
            .unwrap_or_default()
    }

    /// The current name of the one detected profile an older name stood for (the readable base the app used before names were made by
    /// identity), when exactly one current profile does: a dropdown from before an update can still be answered. None when no
    /// profile or several have it, or when `old` is a current name itself.
    pub fn legacy_alias(&self, old: &str) -> Option<String> {
        let found = match &self.found {
            Some(f) => f.snapshot(),
            None => Rc::new(Detection::default()),
        };
        let (list, legacy) =
            choices_with_legacy(&self.config.borrow(), &self.options.env(), &found);
        let current: HashSet<&str> = list.iter().map(|c| c.profile.name()).collect();
        if current.contains(old) {
            return None;
        }
        let mut hits = legacy
            .iter()
            .filter(|(base, name)| base == old && current.contains(name.as_str()))
            .map(|(_, name)| name.clone());
        let first = hits.next()?;
        hits.next().is_none().then_some(first)
    }

    /// Whether the detection the catalog is made from has had its first look (before it, no name can be judged old or unknown).
    pub fn detection_ready(&self) -> bool {
        self.found.as_ref().is_none_or(|f| f.ready())
    }

    /// How many prepared switches are pinned (tests).
    pub fn pinned_len(&self) -> usize {
        self.pinned.borrow().len()
    }

    /// How many profiles the app remembers having listed (tests).
    pub fn shown_len(&self) -> usize {
        self.shown.borrow().len()
    }

    pub fn active(&self) -> String {
        active_name(&self.config.borrow())
    }

    pub fn find(&self, name: &str) -> Option<Profile> {
        self.list().into_iter().find(|p| p.name() == name.trim())
    }

    /// `find`, and failing that a profile the app listed earlier (what the game's dropdown held when the owner chose) that the
    /// latest look no longer lists. It is the app's own profile, checked again as if it were new: its address and settings
    /// (`check_profile`, `check_cli_profile`); the caller then reads its key afresh and, for a coding CLI, finds and vets the
    /// program again. Never a profile made from a name the game sent.
    pub fn find_shown(&self, name: &str) -> Option<Profile> {
        if let Some(p) = self.find(name) {
            return Some(p);
        }
        let p = self
            .shown
            .borrow()
            .get(name.trim())
            .map(|(p, _)| p.clone())?;
        let valid = match &p {
            Profile::Stored { profile, .. } => serde_json::to_value(profile)
                .map_err(|e| e.to_string())
                .and_then(|v| check_profile(&v))
                .is_ok(),
            Profile::Cli { profile, .. } => serde_json::to_value(profile)
                .map_err(|e| e.to_string())
                .and_then(|v| check_cli_profile(&v))
                .is_ok(),
            Profile::Claude { .. } => true,
        };
        valid.then_some(p)
    }

    /// Takes what is saved in config.json into memory: Save in Model & keys only writes the file, and what this holds would
    /// otherwise stay as it was at start and be written back over the owner's save. Everything but the credentials (which live
    /// in memory only; a server's key stays with its address) comes from the file, so a changed provider, active profile,
    /// model, server block, saved profile or coding CLI profile is taken. A file that can't be read (torn, empty) changes nothing.
    /// Called before every prepare, commit and reload; what it changed is reported by the next `reload_saved`.
    fn merge_saved(&self) {
        let Some(mut next) = load_config(&ConfigOptions {
            read_only: true,
            slots: Some(vec![]),
            ..self.options.clone()
        })
        .ok()
        .flatten() else {
            return;
        };
        let mut config = self.config.borrow_mut();
        // A key held in memory (set in this process, not in the store) stays only while its slot's credential is the one in the file.
        let same = |slot: Slot| {
            next.credentials.as_ref().and_then(|c| c.get(&slot))
                == config.credentials.as_ref().and_then(|c| c.get(&slot))
        };
        if same(Slot::Anthropic) {
            next.api_key = config.api_key.clone();
        }
        if same(Slot::Local) {
            keep_key(&mut next.local, &config.local);
        }
        if same(Slot::Openai) {
            keep_key(&mut next.openai, &config.openai);
        }
        // The game's address is the file's (a later commit writes it back); the password stays only for the same host and port.
        match (next.rcon.as_mut(), config.rcon.as_ref()) {
            (Some(n), Some(h)) if n.host == h.host && n.port == h.port && same(Slot::Rcon) => {
                n.password = h.password.clone();
            }
            (None, _) => next.rcon = config.rcon.clone(),
            _ => {}
        }
        if next == *config {
            return;
        }
        let env = self.options.env();
        let (before, after) = (list_profiles(&config, &env), list_profiles(&next, &env));
        // (A replaced key is a change too: the profiles that are called with it, which read the same otherwise.)
        let changed = after
            .iter()
            .filter(|p| {
                before.iter().find(|b| b.name() == p.name()) != Some(*p)
                    || key_slot(&next, p).is_some_and(|slot| !same(slot))
            })
            .map(|p| p.name().to_string());
        self.unreported.borrow_mut().extend(changed);
        *config = next;
        self.changed_active.set(true);
    }

    /// The saved settings, taken (`merge_saved`), and what changed since this was last asked: None when nothing.
    pub fn reload_saved(&self) -> Option<SavedChange> {
        self.merge_saved();
        let mut changed: Vec<String> = std::mem::take(&mut *self.unreported.borrow_mut());
        changed.sort();
        changed.dedup();
        let moved = self.changed_active.replace(false);
        (moved || !changed.is_empty()).then(|| SavedChange {
            active: active_name(&self.config.borrow()),
            changed,
        })
    }

    /// The active profile's backend (at start).
    pub fn current(&self) -> Result<Ready, String> {
        self.prepare_sync(&self.active())
    }

    /// Reads the profile's key and builds its backend. An error is a message for the owner.
    pub fn prepare_sync(&self, name: &str) -> Result<Ready, String> {
        self.merge_saved();
        let p = self.find_shown(name).ok_or_else(|| {
            format!(
                "There's no model called \"{name}\". Choose one of: {}.",
                self.list()
                    .iter()
                    .map(|x| x.name().to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })?;
        // A new switch supersedes any earlier one that was prepared and never committed (it failed, was cancelled, or lost its round).
        self.pinned.borrow_mut().clear();
        let key = profile_key(&self.config.borrow(), &p, &self.options).map_err(|e| match e {
            // Nothing is asked in game or here: a key that's missing is set in setup.
            ConfigError::Credential { message, .. } => format!(
                "{} needs its key, and it isn't available. Set its key with --setup. ({message})",
                p.label()
            ),
            other => other.to_string(),
        })?;
        let backend = create_backend_in(
            &p,
            key.as_deref(),
            &self.config.borrow(),
            self.options.cli_path.as_deref(),
        )?;
        // Pinned only now that the backend exists: the commit of this backend is of exactly this profile. Nothing is pinned by a
        // failed prepare, and the pin is released by the commit (or by the next switch's prepare).
        self.pinned
            .borrow_mut()
            .insert(p.name().to_string(), p.clone());
        Ok(backend)
    }

    /// Saves `backend` as the active profile (config.json, without secrets). On failure nothing changes.
    pub fn commit_sync(&self, backend: &Ready) -> Result<(), String> {
        // (Never written over a Save made since the last look: it is taken first.)
        self.merge_saved();
        let pinned = self.pinned.borrow_mut().remove(&backend.name);
        let p = pinned
            .or_else(|| self.find_shown(&backend.name))
            .ok_or_else(|| format!("There's no model called \"{}\".", backend.name))?;
        // The name may mean another profile by now (a saved one took it): this one is saved under a new name, not swapped for that.
        let p = {
            let config = self.config.borrow();
            let saved = list_profiles(&config, &self.options.env());
            match saved.iter().find(|s| s.name() == p.name()) {
                Some(there) if there.identity() != p.identity() => {
                    let mut taken: HashSet<String> =
                        saved.iter().map(|s| s.name().to_string()).collect();
                    let name = unique_name(&format!("{}-pinned", p.name()), &mut taken);
                    p.renamed(name)
                }
                _ => p,
            }
        };
        let mut next = self.config.borrow().clone();
        activate(&mut next, &p, backend.key.as_deref());
        save_config(
            &mut next,
            &SaveOptions {
                config: self.options.clone(),
                ..Default::default()
            },
        )
        .map_err(|e| e.to_string())?;
        *self.config.borrow_mut() = next;
        Ok(())
    }
}

/// The runner's switcher over `Profiles`; `after` runs once the agent uses the new backend (a local model's warm-up),
/// `committed` is told the backend now in use (a reconnect keeps it).
#[allow(clippy::type_complexity)]
pub struct ProfileSwitch {
    pub profiles: Rc<Profiles>,
    pub settings_path: String,
    pub after: Box<dyn Fn(&Ready, &Rc<crate::agent::Agent>)>,
    pub committed: Box<dyn Fn(&Ready)>,
    pub seen: RefCell<HashSet<String>>,
}

#[async_trait(?Send)]
impl ProfileSwitcher for ProfileSwitch {
    async fn prepare(&self, name: &str) -> Result<Ready, String> {
        self.profiles.prepare_sync(name)
    }
    async fn commit(&self, backend: &Ready) -> Result<(), String> {
        self.profiles.commit_sync(backend)?;
        (self.committed)(backend);
        Ok(())
    }
    fn switched(&self, backend: &Ready, agent: &Rc<crate::agent::Agent>) {
        (self.after)(backend, agent);
    }
    fn settings_path(&self) -> Option<String> {
        Some(self.settings_path.clone())
    }
    fn catalog(&self) -> Option<Vec<CatalogEntry>> {
        Some(self.profiles.choices().iter().map(public_choice).collect())
    }
    fn active(&self) -> Option<String> {
        Some(self.profiles.active())
    }
    fn alias(&self, old: &str) -> Option<String> {
        self.profiles.legacy_alias(old)
    }
    fn detection_ready(&self) -> bool {
        self.profiles.detection_ready()
    }
    fn reload(&self) -> Option<SavedChange> {
        self.profiles.reload_saved()
    }
}

#[cfg(test)]
mod local_limits_tests {
    use super::*;

    fn config(url: &str, context: Option<i64>, think: Option<bool>) -> Config {
        Config {
            local: Some(LocalModel {
                url: Some(url.into()),
                model: Some("m".into()),
                context,
                think,
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn a_servers_limits_come_from_its_configured_context_and_the_apps_reply_size() {
        // Thinking on (the default): room for the reasoning, 3/8 of the context up to 8192.
        let c = config("http://h:8080", Some(16384), None);
        assert_eq!(
            local_limits(&c, "http://h:8080/v1", "m"),
            Some((16384, 6144))
        );
        let c = config("http://h:8080/v1", Some(131072), Some(false));
        assert_eq!(local_limits(&c, "http://h:8080", "m"), Some((131072, 8192)));
    }

    #[test]
    fn nothing_is_declared_when_the_context_is_unknown_or_the_server_is_another() {
        assert_eq!(
            local_limits(&config("http://h:8080", None, None), "http://h:8080", "m"),
            None
        );
        assert_eq!(
            local_limits(
                &config("http://h:8080", Some(0), None),
                "http://h:8080",
                "m"
            ),
            None
        );
        assert_eq!(
            local_limits(
                &config("http://h:8080", Some(8192), None),
                "http://other:1",
                "m"
            ),
            None
        );
        assert_eq!(local_limits(&Config::default(), "http://h:8080", "m"), None);
        // Another model on the same server: its context isn't the configured one's.
        assert_eq!(
            local_limits(
                &config("http://h:8080", Some(8192), None),
                "http://h:8080",
                "other"
            ),
            None
        );
    }
}

#[cfg(test)]
mod reload_saved_tests {
    use super::*;

    fn file(context: i64, think: bool, model: &str) -> String {
        format!(
            r#"{{"provider":"local","local":{{"url":"http://127.0.0.1:9/v1","model":"{model}","context":{context},"think":{think}}},"apiKey":"","model":"sonnet","effort":"medium","humor":1,"rcon":{{"host":"127.0.0.1","port":1,"password":"x"}},"appId":"a"}}"#
        )
    }

    #[test]
    fn what_model_and_keys_saved_meanwhile_is_taken_once_and_nothing_else_is_touched() {
        let dir = std::env::temp_dir().join(format!("aie-reload-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let options = ConfigOptions {
            data_dir: Some(dir.clone()),
            ..Default::default()
        };
        std::fs::write(dir.join("config.json"), file(32768, true, "m")).unwrap();
        let config = load_config(&ConfigOptions {
            read_only: true,
            slots: Some(vec![]),
            ..options.clone()
        })
        .unwrap()
        .unwrap();
        let profiles = Profiles::new(config, options);
        // Nothing changed: nothing to do.
        assert_eq!(profiles.reload_saved(), None);
        // Save in Model & keys: a larger context and no thinking.
        std::fs::write(dir.join("config.json"), file(65536, false, "m")).unwrap();
        let change = profiles.reload_saved().expect("changed");
        let name = change.active.clone();
        assert_eq!(name, profiles.active());
        assert_eq!(change.changed, vec![name.clone()]);
        let held = profiles.config.borrow().local.clone().unwrap();
        assert_eq!((held.context, held.think), (Some(65536), Some(false)));
        // Taken: the same file again changes nothing.
        assert_eq!(profiles.reload_saved(), None);
        // Another model on the server is another profile name.
        std::fs::write(dir.join("config.json"), file(65536, false, "other")).unwrap();
        let other = profiles.reload_saved().expect("changed").active;
        assert_ne!(other, name);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_half_written_or_unreadable_changes_nothing_and_the_whole_one_after_it_is_taken() {
        let dir = std::env::temp_dir().join(format!("aie-reload-torn-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let options = ConfigOptions {
            data_dir: Some(dir.clone()),
            ..Default::default()
        };
        let whole = file(32768, true, "m");
        std::fs::write(dir.join("config.json"), &whole).unwrap();
        let read = |o: &ConfigOptions| {
            load_config(&ConfigOptions {
                read_only: true,
                slots: Some(vec![]),
                ..o.clone()
            })
            .unwrap()
            .unwrap()
        };
        let profiles = Profiles::new(read(&options), options.clone());
        // What a writer that doesn't rename would leave for a moment: the first half, nothing, garbage.
        for torn in [&whole[..whole.len() / 2], "", "\0\0\0"] {
            std::fs::write(dir.join("config.json"), torn).unwrap();
            assert_eq!(profiles.reload_saved(), None, "{torn:?}");
        }
        assert_eq!(
            profiles.config.borrow().local.as_ref().unwrap().context,
            Some(32768)
        );
        std::fs::write(dir.join("config.json"), file(65536, true, "m")).unwrap();
        assert!(profiles.reload_saved().is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_games_address_is_the_files_and_a_key_in_memory_stays_only_while_its_credential_is_the_files()
     {
        let dir = std::env::temp_dir().join(format!("aie-reload-rcon-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let options = ConfigOptions {
            data_dir: Some(dir.clone()),
            ..Default::default()
        };
        let text = file(32768, true, "m");
        std::fs::write(dir.join("config.json"), &text).unwrap();
        let config = load_config(&ConfigOptions {
            read_only: true,
            slots: Some(vec![]),
            ..options.clone()
        })
        .unwrap()
        .unwrap();
        let profiles = Profiles::new(config, options);
        {
            let mut c = profiles.config.borrow_mut();
            c.rcon.as_mut().unwrap().password = Secret::new("pw");
            c.api_key = Secret::new("sk-old");
        }
        // The same game and credentials: what is in memory stays.
        profiles.reload_saved();
        assert_eq!(
            profiles
                .config
                .borrow()
                .rcon
                .as_ref()
                .unwrap()
                .password
                .expose(),
            "pw"
        );
        assert_eq!(profiles.config.borrow().api_key.expose(), "sk-old");
        // Another port saved: it is taken (a later commit would write it back), and the old password isn't the new game's.
        std::fs::write(
            dir.join("config.json"),
            text.replace("\"port\":1", "\"port\":2"),
        )
        .unwrap();
        profiles.reload_saved();
        let rcon = profiles.config.borrow().rcon.clone().unwrap();
        assert_eq!(rcon.port, 2);
        assert_eq!(
            rcon.password.expose(),
            "x",
            "the file's, not the old game's"
        );
        // Another credential bound to the Claude slot: the key held for the old one isn't used.
        let bound = text.replace(
            "\"appId\":\"a\"",
            "\"appId\":\"a\",\"credentials\":{\"anthropic\":{\"endpoint\":\"https://api.anthropic.com\",\"source\":\"saved\",\"id\":\"g9\"}}",
        );
        std::fs::write(dir.join("config.json"), &bound).unwrap();
        let change = profiles.reload_saved().expect("changed");
        assert!(profiles.config.borrow().api_key.is_empty());
        // And the engineers on Claude are told: a running backend holds the old key until it is remade.
        let claude = |c: &SavedChange| {
            profiles.list().iter().any(|p| {
                matches!(p, Profile::Claude { .. }) && c.changed.iter().any(|n| n == p.name())
            })
        };
        assert!(claude(&change), "{change:?}");
        std::fs::write(dir.join("config.json"), bound.replace("g9", "g10")).unwrap();
        let replaced = profiles.reload_saved().expect("changed");
        assert!(
            claude(&replaced),
            "the same slot with another key: {replaced:?}"
        );
        assert_eq!(profiles.reload_saved(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_the_app_itself_saved_is_not_taken_again_as_the_owners_change() {
        let dir = std::env::temp_dir().join(format!("aie-reload-own-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let options = ConfigOptions {
            data_dir: Some(dir.clone()),
            ..Default::default()
        };
        std::fs::write(dir.join("config.json"), file(32768, true, "m")).unwrap();
        let config = load_config(&ConfigOptions {
            read_only: true,
            slots: Some(vec![]),
            ..options.clone()
        })
        .unwrap()
        .unwrap();
        let profiles = Profiles::new(config, options);
        // A switch the app commits (what `commit_sync` does: activate the profile, save, keep what it saved).
        let backend = profiles
            .prepare_sync(&profiles.active())
            .expect("the active profile");
        profiles.commit_sync(&backend).expect("saved");
        assert_eq!(profiles.reload_saved(), None);
        // And once more after the owner's change was taken and the app committed that.
        std::fs::write(dir.join("config.json"), file(65536, false, "m")).unwrap();
        assert!(profiles.reload_saved().is_some());
        let backend = profiles
            .prepare_sync(&profiles.active())
            .expect("the active profile");
        profiles.commit_sync(&backend).expect("saved");
        assert_eq!(profiles.reload_saved(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn held(dir: &std::path::Path, text: &str) -> (Rc<Profiles>, ConfigOptions) {
        std::fs::create_dir_all(dir).unwrap();
        let options = ConfigOptions {
            data_dir: Some(dir.to_path_buf()),
            ..Default::default()
        };
        std::fs::write(dir.join("config.json"), text).unwrap();
        let config = load_config(&ConfigOptions {
            read_only: true,
            slots: Some(vec![]),
            ..options.clone()
        })
        .unwrap()
        .unwrap();
        (Profiles::new(config, options.clone()), options)
    }

    fn edited(text: &str, change: impl FnOnce(&mut serde_json::Value)) -> String {
        let mut v: serde_json::Value = serde_json::from_str(text).unwrap();
        change(&mut v);
        v.to_string()
    }

    #[test]
    fn a_commit_or_a_prepare_never_writes_over_a_save_made_since_the_last_look() {
        let dir = std::env::temp_dir().join(format!("aie-reload-commit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (profiles, _) = held(&dir, &file(32768, true, "m"));
        // The owner saves a larger context seconds before the app commits a switch (made from what it held).
        std::fs::write(dir.join("config.json"), file(65536, true, "m")).unwrap();
        let backend = profiles.prepare_sync(&profiles.active()).expect("prepared");
        profiles.commit_sync(&backend).expect("saved");
        let saved: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("config.json")).unwrap())
                .unwrap();
        assert_eq!(saved["local"]["context"], 65536, "{saved}");
        // The change the merge made inside prepare is still reported by the next reload.
        assert_eq!(profiles.reload_saved().map(|c| c.changed.len()), Some(1));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_whole_file_is_taken_the_provider_and_blocks_memory_lacked_the_active_profile_and_the_cli_profiles()
     {
        let dir = std::env::temp_dir().join(format!("aie-reload-whole-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (profiles, _) = held(&dir, &file(32768, true, "m"));
        assert!(profiles.config.borrow().openai.is_none());
        let next = edited(&file(32768, true, "m"), |v| {
            v["provider"] = serde_json::json!("openai");
            v["openai"] = serde_json::json!({"url": "http://127.0.0.1:9/v1", "model": "gpt", "context": 65536, "think": false});
            v["cliProfiles"] = serde_json::json!([{"name": "claude-code-haiku", "backend": "claude-code", "model": "haiku"}]);
            v["activeProfile"] = serde_json::json!("somewhere");
        });
        std::fs::write(dir.join("config.json"), next).unwrap();
        let change = profiles.reload_saved().expect("changed");
        let config = profiles.config.borrow();
        assert_eq!(config.provider.as_deref(), Some("openai"));
        assert_eq!(
            config.openai.as_ref().unwrap().model.as_deref(),
            Some("gpt")
        );
        assert_eq!(config.cli_profiles.as_ref().map(Vec::len), Some(1));
        assert_eq!(config.active_profile.as_deref(), Some("somewhere"));
        drop(config);
        assert_eq!(change.active, profiles.active());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_profile_whose_settings_changed_is_named_not_only_the_active_one() {
        let dir = std::env::temp_dir().join(format!("aie-reload-names-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let two = |context_b: i64| {
            edited(&file(32768, true, "m"), |v| {
                v["profiles"] = serde_json::json!([
                    {"name": "a", "backend": "local", "url": "http://127.0.0.1:9", "model": "a-model", "context": 32768, "think": true},
                    {"name": "b", "backend": "local", "url": "http://127.0.0.1:9", "model": "b-model", "context": context_b, "think": true}
                ]);
            })
        };
        let (profiles, _) = held(&dir, &two(32768));
        std::fs::write(dir.join("config.json"), two(65536)).unwrap();
        let change = profiles.reload_saved().expect("changed");
        assert_eq!(change.changed, vec!["b".to_string()], "{change:?}");
        // Nothing the second time.
        assert_eq!(profiles.reload_saved(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_servers_key_stays_in_memory_with_its_address_and_goes_when_the_address_changes() {
        let dir = std::env::temp_dir().join(format!("aie-reload-key-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (profiles, _) = held(&dir, &file(32768, true, "m"));
        profiles.config.borrow_mut().local.as_mut().unwrap().api_key = Some("SECRET".into());
        std::fs::write(dir.join("config.json"), file(65536, true, "m")).unwrap();
        profiles.reload_saved().expect("changed");
        assert_eq!(
            profiles
                .config
                .borrow()
                .local
                .as_ref()
                .unwrap()
                .api_key
                .as_ref()
                .map(|k| k.expose().to_string()),
            Some("SECRET".to_string())
        );
        let moved = edited(&file(65536, true, "m"), |v| {
            v["local"]["url"] = serde_json::json!("http://127.0.0.1:10/v1");
        });
        std::fs::write(dir.join("config.json"), moved).unwrap();
        profiles.reload_saved().expect("changed");
        assert_eq!(
            profiles
                .config
                .borrow()
                .local
                .as_ref()
                .unwrap()
                .api_key
                .as_ref()
                .map(|k| k.expose().to_string()),
            None
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
