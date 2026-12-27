//! Port of app/test/config.test.ts (migration, reading, URLs, no leaks, setup keys, saving). The two TS tests that
//! spawn bun children (uncaught CredentialError, eval:planets) and the source-grep one have no Rust equivalent:
//! the Rust error type carries no values by construction (`credential_error_carries_no_values` covers its views).
#[path = "../common/mod.rs"]
mod common;
use common::*;
use engineer_core::config::*;
use engineer_core::credentials::{Env, Slot, credential_name};
use engineer_core::setup::{KeyChoice, ask_secret, confirm_env, keep_option};
use engineer_core::store::MemStore;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

mod connections;
mod migration;
mod reading;
mod saving;

fn load(fx: &Fx) -> Result<Option<Config>, ConfigError> {
    load_config(&fx.opts())
}

fn env(pairs: &[(&str, &str)]) -> Env {
    pairs.iter().fold(Env::default(), |e, (k, v)| e.with(k, v))
}

fn all_slots(fx: &Fx) -> ConfigOptions {
    ConfigOptions {
        slots: Some(SLOT_LIST.to_vec()),
        ..fx.opts()
    }
}

fn save_opts<'a>(fx: &Fx, previous: &Config, changes: &[(Slot, Change)]) -> SaveOptions<'a> {
    SaveOptions {
        config: fx.opts(),
        previous: Some(previous.clone()),
        changes: changes.iter().cloned().collect(),
        ..Default::default()
    }
}

fn loaded(fx: &Fx) -> Config {
    fx.write(&migrated());
    load_config(&all_slots(fx)).unwrap().unwrap()
}

fn cred_err(r: Result<Option<Config>, ConfigError>) -> (Slot, String) {
    match r {
        Err(ConfigError::Credential { slot, message }) => (slot, message),
        other => panic!("expected a CredentialError, got {other:?}"),
    }
}
