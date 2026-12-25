//! The profile catalog helpers settings and setup need (the parts that shape
//! config.json): names, labels, materialising the blocks in use as stored profiles, and attach/detach of key bindings.
use crate::config::*;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;

fn re(p: &str) -> Regex {
    Regex::new(p).unwrap()
}

pub fn slug(text: &str) -> String {
    static A: LazyLock<Regex> = LazyLock::new(|| re(r"[^a-z0-9._-]+"));
    static B: LazyLock<Regex> = LazyLock::new(|| re(r"^[-._]+|[-._]+$"));
    static C: LazyLock<Regex> = LazyLock::new(|| re(r"-{2,}"));
    let s = A.replace_all(&text.to_lowercase(), "-").into_owned();
    let s = B.replace_all(&s, "").into_owned();
    let s = C.replace_all(&s, "-").into_owned();
    if s.is_empty() { "model".into() } else { s }
}

/// A model id safe to show: a path or URL-like id never shows its host, path or query, only the last part of it, in
/// plain characters; an id that is only an address shows as "model".
pub fn model_alias(model: &str) -> String {
    static HOST: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)^[a-z][A-Za-z0-9_+.-]*://[^/?#]*"));
    static QUERY: LazyLock<Regex> = LazyLock::new(|| re(r"[?#].*$"));
    static AT: LazyLock<Regex> = LazyLock::new(|| re(r"^.*@"));
    static ODD: LazyLock<Regex> = LazyLock::new(|| re(r"[^A-Za-z0-9_.:+-]+"));
    static EDGE: LazyLock<Regex> = LazyLock::new(|| re(r"^[-.:]+|[-.:]+$"));
    static PORT: LazyLock<Regex> = LazyLock::new(|| re(r":[0-9]+$"));
    static IP: LazyLock<Regex> = LazyLock::new(|| re(r"^[0-9]{1,3}(\.[0-9]{1,3}){3}$"));
    static DOMAIN: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)^([a-z0-9-]+\.){2,}[a-z]{2,}$"));
    static SCHEME: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)^[a-z][A-Za-z0-9_+.-]*:$"));
    let no_host = HOST.replace(model.trim(), "").into_owned();
    let no_query = QUERY.replace(&no_host, "").into_owned();
    let last = no_query
        .split(['/', '\\'])
        .rfind(|s| !s.is_empty())
        .unwrap_or("");
    let plain = AT.replace(last, "").into_owned();
    let plain = ODD.replace_all(&plain, "-").into_owned();
    let plain = EDGE.replace_all(&plain, "").into_owned();
    let plain: String = plain.chars().take(60).collect();
    let address_like = PORT.is_match(&plain)
        || IP.is_match(&plain)
        || DOMAIN.is_match(&plain)
        || SCHEME.is_match(&plain);
    if plain.is_empty() || address_like {
        "model".into()
    } else {
        plain
    }
}

/// Whether an id holds something shaped like a key or token (a known prefix, or a long unbroken run).
pub fn token_like(id: &str) -> bool {
    static A: LazyLock<Regex> = LazyLock::new(|| {
        re(r"(^|[^A-Za-z0-9])(sk|pk|rk|ghp|gho|xox[a-z]|AKIA|eyJ)[-_A-Za-z0-9]{12,}")
    });
    static B: LazyLock<Regex> = LazyLock::new(|| re(r"[A-Za-z0-9+_=-]{40,}"));
    A.is_match(id) || B.is_match(id)
}

pub struct SafeModel {
    pub key: String,
    pub label: String,
    pub raw: bool,
}

/// A model id as the game and the profile names may show it: a plain id as it is, else an opaque key and label made
/// from its hash; the raw id stays in the app.
pub fn safe_model(id: &str) -> SafeModel {
    static PLAIN: LazyLock<Regex> = LazyLock::new(|| re(r"^[A-Za-z0-9][A-Za-z0-9._:+/-]{0,63}$"));
    let plain = PLAIN.is_match(id)
        && !id.contains("://")
        && !id.contains("..")
        && !token_like(id)
        && model_alias(id) != "model";
    if plain {
        return SafeModel {
            key: id.into(),
            label: if id.contains('/') {
                model_alias(id)
            } else {
                id.into()
            },
            raw: false,
        };
    }
    let hash: String = Sha256::digest(id.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    SafeModel {
        key: format!("m-{}", &hash[..8]),
        label: format!("model {}", &hash[..6]),
        raw: true,
    }
}

pub fn cli_label(p: &CliProfile) -> String {
    let model = p
        .model
        .as_ref()
        .map(|m| format!(" ({})", safe_model(m).label))
        .unwrap_or_default();
    format!("{}{model} (coding CLI)", p.backend.label())
}

pub fn label_of(backend: Backend, model: &str) -> String {
    let name = if token_like(model) {
        safe_model(model).label
    } else {
        model_alias(model)
    };
    format!(
        "{name} ({})",
        if backend == Backend::Local {
            "local"
        } else {
            "OpenAI-compatible API"
        }
    )
}

pub fn same_model(a: &StoredProfile, b: &StoredProfile) -> bool {
    a.backend == b.backend && trim_url(&a.url) == trim_url(&b.url) && a.model == b.model
}

/// The model `model` at `url` as it was set up before (the block in use included): its own switches. None: never set up,
/// and it starts with them off, whatever the model in use has.
pub fn saved_model(
    config: &Config,
    backend: Backend,
    url: &str,
    model: &str,
) -> Option<StoredProfile> {
    let mut copy = config.clone();
    materialize(&mut copy);
    let url = trim_url(url);
    copy.profiles
        .into_iter()
        .flatten()
        .find(|p| p.backend == backend && trim_url(&p.url) == url && p.model == model.trim())
}

/// The local or OpenAI-compatible block in use as a profile's fields (no name yet).
pub fn legacy_block(config: &Config, backend: Backend) -> Option<StoredProfile> {
    let block = if backend == Backend::Local {
        config.local.as_ref()
    } else {
        config.openai.as_ref()
    }?;
    let model = block.model.as_ref().filter(|m| !m.is_empty())?;
    let d = if backend == Backend::Local {
        local_defaults()
    } else {
        openai_defaults()
    };
    Some(StoredProfile {
        name: String::new(),
        backend,
        local_api: block.local_api,
        url: trim_url(block.url.as_deref().unwrap_or(d.url.as_deref().unwrap())),
        model: model.clone(),
        context: block.context.or(d.context).unwrap(),
        think: block.think.or(d.think).unwrap(),
        cheats: block.cheats,
        effort: if backend == Backend::Openai {
            block.effort.clone().filter(|e| !e.is_empty())
        } else {
            None
        },
        credential: None,
    })
}

/// `base`, or `base-2`, `base-3`…, cut so that every candidate fits PROFILE_NAME_MAX.
pub fn unique_name(base: &str, taken: &mut HashSet<String>) -> String {
    let cut = |s: &str, n: usize| -> String { s.chars().take(n).collect() };
    let mut name = cut(base, PROFILE_NAME_MAX);
    let mut i = 2;
    while taken.contains(&name) {
        let suffix = format!("-{i}");
        name = format!("{}{suffix}", cut(base, PROFILE_NAME_MAX - suffix.len()));
        i += 1;
    }
    taken.insert(name.clone());
    name
}

/// The name of a detected, unsaved profile. A function of what the profile is and of the saved names only; never of the order
/// in which things were found. When the readable `base` stands for exactly this model (the id already is its own slug, so no
/// other id makes the same one) it is the name; otherwise the name is the base and `--` and a short hash of the exact identity
/// (provider, address, model id): a slug never contains `--`, so no plain name can equal a hashed one, and two ids that slug
/// alike (`vendor/a:b`, `vendor/a-b`) get different names, whichever is found first. `taken` (the saved names) is only ever
/// consulted for a real clash, which then widens the hash.
pub fn detected_name(base: &str, id: &str, identity: &str, taken: &mut HashSet<String>) -> String {
    // (A base that would be cut to fit is not exact: two long ids with the same start would exchange names.)
    named(
        base,
        slug(id) == id && base.chars().count() <= PROFILE_NAME_MAX,
        identity,
        taken,
    )
}

/// The name of a detected profile that lives on an address (a configured server's model, a local server through OpenCode): always
/// by identity, the address in it, even for a plain id: two servers that both offer `foo` are two profiles whichever is found
/// first, and neither is renamed when the other appears.
pub fn endpoint_detected_name(base: &str, identity: &str, taken: &mut HashSet<String>) -> String {
    named(base, false, identity, taken)
}

/// The name itself: `base` as it is when `exact`, else `base--<hash>` of the identity (8 hex, widened to 16 and 24 only on a real
/// clash with a saved name, then numbered). Every length is bounded, whatever the base: the base is cut to leave room for the tail.
fn named(base: &str, exact: bool, identity: &str, taken: &mut HashSet<String>) -> String {
    let cut = |s: &str, n: usize| -> String { s.chars().take(n).collect() };
    if exact {
        let name = cut(base, PROFILE_NAME_MAX);
        if !taken.contains(&name) {
            taken.insert(name.clone());
            return name;
        }
        return unique_name(&name, taken);
    }
    let hash: String = Sha256::digest(identity.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let with = |width: usize| {
        let tail = format!("--{}", &hash[..width]);
        format!(
            "{}{tail}",
            cut(base, PROFILE_NAME_MAX.saturating_sub(tail.len()))
        )
    };
    for width in [8, 16, 24] {
        let name = with(width);
        if !taken.contains(&name) {
            taken.insert(name.clone());
            return name;
        }
    }
    unique_name(&with(24), taken)
}

pub fn claude_name(key: &str) -> String {
    format!("claude-{key}")
}

/// Adds the local and OpenAI-compatible blocks in use to `config.profiles` when they aren't there yet (named once, so
/// the name stays), and refreshes a listed one's settings from them (the active settings win).
pub fn materialize(config: &mut Config) {
    let mut taken: HashSet<String> = MODEL_KEYS.iter().map(|k| claude_name(k)).collect();
    taken.extend(config.profiles.iter().flatten().map(|p| p.name.clone()));
    taken.extend(config.cli_profiles.iter().flatten().map(|p| p.name.clone()));
    let mut stored = config.profiles.take().unwrap_or_default();
    for backend in [Backend::Local, Backend::Openai] {
        let Some(block) = legacy_block(config, backend) else {
            continue;
        };
        // One API per local address, including its other saved and discovered models.
        if backend == Backend::Local {
            for profile in stored
                .iter_mut()
                .filter(|p| p.backend == backend && trim_url(&p.url) == block.url)
            {
                profile.local_api = block.local_api;
            }
        }
        if let Some(existing) = stored.iter_mut().find(|p| same_model(p, &block)) {
            existing.context = block.context;
            existing.think = block.think;
            existing.cheats = block.cheats;
            existing.effort = block.effort.clone();
        } else {
            let name = unique_name(
                &format!("{}-{}", backend.as_str(), slug(&model_alias(&block.model))),
                &mut taken,
            );
            stored.push(StoredProfile { name, ..block });
        }
    }
    config.profiles = (!stored.is_empty()).then_some(stored);
}

pub fn is_claude(config: &Config) -> bool {
    ProviderKind::of(config.provider.as_deref())
        .server()
        .is_none()
        && cli_active(config).is_none()
}

/// The active profile's name, from the settings in use.
pub fn active_name(config: &Config) -> String {
    if let Some(cli) = cli_active(config) {
        return cli.name.clone();
    }
    if is_claude(config) {
        return claude_name(&config.model);
    }
    let provider = ProviderKind::of(config.provider.as_deref());
    let backend = provider.server().unwrap_or(Backend::Openai);
    let block = legacy_block(config, backend);
    let mut copy = config.clone();
    materialize(&mut copy);
    block
        .and_then(|b| {
            copy.profiles
                .iter()
                .flatten()
                .find(|p| same_model(p, &b))
                .map(|p| p.name.clone())
        })
        .unwrap_or_default()
}

/// Profiles on an endpoint in use follow its binding: their own copy goes (one key per endpoint).
pub fn attach(config: &mut Config) {
    let endpoints = [
        endpoint_of(config, crate::credentials::Slot::Local),
        endpoint_of(config, crate::credentials::Slot::Openai),
    ];
    for s in config.profiles.iter_mut().flatten() {
        let current = &endpoints[if s.backend == Backend::Local { 0 } else { 1 }];
        if current.as_deref() == Some(trim_url(&s.url).as_str()) {
            s.credential = None;
        }
    }
}

/// Before setup changes an address: every profile on the endpoint in use keeps that endpoint's binding as its own.
pub fn detach(config: &mut Config) {
    materialize(config);
    let endpoints = [
        endpoint_of(config, crate::credentials::Slot::Local),
        endpoint_of(config, crate::credentials::Slot::Openai),
    ];
    let bindings = config.credentials.clone();
    for s in config.profiles.iter_mut().flatten() {
        let i = if s.backend == Backend::Local { 0 } else { 1 };
        let binding = bindings.as_ref().and_then(|c| c.get(&s.backend.slot()));
        if endpoints[i].as_deref() == Some(trim_url(&s.url).as_str())
            && binding.is_some_and(|b| b.endpoint == trim_url(&s.url))
        {
            s.credential = binding.cloned();
        }
    }
}

pub(crate) fn binding_of(config: &Config, p: &StoredProfile) -> Option<Binding> {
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
pub(crate) fn as_active(config: &Config, p: &StoredProfile, api_key: Option<&str>) -> Config {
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

/// A saved server profile's key: the one in memory when its address is the one in use, else read now from the credentials
/// module under its binding. Errors when the settings expect one that can't be read. `None`: no key.
pub(crate) fn stored_key(
    config: &Config,
    profile: &StoredProfile,
    options: &ConfigOptions,
) -> Result<Option<String>, ConfigError> {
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

#[cfg(test)]
mod block_tests {
    use super::*;

    #[test]
    fn a_profile_made_the_running_block_and_read_back_loses_no_setting() {
        for backend in [Backend::Local, Backend::Openai] {
            let profile = StoredProfile {
                name: String::new(),
                backend,
                local_api: LocalApi::ChatCompletions,
                url: "http://h:1/v1".into(),
                model: "m".into(),
                context: 12345,
                think: false,
                cheats: Some(true),
                effort: (backend == Backend::Openai).then(|| "low".into()),
                credential: None,
            };
            let mut config = Config::default();
            match backend {
                Backend::Local => config.local = Some(profile.block(None)),
                Backend::Openai => config.openai = Some(profile.block(None)),
            }
            assert_eq!(legacy_block(&config, backend), Some(profile));
        }
    }
}
