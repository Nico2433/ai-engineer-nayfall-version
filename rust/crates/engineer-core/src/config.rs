//! Settings and persistence: config.json (no secrets), the credentials it binds, and their migration. The data folder,
//! file names, appId, binding generations and variables are the format older versions of the app wrote, so their files load.
use crate::credentials::{
    Credentials, CredentialsOptions, Env, FilePut, From as Src, NO_KEYRING, PutResult, SLOTS, Slot,
    WriteOptions, credential_name, new_generation, write_private,
};
use crate::secret::Secret;
use crate::store::{NoStore, SecretStore, os_store};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};

mod check;
mod load;
mod models;
mod parse;
mod provider;
mod save;
mod slots;
pub use check::*;
pub use load::*;
pub use models::*;
pub use parse::*;
pub use provider::*;
pub use save::*;
pub use slots::*;

/// The Claude models' short names, in the order of `MODEL_INFO`, the one table of them.
pub const MODEL_KEYS: [&str; 3] = [MODEL_INFO[0].key, MODEL_INFO[1].key, MODEL_INFO[2].key];
pub const DEFAULT_MODEL: &str = "sonnet";

/// The least context a server's model may be set up with, in tokens.
pub const MIN_CONTEXT: i64 = 8192;

/// Why `tokens` can't be a model's context, if it can't.
pub fn context_problem(tokens: i64) -> Option<String> {
    (tokens < MIN_CONTEXT).then(|| format!("The context length is at least {MIN_CONTEXT} tokens."))
}

/// The reasoning efforts a setting may name.
pub const EFFORTS: [&str; 3] = ["low", "medium", "high"];

pub fn is_effort(value: &str) -> bool {
    EFFORTS.contains(&value)
}

pub const LOCAL_URL: &str = "http://localhost:11434";
pub const LOCAL_MODEL: &str = "qwen3.5:9b";
/// The least a local model can play with: the instructions, the tools and the room for a reply take about 26K (room.rs).
pub const LOCAL_CONTEXT: i64 = 32768;
/// The context length's label in the window's forms for a local server.
pub const LOCAL_CONTEXT_LABEL: &str = "Context length (tokens; 48K or more is best, 32K the least)";
pub const OPENAI_URL: &str = "https://api.openai.com/v1";
pub const OPENAI_MODEL: &str = "gpt-6-luna";
pub const OPENAI_CONTEXT: i64 = 128000;

/// The humor levels as buttons name them, in the order of `HUMOR_LABELS`.
pub const HUMOR_NAMES: [&str; 4] = ["None", "Dry", "Witty", "Banter"];
pub const HUMOR_LABELS: [&str; 4] = [
    "None: all business",
    "Dry: the odd understated remark",
    "Witty: a good-humored companion (recommended)",
    "Comedian: jokes, puns and banter",
];
pub const DEFAULT_HUMOR: i64 = 2;

/// Claude's API: its key is only ever sent here.
/// Where Factorio's RCON is looked for until told otherwise.
pub const RCON_HOST: &str = "127.0.0.1";
pub const RCON_PORT: u16 = 27015;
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
    pub api_key: Option<Secret>,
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

impl StoredProfile {
    /// The settings block that runs this profile (its address without a trailing slash), with `key` when it takes one.
    pub fn block(&self, key: Option<&str>) -> LocalModel {
        LocalModel {
            local_api: self.local_api,
            url: Some(trim_url(&self.url)),
            model: Some(self.model.clone()),
            context: Some(self.context),
            think: Some(self.think),
            cheats: self.cheats,
            effort: self.effort.clone(),
            api_key: key.map(Secret::from),
            ..Default::default()
        }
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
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
    /// The model's effort is two keys in the file, for 0.2.79's sake (it refuses a profile whose `effort` it doesn't know):
    /// read them with `level` and write them with `set_level`, never directly.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(
        default,
        rename = "modelEffort",
        skip_serializing_if = "Option::is_none"
    )]
    pub model_effort: Option<String>,
    #[serde(
        default,
        rename = "opencodeLocal",
        skip_serializing_if = "Option::is_none"
    )]
    pub opencode_local: Option<OpencodeLocal>,
}

impl CliProfile {
    /// The profile's own effort. `effort` wins when both keys are there: this app writes only one, so 0.2.79 added it since.
    pub fn level(&self) -> Option<&str> {
        self.effort.as_deref().or(self.model_effort.as_deref())
    }

    /// The words 0.2.79 knows go where it reads them; any other where it doesn't look.
    pub fn set_level(&mut self, level: Option<&str>) {
        let old = level.is_some_and(is_effort);
        self.effort = level.filter(|_| old).map(String::from);
        self.model_effort = level.filter(|_| !old).map(String::from);
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RconSettings {
    pub host: String,
    pub port: i64,
    #[serde(default)]
    pub password: Secret,
}

/// How the engineer works and talks, whichever model plays it: the settings that change nothing else, so an engineer takes
/// them between two turns as it is.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Manner {
    /// How much it reasons, where the model takes a level: one of `EFFORTS`.
    #[serde(default)]
    pub effort: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub humor: Option<i64>,
}

impl Manner {
    pub fn new(effort: &str, humor: Option<i64>) -> Manner {
        Manner {
            effort: effort.into(),
            humor,
        }
    }

    /// The humor as an index in `HUMOR_LABELS`.
    pub fn level(&self) -> usize {
        self.humor.unwrap_or(DEFAULT_HUMOR).clamp(0, 3) as usize
    }
}

impl RconSettings {
    /// What a connection is made with. Err: the saved port is no port (another one mustn't be tried in its place).
    pub fn options(&self) -> Result<crate::rcon::RconOptions, String> {
        let port = u16::try_from(self.port).ok().filter(|p| *p > 0);
        let port = port.ok_or_else(|| {
            format!(
                "The saved RCON port, {}, isn't a port (1 to 65535). Enter the right one {}.",
                self.port,
                crate::failure::Front::current().key_settings(Slot::Rcon)
            )
        })?;
        Ok(crate::rcon::RconOptions::new(
            &self.host,
            port,
            self.password.expose(),
        ))
    }
}

/// What the agent reads of the settings: `provider` is "cli" for a coding CLI (never in config.json).
#[derive(Clone, Debug, Default)]
pub struct AgentConfig {
    pub provider: Option<String>,
    pub model: String,
    pub manner: Manner,
    pub local: Option<LocalModel>,
    pub openai: Option<LocalModel>,
    /// The profile's own cheats setting (any backend); a local or OpenAI-compatible one's block says the same.
    pub cheats: Option<bool>,
    /// A Claude model's own effort level (another kind's is in its block or its CLI's options).
    pub effort: Option<String>,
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
    pub api_key: Secret,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credentials: Option<IndexMap<Slot, Binding>>,
    #[serde(default)]
    pub model: String,
    #[serde(flatten)]
    pub manner: Manner,
    /// The effort level of a model that has no profile of its own to hold it: a Claude model, or a coding CLI's model
    /// that was detected and never saved (by profile name).
    #[serde(
        default,
        rename = "profileEffort",
        skip_serializing_if = "Option::is_none"
    )]
    pub profile_effort: Option<IndexMap<String, String>>,
    /// The general `effort` above (0.2.79's; kept for it) has been carried to the models it applied to.
    #[serde(
        default,
        rename = "effortPerModel",
        skip_serializing_if = "Option::is_none"
    )]
    pub effort_per_model: Option<bool>,
    /// Every saved game connection, `rcon`'s among them (`connections`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connections: Option<Vec<crate::connections::Connection>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rcon: Option<RconSettings>,
    #[serde(default, rename = "appId")]
    pub app_id: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

// ---------------------------------------------------------------------------------------------------------------------
// Paths

pub use crate::paths::{data_dir, home_dir};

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
                "Couldn't get the {} ({why}). Unlock your system's keyring (credential store), set {} for this run, or enter it again {where_}.",
                slot.label(),
                slot.env_var(),
                where_ = crate::failure::Front::current().key_settings(slot)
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
    /// The data folder (`create`: made private if missing), or why it can't be worked out.
    pub fn dir(&self, create: bool) -> Result<PathBuf, String> {
        match &self.data_dir {
            Some(d) => {
                if create {
                    let _ = std::fs::create_dir_all(d);
                }
                Ok(d.clone())
            }
            None => data_dir(create),
        }
    }
    pub fn config_file(&self, create: bool) -> Result<PathBuf, String> {
        Ok(self.dir(create)?.join("config.json"))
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
    pub fn credentials(&self) -> Result<Credentials, String> {
        let env = self.env();
        let store: Arc<dyn SecretStore> = match &self.store {
            Some(s) => s.clone(),
            None if env.get(NO_KEYRING) == Some("1") => Arc::new(NoStore),
            None => Arc::from(os_store(crate::credentials::SERVICE)),
        };
        Ok(Credentials::new(CredentialsOptions {
            store,
            dir: self.dir(!self.read_only)?,
            env,
            timeout: self.timeout,
            write: self.write.clone(),
        }))
    }
}
