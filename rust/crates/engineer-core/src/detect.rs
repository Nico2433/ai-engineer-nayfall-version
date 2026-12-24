//! What the owner can choose from without running --setup : the installed coding CLIs
//! (version-gated as cli/resolve does), the configured servers' models, and OpenCode's. The slow part (programs, HTTP)
//! runs in the background into a cache (`ModelCatalog`), never in the runner's tick; `catalog::choices_found` is the
//! pure part that merges config and cache.
use crate::cli::backends::{child_env, process_env};
use crate::cli::resolve::{parse_version, run_quiet, version_verdict, which};
use crate::config::*;
use crate::profiles::materialize;
use crate::setup::managed_settings;
use async_trait::async_trait;
use indexmap::IndexMap;
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;
use tokio::sync::Notify;

/// How long a detection stands before the next catalog read starts another in the background.
pub const DETECT_TTL_MS: u64 = 10 * 60 * 1000;

/// Default loopback addresses used by the Strata Qwen launcher and Radiance.
pub(crate) const LOCAL_ENGINES: [(&str, &str, &str); 2] = [
    ("http://127.0.0.1:8095", "strata", "Strata"),
    ("http://127.0.0.1:8000", "radiance", "Radiance"),
];

/// What a background look found. `unavailable` says why a coding CLI isn't offered (shown in the terminal).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Detection {
    /// A coding CLI found and accepted (by `CliKind::as_str`): its selectable model ids (empty: only its own default).
    pub cli: IndexMap<String, Vec<String>>,
    pub unavailable: IndexMap<String, String>,
    /// Models of each configured server: "<backend> <address>" -> ids; absent when it couldn't be asked.
    pub endpoints: IndexMap<String, Vec<String>>,
    /// The saved address that answered for a server in `endpoints` (one server may be saved under several spellings).
    pub asked: IndexMap<String, String>,
    /// Engine labels confirmed by the model list, keyed like `endpoints`.
    pub local_engines: IndexMap<String, &'static str>,
    /// Servers whose key is missing: "<backend> <address>".
    pub keyless: Vec<String>,
    /// Probes that failed for a reason that says nothing about what is there (a server that timed out or was busy, a program that
    /// didn't answer): "endpoint <backend> <address>" and "cli <kind>". Absent, refused and empty answers are not in it.
    pub transient: Vec<Probe>,
}

/// What Claude Code's `--model` accepts as an alias.
pub const CLAUDE_CODE_MODELS: [&str; 3] = [MODEL_KEYS[0], MODEL_KEYS[2], MODEL_KEYS[1]];

/// The base of an OpenAI-compatible server's API: the address, with `/v1` added unless its path already names a
/// version (`/v1`, `/api/paas/v4`, `/v1beta/openai`).
pub fn api_base(url: &str) -> String {
    let base = trim_url(url);
    let version = |segment: &str| {
        let number = segment.strip_prefix('v').unwrap_or("");
        let after = number.trim_start_matches(|c: char| c.is_ascii_digit());
        after.len() < number.len()
            && (after.is_empty() || after.starts_with("alpha") || after.starts_with("beta"))
    };
    let versioned = url::Url::parse(&base).is_ok_and(|u| u.path().split('/').any(version));
    if versioned {
        base
    } else {
        format!("{base}/v1")
    }
}

/// The address a server's model list is asked at.
pub fn models_url(url: &str) -> String {
    format!("{}/models", api_base(url))
}

fn dedup(ids: impl Iterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for id in ids {
        if !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

/// The ids in a `/v1/models` answer, in its order, de-duplicated. Anything else is no list.
pub fn parse_model_list(body: &Value) -> Vec<String> {
    parse_model_list_checked(body).unwrap_or_default()
}

/// The same, but telling a list that is really empty (`{"data": []}`) from an answer that isn't one at all (no `data` array: an
/// error page, another shape): None for the latter.
pub fn parse_model_list_checked(body: &Value) -> Option<Vec<String>> {
    let data = body.get("data").and_then(Value::as_array)?;
    let ids = model_ids(data.iter());
    // Rows, none of them usable: not a list this app reads (only an empty array is "no models").
    if ids.is_empty() && !data.is_empty() {
        return None;
    }
    Some(ids)
}

fn model_ids<'a>(rows: impl Iterator<Item = &'a Value>) -> Vec<String> {
    dedup(
        rows.filter_map(|m| m.get("id").and_then(Value::as_str))
            .filter(|id| !id.trim().is_empty() && id.encode_utf16().count() <= 200)
            .map(String::from),
    )
}

/// `parse_codex_models`, telling a catalog with no models (`{"models": []}`) from output that isn't a catalog (not JSON, no
/// `models` array): None for the latter.
pub fn parse_codex_models_checked(text: &str) -> Option<Vec<String>> {
    let value = serde_json::from_str::<Value>(text).ok()?;
    let models = value.get("models").and_then(Value::as_array)?;
    let ids = parse_codex_models(text);
    if ids.is_empty() && !models.is_empty() {
        return None;
    }
    Some(ids)
}

/// The slugs in `codex debug models` (a JSON catalog): the ones it lists to pick from, else every one.
pub fn parse_codex_models(text: &str) -> Vec<String> {
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return vec![];
    };
    let list: Vec<&Value> = value
        .get("models")
        .and_then(Value::as_array)
        .map(|a| a.iter().collect())
        .unwrap_or_default();
    let slugs = |shown: bool| -> Vec<String> {
        list.iter()
            .filter(|m| m.get("slug").is_some_and(Value::is_string))
            .filter(|m| {
                !shown
                    || m.get("visibility")
                        .is_none_or(|v| v.is_null() || v == "list")
            })
            .map(|m| m["slug"].as_str().unwrap().to_string())
            .collect()
    };
    let picked = slugs(true);
    dedup(
        if picked.is_empty() {
            slugs(false)
        } else {
            picked
        }
        .into_iter(),
    )
}

/// Dependencies of the background look, replaceable in tests.
#[async_trait(?Send)]
pub trait DetectDeps {
    /// Err: the look itself failed (the cache keeps its earlier result).
    fn which(&self, command: &str) -> Result<Option<String>, String>;
    /// Runs a program (own home, short timeout) and returns its output, or None when it failed.
    async fn run(&self, path: &str, args: &[&str], kind: CliKind) -> Option<String>;
    async fn fetch_json(&self, url: &str, key: Option<&str>) -> Result<Value, FetchError>;
    /// A stored profile's key: Err(Credential) when the settings expect one that can't be read.
    async fn key(&self, config: &Config, p: &StoredProfile) -> Result<Option<String>, ConfigError>;
    fn exists(&self, path: &str) -> bool {
        Path::new(path).exists()
    }
}

/// Looks at the machine: which coding CLIs are installed and accepted (their version, the administrator's policy), what
/// models each offers, and what each configured or known local server lists.
pub async fn detect(config: &Config, deps: &dyn DetectDeps) -> Result<Detection, String> {
    let mut found = Detection::default();
    let mut copy = config.clone();
    materialize(&mut copy);
    let stored: Vec<StoredProfile> = copy.profiles.clone().unwrap_or_default();

    // Servers first (OpenCode's list adds the local ones). One saved under several spellings is one server.
    let mut servers: IndexMap<String, Vec<&StoredProfile>> = IndexMap::new();
    for p in &stored {
        servers
            .entry(endpoint_key(p.backend, &p.url))
            .or_default()
            .push(p);
    }
    for (key, profiles) in &servers {
        ask_server(config, deps, key, profiles, &mut found).await;
    }
    let done: Vec<String> = servers.keys().cloned().collect();

    // No credentials or generation requests for unconfigured servers. Require the engine's
    // model-card signature: another service (for example vLLM) can use the same port.
    for (url, owner, label) in LOCAL_ENGINES {
        let key = endpoint_key(Backend::Local, url);
        if done.contains(&key) {
            continue;
        }
        if let Ok(body) = deps.fetch_json(&models_url(url), None).await
            && let Some(ids) = engine_models(&body, owner)
            && !ids.is_empty()
        {
            found.local_engines.insert(key.clone(), label);
            found.endpoints.insert(key, ids);
        }
    }

    for kind in CLI_KINDS {
        let Some(path) = deps.which(kind.command())? else {
            continue;
        };
        let output = deps.run(&path, &["--version"], kind).await;
        if output.is_none() {
            // It was there but didn't answer (slow, busy, killed): not the same as an old version.
            found.transient.push(Probe::Cli(kind));
            continue;
        }
        let verdict = version_verdict(kind, output.as_deref().and_then(parse_version));
        if let Some(why) = verdict.refuse {
            found.unavailable.insert(kind.as_str().into(), why);
            continue;
        }
        let exists = |p: &str| deps.exists(p);
        let managed = managed_settings(kind, &exists);
        // (A detected model is never offered under an administrator's policy, even when a saved profile allowed it: the
        // allowance is that profile's, not extended to the ones made here.)
        if !managed.is_empty() {
            found.unavailable.insert(
                kind.as_str().into(),
                format!("{} has machine-wide settings ({}); only a profile with \"allowManagedPolicy\" in config.json uses it (docs/coding-clis.md).", kind.label(), managed.join(", ")),
            );
            continue;
        }
        let ids = match kind {
            CliKind::ClaudeCode => CLAUDE_CODE_MODELS.iter().map(|s| s.to_string()).collect(),
            CliKind::Codex => {
                let listed = deps.run(&path, &["debug", "models"], kind).await;
                match listed.as_deref().and_then(parse_codex_models_checked) {
                    Some(ids) => ids,
                    // Nothing came, or it wasn't Codex's catalog: not "no models".
                    None => {
                        found.transient.push(Probe::Cli(kind));
                        vec![]
                    }
                }
            }
            CliKind::OpenCode => {
                let listed = deps.run(&path, &["models", "--standalone"], kind).await;
                if listed.is_none() {
                    found.transient.push(Probe::Cli(kind));
                }
                let text = listed.unwrap_or_default();
                let ids: Vec<String> = crate::opencode_model::parse_models(&text);
                // Text that holds no model at all is an empty list only when it is empty; a message in its place is a failure.
                if ids.is_empty()
                    && !text.trim().is_empty()
                    && !found.transient.contains(&Probe::Cli(kind))
                {
                    found.transient.push(Probe::Cli(kind));
                }
                ids
            }
        };
        found.cli.insert(kind.as_str().into(), ids);
    }
    Ok(found)
}

/// Lists the models of one server. Each saved address is asked with its own key and no other: the ones with a key first, in
/// the order saved, then (a local server only) one that needs none; the first that answers stands for the server.
async fn ask_server(
    config: &Config,
    deps: &dyn DetectDeps,
    key: &str,
    profiles: &[&StoredProfile],
    found: &mut Detection,
) {
    let mut read: Vec<(String, &Option<Binding>)> = vec![];
    let mut ways: Vec<(&str, Option<String>)> = vec![];
    let mut keyless = false;
    for &p in profiles {
        let saved = (trim_url(&p.url), &p.credential);
        if read.contains(&saved) {
            continue;
        }
        read.push(saved);
        match deps.key(config, p).await {
            Ok(secret) if secret.is_some() || p.backend == Backend::Local => {
                ways.push((&p.url, secret));
            }
            Ok(_) | Err(ConfigError::Credential { .. }) => keyless = true,
            Err(_) => {}
        }
    }
    ways.sort_by_key(|(_, secret)| secret.is_none());
    let mut transient = false;
    for (url, secret) in ways {
        let body = match deps.fetch_json(&models_url(url), secret.as_deref()).await {
            Ok(body) => body,
            // A refusal (401, 403, 404…) is an answer too; a timeout, a connection that failed or a server error says nothing.
            Err(e) => {
                transient |= transient_failure(e);
                continue;
            }
        };
        let engine = LOCAL_ENGINES
            .iter()
            .find(|(url, _, _)| key == endpoint_key(Backend::Local, url))
            .and_then(|(_, owner, label)| engine_models(&body, owner).map(|ids| (ids, *label)));
        let models = match engine {
            Some((ids, label)) => {
                found.local_engines.insert(key.into(), label);
                Some(ids)
            }
            None => parse_model_list_checked(&body),
        };
        match models {
            // (An empty list is an answer: nothing is offered there now.)
            Some(ids) if ids.is_empty() => {}
            Some(ids) => {
                found.endpoints.insert(key.into(), ids);
                found.asked.insert(key.into(), trim_url(url));
            }
            // A 200 that isn't a model list (an error page, another API): says nothing about what is there.
            None => {
                transient = true;
                continue;
            }
        }
        return;
    }
    if keyless {
        found.keyless.push(key.into());
    } else if transient {
        found.transient.push(Probe::Endpoint(key.into()));
    }
}

fn engine_models(body: &Value, owner: &str) -> Option<Vec<String>> {
    let rows = body.get("data")?.as_array()?;
    let is_ours = |m: &&Value| m["owned_by"].as_str() == Some(owner);
    rows.iter().any(|m| is_ours(&m)).then(|| {
        model_ids(rows.iter().filter(is_ours).filter(|m| {
            m.pointer("/capabilities/chat").and_then(Value::as_bool) != Some(false)
                && m.pointer("/architecture/output_modalities")
                    .and_then(Value::as_array)
                    .is_none_or(|modalities| modalities.iter().any(|v| v == "text"))
        }))
    })
}

/// `^[\w.-]+\/\S+$` (ASCII word characters, as JavaScript's \w).
pub fn opencode_id(line: &str) -> bool {
    let Some((head, tail)) = line.split_once('/') else {
        return false;
    };
    !head.is_empty()
        && head
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
        && !tail.is_empty()
        && !tail.chars().any(|c| c.is_whitespace())
}

/// Something a look asks, that can fail without saying anything about what is there.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Probe {
    Cli(CliKind),
    /// A server, by its backend and address.
    Endpoint(String),
}

/// Where the catalog gets its detection from (`Profiles`); `maybe_refresh` starts a look in the background if one is due.
pub trait DetectionSource {
    fn snapshot(&self) -> Rc<Detection>;
    fn maybe_refresh(&self) {}
    /// A first look has completed (an empty snapshot before it says nothing about what is there).
    fn ready(&self) -> bool {
        true
    }
    /// The settings were changed: the next look is about these.
    fn follow(&self, _config: &Config) {}
}

/// A fixed detection (tests).
impl DetectionSource for Detection {
    fn snapshot(&self) -> Rc<Detection> {
        Rc::new(self.clone())
    }
}

/// Why a server's model list didn't come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FetchError {
    /// The server's HTTP status.
    Status(u16),
    /// None at all: a timeout, a refused connection, or an answer that wasn't JSON.
    NoAnswer,
}

/// A failure that says nothing about what is there: no answer, a server error, a timeout status or a rate limit. Any other
/// status (401, 403, 404…) is the server's answer.
pub fn transient_failure(error: FetchError) -> bool {
    match error {
        FetchError::Status(status) => status >= 500 || status == 408 || status == 429,
        FetchError::NoAnswer => true,
    }
}

/// How many looks in a row, and for how long, a probe that keeps failing is still taken as what the last good look found.
pub const MAX_STALE_LOOKS: u32 = 3;
pub const MAX_STALE_MS: u64 = 30 * 60 * 1000;

/// Where each failing probe stands: how many looks in a row it has failed and when the first of them was (ms).
pub type Misses = BTreeMap<Probe, (u32, u64)>;

/// A probe that failed for a reason that says nothing (`Detection::transient`) keeps what the last look found, for at most
/// `MAX_STALE_LOOKS` looks in a row and `MAX_STALE_MS`; after that the models are gone like any that isn't there. A program or server
/// that is absent, refused (`unavailable`, `keyless`, a 401) or answered with nothing is taken as it is, at once; so is any probe
/// that worked, and its failure count starts again.
pub fn merge_probes(
    before: &Detection,
    mut now: Detection,
    misses: &mut Misses,
    at_ms: u64,
) -> Detection {
    let failing = now.transient.clone();
    misses.retain(|k, _| failing.contains(k));
    for key in &failing {
        let kept_data = match key {
            Probe::Endpoint(k) => {
                before.endpoints.contains_key(k) && !now.endpoints.contains_key(k)
            }
            Probe::Cli(kind) => {
                let k = kind.as_str();
                before.cli.get(k).is_some_and(|m| !m.is_empty())
                    && now.cli.get(k).is_none_or(|m| m.is_empty())
                    && !now.unavailable.contains_key(k)
            }
        };
        if !kept_data {
            misses.remove(key);
            continue;
        }
        let (n, first) = misses.get(key).copied().unwrap_or((0, at_ms));
        let (n, first) = (n + 1, first);
        misses.insert(key.clone(), (n, first));
        if n > MAX_STALE_LOOKS || at_ms.saturating_sub(first) > MAX_STALE_MS {
            continue; // (too long: gone)
        }
        match key {
            Probe::Endpoint(k) => {
                if let Some(models) = before.endpoints.get(k) {
                    now.endpoints.insert(k.clone(), models.clone());
                    if let Some(address) = before.asked.get(k) {
                        now.asked.insert(k.clone(), address.clone());
                    }
                    if let Some(label) = before.local_engines.get(k) {
                        now.local_engines.insert(k.clone(), label);
                    }
                }
            }
            Probe::Cli(kind) => {
                if let Some(models) = before.cli.get(kind.as_str()) {
                    now.cli.insert(kind.as_str().into(), models.clone());
                }
            }
        }
    }
    now
}

/// The cached detection: `snapshot()` never waits; `refresh()` looks again (once at a time) and `stale()` says a look is
/// due. A new look replaces the cache only when it ends, so a slow program or server never holds anything up.
pub struct ModelCatalog {
    config: RefCell<Config>,
    /// The servers or keys changed, or the player asked, since the last look began.
    changed: Cell<bool>,
    deps: Rc<dyn DetectDeps>,
    now: Box<dyn Fn() -> u64>,
    found: RefCell<Rc<Detection>>,
    at: Cell<u64>,
    running: Cell<bool>,
    looked: Cell<bool>,
    done: Notify,
    /// Something outside (a sign-in made in another process) that makes the look due when it changes: its value as the last look saw it.
    trigger: RefCell<Option<Box<dyn Fn() -> u64>>>,
    seen_trigger: Cell<u64>,
    misses: RefCell<Misses>,
}

impl ModelCatalog {
    pub fn new(
        config: Config,
        deps: Rc<dyn DetectDeps>,
        now: Box<dyn Fn() -> u64>,
    ) -> Rc<ModelCatalog> {
        Rc::new(ModelCatalog {
            config: RefCell::new(config),
            changed: Cell::new(false),
            deps,
            now,
            found: RefCell::new(Rc::new(Detection::default())),
            at: Cell::new(0),
            running: Cell::new(false),
            looked: Cell::new(false),
            done: Notify::new(),
            trigger: RefCell::new(None),
            seen_trigger: Cell::new(0),
            misses: RefCell::new(Misses::new()),
        })
    }

    /// A value that is read before each decision to look again; when it changes the look is due at once (a sign-in made by
    /// another program of the app, say, that the cache can't know about).
    pub fn set_trigger(&self, f: Box<dyn Fn() -> u64>) {
        self.seen_trigger.set(f());
        *self.trigger.borrow_mut() = Some(f);
    }

    pub fn with_clock(config: Config, deps: Rc<dyn DetectDeps>) -> Rc<ModelCatalog> {
        ModelCatalog::new(
            config,
            deps,
            Box::new(|| {
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0)
            }),
        )
    }

    pub fn stale(&self) -> bool {
        let changed = self
            .trigger
            .borrow()
            .as_ref()
            .is_some_and(|f| f() != self.seen_trigger.get());
        !self.running.get()
            && (changed
                || self.changed.get()
                || (self.now)().saturating_sub(self.at.get()) > DETECT_TTL_MS)
    }

    /// Takes the settings as they are now; the look is due at once when the servers it asks, or their keys, are others.
    pub fn follow(&self, config: &Config) {
        let before = self.config.replace(config.clone());
        if asked_of(&before) != asked_of(config) {
            self.changed.set(true);
        }
    }

    /// What is there may be new (the player says so, or saved a key): a look under way may have asked before that, so `refresh`
    /// makes another after it.
    pub fn look_again(&self) {
        self.changed.set(true);
    }

    /// Starts a look unless one is running that nothing has outdated since; resolves when it ends (never fails).
    pub async fn refresh(&self) {
        while self.running.get() {
            while self.running.get() {
                let waiting = self.done.notified();
                if !self.running.get() {
                    break;
                }
                waiting.await;
            }
            if !self.changed.get() {
                return;
            }
        }
        self.running.set(true);
        self.changed.set(false);
        if let Some(f) = self.trigger.borrow().as_ref() {
            self.seen_trigger.set(f());
        }
        let config = self.config.borrow().clone();
        if let Ok(found) = detect(&config, self.deps.as_ref()).await {
            let before = self.found.borrow().clone();
            let merged = merge_probes(&before, found, &mut self.misses.borrow_mut(), (self.now)());
            *self.found.borrow_mut() = Rc::new(merged);
        }
        self.at.set((self.now)());
        self.looked.set(true);
        self.running.set(false);
        self.done.notify_waiters();
    }
}

/// What of the settings a look depends on (which keys, by their bindings: a value held in memory changes nothing).
fn asked_of(config: &Config) -> Config {
    let mut asked = Config {
        provider: config.provider.clone(),
        local: config.local.clone(),
        openai: config.openai.clone(),
        profiles: config.profiles.clone(),
        credentials: config.credentials.clone(),
        ..Default::default()
    };
    for slot in crate::credentials::SLOTS {
        set_secret(&mut asked, slot, None);
    }
    asked
}

impl DetectionSource for Rc<ModelCatalog> {
    fn snapshot(&self) -> Rc<Detection> {
        self.found.borrow().clone()
    }
    fn ready(&self) -> bool {
        self.looked.get()
    }
    fn follow(&self, config: &Config) {
        ModelCatalog::follow(self, config);
    }
    /// A look in the background when one is due; returns at once.
    fn maybe_refresh(&self) {
        if self.stale() {
            let me = self.clone();
            tokio::task::spawn_local(async move { me.refresh().await });
        }
    }
}

/// The real machine: programs on the PATH (run with a clean environment in a throwaway home), HTTP without redirects (a
/// key goes only to the address it is bound to, never to wherever an answer points).
pub struct RealDeps {
    pub options: ConfigOptions,
    /// OpenCode's own home (its app-owned login): the environment and folder `opencode models` runs in.
    #[allow(clippy::type_complexity)]
    /// None from it: its home couldn't be made private, so OpenCode isn't run at all.
    pub opencode_env:
        Option<Box<dyn Fn() -> Option<(BTreeMap<String, String>, std::path::PathBuf)>>>,
}

#[async_trait(?Send)]
impl DetectDeps for RealDeps {
    fn which(&self, command: &str) -> Result<Option<String>, String> {
        let path = self
            .options
            .cli_path
            .clone()
            .unwrap_or_else(crate::paths::process_path);
        Ok(which(command, &path).map(|p| p.to_string_lossy().into_owned()))
    }

    async fn run(&self, path: &str, args: &[&str], kind: CliKind) -> Option<String> {
        let (env, cwd, limit, scratch) = match (&self.opencode_env, kind, args.first()) {
            (Some(f), CliKind::OpenCode, Some(&"models")) => {
                let (vars, cwd) = f()?;
                (vars, cwd, 60, None)
            }
            _ => {
                let scratch =
                    std::env::temp_dir().join(format!("aie-det-{}", uuid::Uuid::new_v4().simple()));
                std::fs::create_dir_all(&scratch).ok()?;
                (
                    child_env(
                        &process_env(),
                        &scratch.to_string_lossy(),
                        false,
                        &BTreeMap::new(),
                    ),
                    scratch.clone(),
                    20,
                    Some(scratch),
                )
            }
        };
        let (path, args): (std::path::PathBuf, Vec<String>) =
            (path.into(), args.iter().map(|s| s.to_string()).collect());
        let ran = tokio::task::spawn_blocking(move || {
            let a: Vec<&str> = args.iter().map(String::as_str).collect();
            run_quiet(&path, &a, &env, &cwd, Duration::from_secs(limit))
        })
        .await
        .ok()
        .flatten();
        if let Some(s) = scratch {
            let _ = std::fs::remove_dir_all(s);
        }
        // (Only a program that succeeded: its words, as cli/resolve reads --version; a failed one's stderr is no version.)
        match ran {
            Some((0, text)) => Some(text),
            _ => None,
        }
    }

    async fn fetch_json(&self, url: &str, key: Option<&str>) -> Result<Value, FetchError> {
        let client = crate::http::no_redirect_client();
        let mut req = client.get(url).timeout(Duration::from_secs(8));
        if let Some(k) = key {
            req = req.header("authorization", format!("Bearer {k}"));
        }
        let response = req.send().await.map_err(|_| FetchError::NoAnswer)?;
        if !response.status().is_success() {
            return Err(FetchError::Status(response.status().as_u16()));
        }
        response
            .json::<Value>()
            .await
            .map_err(|_| FetchError::NoAnswer)
    }

    async fn key(&self, config: &Config, p: &StoredProfile) -> Result<Option<String>, ConfigError> {
        let profile = crate::catalog::Profile::Stored {
            label: String::new(),
            profile: p.clone(),
        };
        // (The credential store may take its time.)
        let (config, options) = (config.clone(), self.options.clone());
        tokio::task::spawn_blocking(move || {
            crate::catalog::profile_key(&config, &profile, &options)
        })
        .await
        .unwrap_or_else(|e| Err(ConfigError::Invalid(e.to_string())))
    }
}
