//! The rest of app/test/detect.test.ts: what is detected on the machine (coding CLIs, servers' models), how it merges into
//! the choices, how choosing a detected model saves it, and the catalog's background cache.
#![allow(clippy::type_complexity)]
#[path = "../common/mod.rs"]
mod common;
use async_trait::async_trait;
use common::fakes::local;
use common::*;
use engineer_core::catalog::*;
use engineer_core::config::*;
use engineer_core::credentials::{Env, Slot, credential_name};
use engineer_core::detect::*;
use engineer_core::profiles::active_name;
use engineer_core::runner::{CatalogEntry, MODELS_PER_PROVIDER, MODELS_TOTAL, bound_catalog};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

mod choices;
mod levels;
mod look;
mod names;
mod spellings;
use look::*;

const APP2: &str = "app-1";
const LOCAL: &str = "http://127.0.0.1:9999";
const OPENAI: &str = "https://api.openai.com/v1";
/// The same server as detection names it (`server_identity`).
const OPENAI_SERVER: &str = "https://api.openai.com";
const OTHER: &str = "http://127.0.0.1:9998";

fn settings() -> Config {
    serde_json::from_value(json!({
        "provider": "local",
        "local": {"url": LOCAL, "model": "qwen3:4b", "context": 32768, "think": true, "apiKey": "SENTINEL-local"},
        "apiKey": "", "model": "sonnet", "effort": "medium", "humor": 2,
        "rcon": {"host": "127.0.0.1", "port": 27015, "password": "SENTINEL-rcon"},
        "appId": APP2,
        "credentials": {
            "local": {"endpoint": LOCAL, "source": "saved", "id": "g0"},
            "rcon": {"endpoint": "127.0.0.1:27015", "source": "saved", "id": "g0", "envAllowed": true},
        }
    }))
    .unwrap()
}

fn found(f: impl FnOnce(&mut Detection)) -> Detection {
    let mut d = Detection::default();
    f(&mut d);
    d
}

fn ids(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

fn names(list: &[Choice]) -> Vec<String> {
    list.iter().map(|c| c.profile.name().to_string()).collect()
}

fn no_env() -> Env {
    Env::default()
}

fn cli_profile(v: Value) -> CliProfile {
    serde_json::from_value(v).unwrap()
}
