//! Shared helpers for the integration tests: a private data folder and an in-memory credential store per test.
#![allow(dead_code)]
pub mod fakes;
pub mod http;
use engineer_core::config::*;
use engineer_core::credentials::{Env, Slot, credential_name};
use engineer_core::store::MemStore;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new(tag: &str) -> TempDir {
        let p = std::env::temp_dir().join(format!("aie-{tag}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&p).unwrap();
        TempDir(p)
    }
    pub fn path(&self) -> &Path {
        &self.0
    }
    pub fn join(&self, f: &str) -> PathBuf {
        self.0.join(f)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A folder with a program `name` that prints `version` (a shell script; on Windows a `.cmd`): for tests that need a coding CLI
/// on the PATH without depending on the machine having one installed. Use it as `cli_path`.
pub fn fake_program_dir(name: &str, version: &str) -> TempDir {
    let dir = TempDir::new("fakeprog");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let f = dir.join(name);
        std::fs::write(&f, format!("#!/bin/sh\necho '{version}'\n")).unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    #[cfg(windows)]
    std::fs::write(
        dir.join(&format!("{name}.cmd")),
        format!("@echo {version}\r\n"),
    )
    .unwrap();
    dir
}

pub const APP: &str = "app-1";
pub const SLOT_LIST: [Slot; 4] = [Slot::Anthropic, Slot::Openai, Slot::Local, Slot::Rcon];

pub fn secret(slot: Slot) -> &'static str {
    match slot {
        Slot::Anthropic => "SENTINEL-anthropic-0123456789abcdefghij",
        Slot::Openai => "SENTINEL-openai-xyz",
        Slot::Local => "SENTINEL-local-123",
        Slot::Rcon => "SENTINEL-rcon-456",
    }
}

pub fn endpoint(slot: Slot) -> &'static str {
    match slot {
        Slot::Anthropic => "https://api.anthropic.com",
        Slot::Openai => "https://api.openai.com/v1",
        Slot::Local => "http://localhost:8080",
        Slot::Rcon => "127.0.0.1:27015",
    }
}

pub fn base(slot: Slot) -> String {
    credential_name(APP, slot, endpoint(slot), None)
}

pub fn g0(slot: Slot) -> String {
    format!("{}#g0", base(slot))
}

/// The generation names stored for a slot's endpoint.
pub fn generations(store: &MemStore, slot: Slot, ep: &str) -> Vec<String> {
    let prefix = format!("{}#", credential_name(APP, slot, ep, None));
    store
        .names()
        .into_iter()
        .filter(|n| n.starts_with(&prefix))
        .collect()
}

pub fn values_for(store: &MemStore, slot: Slot, ep: Option<&str>) -> Vec<String> {
    generations(store, slot, ep.unwrap_or(endpoint(slot)))
        .iter()
        .filter_map(|n| store.value(n))
        .collect()
}

/// An older version's config.json: every credential in plaintext, the Claude one inactive.
pub fn legacy() -> Value {
    json!({
        "provider": "local",
        "local": {"url": "http://localhost:8080/", "model": "qwen", "context": 16384, "think": true, "apiKey": secret(Slot::Local)},
        "openai": {"url": "https://api.openai.com/v1", "model": "gpt-5-mini", "context": 128000, "think": false, "apiKey": secret(Slot::Openai)},
        "apiKey": secret(Slot::Anthropic),
        "model": "sonnet",
        "effort": "medium",
        "humor": 2,
        "rcon": {"host": "127.0.0.1", "port": 27015, "password": secret(Slot::Rcon)},
        "appId": APP,
    })
}

/// The same settings migrated: no values, every slot bound to generation g0.
pub fn migrated() -> Value {
    let mut c = legacy();
    c.as_object_mut().unwrap().remove("apiKey");
    c["local"].as_object_mut().unwrap().remove("apiKey");
    c["openai"].as_object_mut().unwrap().remove("apiKey");
    c["rcon"].as_object_mut().unwrap().remove("password");
    c["local"]["url"] = json!("http://localhost:8080");
    let mut creds = serde_json::Map::new();
    for slot in SLOT_LIST {
        creds.insert(
            slot.as_str().into(),
            json!({"endpoint": endpoint(slot), "source": "saved", "id": "g0"}),
        );
    }
    c["credentials"] = Value::Object(creds);
    c
}

pub struct Fx {
    pub dir: TempDir,
    pub store: Arc<MemStore>,
    pub warnings: Arc<Mutex<Vec<String>>>,
}

impl Fx {
    pub fn new() -> Fx {
        Fx {
            dir: TempDir::new("config"),
            store: Arc::new(MemStore::default()),
            warnings: Arc::new(Mutex::new(vec![])),
        }
    }
    pub fn filled() -> Fx {
        let fx = Fx::new();
        for slot in SLOT_LIST {
            fx.store.put(&g0(slot), secret(slot));
        }
        fx
    }
    pub fn opts(&self) -> ConfigOptions {
        let w = self.warnings.clone();
        ConfigOptions {
            store: Some(self.store.clone()),
            env: Some(Env::default()),
            warn: Some(Arc::new(move |l| w.lock().unwrap().push(l.to_string()))),
            data_dir: Some(self.dir.0.clone()),
            ..Default::default()
        }
    }
    pub fn config_file(&self) -> PathBuf {
        self.dir.join("config.json")
    }
    pub fn creds_file(&self) -> PathBuf {
        self.dir.join("credentials.json")
    }
    pub fn write(&self, v: &Value) {
        std::fs::write(self.config_file(), serde_json::to_string_pretty(v).unwrap()).unwrap();
    }
    pub fn on_disk(&self) -> String {
        std::fs::read_to_string(self.config_file()).unwrap()
    }
    pub fn disk_json(&self) -> Value {
        serde_json::from_str(&self.on_disk()).unwrap()
    }
    pub fn warnings(&self) -> String {
        self.warnings.lock().unwrap().join("\n")
    }
    pub fn warning_list(&self) -> Vec<String> {
        self.warnings.lock().unwrap().clone()
    }
}

pub fn expect_secret_free(text: &str, extra: &[&str]) {
    for slot in SLOT_LIST {
        assert!(!text.contains(secret(slot)), "{text}");
    }
    for v in extra {
        assert!(!text.contains(v));
    }
    assert!(!text.contains("apiKey"));
    assert!(!text.contains("password"));
}

#[cfg(unix)]
pub fn mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

/// The tools whose newest answer replaces the older one, as the mod marks them.
pub fn latest() -> std::collections::HashSet<String> {
    ["observe", "inventory"].map(String::from).into()
}

/// Whether a process still runs. A killed child nobody has waited for yet still answers `kill 0`; it counts as gone.
pub fn alive(pid: u32) -> bool {
    let zombie = std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|s| {
        s.rsplit(')')
            .next()
            .is_some_and(|r| r.trim_start().starts_with('Z'))
    });
    engineer_core::fsx::pid_alive(pid) && !zombie
}
