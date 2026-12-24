//! Addresses, and which key slot a setting uses.
use super::*;

// ---------------------------------------------------------------------------------------------------------------------
// Small helpers

pub(super) static URL_SCHEME: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"(?i)^[a-z][A-Za-z0-9_+.-]*://").unwrap());

/// JavaScript's `.length` of a string (UTF-16 units).
pub fn js_len(s: &str) -> usize {
    s.encode_utf16().count()
}

pub fn trim_url(url: &str) -> String {
    url.trim_end_matches('/').to_string()
}

/// Which model server an address is: scheme and host in lower case, this machine under one name, no trailing slash or
/// `/v1`. For comparing only: a request goes to the address as saved, and a key is bound to the address as saved.
pub fn server_identity(url: &str) -> String {
    let url = url.trim();
    let Ok(mut parsed) = url::Url::parse(url) else {
        return trim_url(url);
    };
    if matches!(parsed.host_str(), Some("localhost" | "[::1]")) {
        let _ = parsed.set_host(Some("127.0.0.1"));
    }
    let text = parsed.as_str().trim_end_matches('/');
    trim_url(text.strip_suffix("/v1").unwrap_or(text))
}

/// Which server of which backend: one entry in the list of choices and in what a look found.
pub fn endpoint_key(backend: Backend, url: &str) -> String {
    format!("{} {}", backend.as_str(), server_identity(url))
}

/// Whether `key` looks like an Anthropic API key: `sk-ant-` and at least 20 more characters.
pub fn anthropic_key_shape(key: &str) -> bool {
    key.strip_prefix("sk-ant-").is_some_and(|rest| {
        rest.len() >= 20
            && rest
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    })
}

/// An address fit for messages: no user name, password, query or fragment.
pub fn redact_url(url: &str) -> String {
    if !URL_SCHEME.is_match(url) {
        return url.to_string();
    }
    match url::Url::parse(url) {
        Ok(u) => {
            let host = u.host_str().unwrap_or("");
            let port = u.port().map(|p| format!(":{p}")).unwrap_or_default();
            let path = if u.path() == "/" { "" } else { u.path() };
            format!("{}://{host}{port}{path}", u.scheme())
        }
        Err(_) => {
            let no_user = regex::Regex::new(r"//[^/]*@")
                .unwrap()
                .replace(url, "//")
                .into_owned();
            regex::Regex::new(r"[?#].*$")
                .unwrap()
                .replace(&no_user, "")
                .into_owned()
        }
    }
}

/// Why a server address can't be used (credentials or a query in it), or None.
pub fn url_problem(url: &str) -> Option<&'static str> {
    let Ok(u) = url::Url::parse(url) else {
        return Some("that isn't a valid address (it starts with http:// or https://)");
    };
    if u.scheme() != "http" && u.scheme() != "https" {
        return Some("the address must start with http:// or https://");
    }
    if !u.username().is_empty() || u.password().is_some() {
        return Some(
            "the address has a user name or password in it; give the key on its own when asked",
        );
    }
    if u.query().is_some() || u.fragment().is_some() {
        return Some(
            "the address has a ? or # part in it; leave that out (keys are asked for separately)",
        );
    }
    None
}

/// The credential each slot holds in memory (`""`: none).
pub fn secret_of(config: &Config, slot: Slot) -> Option<Secret> {
    let v = match slot {
        Slot::Anthropic => Some(config.api_key.clone()),
        Slot::Openai => config.openai.as_ref().and_then(|b| b.api_key.clone()),
        Slot::Local => config.local.as_ref().and_then(|b| b.api_key.clone()),
        Slot::Rcon => config.rcon.as_ref().map(|r| r.password.clone()),
    };
    v.filter(|v| !v.is_empty())
}

pub fn set_secret(config: &mut Config, slot: Slot, value: Option<Secret>) {
    match slot {
        Slot::Anthropic => config.api_key = value.unwrap_or_default(),
        Slot::Rcon => {
            if let Some(r) = config.rcon.as_mut() {
                r.password = value.unwrap_or_default();
            }
        }
        Slot::Local => {
            if let Some(b) = config.local.as_mut() {
                b.api_key = value;
            }
        }
        Slot::Openai => {
            if let Some(b) = config.openai.as_mut() {
                b.api_key = value;
            }
        }
    }
}

/// Where a slot's credential is used: its key is bound to it. A block without a `url` uses the default one. None when
/// that backend isn't set up, or its address can't be read.
pub fn endpoint_of(config: &Config, slot: Slot) -> Option<String> {
    match slot {
        Slot::Anthropic => Some(ANTHROPIC_ENDPOINT.into()),
        Slot::Rcon => {
            let r = config.rcon.as_ref()?;
            (!r.host.is_empty()).then(|| format!("{}:{}", r.host, r.port))
        }
        Slot::Local | Slot::Openai => {
            let block = if slot == Slot::Local {
                config.local.as_ref()
            } else {
                config.openai.as_ref()
            }?;
            let url = match &block.url {
                Some(u) => u.clone(),
                None => (if slot == Slot::Local {
                    LOCAL_URL
                } else {
                    OPENAI_URL
                })
                .to_string(),
            };
            (!url.is_empty()).then(|| trim_url(&url))
        }
    }
}

/// The endpoint a slot's variable is used for without being confirmed in setup.
pub fn default_endpoint(slot: Slot) -> String {
    match slot {
        Slot::Anthropic => ANTHROPIC_ENDPOINT.into(),
        Slot::Local => trim_url(LOCAL_URL),
        Slot::Openai => trim_url(OPENAI_URL),
        Slot::Rcon => format!("{RCON_HOST}:{RCON_PORT}"),
    }
}

/// The coding CLI profile that's the active one, if any.
pub fn cli_active(config: &Config) -> Option<&CliProfile> {
    let name = config.active_profile.as_ref()?;
    config
        .cli_profiles
        .as_ref()?
        .iter()
        .find(|p| &p.name == name)
}

/// Which kind of model `provider` names in the settings. Anything unnamed or unknown is Claude.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderKind {
    Anthropic,
    Local,
    Openai,
    Cli,
}

impl ProviderKind {
    pub fn of(name: Option<&str>) -> ProviderKind {
        match name {
            Some("local") => ProviderKind::Local,
            Some("openai") => ProviderKind::Openai,
            Some("cli") => ProviderKind::Cli,
            _ => ProviderKind::Anthropic,
        }
    }

    /// The server backend, for a model reached at an address.
    pub fn server(self) -> Option<Backend> {
        match self {
            ProviderKind::Local => Some(Backend::Local),
            ProviderKind::Openai => Some(Backend::Openai),
            ProviderKind::Anthropic | ProviderKind::Cli => None,
        }
    }

    /// The slot its key is in (a coding CLI has its own login: the Claude slot is what's left).
    pub fn slot(self) -> Slot {
        self.server().map_or(Slot::Anthropic, Backend::slot)
    }
}

/// The slot the active backend's key is in.
pub fn active_slot(config: &Config) -> Slot {
    ProviderKind::of(config.provider.as_deref()).slot()
}

pub(super) fn wanted_slots(config: &Config) -> Vec<Slot> {
    if cli_active(config).is_some() {
        vec![Slot::Rcon]
    } else {
        vec![active_slot(config), Slot::Rcon]
    }
}
