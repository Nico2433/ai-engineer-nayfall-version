//! Settings and persistence: config.json (no secrets), the credentials it binds, and their migration. Port of
//! app/src/config.ts with the same data folder, file names, appId, binding generations and variables, so the Bun
//! app and this one read each other's files.
use crate::credentials::{
    Credentials, CredentialsOptions, Env, FilePut, From as Src, NO_KEYRING, PutResult, SLOTS, Slot,
    WriteOptions, credential_name, new_generation, write_private,
};
use crate::store::{NoStore, SecretStore, os_store};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};

pub const MODEL_KEYS: [&str; 3] = ["sonnet", "haiku", "opus"];
pub const DEFAULT_MODEL: &str = "sonnet";

/// (key, id, label) of the Claude models; the first is the default. Prices come with the Claude adapter.
pub const MODELS: [(&str, &str, &str); 3] = [
    (
        "sonnet",
        "claude-sonnet-5-5",
        "Claude Sonnet 5.5 (recommended)",
    ),
    (
        "haiku",
        "claude-haiku-5-5",
        "Claude Haiku 5.5 (by far the cheapest, less capable)",
    ),
    (
        "opus",
        "claude-opus-5-5",
        "Claude Opus 5.5 (smartest, about twice Sonnet's price)",
    ),
];

pub fn is_effort(value: &str) -> bool {
    matches!(value, "low" | "medium" | "high")
}

pub const LOCAL_URL: &str = "http://localhost:11434";
pub const LOCAL_MODEL: &str = "qwen3:4b";
pub const LOCAL_CONTEXT: i64 = 16384;
pub const OPENAI_URL: &str = "https://api.openai.com/v1";
pub const OPENAI_MODEL: &str = "gpt-5-mini";
pub const OPENAI_CONTEXT: i64 = 128000;

pub const HUMOR_LABELS: [&str; 4] = [
    "None: all business",
    "Dry: the odd understated remark",
    "Witty: a good-humored companion (recommended)",
    "Comedian: jokes, puns and banter",
];
pub const DEFAULT_HUMOR: i64 = 2;

/// Claude's API: its key is only ever sent here.
pub const ANTHROPIC_ENDPOINT: &str = "https://api.anthropic.com";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Saved,
    Env,
    None,
}

/// Which credential a slot uses, bound to the endpoint it's for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Binding {
    pub endpoint: String,
    pub source: Source,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(
        default,
        rename = "envAllowed",
        skip_serializing_if = "Option::is_none"
    )]
    pub env_allowed: Option<bool>,
}

impl Binding {
    pub fn new(endpoint: &str, source: Source) -> Binding {
        Binding {
            endpoint: endpoint.into(),
            source,
            id: None,
            env_allowed: None,
        }
    }
}

/// The inference API used by a Local server.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LocalApi {
    #[default]
    Messages,
    ChatCompletions,
}

impl LocalApi {
    fn is_messages(&self) -> bool {
        *self == Self::Messages
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Messages => "Messages",
            Self::ChatCompletions => "Chat Completions",
        }
    }
}

/// A local or OpenAI-compatible model block. Missing optional fields get defaults in `normalize`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LocalModel {
    #[serde(
        default,
        rename = "localApi",
        skip_serializing_if = "LocalApi::is_messages"
    )]
    pub local_api: LocalApi,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub think: Option<bool>,
    #[serde(default, rename = "apiKey", skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cheats: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

pub fn local_defaults() -> LocalModel {
    LocalModel {
        url: Some(LOCAL_URL.into()),
        model: Some(LOCAL_MODEL.into()),
        context: Some(LOCAL_CONTEXT),
        think: Some(true),
        ..Default::default()
    }
}

pub fn openai_defaults() -> LocalModel {
    LocalModel {
        url: Some(OPENAI_URL.into()),
        model: Some(OPENAI_MODEL.into()),
        context: Some(OPENAI_CONTEXT),
        think: Some(false),
        ..Default::default()
    }
}

impl LocalModel {
    /// `{...defaults, ...self}`: the file's own fields win.
    pub fn with_defaults(mut self, d: LocalModel) -> LocalModel {
        self.url = self.url.or(d.url);
        self.model = self.model.or(d.model);
        self.context = self.context.or(d.context);
        self.think = self.think.or(d.think);
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Backend {
    Local,
    Openai,
}

impl Backend {
    pub fn slot(self) -> Slot {
        match self {
            Backend::Local => Slot::Local,
            Backend::Openai => Slot::Openai,
        }
    }
    pub fn as_str(self) -> &'static str {
        self.slot().as_str()
    }
}

/// A local or OpenAI-compatible model set up before, kept to switch back to (profiles.rs). Never holds a key.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StoredProfile {
    pub name: String,
    pub backend: Backend,
    #[serde(
        default,
        rename = "localApi",
        skip_serializing_if = "LocalApi::is_messages"
    )]
    pub local_api: LocalApi,
    pub url: String,
    pub model: String,
    pub context: i64,
    pub think: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cheats: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential: Option<Binding>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CliKind {
    #[serde(rename = "claude-code")]
    ClaudeCode,
    #[serde(rename = "codex")]
    Codex,
    #[serde(rename = "opencode")]
    OpenCode,
}

pub const CLI_KINDS: [CliKind; 3] = [CliKind::ClaudeCode, CliKind::Codex, CliKind::OpenCode];

impl CliKind {
    pub fn as_str(self) -> &'static str {
        match self {
            CliKind::ClaudeCode => "claude-code",
            CliKind::Codex => "codex",
            CliKind::OpenCode => "opencode",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            CliKind::ClaudeCode => "Claude Code",
            CliKind::Codex => "Codex",
            CliKind::OpenCode => "OpenCode",
        }
    }
    pub fn command(self) -> &'static str {
        match self {
            CliKind::ClaudeCode => "claude",
            CliKind::Codex => "codex",
            CliKind::OpenCode => "opencode",
        }
    }
    pub fn parse(s: &str) -> Option<CliKind> {
        CLI_KINDS.into_iter().find(|k| k.as_str() == s)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OpencodeLocal {
    pub url: String,
}

/// A coding CLI the owner can have play the engineer (cli/): on their own login, so no key.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CliProfile {
    pub name: String,
    pub backend: CliKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(
        default,
        rename = "allowManagedPolicy",
        skip_serializing_if = "Option::is_none"
    )]
    pub allow_managed_policy: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cheats: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(
        default,
        rename = "opencodeLocal",
        skip_serializing_if = "Option::is_none"
    )]
    pub opencode_local: Option<OpencodeLocal>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RconSettings {
    pub host: String,
    pub port: i64,
    #[serde(default)]
    pub password: String,
}

/// config.json in memory. Credentials (`api_key`, `local.api_key`, `openai.api_key`, `rcon.password`) are only in
/// memory: they live in the OS credential store, not in config.json.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Config {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local: Option<LocalModel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub openai: Option<LocalModel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profiles: Option<Vec<StoredProfile>>,
    #[serde(
        default,
        rename = "cliProfiles",
        skip_serializing_if = "Option::is_none"
    )]
    pub cli_profiles: Option<Vec<CliProfile>>,
    #[serde(
        default,
        rename = "profileCheats",
        skip_serializing_if = "Option::is_none"
    )]
    pub profile_cheats: Option<IndexMap<String, bool>>,
    #[serde(
        default,
        rename = "activeProfile",
        skip_serializing_if = "Option::is_none"
    )]
    pub active_profile: Option<String>,
    #[serde(default, rename = "apiKey")]
    pub api_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credentials: Option<IndexMap<Slot, Binding>>,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub effort: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub humor: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rcon: Option<RconSettings>,
    #[serde(default, rename = "appId")]
    pub app_id: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

// ---------------------------------------------------------------------------------------------------------------------
// Paths

pub fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn base_dir() -> PathBuf {
    let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    if let Some(home) = var("AI_ENGINEER_HOME") {
        return home.into();
    }
    if cfg!(windows) {
        var("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| home_dir().join("AppData").join("Roaming"))
            .join("ai-engineer")
    } else if cfg!(target_os = "macos") {
        home_dir()
            .join("Library")
            .join("Application Support")
            .join("ai-engineer")
    } else {
        var("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home_dir().join(".config"))
            .join("ai-engineer")
    }
}

/// Per-user data folder: config, conversations. Created unless `create` is false.
pub fn data_dir(create: bool) -> PathBuf {
    let base = base_dir();
    if create {
        let _ = std::fs::create_dir_all(&base);
    }
    base
}

// ---------------------------------------------------------------------------------------------------------------------
// Errors and options

/// A credential the settings say exists couldn't be read: never treated as "no key". Carries no values.
#[derive(Debug, Clone)]
pub enum ConfigError {
    Credential {
        slot: Slot,
        message: String,
    },
    /// Saving the settings failed; the old settings and credentials were left as they were.
    Save(String),
    /// config.json exists but isn't a usable settings file.
    Invalid(String),
}

impl ConfigError {
    pub fn credential(slot: Slot, why: &str) -> ConfigError {
        ConfigError::Credential {
            slot,
            message: format!(
                "Couldn't get the {} ({why}). Unlock your system's keyring (credential store), set {} for this run, or start the app with --setup to enter it again.",
                slot.label(),
                slot.env_var()
            ),
        }
    }
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConfigError::Credential { message, .. } => f.write_str(message),
            ConfigError::Save(m) | ConfigError::Invalid(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for ConfigError {}

pub type Warn = Arc<dyn Fn(&str) + Send + Sync>;

#[derive(Clone, Default)]
pub struct ConfigOptions {
    /// The OS credential store; tests pass their own.
    pub store: Option<Arc<dyn SecretStore>>,
    pub env: Option<Env>,
    /// Where warnings go (they never contain a credential). Default: stderr.
    pub warn: Option<Warn>,
    /// Read only: no migration, nothing written, no folder created.
    pub read_only: bool,
    /// The slots to read (default: the active backend's and RCON's).
    pub slots: Option<Vec<Slot>>,
    /// For setup: a credential that can't be read is left empty with a warning instead of an error.
    pub lenient: bool,
    pub timeout: Option<std::time::Duration>,
    pub write: WriteOptions,
    /// Overrides the data folder (tests); default `data_dir()`.
    pub data_dir: Option<PathBuf>,
    /// Overrides the PATH the coding CLIs are looked for on (tests); default the process's.
    pub cli_path: Option<String>,
    /// Overrides the user's home for the start-with-the-OS files (tests); default the real one.
    pub os_home: Option<PathBuf>,
}

impl ConfigOptions {
    pub fn dir(&self, create: bool) -> PathBuf {
        match &self.data_dir {
            Some(d) => {
                if create {
                    let _ = std::fs::create_dir_all(d);
                }
                d.clone()
            }
            None => data_dir(create),
        }
    }
    pub fn config_file(&self, create: bool) -> PathBuf {
        self.dir(create).join("config.json")
    }
    pub fn env(&self) -> Env {
        self.env.clone().unwrap_or_else(Env::process)
    }
    pub fn warn(&self, line: &str) {
        match &self.warn {
            Some(w) => w(line),
            None => eprintln!("{line}"),
        }
    }
    pub fn is_windows(&self) -> bool {
        self.write.is_windows()
    }
    pub fn credentials(&self) -> Credentials {
        let env = self.env();
        let store: Arc<dyn SecretStore> = match &self.store {
            Some(s) => s.clone(),
            None if env.get(NO_KEYRING) == Some("1") => Arc::new(NoStore),
            None => Arc::from(os_store(crate::credentials::SERVICE)),
        };
        Credentials::new(CredentialsOptions {
            store,
            dir: self.dir(!self.read_only),
            env,
            timeout: self.timeout,
            write: self.write.clone(),
        })
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Small helpers (config.ts)

static URL_SCHEME: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"(?i)^[a-z][A-Za-z0-9_+.-]*://").unwrap());

/// JavaScript's `.length` of a string (UTF-16 units).
pub fn js_len(s: &str) -> usize {
    s.encode_utf16().count()
}

pub fn trim_url(url: &str) -> String {
    url.trim_end_matches('/').to_string()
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
pub fn secret_of(config: &Config, slot: Slot) -> Option<String> {
    let v = match slot {
        Slot::Anthropic => Some(config.api_key.clone()),
        Slot::Openai => config.openai.as_ref().and_then(|b| b.api_key.clone()),
        Slot::Local => config.local.as_ref().and_then(|b| b.api_key.clone()),
        Slot::Rcon => config.rcon.as_ref().map(|r| r.password.clone()),
    };
    v.filter(|v| !v.is_empty())
}

pub fn set_secret(config: &mut Config, slot: Slot, value: Option<String>) {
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
        Slot::Rcon => "127.0.0.1:27015".into(),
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

/// The slot the active backend's key is in.
pub fn active_slot(config: &Config) -> Slot {
    match config.provider.as_deref() {
        Some("local") => Slot::Local,
        Some("openai") => Slot::Openai,
        _ => Slot::Anthropic,
    }
}

fn wanted_slots(config: &Config) -> Vec<Slot> {
    if cli_active(config).is_some() {
        vec![Slot::Rcon]
    } else {
        vec![active_slot(config), Slot::Rcon]
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Profile validation (config.ts checkProfile & co)

pub const PROFILE_NAME_MAX: usize = 64;
static PROFILE_NAME: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"^[a-z0-9][a-z0-9._-]*$").unwrap());
static LOCAL_MODEL_ID: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"^local/[A-Za-z0-9_.:+-]{1,100}$").unwrap());

/// JavaScript `Number.isInteger` on a JSON value.
pub fn as_integer(v: &Value) -> Option<i64> {
    if let Some(i) = v.as_i64() {
        return Some(i);
    }
    let f = v.as_f64()?;
    (f.fract() == 0.0 && f.abs() < 9e15).then_some(f as i64)
}

fn check_binding(value: &Value, url: &str) -> Result<Binding, String> {
    let invalid = || "its key binding isn't valid".to_string();
    let b = value.as_object().ok_or_else(invalid)?;
    let source = match b.get("source").and_then(Value::as_str) {
        Some("saved") => Source::Saved,
        Some("env") => Source::Env,
        Some("none") => Source::None,
        _ => return Err(invalid()),
    };
    let endpoint = b
        .get("endpoint")
        .and_then(Value::as_str)
        .filter(|e| url_problem(e).is_none());
    let Some(endpoint) = endpoint else {
        return Err("its key binding's address can't be used".into());
    };
    if trim_url(endpoint) != url {
        return Err("its key binding is for another address".into());
    }
    let mut binding = Binding::new(url, source);
    match b.get("id") {
        None => {}
        Some(Value::String(s)) if !s.is_empty() => binding.id = Some(s.clone()),
        Some(_) => return Err(invalid()),
    }
    match b.get("envAllowed") {
        None => {}
        Some(Value::Bool(true)) => binding.env_allowed = Some(true),
        Some(_) => return Err(invalid()),
    }
    Ok(binding)
}

fn valid_profile_name(name: &Value) -> Option<&str> {
    name.as_str()
        .filter(|n| js_len(n) <= PROFILE_NAME_MAX && PROFILE_NAME.is_match(n))
}

/// A stored profile with only its known fields, or why it can't be used.
pub fn check_profile(value: &Value) -> Result<StoredProfile, String> {
    let p = value.as_object().ok_or("it isn't a profile")?;
    let name = p.get("name").and_then(valid_profile_name).filter(|n| !n.starts_with("claude-")).ok_or_else(|| {
        format!("its name isn't a lowercase name of at most {PROFILE_NAME_MAX} letters, digits, \".\", \"_\" or \"-\" (and not claude-…)")
    })?;
    let backend = match p.get("backend").and_then(Value::as_str) {
        Some("local") => Backend::Local,
        Some("openai") => Backend::Openai,
        _ => return Err("its backend isn't \"local\" or \"openai\"".into()),
    };
    let url_raw = p
        .get("url")
        .and_then(Value::as_str)
        .filter(|u| url_problem(u).is_none())
        .ok_or("its address can't be used")?;
    let model = p
        .get("model")
        .and_then(Value::as_str)
        .filter(|m| !m.trim().is_empty() && js_len(m) <= 200)
        .ok_or("it has no model name")?;
    let defaults = if backend == Backend::Local {
        local_defaults()
    } else {
        openai_defaults()
    };
    let url = trim_url(url_raw);
    let mut profile = StoredProfile {
        name: name.into(),
        backend,
        local_api: match p.get("localApi") {
            Some(api) if backend == Backend::Local => serde_json::from_value(api.clone())
                .map_err(|_| "its localApi isn't \"messages\" or \"chat-completions\"")?,
            _ => LocalApi::default(),
        },
        url: url.clone(),
        model: model.into(),
        context: p
            .get("context")
            .and_then(as_integer)
            .filter(|c| *c > 0)
            .unwrap_or(defaults.context.unwrap()),
        think: p
            .get("think")
            .and_then(Value::as_bool)
            .unwrap_or(defaults.think.unwrap()),
        cheats: p.get("cheats").and_then(Value::as_bool),
        effort: None,
        credential: None,
    };
    if backend == Backend::Openai {
        profile.effort = p
            .get("effort")
            .and_then(Value::as_str)
            .filter(|e| is_effort(e))
            .map(String::from);
    }
    // Only a missing field is "no binding": a JSON null is a declared (invalid) one, as in the TS.
    if let Some(c) = p.get("credential") {
        profile.credential = Some(check_binding(c, &url)?);
    }
    Ok(profile)
}

/// A coding CLI profile with only its known fields, or why it can't be used.
pub fn check_cli_profile(value: &Value) -> Result<CliProfile, String> {
    let p = value.as_object().ok_or("it isn't a profile")?;
    let name = p
        .get("name")
        .and_then(valid_profile_name)
        .filter(|n| !(n.starts_with("claude-") && MODEL_KEYS.contains(&&n[7..])))
        .ok_or_else(|| {
            format!("its name isn't a lowercase name of at most {PROFILE_NAME_MAX} letters, digits, \".\", \"_\" or \"-\" (and not a Claude model's)")
        })?;
    let backend = p
        .get("backend")
        .and_then(Value::as_str)
        .and_then(CliKind::parse)
        .ok_or_else(|| {
            format!(
                "its backend isn't one of {}",
                CLI_KINDS.map(|k| k.as_str()).join(", ")
            )
        })?;
    match p.get("model") {
        None => {}
        Some(Value::String(m))
            if !m.trim().is_empty()
                && js_len(m) <= 200
                && !m.trim().chars().any(char::is_whitespace) => {}
        Some(_) => return Err("its model isn't a model name".into()),
    }
    if let Some(v) = p.get("allowManagedPolicy")
        && *v != Value::Bool(true)
    {
        return Err("its allowManagedPolicy isn't true".into());
    }
    let mut profile = CliProfile {
        name: name.into(),
        backend,
        model: p
            .get("model")
            .and_then(Value::as_str)
            .map(|m| m.trim().to_string()),
        allow_managed_policy: None,
        cheats: None,
        effort: None,
        opencode_local: None,
    };
    if let Some(local) = p.get("opencodeLocal") {
        if backend != CliKind::OpenCode {
            return Err("only OpenCode can use a local server".into());
        }
        let url = local
            .get("url")
            .and_then(Value::as_str)
            .filter(|u| url_problem(u).is_none());
        let Some(url) = url else {
            return Err("its local server's address can't be used".into());
        };
        if !profile
            .model
            .as_deref()
            .is_some_and(|m| LOCAL_MODEL_ID.is_match(m))
        {
            return Err("its model must be \"local/<model name>\" for a local server".into());
        }
        profile.opencode_local = Some(OpencodeLocal { url: trim_url(url) });
    }
    if p.get("allowManagedPolicy") == Some(&Value::Bool(true)) {
        profile.allow_managed_policy = Some(true);
    }
    if let Some(c) = p.get("cheats") {
        profile.cheats = Some(c.as_bool().ok_or("its cheats isn't true or false")?);
    }
    if let Some(e) = p.get("effort") {
        match e.as_str() {
            Some(e) if is_effort(e) => profile.effort = Some(e.into()),
            _ => return Err("its effort isn't low, medium or high".into()),
        }
    }
    Ok(profile)
}

fn label_of_entry(raw: &Value, index: usize) -> String {
    match raw.get("name").and_then(valid_profile_name) {
        Some(n) => format!("\"{n}\""),
        None => format!("number {}", index + 1),
    }
}

/// What's wrong with a settings file's coding CLI profiles, one line each.
pub fn cli_problems(list: Option<&Value>, others: &[String]) -> Vec<String> {
    let Some(list) = list else { return vec![] };
    let Some(items) = list.as_array() else {
        return vec!["\"cliProfiles\" isn't a list".into()];
    };
    let mut names: HashSet<String> = others.iter().cloned().collect();
    let mut out = vec![];
    for (i, p) in items.iter().enumerate() {
        let label = label_of_entry(p, i);
        match check_cli_profile(p) {
            Err(problem) => out.push(format!("coding CLI profile {label}: {problem}")),
            Ok(c) => {
                if names.contains(&c.name) {
                    out.push(format!(
                        "coding CLI profile {label}: another profile has the same name"
                    ));
                } else {
                    names.insert(c.name);
                }
            }
        }
    }
    out
}

/// What's wrong with a settings file's profiles, one line each, duplicates included.
pub fn profile_problems(list: Option<&Value>) -> Vec<String> {
    let Some(list) = list else { return vec![] };
    let Some(items) = list.as_array() else {
        return vec!["\"profiles\" isn't a list".into()];
    };
    let mut names: HashSet<String> = HashSet::new();
    let mut out = vec![];
    for (i, p) in items.iter().enumerate() {
        let label = label_of_entry(p, i);
        match check_profile(p) {
            Err(problem) => out.push(format!("model profile {label}: {problem}")),
            Ok(c) => {
                if names.contains(&c.name) {
                    out.push(format!(
                        "model profile {label}: another one has the same name"
                    ));
                } else {
                    names.insert(c.name);
                }
            }
        }
    }
    out
}

fn typed_to_value<T: Serialize>(list: &Option<Vec<T>>) -> Option<Value> {
    list.as_ref().map(|l| serde_json::to_value(l).unwrap())
}

// ---------------------------------------------------------------------------------------------------------------------
// Reading

/// config.json's text as the settings plus the raw profile lists (which `normalize` checks entry by entry).
struct Parsed {
    config: Config,
    raw_profiles: Option<Value>,
    raw_cli: Option<Value>,
    raw_cheats: Option<Value>,
}

fn parse(value: Value) -> Result<Option<Parsed>, ConfigError> {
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

fn valid_profiles(raw: Option<&Value>) -> Vec<StoredProfile> {
    let mut names = HashSet::new();
    raw.and_then(Value::as_array)
        .map(|a| a.as_slice())
        .unwrap_or(&[])
        .iter()
        .filter_map(|p| check_profile(p).ok())
        .filter(|c| names.insert(c.name.clone()))
        .collect()
}

fn normalize(p: &mut Parsed, options: &ConfigOptions) {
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
    let clis: Vec<CliProfile> = p
        .raw_cli
        .as_ref()
        .and_then(Value::as_array)
        .map(|a| a.as_slice())
        .unwrap_or(&[])
        .iter()
        .filter_map(|v| check_cli_profile(v).ok())
        .filter(|c| cli_names.insert(c.name.clone()))
        .collect();
    config.cli_profiles = (!clis.is_empty()).then_some(clis);
}

/// A credential's lookup result: its value, or why the settings expect one that couldn't be read.
#[derive(Debug, Default, Clone)]
pub struct Found {
    pub value: Option<String>,
    pub missing: Option<String>,
}

fn resolve_slot(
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
            "{} is set but isn't used for {} until you confirm it in --setup.",
            slot.env_var(),
            redact_url(&endpoint)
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
            "it was set up for {}, and the address is now {}; run --setup to give one for the new address",
            redact_url(&binding.endpoint),
            redact_url(&endpoint)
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
            "the credential store and {file} hold different ones; run --setup to choose one"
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
            && matches!(creds.put(&name, &value), PutResult::Stored { .. })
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
    resolve_slot(&options.credentials(), config, slot, options)
}

/// Makes sure the active backend's key and the RCON password are there before the app starts. Errors when one the
/// settings expect can't be read, or a required one is missing.
pub fn ensure_usable(config: &mut Config, options: &ConfigOptions) -> Result<(), ConfigError> {
    let creds = options.credentials();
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

/// config.json's contents: everything but the credentials, except `plain` (ones not stored anywhere else yet).
fn sanitized(config: &Config, plain: &HashMap<Slot, String>) -> Result<Value, String> {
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

fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap()
}

/// Moves credentials an older config.json holds in plaintext: every one of them put in the OS store under a fresh
/// generation and read back, else (not on Windows) the private credentials.json; then config.json rewritten without
/// them, last. Anything that can't be mapped, a mismatch or a failed write removes what was written and leaves
/// config.json as it was; the next start tries again.
fn migrate(
    creds: &Credentials,
    config: &mut Config,
    raw_profiles: Option<&Value>,
    raw_cli: Option<&Value>,
    options: &ConfigOptions,
) {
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
        let put = creds.put(&name, &value);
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
                match creds.put_file(&name, &value) {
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
    // The problems TS raises inside `sanitized` (a coding CLI profile list that isn't valid) keep config.json as is.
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
    if let Err(error) = write_private(&options.config_file(true), &text, &options.write) {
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
    let path = options.config_file(!options.read_only);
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
    let creds = options.credentials();

    // Plaintext credentials an older version left: used as they are this time, moved out of the file.
    let mut values: HashMap<Slot, Option<String>> = HashMap::new();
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

// ---------------------------------------------------------------------------------------------------------------------
// Saving

/// What setup decided for a credential: a new value to save, the slot's variable only (never stored), or none.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Value(String),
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
    let creds = o.credentials();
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
    let mut plain: HashMap<Slot, String> = HashMap::new();
    let mut on_disk: Option<Parsed> = None;
    match std::fs::read_to_string(o.config_file(false)) {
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
        let put = creds.put(&name, value);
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
                match creds.put_file(&name, value) {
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
    if let Err(error) = write_private(&o.config_file(true), &text, &o.write) {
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

pub fn config_path(options: &ConfigOptions) -> PathBuf {
    options.config_file(false)
}

// ---------------------------------------------------------------------------------------------------------------------
// Claude models: capabilities and prices (dollars per million tokens)

/// `cache_write` is the 5-minute rate; 1-hour writes cost 2x input.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Price {
    pub input: f64,
    pub output: f64,
    pub cache_read: f64,
    pub cache_write: f64,
}

pub struct ModelInfo {
    pub key: &'static str,
    pub id: &'static str,
    pub label: &'static str,
    pub updates: bool,
    pub fallback: bool,
    pub price: Price,
    /// Prompts over 100K tokens cost this instead.
    pub long_prompt: Option<Price>,
}

/// The price table's version (dollars per million tokens as published; bump it with any price or model change).
pub const PRICES_VERSION: &str = "2026-12-03";

pub const MODEL_INFO: [ModelInfo; 3] = [
    ModelInfo {
        key: "sonnet",
        id: "claude-sonnet-5-5",
        label: "Claude Sonnet 5.5 (recommended)",
        updates: true,
        fallback: true,
        price: Price {
            input: 2.0,
            output: 10.0,
            cache_read: 0.2,
            cache_write: 2.5,
        },
        long_prompt: None,
    },
    ModelInfo {
        key: "haiku",
        id: "claude-haiku-5-5",
        label: "Claude Haiku 5.5 (by far the cheapest, less capable)",
        updates: false,
        fallback: false,
        price: Price {
            input: 0.1,
            output: 0.5,
            cache_read: 0.01,
            cache_write: 0.125,
        },
        long_prompt: Some(Price {
            input: 0.5,
            output: 2.5,
            cache_read: 0.05,
            cache_write: 0.625,
        }),
    },
    ModelInfo {
        key: "opus",
        id: "claude-opus-5-5",
        label: "Claude Opus 5.5 (smartest, about twice Sonnet's price)",
        updates: true,
        fallback: true,
        price: Price {
            input: 4.0,
            output: 20.0,
            cache_read: 0.2,
            cache_write: 5.0,
        },
        long_prompt: None,
    },
];

pub fn model_info(key: &str) -> &'static ModelInfo {
    MODEL_INFO
        .iter()
        .find(|m| m.key == key)
        .unwrap_or(&MODEL_INFO[0])
}

const HOUR_WRITE: f64 = 2.0;

/// Estimated dollars for one response. `model` is the id that answered (it can differ after a fallback).
pub fn cost_of(model: &str, fallback: &str, usage: Option<&Value>) -> f64 {
    let Some(usage) = usage.filter(|u| u.is_object()) else {
        return 0.0;
    };
    let entry = MODEL_INFO
        .iter()
        .find(|m| m.id == model)
        .unwrap_or_else(|| model_info(fallback));
    let n = |v: &Value| v.as_f64().unwrap_or(0.0);
    let input = n(&usage["input_tokens"]);
    let output = n(&usage["output_tokens"]);
    let cache_read = n(&usage["cache_read_input_tokens"]);
    let cache_write = n(&usage["cache_creation_input_tokens"]);
    let prompt = input + cache_read + cache_write;
    let price = match entry.long_prompt {
        Some(p) if prompt > 100_000.0 => p,
        _ => entry.price,
    };
    let hour_write = n(&usage["cache_creation"]["ephemeral_1h_input_tokens"]).min(cache_write);
    (input * price.input
        + output * price.output
        + cache_read * price.cache_read
        + (cache_write - hour_write) * price.cache_write
        + hour_write * price.input * HOUR_WRITE)
        / 1_000_000.0
}
