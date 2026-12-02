//! Credentials (API keys and the RCON password) kept out of config.json: in the OS credential store, else an
//! environment variable, else a private credentials.json (owner-only on Unix, not encrypted). Port of
//! app/src/credentials.ts. Nothing here ever logs or returns a value in an error.
use crate::store::SecretStore;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

/// One credential per backend, plus the helper's copy of the RCON password.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Slot {
    Anthropic,
    Openai,
    Local,
    Rcon,
}

pub const SLOTS: [Slot; 4] = [Slot::Anthropic, Slot::Openai, Slot::Local, Slot::Rcon];

impl Slot {
    pub fn as_str(self) -> &'static str {
        match self {
            Slot::Anthropic => "anthropic",
            Slot::Openai => "openai",
            Slot::Local => "local",
            Slot::Rcon => "rcon",
        }
    }
    pub fn env_var(self) -> &'static str {
        match self {
            Slot::Anthropic => "AI_ENGINEER_ANTHROPIC_API_KEY",
            Slot::Openai => "AI_ENGINEER_OPENAI_API_KEY",
            Slot::Local => "AI_ENGINEER_LOCAL_API_KEY",
            Slot::Rcon => "AI_ENGINEER_RCON_PASSWORD",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Slot::Anthropic => "Anthropic API key",
            Slot::Openai => "OpenAI-compatible API key",
            Slot::Local => "local model server's API key",
            Slot::Rcon => "RCON password",
        }
    }
}

/// Set to 1 to never touch the OS credential store.
pub const NO_KEYRING: &str = "AI_ENGINEER_NO_KEYRING";
pub const SERVICE: &str = "ai-engineer";
/// How long one store operation may take (a locked keyring can sit on an unlock prompt).
pub const STORE_TIMEOUT: Duration = Duration::from_secs(10);

/// The environment the credentials module reads (the real one, or a test's own).
#[derive(Clone, Default, Debug)]
pub struct Env(pub HashMap<String, String>);

impl Env {
    pub fn process() -> Env {
        Env(std::env::vars().collect())
    }
    pub fn with(mut self, key: &str, value: &str) -> Env {
        self.0.insert(key.into(), value.into());
        self
    }
    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(String::as_str)
    }
}

/// A credential's name in the store: per install (`appId`), backend, endpoint and generation (`id`).
pub fn credential_name(app_id: &str, slot: Slot, endpoint: &str, id: Option<&str>) -> String {
    match id {
        Some(id) if !id.is_empty() => format!("{app_id}/{}/{endpoint}#{id}", slot.as_str()),
        _ => format!("{app_id}/{}/{endpoint}", slot.as_str()),
    }
}

/// A fresh generation id.
pub fn new_generation() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// A private file write that failed. `renamed`: the new file is in place, only its durability is uncertain.
#[derive(Debug, Clone)]
pub struct WriteError {
    pub message: String,
    pub renamed: bool,
}

impl std::fmt::Display for WriteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for WriteError {}

#[derive(Clone, Default)]
pub struct WriteOptions {
    /// For tests: replace the rename that puts the file in place, and the folder flush after it.
    pub rename: Option<fn(&Path, &Path) -> std::io::Result<()>>,
    pub sync_dir: Option<fn(&Path) -> std::io::Result<()>>,
    /// Pretend to be on Windows (no owner-only mode, no folder flush).
    pub windows: Option<bool>,
}

impl WriteOptions {
    pub fn is_windows(&self) -> bool {
        self.windows.unwrap_or(cfg!(windows))
    }
}

fn sync_dir(dir: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        fs::File::open(dir)?.sync_all()
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
        Ok(())
    }
}

/// Writes a file only its owner can read (Unix): an exclusive 0600 temp file, flushed, renamed over the target, then
/// the folder flushed. Before the rename nothing changed (the temp file is removed).
pub fn write_private(path: &Path, text: &str, options: &WriteOptions) -> Result<(), WriteError> {
    let tmp = PathBuf::from(format!(
        "{}.{}.{}.tmp",
        path.display(),
        std::process::id(),
        uuid::Uuid::new_v4()
    ));
    let result = (|| -> std::io::Result<()> {
        let mut open = fs::OpenOptions::new();
        open.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
        let mut file = open.open(&tmp)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        drop(file);
        match options.rename {
            Some(rename) => rename(&tmp, path),
            None => fs::rename(&tmp, path),
        }
    })();
    if let Err(e) = result {
        let _ = fs::remove_file(&tmp);
        return Err(WriteError {
            message: e.to_string(),
            renamed: false,
        });
    }
    if options.is_windows() {
        return Ok(());
    }
    let dir = path.parent().unwrap_or(Path::new("."));
    if let Err(e) = options.sync_dir.unwrap_or(sync_dir)(dir) {
        return Err(WriteError {
            message: format!("{e} (after the file was replaced)"),
            renamed: true,
        });
    }
    Ok(())
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Resolved {
    pub value: Option<String>,
    pub from: Option<From>,
    /// Why the OS store couldn't be read.
    pub store_error: Option<String>,
    /// Why credentials.json couldn't be read.
    pub file_error: Option<String>,
    /// The store and credentials.json hold different values: neither is used.
    pub conflict: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum From {
    Store,
    Env,
    File,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PutResult {
    /// `existed`: the name already held this value before (so it isn't this write's to undo).
    Stored {
        existed: bool,
    },
    Unavailable(String),
    /// Something else is already stored under that name.
    Conflict,
    /// The store took the value but gave back something else.
    Mismatch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilePut {
    Stored,
    Existed,
    Conflict,
}

pub struct Credentials {
    pub file: PathBuf,
    store: Arc<dyn SecretStore>,
    env: Env,
    timeout: Duration,
    write: WriteOptions,
    /// Set once an operation timed out or failed: later ones fail at once, nothing is retried blindly.
    down: Mutex<Option<String>>,
}

pub struct CredentialsOptions {
    pub store: Arc<dyn SecretStore>,
    pub dir: PathBuf,
    pub env: Env,
    pub timeout: Option<Duration>,
    pub write: WriteOptions,
}

impl Credentials {
    pub fn new(o: CredentialsOptions) -> Credentials {
        Credentials {
            file: o.dir.join("credentials.json"),
            store: o.store,
            env: o.env,
            timeout: o.timeout.unwrap_or(STORE_TIMEOUT),
            write: o.write,
            down: Mutex::new(None),
        }
    }

    /// One store call, bounded: past the timeout its late result is discarded.
    fn op<T: Send + 'static>(
        &self,
        run: impl FnOnce(Arc<dyn SecretStore>) -> Result<T, String> + Send + 'static,
    ) -> Result<T, String> {
        if let Some(down) = self.down.lock().unwrap().clone() {
            return Err(down);
        }
        let (tx, rx) = mpsc::channel();
        let store = self.store.clone();
        std::thread::spawn(move || {
            let _ = tx.send(run(store));
        });
        let result = match rx.recv_timeout(self.timeout) {
            Ok(r) => r,
            Err(_) => Err(format!(
                "the credential store didn't answer within {} s",
                (self.timeout.as_millis() as f64 / 1000.0).round()
            )),
        };
        if let Err(e) = &result {
            *self.down.lock().unwrap() = Some(e.clone());
        }
        result
    }

    pub fn unavailable(&self) -> Option<String> {
        self.down.lock().unwrap().clone()
    }

    fn store_get(&self, name: &str) -> Result<Option<String>, String> {
        let name = name.to_string();
        self.op(move |s| s.get(&name))
    }

    /// The OS store, then (when `env`) the slot's variable, then credentials.json. A store or file error is reported,
    /// not taken as "none"; a store value that differs from the file's is a conflict.
    pub fn resolve(&self, name: &str, slot: Slot, env: bool) -> Resolved {
        let (stored, store_error) = match self.store_get(name) {
            Ok(v) => (v, None),
            Err(e) => (None, Some(e)),
        };
        let (file, file_error) = match self.read_file() {
            Ok(m) => (m.get(name).cloned(), None),
            Err(e) => (None, Some(e)),
        };
        if let Some(stored) = stored.filter(|s| !s.is_empty()) {
            if file.as_ref().is_some_and(|f| *f != stored) {
                return Resolved {
                    conflict: true,
                    ..Default::default()
                };
            }
            return Resolved {
                value: Some(stored),
                from: Some(From::Store),
                file_error,
                ..Default::default()
            };
        }
        if env {
            if let Some(v) = self.from_env(slot) {
                return Resolved {
                    value: Some(v),
                    from: Some(From::Env),
                    store_error,
                    file_error,
                    ..Default::default()
                };
            }
        }
        if let Some(f) = file.filter(|f| !f.is_empty()) {
            return Resolved {
                value: Some(f),
                from: Some(From::File),
                store_error,
                ..Default::default()
            };
        }
        Resolved {
            store_error,
            file_error,
            ..Default::default()
        }
    }

    pub fn from_env(&self, slot: Slot) -> Option<String> {
        self.env
            .get(slot.env_var())
            .filter(|v| !v.is_empty())
            .map(String::from)
    }

    /// Stores a value under a name (a fresh generation, or the same value again) and reads it back.
    pub fn put(&self, name: &str, value: &str) -> PutResult {
        assert!(!value.is_empty(), "Refusing to store an empty credential");
        let existing = match self.store_get(name) {
            Ok(v) => v,
            Err(e) => return PutResult::Unavailable(e),
        };
        if existing.as_deref() == Some(value) {
            return PutResult::Stored { existed: true };
        }
        if existing.as_deref().is_some_and(|e| !e.is_empty()) {
            return PutResult::Conflict;
        }
        let (n, v) = (name.to_string(), value.to_string());
        if let Err(e) = self.op(move |s| s.set(&n, &v)) {
            // A write that failed or timed out may or may not have landed: reported, never retried.
            return PutResult::Unavailable(e);
        }
        match self.store_get(name) {
            Ok(Some(got)) if got == value => PutResult::Stored { existed: false },
            Ok(_) => PutResult::Mismatch,
            Err(e) => PutResult::Unavailable(e),
        }
    }

    /// Removes a name from the store and credentials.json. Returns what went wrong, if anything.
    pub fn remove(&self, name: &str) -> Option<String> {
        let mut errors = vec![];
        if let Err(e) = self.drop_file(name) {
            errors.push(e);
        }
        let n = name.to_string();
        if let Err(e) = self.op(move |s| s.delete(&n)) {
            errors.push(e);
        }
        (!errors.is_empty()).then(|| errors.join("; "))
    }

    /// The private fallback, credentials.json; a different value already under that name is a conflict.
    pub fn put_file(&self, name: &str, value: &str) -> Result<FilePut, String> {
        let mut all = self.read_file()?;
        match all.get(name) {
            Some(v) if v == value => return Ok(FilePut::Existed),
            Some(_) => return Ok(FilePut::Conflict),
            None => {}
        }
        all.insert(name.into(), value.into());
        self.write_file(&all)?;
        Ok(FilePut::Stored)
    }

    pub fn drop_file(&self, name: &str) -> Result<(), String> {
        let mut all = self.read_file()?;
        if all.shift_remove(name).is_none() {
            return Ok(());
        }
        self.write_file(&all)
    }

    /// credentials.json's entries. Only a missing file is empty: unreadable or malformed is an error.
    pub fn read_file(&self) -> Result<IndexMap<String, String>, String> {
        let text = match fs::read_to_string(&self.file) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(IndexMap::new()),
            Err(e) => {
                return Err(format!(
                    "{} can't be read ({})",
                    self.file.display(),
                    e.kind()
                ));
            }
        };
        let value: serde_json::Value = serde_json::from_str(&text)
            .map_err(|_| format!("{} isn't valid JSON", self.file.display()))?;
        let bad = || format!("{} isn't a list of credentials", self.file.display());
        let obj = value.as_object().ok_or_else(bad)?;
        let mut out = IndexMap::new();
        for (k, v) in obj {
            out.insert(k.clone(), v.as_str().ok_or_else(bad)?.to_string());
        }
        Ok(out)
    }

    fn write_file(&self, all: &IndexMap<String, String>) -> Result<(), String> {
        if all.is_empty() {
            return match fs::remove_file(&self.file) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(e.to_string()),
            };
        }
        let text = serde_json::to_string_pretty(all).map_err(|e| e.to_string())?;
        write_private(&self.file, &text, &self.write).map_err(|e| e.message)
    }

    pub fn write_options(&self) -> &WriteOptions {
        &self.write
    }
}
